use super::*;
use cache::{err, hash};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Profile {
    Standard,
    Unity,
    SceneFeed,
}
impl Profile {
    pub(super) fn select(unity: bool, scene: bool) -> Self {
        if unity {
            Self::Unity
        } else if scene {
            Self::SceneFeed
        } else {
            Self::Standard
        }
    }
    pub(super) fn installed(dir: &Path, m: &OptiManifest) -> Self {
        if m.channel == scene::CHANNEL {
            Self::SceneFeed
        } else {
            Self::select(unity::directory(dir), false)
        }
    }
    pub(super) fn game(g: &OptiInspectResult) -> Self {
        Self::select(
            g.engine == "Unity",
            g.installed_channel.as_deref() == Some(scene::CHANNEL) || g.scene_feed_available,
        )
    }
    pub(super) fn configure(self, config: &mut OptiConfig) {
        match self {
            Self::Unity => unity::apply_profile(config),
            Self::SceneFeed => {
                config.fg_input = "plugin".into();
                config.fg_output = "dlssg".into();
                config.fg_nvgx = "MFGUnlocker".into();
            }
            Self::Standard => {}
        }
        config.load_asi_plugins = true;
    }
    pub(super) fn skip(self, path: &str) -> bool {
        self != Self::Standard
            && (path.ends_with(".asi")
                || path.starts_with("optiscaler/plugins/")
                || path.starts_with("optiscaler/custom/")
                || (self == Self::Unity && path.ends_with("libxess_fg.dll")))
    }
    pub(super) fn independent_addons(self) -> bool {
        self == Self::Standard
    }
}

pub(super) fn safe_target(dir: &Path, rel: &str) -> Result<PathBuf, String> {
    let path = Path::new(rel);
    if rel.is_empty()
        || rel.contains(':')
        || !is_safe_relative_path(path)
        || path
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err(format!("Недопустимый путь {rel}"));
    }
    let mut target = dir.to_owned();
    for c in path.components() {
        target.push(c);
        match fs::symlink_metadata(&target) {
            Ok(m) => {
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    if m.file_attributes() & 0x400 != 0 {
                        return Err(format!("Ссылка в пути {rel}"));
                    }
                }
                if m.file_type().is_symlink() {
                    return Err(format!("Ссылка в пути {rel}"));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
            Err(e) => return Err(err(e)),
        }
    }
    Ok(dir.join(path))
}
pub(super) fn commit(
    dir: &Path,
    stage: tempfile::TempDir,
    entries: Vec<(PathBuf, Option<PathBuf>)>,
) -> Result<(), String> {
    if let Err(e) = ray_reconstruction::commit(dir, stage.path(), entries) {
        if fs::read_dir(stage.path())
            .map(|mut list| {
                list.any(|v| v.is_ok_and(|f| f.file_name().to_string_lossy().starts_with("old-")))
            })
            .unwrap_or(true)
        {
            let _ = stage.keep();
        }
        return Err(e);
    }
    Ok(())
}

// The existing installer still handles first installs and proxy switches.
// For managed upgrades, assemble the candidate separately and publish only differences.
pub(super) fn upgrade(
    base: &Path,
    dir: &Path,
    old: &OptiManifest,
    req: &OptiInstallRequest,
    app: Option<&AppHandle>,
) -> Result<OptiActionResult, String> {
    smart_menu::ensure_active(dir, old)?;
    scene::protect(dir)?;
    let profile = Profile::installed(dir, old);
    let _lock = tempfile::Builder::new()
        .prefix(".cgs-rr-lock")
        .rand_bytes(0)
        .tempfile_in(dir)
        .map_err(|_| "Папка игры занята")?;
    let stage = tempfile::Builder::new()
        .prefix(".cgs-upgrade-")
        .tempdir_in(dir)
        .map_err(err)?;
    let root = stage.path();
    let (mut m, mut result) = if profile == Profile::Unity
        && old.version == req.version
        && old.channel == req.channel
        && dir.join(&old.proxy_dll).is_file()
        && dir.join(INI_FILE).is_file()
    {
        // Unity add-ons can advance between Nightlies. Avoid loading the core archive.
        let bundle = unity::Bundle::prepare(true, app)?;
        let mut m = old.clone();
        m.bridge_version = bundle.bridge_version;
        m.installed_files.clear();
        for (rel, src) in bundle.files {
            let dst = root.join(&rel);
            fs::create_dir_all(dst.parent().unwrap()).map_err(err)?;
            fs::copy(src, dst).map_err(err)?;
            m.installed_files.push(rel);
        }
        (
            m,
            OptiActionResult {
                success: true,
                message: String::new(),
                logs: vec![],
            },
        )
    } else {
        let result = install_package(base, req, app, Some((root, profile)))?;
        (
            read_manifest(root).ok_or("Нет манифеста обновления")?,
            result,
        )
    };
    let current = read_manifest(dir).ok_or("Установка удалена")?;
    if current.installed_at != old.installed_at
        || current.version != old.version
        || current.proxy_dll != old.proxy_dll
        || current.installed_files != old.installed_files
    {
        return Err("Установка изменилась во время обновления".into());
    }
    smart_menu::ensure_active(dir, &current)?;
    m.backed_up_files = old.backed_up_files.clone();
    let mut entries = Vec::new();
    let mut changed = Vec::new();
    for rel in &m.installed_files {
        let dst = safe_target(dir, rel)?;
        let src = root.join(rel);
        if dst.try_exists().map_err(err)? {
            if !old
                .installed_files
                .iter()
                .any(|p| p.eq_ignore_ascii_case(rel))
                || !dst.is_file()
            {
                return Err(format!("Сторонний файл {rel}. Обновление отменено."));
            }
            if rel.to_ascii_lowercase().ends_with(".ini") || hash(&dst)? == hash(&src)? {
                continue;
            }
        }
        fs::create_dir_all(dst.parent().unwrap()).map_err(err)?;
        changed.push(rel.clone());
        entries.push((PathBuf::from(rel), Some(src)));
    }
    for rel in &old.installed_files {
        if m.installed_files
            .iter()
            .any(|p| p.eq_ignore_ascii_case(rel))
        {
            continue;
        }
        // Keep ownership of optional plug-ins, retired files and backups until uninstall.
        safe_target(dir, rel)?;
        m.installed_files.push(rel.clone());
    }
    let contents_changed = !entries.is_empty()
        || old.version != m.version
        || old.channel != m.channel
        || old.bridge_version != m.bridge_version;
    if contents_changed {
        write_manifest(root, &m)?;
        entries.sort_by_key(|(p, _)| p == Path::new(&m.proxy_dll));
        entries.push((MANIFEST_FILE.into(), Some(root.join(MANIFEST_FILE))));
        check_cancelled()?;
        commit(dir, stage, entries)?;
    } else {
        m = current;
    }
    result.message = if contents_changed {
        format!(
            "OptiScaler {} · обновлено файлов: {}",
            m.version,
            changed.len()
        )
    } else {
        "Все компоненты актуальны".into()
    };
    result.logs = changed;
    result.logs.push(result.message.clone());
    Ok(result)
}

