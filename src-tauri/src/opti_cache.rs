use super::*;
use sha2::{Digest, Sha256};
use std::sync::OnceLock;

static BASE: OnceLock<PathBuf> = OnceLock::new();
pub(super) fn set_base(base: PathBuf) {
    let _ = BASE.set(base);
}
pub(super) fn base() -> Option<&'static Path> {
    BASE.get().map(PathBuf::as_path)
}
pub(super) fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
pub(super) fn key(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
pub(super) fn hash(path: &Path) -> Result<String, String> {
    let mut h = Sha256::new();
    std::io::copy(&mut fs::File::open(path).map_err(err)?, &mut h).map_err(err)?;
    Ok(format!("{:x}", h.finalize()))
}
pub(super) fn write_json(path: &Path, v: &impl Serialize) -> Result<(), String> {
    let parent = path.parent().ok_or("Нет папки кэша")?;
    fs::create_dir_all(parent).map_err(err)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(err)?;
    serde_json::to_writer(&mut tmp, v).map_err(err)?;
    tmp.persist(path).map_err(err)?;
    Ok(())
}
pub(super) fn json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

type Inventory = BTreeMap<String, String>;
fn inventory(root: &Path) -> Result<Inventory, String> {
    let mut files = Inventory::new();
    for entry in WalkDir::new(root) {
        let e = entry.map_err(err)?;
        if e.file_type().is_dir() {
            continue;
        }
        if !e.file_type().is_file() {
            return Err("Недопустимый файл в кэше".into());
        }
        let rel = e
            .path()
            .strip_prefix(root)
            .map_err(err)?
            .to_str()
            .ok_or("Неверное имя файла")?;
        files.insert(rel.into(), hash(e.path())?);
    }
    Ok(files)
}

pub(super) struct Unpacked {
    path: PathBuf,
    _tmp: Option<tempfile::TempDir>,
}
impl Unpacked {
    pub(super) fn path(&self) -> &Path {
        &self.path
    }
}

// A new directory becomes visible only after extraction and hashing have finished.
pub(super) fn unpack(base: Option<&Path>, archive: &Path, kind: &str) -> Result<Unpacked, String> {
    let parent = base.map(|b| b.join("optiscaler/unpacked").join(kind));
    let Some(parent) = parent.filter(|p| fs::create_dir_all(p).is_ok()) else {
        let temp = tempfile::tempdir().map_err(err)?;
        extract_archive(archive, temp.path())?;
        return Ok(Unpacked {
            path: temp.path().into(),
            _tmp: Some(temp),
        });
    };
    if !matches!(
        archive
            .extension()
            .and_then(|v| v.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("zip" | "7z")
    ) {
        return Err("Поддерживаются только архивы .7z и .zip".into());
    }
    let id = hash(archive)?;
    let dest = parent.join(&id);
    let valid = || {
        json::<Inventory>(&dest.join("files.json")).is_some_and(|expected| {
            !expected.is_empty() && inventory(&dest.join("data")).is_ok_and(|v| v == expected)
        })
    };
    if valid() {
        return Ok(Unpacked {
            path: dest.join("data"),
            _tmp: None,
        });
    }
    let tmp = tempfile::tempdir_in(&parent).map_err(err)?;
    let path = tmp.path().join("data");
    fs::create_dir(&path).map_err(err)?;
    extract_archive(archive, &path)?;
    check_cancelled()?;
    let items = inventory(&path)?;
    if items.is_empty() || hash(archive)? != id {
        return Err("Архив пуст или изменился при распаковке".into());
    }
    write_json(&tmp.path().join("files.json"), &items)?;
    if dest.exists() && !valid() {
        let bad = tempfile::tempdir_in(&parent).map_err(err)?;
        let _ = fs::rename(&dest, bad.path().join("invalid"));
    }
    if fs::rename(tmp.path(), &dest).is_err() && !valid() {
        return Ok(Unpacked {
            path,
            _tmp: Some(tmp),
        });
    }
    // Retain two complete extractions per component. Never prune archives or repair data.
    let mut dirs: Vec<_> = fs::read_dir(&parent)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_str()?.to_owned();
            if name == id
                || name.len() != 64
                || !name.bytes().all(|b| b.is_ascii_hexdigit())
                || !e.file_type().ok()?.is_dir()
                || !e.path().join("files.json").is_file()
            {
                return None;
            }
            Some((e.metadata().ok()?.modified().ok()?, e.path()))
        })
        .collect();
    dirs.sort_by_key(|v| std::cmp::Reverse(v.0));
    for (time, p) in dirs.into_iter().skip(1) {
        if time.elapsed().is_ok_and(|t| t.as_secs() > 3600) {
            let _ = fs::remove_dir_all(p);
        }
    }
    Ok(Unpacked {
        path: dest.join("data"),
        _tmp: None,
    })
}

