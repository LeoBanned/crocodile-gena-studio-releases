use super::*;
use sha2::{Digest, Sha256};

pub(super) const PROFILE: [(&str, &str); 3] = [
    ("fgInput", "upscaler"),
    ("fgOutput", "dlssg"),
    ("fgNvgx", "MFGUnlocker"),
];

pub(super) fn apply_profile(config: &mut OptiConfig) {
    config.fg_input = PROFILE[0].1.into();
    config.fg_output = PROFILE[1].1.into();
    config.fg_nvgx = PROFILE[2].1.into();
}

pub(super) fn game(exe: &Path) -> bool {
    let Some(dir) = exe.parent() else {
        return false;
    };
    let Some(stem) = exe.file_stem() else {
        return false;
    };
    let data = dir.join(format!("{}_Data", stem.to_string_lossy()));
    data.is_dir()
        && (dir.join("UnityPlayer.dll").is_file()
            || data.join("globalgamemanagers").is_file()
            || data.join("Managed/UnityEngine.dll").is_file()
            || data.join("Managed/UnityEngine.CoreModule.dll").is_file())
}
pub(super) fn directory(dir: &Path) -> bool {
    dir.join("UnityPlayer.dll").is_file()
        || fs::read_dir(dir).into_iter().flatten().flatten().any(|e| {
            let p = e.path();
            p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) && game(&p)
        })
}
pub(super) fn reject_single(path: &Path) -> Result<(), String> {
    let dir = if path.is_file() {
        path.parent().unwrap_or(path)
    } else {
        path
    };
    super::scene::protect(dir)?;
    if !Profile::select(directory(dir), false).independent_addons() {
        return Err(
            "Unity: установите OptiScaler, UnityUpscalerBridge и MFGUnlocker одним комплектом."
                .into(),
        );
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}
#[derive(Serialize, Deserialize)]
pub(super) struct Asset {
    name: String,
    browser_download_url: String,
    digest: String,
    size: u64,
}

pub(super) fn fetch(
    repo: &str,
    prefix: &str,
    suffix: &str,
    dest: &Path,
    app: Option<&AppHandle>,
) -> Result<String, String> {
    fetch_release(repo, "latest", prefix, suffix, dest, app)
}

pub(super) fn fetch_release(
    repo: &str,
    release: &str,
    prefix: &str,
    suffix: &str,
    dest: &Path,
    app: Option<&AppHandle>,
) -> Result<String, String> {
    let (tag, asset) = release_asset(repo, release, prefix, suffix)?;
    asset.stage(dest, app)?;
    Ok(tag)
}

pub(super) fn release_asset(
    repo: &str,
    release: &str,
    prefix: &str,
    suffix: &str,
) -> Result<(String, Asset), String> {
    let path = cache::base().map(|base| {
        base.join("optiscaler/metadata")
            .join(cache::key(format!("{repo}/{release}").as_bytes()))
    });
    let fresh = path
        .as_ref()
        .and_then(|p| p.metadata().ok()?.modified().ok()?.elapsed().ok())
        .is_some_and(|age| age < Duration::from_secs(60));
    let cached = path.as_deref().and_then(cache::json::<Release>);
    let request = || -> Result<Release, String> {
        let mut json = Vec::new();
        http_client(20)?
            .get(format!(
                "https://api.github.com/repos/{repo}/releases/{release}"
            ))
            .send()
            .and_then(|r| r.error_for_status())
            .map_err(|e| format!("{repo}: {e}"))?
            .take(MAX_RELEASE_JSON_BYTES as u64 + 1)
            .read_to_end(&mut json)
            .map_err(err)?;
        let rel: Release = serde_json::from_slice(&json).map_err(err)?;
        if let Some(p) = &path {
            let _ = cache::write_json(p, &rel);
        }
        Ok(rel)
    };
    let rel = match cached {
        Some(rel) if fresh => rel,
        Some(rel) => request().unwrap_or(rel),
        None => request()?,
    };
    if release != "latest" && release != format!("tags/{}", rel.tag_name) {
        return Err("Версия DLL не совпадает с версией MFGUnlocker".into());
    }
    let asset = rel
        .assets
        .into_iter()
        .find(|a| {
            (prefix != suffix || a.name == prefix)
                && a.name.starts_with(prefix)
                && a.name.ends_with(suffix)
                && a.browser_download_url
                    == format!(
                        "https://github.com/{repo}/releases/download/{}/{}",
                        rel.tag_name, a.name
                    )
                && a.size > 0
                && a.size < 256 * 1024 * 1024
        })
        .ok_or_else(|| format!("{repo}: файл релиза не найден"))?;
    if !asset
        .digest
        .strip_prefix("sha256:")
        .is_some_and(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()))
    {
        return Err(format!("{repo}: нет SHA-256 для {}", asset.name));
    }
    Ok((rel.tag_name, asset))
}

impl Asset {
    pub(super) fn verify(&self, path: &Path) -> Result<(), String> {
        let mut hash = Sha256::new();
        let size =
            std::io::copy(&mut fs::File::open(path).map_err(err)?, &mut hash).map_err(err)?;
        if size != self.size || format!("sha256:{:x}", hash.finalize()) != self.digest {
            return Err(format!("{}: ошибка проверки SHA-256", self.name));
        }
        Ok(())
    }

    fn download(&self, dest: &Path, app: Option<&AppHandle>) -> Result<(), String> {
        download_archive(&self.browser_download_url, dest, app, &self.name)?;
        self.verify(dest)
    }

