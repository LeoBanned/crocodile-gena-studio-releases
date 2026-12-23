//! AMD Ray Reconstruction tools for the selected OptiScaler game.
use super::*;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Tool {
    OpenRR,
    OtterRR,
}
use Tool::*;
const TOOLS: [Tool; 2] = [OpenRR, OtterRR];
const MARKER: &str = ".cgs-rr.json";

impl Tool {
    fn repo(self) -> &'static str {
        match self {
            OpenRR => "OpenNeuralRendering/OpenRR",
            OtterRR => "TheAutomatic/OtterRR",
        }
    }
    fn stem(self) -> &'static str {
        match self {
            OpenRR => "openrr-amd",
            OtterRR => "OtterRR",
        }
    }
    fn asi(self) -> PathBuf {
        Path::new("optiscaler/plugins").join(format!("{}.asi", self.stem()))
    }
    fn ini(self) -> PathBuf {
        PathBuf::from(format!("{}.ini", self.stem()))
    }
    fn other(self) -> Tool {
        if self == OpenRR {
            OtterRR
        } else {
            OpenRR
        }
    }
}

fn generation(name: &str) -> Option<u8> {
    let upper = name.to_ascii_uppercase().replace("(TM)", "");
    if !upper.contains("RADEON") {
        return None;
    }
    for word in upper.split_whitespace() {
        let model = word.trim_start_matches(|c: char| !c.is_ascii_digit());
        let digits = model.trim_end_matches(|c: char| !c.is_ascii_digit());
        match digits {
            "740" | "760" | "780" | "8050" | "8060" | "890" | "880" | "860" | "840"
                if model.ends_with('M') =>
            {
                return Some(3)
            }
            "7400" | "7500" | "7600" | "7700" | "7800" | "7900"
                if upper.contains("RX") || upper.contains("PRO W") =>
            {
                return Some(3)
            }
            "9060" | "9070" | "9700" if upper.contains("RX") || upper.contains("PRO") => {
                return Some(4)
            }
            _ => {}
        }
    }
    None
}

pub(super) fn adapters() -> Vec<String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let Some(root) = std::env::var_os("SystemRoot") else {
            return vec![];
        };
        let ps = PathBuf::from(root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        if let Ok(output)=std::process::Command::new(ps)
            .args(["-NoProfile","-NonInteractive","-Command",
                "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-CimInstance Win32_VideoController | Where-Object { $_.ConfigManagerErrorCode -eq 0 } | Select-Object -ExpandProperty Name"])
            .creation_flags(0x08000000).output(){
            return String::from_utf8_lossy(&output.stdout).lines().map(|s|s.trim().to_owned()).collect();
        }
    }
    vec![]
}

#[derive(Deserialize, Clone)]
struct Asset {
    name: String,
    browser_download_url: String,
    digest: Option<String>,
    size: u64,
}
#[derive(Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}
impl Release {
    fn asset(&self, tool: Tool, extra: bool) -> Result<&Asset, String> {
        let prefix = match (tool, extra) {
            (OpenRR, true) => "openrr-gfx11-",
            (OpenRR, false) => "openrr-amd-asi-",
            (OtterRR, _) => "otterrr-",
        };
        let mut options = self.assets.iter().filter(|a| {
            let name = a.name.to_ascii_lowercase();
            name.starts_with(prefix)
                && name.ends_with(".zip")
                && !name.contains("source")
                && !name.contains("debug")
        });
        let asset = options.next().ok_or_else(|| {
            format!(
                "{} · {}: отсутствует {prefix}*.zip",
                tool.repo(),
                self.tag_name
            )
        })?;
        if options.next().is_some() {
            return Err("В релизе несколько вариантов ZIP. Проверьте релиз на GitHub.".into());
        }
        let url = format!(
            "https://github.com/{}/releases/download/{}/{}",
            tool.repo(),
            self.tag_name,
            asset.name
        );
        if asset.browser_download_url != url || asset.size == 0 || asset.size > MAX_ARCHIVE_BYTES {
            return Err("Неожиданный файл в релизе GitHub".into());
        }
        Ok(asset)
    }
}