#[derive(Serialize, Deserialize, PartialEq, Debug)]
pub(super) struct Stamp(PathBuf, u64, SystemTime);
pub(super) fn stamp(path: &Path) -> Option<Stamp> {
    let m = fs::symlink_metadata(path).ok()?;
    if m.file_type().is_symlink() {
        return None;
    }
    Some(Stamp(path.into(), m.len(), m.modified().ok()?))
}
#[derive(Serialize, Deserialize)]
struct Report<T> {
    stamps: Vec<Stamp>,
    result: T,
}
pub(super) fn analysis<T: Serialize + serde::de::DeserializeOwned>(
    root: Option<&Path>,
    path: &Path,
    kind: &str,
    scan: impl FnOnce(&mut Vec<Stamp>) -> (T, bool),
) -> T {
    let file = root.map(|b| {
        b.join("optiscaler/analysis-v1").join(format!(
            "{kind}-{}.json",
            key(path.to_string_lossy().as_bytes())
        ))
    });
    if let Some(report) = file.as_deref().and_then(json::<Report<T>>) {
        if !report.stamps.is_empty()
            && report
                .stamps
                .iter()
                .all(|s| stamp(&s.0).as_ref() == Some(s))
        {
            return report.result;
        }
    }
    let mut stamps = Vec::new();
    let (result, complete) = scan(&mut stamps);
    if let Some(f) = file.filter(|_| {
        complete && !stamps.is_empty() && stamps.iter().all(|s| stamp(&s.0).as_ref() == Some(s))
    }) {
        let _ = write_json(
            &f,
            &Report {
                stamps,
                result: &result,
            },
        );
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalidation() {
        let tmp = tempfile::tempdir().unwrap();
        let exe = tmp.path().join("game.exe");
        fs::write(&exe, b"initial").unwrap();
        let scan = |v: usize| {
            analysis(Some(tmp.path()), &exe, "exe", |stamps| {
                stamps.push(stamp(&exe).unwrap());
                (v, true)
            })
        };
        assert_eq!(scan(1), 1);
        assert_eq!(scan(2), 1);
        fs::write(&exe, b"changed binary").unwrap();
        assert_eq!(scan(3), 3);
    }
    #[test]
    fn archive_cache_self_heals() {
        let tmp = tempfile::tempdir().unwrap();
        let zip = tmp.path().join("release.zip");
        let build = |v: &[u8]| {
            let mut writer = zip::ZipWriter::new(fs::File::create(&zip).unwrap());
            writer
                .start_file("file.dll", zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(v).unwrap();
            writer.finish().unwrap();
        };
        let get = || {
            unpack(Some(tmp.path()), &zip, "test")
                .unwrap()
                .path()
                .join("file.dll")
        };
        build(b"verified");
        let path = get();
        let date = path.metadata().unwrap().modified().unwrap();
        assert_eq!(get().metadata().unwrap().modified().unwrap(), date);
        fs::write(&path, b"broken").unwrap();
        assert_eq!(fs::read(get()).unwrap(), b"verified");
        build(b"another release");
        assert_ne!(path, get());
    }
}