    fn archive(&self, base: &Path) -> PathBuf {
        let folder = if self.name == "OptiScaler.dll" || self.name.starts_with("MFGUnlocker-") {
            "scene-feed"
        } else {
            "unity"
        };
        base.join("optiscaler/archives")
            .join(folder)
            .join(&self.digest[7..])
    }

    pub(super) fn stage(&self, dest: &Path, app: Option<&AppHandle>) -> Result<(), String> {
        let cache = app
            .and_then(|a| a.path().app_local_data_dir().ok())
            .map(|base| self.archive(&base));
        if let Some(path) = cache.as_ref().filter(|p| p.is_file()) {
            if fs::copy(path, dest).is_ok() && self.verify(dest).is_ok() {
                return Ok(());
            }
            let _ = fs::remove_file(dest);
        }
        self.download(dest, app)?;
        if let Some(path) = cache {
            if fs::create_dir_all(path.parent().unwrap()).is_ok() {
                let _ = fs::copy(dest, path);
            }
        }
        Ok(())
    }
}
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
pub(super) fn exact(root: &Path, names: &[&str]) -> Result<PathBuf, String> {
    let mut entries = WalkDir::new(root)
        .max_depth(6)
        .into_iter()
        .flatten()
        .filter(|e| {
            e.file_type().is_file() && names.iter().any(|n| e.file_name().eq_ignore_ascii_case(n))
        });
    let file = entries
        .next()
        .ok_or_else(|| format!("В архиве отсутствует {}", names[0]))?;
    if entries.next().is_some() {
        return Err(format!("В архиве несколько {}", names[0]));
    }
    Ok(file.into_path())
}

pub(super) struct Bundle {
    pub files: Vec<(String, PathBuf)>,
    pub versions: Vec<String>,
    pub bridge_version: Option<String>,
    _temp: tempfile::TempDir,
    _sources: Vec<cache::Unpacked>,
}
impl Bundle {
    pub fn prepare(unity: bool, app: Option<&AppHandle>) -> Result<Self, String> {
        let temp = tempfile::tempdir().map_err(err)?;
        let root = temp.path();
        let mut files: Vec<(String, PathBuf)> = vec![];
        let mut versions = vec![];
        let mut sources = Vec::new();
        let mut bridge_version = None;
        if unity {
            let zip = root.join("mfg.zip");
            let tag = fetch("dashdogy/MFG-Unlocker", "MFGUnlocker-", ".zip", &zip, app)?;
            let unpacked = cache::unpack(cache::base(), &zip, "mfg")?;
            sources.push(unpacked);
            let dir = sources.last().unwrap().path();
            files.push((
                "MFGUnlocker.asi".into(),
                exact(&dir, &["MFGUnlocker.dll", "MFGUnlocker.asi"])?,
            ));
            let version = root.join("mfg-version");
            fs::write(&version, &tag).map_err(err)?;
            files.push((".mfg-unlocker-version".into(), version));
            versions.push(format!("MFGUnlocker {tag}"));
            let zip = root.join("bridge.zip");
            let tag = fetch(
                "cdozdil/UnityUpscalerBridge",
                "UnityUpscalerBridge-",
                ".zip",
                &zip,
                app,
            )?;
            let unpacked = cache::unpack(cache::base(), &zip, "bridge")?;
            sources.push(unpacked);
            let dir = sources.last().unwrap().path();
            for name in ["UnityUpscalerBridge.asi", "UnityUpscalerBridge.ini"] {
                files.push((name.into(), exact(&dir, &[name])?));
            }
            bridge_version = Some(tag.clone());
            versions.push(format!("UnityUpscalerBridge {tag}"));
            for (relative, _) in &mut files {
                *relative = format!("optiscaler/plugins/{relative}");
            }

            let zip = root.join("xefg.zip");
            let tag = fetch(
                "FakeMichau/dlssg-to-xefg",
                "dlssg-to-xefg-",
                ".zip",
                &zip,
                app,
            )?;
            let unpacked = cache::unpack(cache::base(), &zip, "xefg")?;
            sources.push(unpacked);
            let dir = sources.last().unwrap().path();
            let dll = "dlssg_to_xefg_intel_is_better.dll";
            let custom = "optiscaler/custom/FakeMichau/dlssg";
            files.push((format!("{custom}/{dll}"), exact(&dir, &[dll])?));
            let version = root.join("xefg-version");
            fs::write(&version, &tag).map_err(err)?;
            files.push((format!("{custom}/.xefg-version"), version));
            versions.push(format!("dlssg-to-xefg {tag}"));
        }
        Ok(Self {
            files,
            versions,
            bridge_version,
            _temp: temp,
            _sources: sources,
        })
    }
}

pub(super) fn quick(
    base: &Path,
    game: &OptiInspectResult,
    release: &OptiRelease,
    proxy: String,
    app: Option<&AppHandle>,
) -> Result<OptiQuickResult, String> {
    let exe = game.selected_exe.clone().ok_or("EXE не найден")?;
    let result = install_optiscaler_impl(
        base,
        &OptiInstallRequest {
            exe_path: exe.clone(),
            channel: "nightly".into(),
            version: release.tag.clone(),
            asset_name: Some(release.asset_name.clone()),
            download_url: Some(release.download_url.clone()),
            local_archive_path: None,
            proxy_dll: proxy,
            config: game.config.clone(),
        },
        app,
    )?;
    Ok(OptiQuickResult {
        success: true,
        badge: game.engine.clone(),
        title: result.message,
        subtitle: "UnityUpscalerBridge + MFGUnlocker + dlssg-to-xefg".into(),
        rows: vec![],
        install_dir: Path::new(&exe).parent().map(display_path),
        reveal_path: None,
        error: None,
    })
}