pub(super) fn addon(
    dir: &Path,
    old: &OptiManifest,
    archive: &Path,
    version: &str,
    mfg: bool,
) -> Result<OptiActionResult, String> {
    smart_menu::ensure_active(dir, old)?;
    if !Profile::installed(dir, old).independent_addons() {
        return Err("Плагин обновляется вместе с комплектом игры".into());
    }
    let _lock = tempfile::Builder::new()
        .prefix(".cgs-rr-lock")
        .rand_bytes(0)
        .tempfile_in(dir)
        .map_err(|_| "Папка игры занята")?;
    let stage = tempfile::Builder::new()
        .prefix(".cgs-addon-")
        .tempdir_in(dir)
        .map_err(err)?;
    let root = stage.path();
    let mut manifest = old.clone();
    let mut entries = Vec::new();
    let mut files = Vec::new();
    let existing_mfg = old
        .installed_files
        .iter()
        .any(|r| r.eq_ignore_ascii_case("optiscaler/plugins/MFGUnlocker.asi"));
    let result = if mfg {
        let ini = safe_target(dir, INI_FILE)?;
        if ini.is_file() {
            fs::copy(&ini, root.join(INI_FILE)).map_err(err)?;
        }
        install_mfg_unlocker_from_archive(root, archive, version)?
    } else {
        install_xefg_from_archive(root, archive, version)?
    };
    for e in WalkDir::new(root).into_iter() {
        let entry = e.map_err(err)?;
        if !entry.file_type().is_file() {
            continue;
        }
        let src = entry.path();
        let rel = src
            .strip_prefix(root)
            .map_err(err)?
            .to_string_lossy()
            .replace('\\', "/");
        if rel == INI_FILE && existing_mfg && dir.join(INI_FILE).is_file() {
            continue;
        }
        let dst = safe_target(dir, &rel)?;
        if !manifest
            .installed_files
            .iter()
            .any(|r| r.eq_ignore_ascii_case(&rel))
        {
            if dst.exists() {
                return Err(format!("Обнаружен сторонний файл {rel}"));
            }
            manifest.installed_files.push(rel.clone());
        }
        if rel != INI_FILE {
            files.push(rel.clone());
        }
        if dst.is_file() && hash(&dst)? == hash(src)? {
            continue;
        }
        fs::create_dir_all(dst.parent().unwrap()).map_err(err)?;
        entries.push((PathBuf::from(&rel), Some(src.to_owned())));
    }
    if !mfg {
        for rel in &old.installed_files {
            let name = rel.to_ascii_lowercase();
            if name.starts_with("optiscaler/custom/fakemichau/dlssg/")
                && name.ends_with(".dll")
                && !files.iter().any(|f| f.eq_ignore_ascii_case(rel))
            {
                if safe_target(dir, rel)?.is_file() {
                    entries.push((PathBuf::from(rel), None));
                }
                manifest.installed_files.retain(|p| p != rel);
            }
        }
    }
    let current = read_manifest(dir).ok_or("Установка удалена")?;
    if current.installed_at != old.installed_at
        || current.version != old.version
        || current.installed_files != old.installed_files
    {
        return Err("Установка изменилась".into());
    }
    if !entries.is_empty() {
        write_manifest(root, &manifest)?;
        entries.push((MANIFEST_FILE.into(), Some(root.join(MANIFEST_FILE))));
        check_cancelled()?;
        commit(dir, stage, entries)?;
    }
    Ok(result)
}