fn latest(tool: Tool) -> Result<Release, String> {
    let url = format!(
        "https://api.github.com/repos/{}/releases/latest",
        tool.repo()
    );
    let res = http_client(25)?
        .get(url)
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?;
    let release: Release =
        serde_json::from_reader(res.take(4 * 1024 * 1024)).map_err(|e| e.to_string())?;
    release.asset(tool, false)?;
    Ok(release)
}

fn hash(path: &Path) -> Result<String, String> {
    let mut sha = Sha256::new();
    let mut file = fs::File::open(path).map_err(err)?;
    std::io::copy(&mut file, &mut sha).map_err(err)?;
    Ok(format!("{:x}", sha.finalize()))
}
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn unpack(
    asset: &Asset,
    stage: &Path,
    label: &str,
    app: Option<&AppHandle>,
) -> Result<PathBuf, String> {
    let archive = stage.join(format!("{label}.zip"));
    let expected = asset
        .digest
        .as_deref()
        .and_then(|s| s.strip_prefix("sha256:"))
        .ok_or("GitHub не предоставил SHA-256 для архива")?;
    download_archive(&asset.browser_download_url, &archive, app, &asset.name)?;
    if hash(&archive)? != expected {
        return Err("SHA-256 архива не совпадает с GitHub".into());
    }
    let dest = stage.join(label);
    let mut zip = zip::ZipArchive::new(fs::File::open(&archive).map_err(err)?).map_err(err)?;
    let mut remaining = 512u64 * 1024 * 1024;
    for i in 0..zip.len() {
        let file = zip.by_index(i).map_err(err)?;
        remaining = remaining
            .checked_sub(file.size())
            .ok_or("Слишком большой архив")?;
        if file.enclosed_name().is_none() || file.name().contains(':') || file.is_symlink() {
            return Err("Недопустимый путь в архиве".into());
        }
    }
    drop(zip);
    extract_zip_safe(&archive, &dest)?;
    Ok(dest)
}

fn game_dir(exe: &str) -> Result<PathBuf, String> {
    let path = Path::new(exe);
    if !path.is_file()
        || !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
    {
        return Err("Выберите EXE игры".into());
    }
    path.parent()
        .map(Path::to_path_buf)
        .ok_or("Нет папки игры".into())
}

#[derive(Serialize, Deserialize)]
struct Record {
    version: String,
    asi_hash: String,
    ini_hash: String,
    files: Vec<String>,
}
fn record(root: &Path, tool: Tool) -> Option<Record> {
    serde_json::from_slice(&fs::read(root.join(tool.stem()).join(MARKER)).ok()?).ok()
}

fn ensure_paths(root: &Path, tool: Tool) -> Result<(), String> {
    for rel in [
        PathBuf::from("optiscaler"),
        PathBuf::from("optiscaler/plugins"),
        tool.asi(),
        tool.ini(),
        PathBuf::from(tool.stem()),
        PathBuf::from(INI_FILE),
    ] {
        let path = root.join(rel);
        if let Ok(meta) = fs::symlink_metadata(&path) {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & 0x400 != 0 {
                    return Err(format!("Обнаружена ссылка: {}", display_path(&path)));
                }
            }
            if meta.is_symlink() {
                return Err("Символическая ссылка в пути установки".into());
            }
        }
    }
    Ok(())
}

fn inventory(data: &Path) -> Result<Vec<String>, String> {
    let mut files = Vec::new();
    for entry in WalkDir::new(data) {
        let e = entry.map_err(err)?;
        if e.file_type().is_symlink() {
            return Err("Ссылка в папке плагина".into());
        }
        if e.file_type().is_file() {
            let rel = e
                .path()
                .strip_prefix(data)
                .map_err(err)?
                .to_string_lossy()
                .to_string();
            if rel != MARKER {
                files.push(rel)
            }
        }
    }
    files.sort();
    Ok(files)
}

// Stage and validate everything before touching the game's files. On a locked
// destination, restore the original entries in reverse order.
pub(super) fn commit(
    root: &Path,
    stage: &Path,
    entries: Vec<(PathBuf, Option<PathBuf>)>,
) -> Result<(), String> {
    let mut moved = Vec::new();
    let result = (|| -> std::io::Result<()> {
        for (i, (rel, new)) in entries.into_iter().enumerate() {
            let dest = root.join(rel);
            if dest.try_exists()? {
                let old = stage.join(format!("old-{i}"));
                fs::rename(&dest, &old)?;
                moved.push((old, dest.clone()));
            }
            if let Some(src) = new {
                fs::rename(&src, &dest)?;
                moved.push((dest, src));
            }
        }
        Ok(())
    })();
    if let Err(e) = result {
        let mut failed = false;
        for (from, to) in moved.into_iter().rev() {
            if fs::rename(from, to).is_err() {
                failed = true
            }
        }
        if failed {
            return Err(format!(
                "Не удалось откатить изменения. Копии в {}: {e}",
                display_path(stage)
            ));
        }
        return Err(format!("Закройте игру и проверьте доступ к файлам: {e}"));
    }
    Ok(())
}

fn apply(
    root: &Path,
    tool: Tool,
    stage: tempfile::TempDir,
    package: Option<(&Path, &str)>,
) -> Result<(), String> {
    ensure_paths(root, tool)?;
    let data = PathBuf::from(tool.stem());
    let asi = tool.asi();
    let ini = tool.ini();
    for file in [&asi, &ini] {
        let path = root.join(file);
        if path.exists() && !path.is_file() {
            return Err(format!("Ожидался файл: {}", display_path(&path)));
        }
    }
    let current = record(root, tool);
    if let Some(old) = &current {
        if root.join(&asi).exists() && hash(&root.join(&asi))? != old.asi_hash {
            return Err("ASI изменён вручную. Сохраните и уберите его перед обновлением.".into());
        }
        let existing = inventory(&root.join(&data))?;
        if existing.iter().any(|f| old.files.binary_search(f).is_err()) {
            return Err(
                "В папке плагина найдены дополнительные файлы. Перенесите их перед изменением."
                    .into(),
            );
        }
    } else if package.is_none() || root.join(&asi).exists() || root.join(&data).exists() {
        return Err("Обнаружена сторонняя установка. Уберите её вручную перед установкой.".into());
    }
    let mut entries = vec![];
    if let Some((src, version)) = package {
        if root.join(tool.other().asi()).exists() {
            return Err("Сначала удалите другой RR-плагин".into());
        }
        let source_asi = match tool {
            OpenRR => src.join("plugins/openrr-amd.asi"),
            OtterRR => src.join("OptiScaler/plugins/OtterRR.asi"),
        };
        let source_data = src.join(&data);
        let source_ini = src.join(&ini);
        if !source_asi.is_file() || !source_data.join("shaders").is_dir() || !source_ini.is_file() {
            return Err("В архиве отсутствуют ASI, INI или шейдеры".into());
        }
        let opti = root.join(INI_FILE);
        if !opti.is_file() || !root.join("optiscaler").is_dir() {
            return Err("Сначала установите OptiScaler".into());
        }
        let patched = stage.path().join(INI_FILE);
        fs::write(&patched, fs::read_to_string(&opti).map_err(err)?).map_err(err)?;
        set_load_asi_plugins_in_ini(&patched, true)?;
        let replace_ini = !root.join(&ini).exists()
            || current
                .as_ref()
                .is_some_and(|c| hash(&root.join(&ini)).ok().as_ref() == Some(&c.ini_hash));
        let rec = Record {
            version: version.into(),
            asi_hash: hash(&source_asi)?,
            ini_hash: if replace_ini {
                hash(&source_ini)?
            } else {
                String::new()
            },
            files: inventory(&source_data)?,
        };
        fs::write(
            source_data.join(MARKER),
            serde_json::to_vec(&rec).map_err(err)?,
        )
        .map_err(err)?;
        if replace_ini {
            entries.push((ini, Some(source_ini)));
        }
        fs::create_dir_all(root.join("optiscaler/plugins")).map_err(err)?;
        entries.push((data, Some(source_data)));
        entries.push((PathBuf::from(INI_FILE), Some(patched)));
        entries.push((asi, Some(source_asi)));
    } else {
        entries.push((asi, None));
        entries.push((data, None));
        if current.is_some_and(|c| hash(&root.join(&ini)).ok() == Some(c.ini_hash)) {
            entries.push((ini, None));
        }
    }
    if let Err(e) = commit(root, stage.path(), entries) {
        let _ = stage.keep();
        return Err(e);
    }
    Ok(())
}

pub(super) fn remove_managed(root: &Path) -> Result<(), String> {
    for tool in TOOLS {
        if record(root, tool).is_some() {
            let stage = tempfile::Builder::new()
                .prefix(".cgs-rr-")
                .tempdir_in(root)
                .map_err(err)?;
            apply(root, tool, stage, None)?;
        }
    }
    Ok(())
}

fn install(root: &Path, tool: Tool, rdna: u8, app: Option<&AppHandle>) -> Result<(), String> {
    super::unity::reject_single(root)?;
    if !matches!(rdna, 3 | 4) {
        return Err("Требуется AMD RDNA 3 или 4".into());
    }
    ensure_paths(root, tool)?;
    if !root.join(INI_FILE).is_file() || !root.join("optiscaler").is_dir() {
        return Err("Сначала установите OptiScaler".into());
    }
    if root.join(tool.other().asi()).exists() {
        return Err("Сначала удалите другой RR-плагин".into());
    }
    let release = latest(tool)?;
    let stage = tempfile::Builder::new()
        .prefix(".cgs-rr-")
        .tempdir_in(root)
        .map_err(err)?;
    let src = unpack(release.asset(tool, false)?, stage.path(), "plugin", app)?;
    let shaders = src.join(tool.stem()).join("shaders-gfx11");
    if tool == OpenRR && rdna == 3 && !shaders.is_dir() {
        let extra = unpack(release.asset(tool, true)?, stage.path(), "gfx11", app)?;
        fs::rename(extra.join("opennr-rr.shaders-gfx11"), &shaders).map_err(err)?;
    }
    if rdna == 3 && !shaders.join("ae.spv").is_file() {
        return Err("Нет шейдеров RDNA 3".into());
    }
    check_cancelled()?;
    emit_progress(app, "install", "Установка Ray Reconstruction…", 0, 0, 0.);
    apply(root, tool, stage, Some((&src, &release.tag_name)))
}

#[tauri::command]
pub(crate) async fn rr_status(exe: String) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move||{
        let dir=game_dir(&exe)?;
        let gpu=adapters();
        let tools=TOOLS.map(|t|{
            let version=record(&dir,t).map(|r|r.version);
            let active=dir.join(t.asi()).is_file();
            json!({"id":t,"active":active,"version":version,"foreign":version.is_none()&&(active||dir.join(t.stem()).exists())})
        });
        Ok(json!({"gpu":gpu,"rdna":gpu.iter().filter_map(|s|generation(s)).min(),"tools":tools,
            "ready":dir.join(INI_FILE).is_file() && dir.join("optiscaler").is_dir()}))
    }).await.map_err(err)?
}

#[tauri::command]
pub(crate) async fn rr_latest(tool: Tool) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || latest(tool).map(|r| r.tag_name))
        .await
        .map_err(err)?
}

#[tauri::command]
pub(crate) async fn rr_apply(
    app: AppHandle,
    exe: String,
    tool: Tool,
    remove: bool,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let root = game_dir(&exe)?;
        let _lock = tempfile::Builder::new()
            .prefix(".cgs-rr-lock")
            .rand_bytes(0)
            .tempfile_in(&root)
            .map_err(err)?;
        if remove {
            let stage = tempfile::Builder::new()
                .prefix(".cgs-rr-")
                .tempdir_in(&root)
                .map_err(err)?;
            apply(&root, tool, stage, None)
        } else {
            INSTALL_CANCELLED.store(false, Ordering::SeqCst);
            let rdna = adapters()
                .iter()
                .filter_map(|n| generation(n))
                .min()
                .ok_or("Требуется AMD RDNA 3 или 4")?;
            install(&root, tool, rdna, Some(&app))
        }
    })
    .await
    .map_err(err)?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn models() {
        for (gpu, gen) in [
            ("AMD Radeon RX 6700", None),
            ("AMD Radeon RX 7900 XTX", Some(3)),
            ("AMD Radeon(TM) 780M", Some(3)),
            ("AMD Radeon RX 9070 XT", Some(4)),
            ("NVIDIA GeForce RTX 4070", None),
            ("AMD Radeon Graphics", None),
        ] {
            assert_eq!(generation(gpu), gen);
        }
    }
    #[test]
    fn rollback_on_missing_source() {
        let root = tempfile::tempdir().unwrap();
        let stage = tempfile::tempdir_in(root.path()).unwrap();
        fs::write(root.path().join("old"), "original").unwrap();
        assert!(commit(
            root.path(),
            stage.path(),
            vec![("old".into(), Some(stage.path().join("missing")))]
        )
        .is_err());
        assert_eq!(
            fs::read_to_string(root.path().join("old")).unwrap(),
            "original"
        );
    }
    fn setup() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("OptiScaler/plugins")).unwrap();
        fs::write(
            dir.path().join("OptiScaler/plugins/MFGUnlocker.asi"),
            "existing",
        )
        .unwrap();
        fs::write(
            dir.path().join(INI_FILE),
            "[Plugins]\nLoadAsiPlugins=false\n",
        )
        .unwrap();
        dir
    }
    #[test]
    fn local_plugin_lifecycle() {
        for t in TOOLS {
            let dir = setup();
            let root = dir.path();
            for v in ["1", "2"] {
                let stage = tempfile::tempdir_in(root).unwrap();
                let src = stage.path().join("plugin");
                fs::create_dir_all(src.join(t.stem()).join("shaders")).unwrap();
                fs::write(src.join(t.stem()).join("shaders/test"), v).unwrap();
                fs::write(src.join(t.ini()), v).unwrap();
                let asi = if t == OpenRR {
                    src.join("plugins/openrr-amd.asi")
                } else {
                    src.join(t.asi())
                };
                fs::create_dir_all(asi.parent().unwrap()).unwrap();
                fs::write(asi, v).unwrap();
                apply(root, t, stage, Some((&src, v))).unwrap();
                assert_eq!(record(root, t).unwrap().version, v);
                assert_eq!(fs::read_to_string(root.join(t.asi())).unwrap(), v);
                assert!(fs::read_to_string(root.join(INI_FILE))
                    .unwrap()
                    .contains("LoadAsiPlugins=true"));
                if v == "1" {
                    fs::write(root.join(t.ini()), "custom").unwrap()
                }
            }
            assert!(install(root, t.other(), 4, None).is_err());
            remove_managed(root).unwrap();
            assert_eq!(fs::read_to_string(root.join(t.ini())).unwrap(), "custom");
            assert!(!root.join(t.asi()).exists());
            assert!(!root.join(t.stem()).exists());
            assert!(root.join("OptiScaler/plugins/MFGUnlocker.asi").is_file());
        }
    }
    #[test]
    #[ignore = "downloads the latest official GitHub archives to a temporary fixture"]
    fn actual_packages() {
        println!("Adapters: {:?}", adapters());
        for t in TOOLS {
            let dir = setup();
            let root = dir.path();
            install(root, t, 3, None).unwrap();
            println!("Installed {:?} {}", t, record(root, t).unwrap().version);
            assert!(root.join(t.asi()).is_file());
            assert!(root.join(t.ini()).is_file());
            assert!(root.join(t.stem()).join("shaders-gfx11/ae.spv").is_file());
            apply(root, t, tempfile::tempdir_in(root).unwrap(), None).unwrap();
            assert!(!root.join(t.ini()).exists());
        }
    }
}
