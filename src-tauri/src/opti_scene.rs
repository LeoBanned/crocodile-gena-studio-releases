use super::*;
use std::io::{Read, Seek, SeekFrom};

pub(super) const CHANNEL: &str = "scene-feed";
const SL: &str = "optiscaler/streamline/sl.interposer.dll";
const RTX_FILE: &str = "Only for games without DLSS/RTXMFG-Streamline/sl.interposer.dll";

fn nvidia(names: &[String]) -> bool {
    names
        .iter()
        .any(|name| name.to_ascii_lowercase().contains("nvidia"))
}

fn extract(zip: &Path, file: &str, dest: &Path) -> Result<(), String> {
    let mut archive = zip::ZipArchive::new(fs::File::open(zip).map_err(err)?).map_err(err)?;
    let mut item = archive.by_name(file).map_err(|e| format!("{file}: {e}"))?;
    if item.size() > 128 * 1024 * 1024 {
        return Err(format!("Слишком большой файл {file}"));
    }
    std::io::copy(&mut item, &mut fs::File::create(dest).map_err(err)?).map_err(err)?;
    if !x64(dest) {
        return Err(format!("Неверный формат {file}"));
    }
    Ok(())
}

const PLUGIN: &str = "optiscaler/plugins/MFGUnlocker.asi";
const LEGACY_VERSION: &str = "optiscaler/plugins/.mfg-unlocker-version";

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn x64(path: &Path) -> bool {
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut dos = [0; 64];
    let mut pe = [0; 26];
    file.read_exact(&mut dos).is_ok()
        && dos.starts_with(b"MZ")
        && file
            .seek(SeekFrom::Start(read_u32_le(&dos, 60).unwrap() as u64))
            .is_ok()
        && file.read_exact(&mut pe).is_ok()
        && pe.starts_with(b"PE\0\0")
        && read_u16_le(&pe, 4) == Some(0x8664)
        && read_u16_le(&pe, 24) == Some(0x20b)
}

pub(super) fn eligible(game: &OptiInspectResult, tags: &[String], fg: &FgEvidence) -> bool {
    !game.installed
        && game.engine != "Unity"
        && tags.is_empty()
        && game.detected_upscalers.is_empty()
        && !fg.incomplete
        && !fg.spatial_fsr
        && fg.assessment() == "unknown"
        && game.selected_exe.as_deref().is_some_and(|s| {
            let path = Path::new(s);
            x64(path) && path.parent().is_some_and(|dir| !unity::directory(dir))
        })
}

pub(super) fn inspect(input: &str) -> Result<OptiInspectResult, String> {
    let mut game = inspect_game_impl(input)?;
    if !game.installed && game.engine != "Unity" && game.detected_upscalers.is_empty() {
        if let Some(exe) = game.selected_exe.as_deref() {
            let (tags, fg) = scan_game_graphics(Path::new(&game.game_dir), Path::new(exe), true);
            game.scene_feed_available = eligible(&game, &tags, &fg);
            game.detected_upscalers = tags;
            if game.scene_feed_available || !game.detected_upscalers.is_empty() {
                game.profile = Some(Profile::game(&game));
            }
        }
    }
    Ok(game)
}

pub(super) fn protect(dir: &Path) -> Result<(), String> {
    if read_manifest(dir).is_some_and(|m| m.channel == CHANNEL) {
        return Err("Сначала удалите комплект Scene Feed. Его DLL и MFGUnlocker должны совпадать по версии.".into());
    }
    Ok(())
}

pub(super) fn install(
    base_dir: &Path,
    game: &OptiInspectResult,
    proxy: &str,
    app: Option<&AppHandle>,
) -> Result<OptiQuickResult, String> {
    let exe = Path::new(game.selected_exe.as_deref().ok_or("Не выбран EXE")?);
    let (tags, fg) = scan_game_graphics(Path::new(&game.game_dir), exe, true);
    if !eligible(game, &tags, &fg) {
        return Err(
            "Scene Feed доступен только для 64-битных игр без апскейлера и FG, кроме Unity.".into(),
        );
    }
    let dir = exe.parent().ok_or("Нет папки игры")?;
    let proxy = validate_proxy_name(proxy)?;
    preflight(dir, proxy)?;
    let pair = latest()?;
    let tag = &pair.tag;
    let package = prepare(&pair, nvidia(&ray_reconstruction::adapters()), app)?;
    deploy(base_dir, dir, proxy, tag, &package, None, app)?;
    Ok(OptiQuickResult {
        success: true,
        badge: "Scene Feed".into(),
        title: format!("Scene Feed {tag} установлен"),
        subtitle: "Plugin → DLSS-G → MFGUnlocker".into(),
        rows: vec![OptiQuickRow {
            label: "Proxy DLL".into(),
            value: proxy.into(),
            updated: true,
        }],
        install_dir: Some(display_path(dir)),
        reveal_path: None,
        error: None,
    })
}

struct Pair {
    tag: String,
    mfg: unity::Asset,
    proxy: unity::Asset,
}

fn version(tag: &str) -> Result<[u32; 3], String> {
    let invalid = || format!("Неизвестный формат версии MFGUnlocker: {tag}");
    let mut parts = tag.strip_prefix('v').ok_or_else(invalid)?.split('.');
    let mut v = [0; 3];
    for n in &mut v {
        let p = parts.next().ok_or_else(invalid)?;
        if !p.bytes().all(|c| c.is_ascii_digit()) {
            return Err(invalid());
        }
        *n = p.parse().map_err(|_| invalid())?;
    }
    if parts.next().is_some() {
        return Err(invalid());
    }
    Ok(v)
}

fn latest() -> Result<std::sync::Arc<Pair>, String> {
    use std::sync::{Arc, Mutex, OnceLock};
    use std::time::Instant;
    static LAST: OnceLock<Mutex<Option<(Instant, Arc<Pair>)>>> = OnceLock::new();
    let mut cache = LAST.get_or_init(|| Mutex::new(None)).lock().map_err(err)?;
    if let Some((at, pair)) = &*cache {
        if at.elapsed() < Duration::from_secs(60) {
            return Ok(pair.clone());
        }
    }
    let (tag, mfg) =
        unity::release_asset("dashdogy/MFG-Unlocker", "latest", "MFGUnlocker-", ".zip")?;
    version(&tag)?;
    let (_, proxy) = unity::release_asset(
        "dashdogy/OptiScaler",
        &format!("tags/mfgunlocker-{tag}"),
        "OptiScaler.dll",
        "OptiScaler.dll",
    )
    .map_err(|e| {
        format!("Не удалось подтвердить парную DLL для {tag}. Файлы игры не изменены. {e}")
    })?;
    let pair = Arc::new(Pair { tag, mfg, proxy });
    *cache = Some((Instant::now(), pair.clone()));
    Ok(pair)
}

pub(super) fn latest_tag() -> Result<String, String> {
    Ok(latest()?.tag.clone())
}

struct Package {
    _tmp: tempfile::TempDir,
    dll: PathBuf,
    asi: PathBuf,
    interposer: Option<PathBuf>,
}

fn prepare(pair: &Pair, use_rtx: bool, app: Option<&AppHandle>) -> Result<Package, String> {
    let tmp = tempfile::tempdir().map_err(err)?;
    let zip = tmp.path().join("mfg.zip");
    pair.mfg.stage(&zip, app)?;
    check_cancelled()?;
    let asi = tmp.path().join("MFGUnlocker.asi");
    let unpacked = cache::unpack(cache::base(), &zip, "mfg")?;
    let copy = |rel: &str, dst: &Path| -> Result<(), String> {
        let src = unpacked.path().join(rel);
        if !x64(&src) {
            return Err(format!("Неверный формат {rel}"));
        }
        fs::copy(src, dst).map_err(err)?;
        Ok(())
    };
    copy("MFGUnlocker.dll", &asi)?;
    let interposer = if use_rtx {
        let path = tmp.path().join("sl.interposer.dll");
        copy(RTX_FILE, &path)?;
        Some(path)
    } else {
        None
    };
    let dll = tmp.path().join("OptiScaler.dll");
    pair.proxy.stage(&dll, app)?;
    if !x64(&dll) {
        return Err("Недопустимый формат Proxy DLL Scene Feed".into());
    }
    check_cancelled()?;
    Ok(Package {
        _tmp: tmp,
        dll,
        asi,
        interposer,
    })
}

pub(super) fn installed_tag(dir: &Path) -> Option<String> {
    let m = read_manifest(dir)?;
    if m.channel != CHANNEL {
        return None;
    }
    Some(m.version.strip_prefix("Scene Feed ")?.to_owned())
}

fn legacy(m: &OptiManifest) -> bool {
    m.installed_files
        .iter()
        .any(|f| f.eq_ignore_ascii_case(LEGACY_VERSION))
}

fn installed(dir: &Path) -> Result<OptiManifest, String> {
    let m = read_manifest(dir)
        .filter(|m| m.channel == CHANNEL)
        .ok_or("Комплект Scene Feed не найден")?;
    let proxy = validate_proxy_name(&m.proxy_dll)?;
    smart_menu::ensure_active(dir, &m)?;
    let root = dir.canonicalize().map_err(err)?;
    for rel in [proxy, PLUGIN, INI_FILE, MANIFEST_FILE]
        .into_iter()
        .chain(legacy(&m).then_some(LEGACY_VERSION))
    {
        let path = dir.join(rel);
        if (rel != MANIFEST_FILE
            && !m
                .installed_files
                .iter()
                .any(|f| f.eq_ignore_ascii_case(rel)))
            || !fs::symlink_metadata(&path).is_ok_and(|v| v.is_file())
            || !path.canonicalize().map_err(err)?.starts_with(&root)
        {
            return Err(format!("Не удалось подтвердить файл Scene Feed: {rel}"));
        }
    }
    if (legacy(&m)
        && m.version
            != format!(
                "Scene Feed {}",
                fs::read_to_string(dir.join(LEGACY_VERSION))
                    .map_err(err)?
                    .trim()
            ))
        || !x64(&dir.join(proxy))
        || !x64(&dir.join(PLUGIN))
    {
        return Err("Версии или файлы Scene Feed изменены вручную. Обновление остановлено.".into());
    }
    Ok(m)
}

fn deploy(
    base: &Path,
    dir: &Path,
    proxy: &str,
    tag: &str,
    package: &Package,
    old: Option<&OptiManifest>,
    app: Option<&AppHandle>,
) -> Result<(), String> {
    let rebuild = old.is_none_or(legacy);
    let nightly = if rebuild {
        let releases = load_releases_impl(base, "nightly", true);
        let stale = releases.stale
            && releases
                .releases
                .iter()
                .any(|r| archive_cache_path(base, "nightly", &r.asset_name).is_file());
        Some(
            releases
                .releases
                .into_iter()
                .find(|r| !stale || archive_cache_path(base, "nightly", &r.asset_name).is_file())
                .ok_or("Не удалось найти Nightly на GitHub или в кэше")?,
        )
    } else {
        None
    };
    publish(base, dir, proxy, tag, package, old, nightly.as_ref(), app)
}

fn publish(
    base: &Path,
    dir: &Path,
    proxy: &str,
    tag: &str,
    package: &Package,
    old: Option<&OptiManifest>,
    nightly: Option<&OptiRelease>,
    app: Option<&AppHandle>,
) -> Result<(), String> {
    let _lock = tempfile::Builder::new()
        .prefix(".cgs-rr-lock")
        .rand_bytes(0)
        .tempfile_in(dir)
        .map_err(|_| "Другая операция в папке игры или нет доступа на запись")?;
    let stage = tempfile::Builder::new()
        .prefix(".cgs-scene-")
        .tempdir_in(dir)
        .map_err(err)?;
    let root = stage.path();
    let mut m = if let Some(release) = nightly {
        let request = OptiInstallRequest {
            exe_path: String::new(),
            channel: "nightly".into(),
            version: release.tag.clone(),
            asset_name: Some(release.asset_name.clone()),
            download_url: Some(release.download_url.clone()),
            local_archive_path: None,
            proxy_dll: proxy.into(),
            config: OptiConfig::default(),
        };
        install_package(base, &request, app, Some((root, Profile::SceneFeed)))?;
        let mut m = read_manifest(root).ok_or("Нет манифеста Nightly")?;
        m.channel = CHANNEL.into();
        m.installed_files.push(PLUGIN.into());
        m
    } else {
        old.cloned().ok_or("Нет базовой установки Nightly")?
    };
    if let Some(old) = old {
        let current = installed(dir)?;
        if old.version != current.version
            || old.proxy_dll != current.proxy_dll
            || old.installed_at != current.installed_at
        {
            return Err("Установка изменилась во время загрузки. Повторите проверку.".into());
        }
    } else {
        preflight(dir, proxy)?;
    }
    emit_progress(app, "install", "Установка Scene Feed…", 0, 0, 0.0);
    fs::create_dir_all(root.join("optiscaler/plugins")).map_err(err)?;
    fs::copy(&package.asi, root.join(PLUGIN)).map_err(err)?;
    fs::copy(&package.dll, root.join(proxy)).map_err(err)?;
    m.version = format!("Scene Feed {tag}");
    write_manifest(root, &m)?;
    let mut entries = Vec::new();
    if old.is_some_and(legacy) {
        let backups = base.join("optiscaler/scene-ini-backups");
        fs::create_dir_all(&backups).map_err(err)?;
        let backup = tempfile::Builder::new()
            .prefix("OptiScaler-")
            .suffix(".ini")
            .tempfile_in(&backups)
            .map_err(err)?;
        std::io::copy(
            &mut fs::File::open(dir.join(INI_FILE)).map_err(err)?,
            &mut backup.as_file(),
        )
        .map_err(err)?;
        backup.keep().map_err(err)?;
        entries.push((PathBuf::from(LEGACY_VERSION), None));
    }
    let canonical = dir.canonicalize().map_err(err)?;
    let mut files = vec![PLUGIN, MANIFEST_FILE, proxy];
    if let Some(src) = &package.interposer {
        if !m.installed_files.iter().any(|f| f.eq_ignore_ascii_case(SL)) {
            return Err("В установке Scene Feed не найден управляемый sl.interposer.dll".into());
        }
        let dest = root.join(SL);
        fs::create_dir_all(dest.parent().unwrap()).map_err(err)?;
        fs::copy(src, dest).map_err(err)?;
        files.push(SL);
    }
    if nightly.is_some() {
        for rel in &m.installed_files {
            if !files.iter().any(|f| f.eq_ignore_ascii_case(rel)) {
                files.push(rel);
            }
        }
        check_empty(dir, "optiscaler/custom")?;
        fs::create_dir_all(dir.join("optiscaler/custom")).map_err(err)?;
    }
    for rel in files {
        let target = dir.join(rel);
        let owned = old.is_some_and(|o| {
            rel == MANIFEST_FILE
                || o.installed_files
                    .iter()
                    .any(|f| f.eq_ignore_ascii_case(rel))
        });
        if target.try_exists().map_err(err)?
            && (!owned || !fs::symlink_metadata(&target).map_err(err)?.is_file())
        {
            return Err(format!(
                "Обнаружен сторонний файл: {rel}. Установка отменена."
            ));
        }
        let parent = target.parent().unwrap();
        for path in parent.ancestors().take_while(|p| *p != dir) {
            if path.exists()
                && fs::symlink_metadata(path)
                    .map_err(err)?
                    .file_type()
                    .is_symlink()
            {
                return Err(format!("Недопустимый путь {rel}"));
            }
        }
        fs::create_dir_all(parent).map_err(err)?;
        if !parent.canonicalize().map_err(err)?.starts_with(&canonical) {
            return Err(format!("Недопустимый путь {rel}"));
        }
        entries.push((PathBuf::from(rel), Some(root.join(rel))));
    }
    // Activate the modified DLL only after all companion files are in place.
    entries.sort_by_key(|(rel, _)| rel == Path::new(proxy));
    check_cancelled()?;
    if let Err(e) = ray_reconstruction::commit(dir, root, entries) {
        if fs::read_dir(root)
            .map_err(err)?
            .flatten()
            .any(|f| f.file_name().to_string_lossy().starts_with("old-"))
        {
            let _ = stage.keep();
        }
        return Err(e);
    }
    Ok(())
}

// Repair the standard interposer left by earlier full Nightly installs without
// touching the proxy, ASI, INI or a manually supplied Streamline build.
fn repair_interposer(
    base: &Path,
    dir: &Path,
    m: &OptiManifest,
    pair: &Pair,
    app: Option<&AppHandle>,
) -> Result<bool, String> {
    let dest = dir.join(SL);
    let standard = base.join(SL);
    if !m.installed_files.iter().any(|f| f.eq_ignore_ascii_case(SL))
        || !standard.is_file()
        || !dest.is_file()
    {
        return Ok(false);
    }
    let bytes = fs::read(standard).map_err(err)?;
    if fs::read(&dest).map_err(err)? != bytes {
        return Ok(false);
    }
    let tmp = tempfile::tempdir().map_err(err)?;
    let zip = tmp.path().join("mfg.zip");
    pair.mfg.stage(&zip, app)?;
    let _lock = tempfile::Builder::new()
        .prefix(".cgs-rr-lock")
        .rand_bytes(0)
        .tempfile_in(dir)
        .map_err(err)?;
    if installed(dir)?.installed_at != m.installed_at
        || !fs::symlink_metadata(&dest).map_err(err)?.is_file()
        || !dest
            .canonicalize()
            .map_err(err)?
            .starts_with(dir.canonicalize().map_err(err)?)
        || fs::read(&dest).map_err(err)? != bytes
    {
        return Err("Установка изменилась во время загрузки. Повторите проверку.".into());
    }
    let staged = tempfile::NamedTempFile::new_in(dest.parent().unwrap()).map_err(err)?;
    extract(&zip, RTX_FILE, staged.path())?;
    check_cancelled()?;
    if fs::read(staged.path()).map_err(err)? == bytes {
        return Ok(false);
    }
    staged.persist(dest).map_err(err)?;
    Ok(true)
}

pub(super) fn update(
    base_dir: &Path,
    game: &OptiInspectResult,
    app: Option<&AppHandle>,
) -> Result<OptiQuickResult, String> {
    if game.engine == "Unity" {
        return Err("Для Unity используется отдельный комплект".into());
    }
    let dir = Path::new(game.selected_exe.as_deref().ok_or("EXE не найден")?)
        .parent()
        .ok_or("Папка игры не найдена")?;
    let m = installed(dir)?;
    let current = m
        .version
        .strip_prefix("Scene Feed ")
        .ok_or("Неизвестная версия Scene Feed")?;
    let pair = latest()?;
    let repair = legacy(&m);
    let updated = version(&pair.tag)? > version(current)? || (repair && pair.tag == current);
    if !updated
        && current == pair.tag
        && nvidia(&ray_reconstruction::adapters())
        && repair_interposer(base_dir, dir, &m, &pair, app)?
    {
        return Ok(OptiQuickResult {
            success: true,
            badge: "Scene Feed".into(),
            title: "Обновлён sl.interposer.dll для NVIDIA".into(),
            subtitle: format!("{} · настройки сохранены", m.proxy_dll),
            rows: vec![OptiQuickRow {
                label: "sl.interposer.dll".into(),
                value: format!("MFGUnlocker {current}"),
                updated: true,
            }],
            install_dir: Some(display_path(dir)),
            reveal_path: None,
            error: None,
        });
    }
    if updated {
        let package = prepare(&pair, nvidia(&ray_reconstruction::adapters()), app)?;
        deploy(
            base_dir,
            dir,
            &m.proxy_dll,
            &pair.tag,
            &package,
            Some(&m),
            app,
        )?;
    }
    Ok(OptiQuickResult {
        success: true,
        badge: "Scene Feed".into(),
        title: if repair && updated {
            format!("Scene Feed {} · восстановлена установка Nightly", pair.tag)
        } else if updated {
            format!("Scene Feed обновлён до {}", pair.tag)
        } else {
            format!("Scene Feed {current} · обновление не требуется")
        },
        subtitle: if repair && updated {
            format!("{} · восстановлена структура Nightly и INI", m.proxy_dll)
        } else {
            format!("{} · настройки сохранены", m.proxy_dll)
        },
        rows: vec![OptiQuickRow {
            label: "MFGUnlocker + OptiScaler".into(),
            value: if updated {
                format!("{current} → {}", pair.tag)
            } else {
                current.into()
            },
            updated,
        }],
        install_dir: Some(display_path(dir)),
        reveal_path: None,
        error: None,
    })
}

fn preflight(dir: &Path, proxy: &str) -> Result<(), String> {
    for rel in ["optiscaler", "optiscaler/plugins"] {
        let path = dir.join(rel);
        if path.try_exists().map_err(err)?
            && (!path.is_dir()
                || !path
                    .canonicalize()
                    .map_err(err)?
                    .starts_with(dir.canonicalize().map_err(err)?))
        {
            return Err(format!("Недопустимый путь {rel}"));
        }
    }
    check_empty(dir, "optiscaler/plugins")?;
    check_empty(dir, "optiscaler/custom")?;
    for rel in [
        proxy,
        INI_FILE,
        MANIFEST_FILE,
        PLUGIN,
        LEGACY_VERSION,
        BACKUP_DIR,
    ] {
        if dir.join(rel).try_exists().map_err(err)? {
            return Err(format!("Уже существует {rel}. Файлы не заменены."));
        }
    }
    Ok(())
}

fn check_empty(dir: &Path, rel: &str) -> Result<(), String> {
    let path = dir.join(rel);
    if path.try_exists().map_err(err)?
        && (fs::symlink_metadata(&path)
            .map_err(err)?
            .file_type()
            .is_symlink()
            || fs::read_dir(&path).map_err(err)?.next().is_some())
    {
        return Err(format!(
            "Папка {rel} содержит сторонние файлы. Перенесите их перед установкой."
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn game() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        let mut bytes = vec![0u8; 1024];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[60] = 128;
        bytes[128..130].copy_from_slice(b"PE");
        bytes[132..134].copy_from_slice(&0x8664u16.to_le_bytes());
        bytes[152..154].copy_from_slice(&0x20bu16.to_le_bytes());
        fs::write(d.path().join("SampleGame.exe"), bytes).unwrap();
        d
    }
    fn fixture(dir: &Path) {
        use std::io::Write;
        let base = tempfile::tempdir().unwrap();
        let cache = base.path();
        let release = OptiRelease {
            tag: "test".into(),
            name: String::new(),
            channel: "nightly".into(),
            published_at: String::new(),
            prerelease: true,
            asset_name: "test.zip".into(),
            download_url: "unused".into(),
            size: 0,
            cached: true,
        };
        let archive = archive_cache_path(cache, "nightly", &release.asset_name);
        fs::create_dir_all(archive.parent().unwrap()).unwrap();
        let mut zip = zip::ZipWriter::new(fs::File::create(archive).unwrap());
        for (name, data) in [
            ("OptiScaler.dll", "nightly"),
            (
                "OptiScaler.ini",
                "; nightly sentinel\r\n[FrameGen]\r\nFGInput=auto\r\n",
            ),
            ("optiscaler/plugins/other.asi", "skip"),
            ("optiscaler/custom/extra.dll", "skip"),
            ("optiscaler/runtime.dll", "keep"),
        ] {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(data.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        let exe = dir.join("SampleGame.exe");
        for rel in [
            SL,
            "optiscaler/streamline/nvngx_dlss.dll",
            "optiscaler/libxess_fg/libxess_fg.dll",
        ] {
            fs::create_dir_all(cache.join(rel).parent().unwrap()).unwrap();
            fs::copy(&exe, cache.join(rel)).unwrap();
        }
        let package = Package {
            _tmp: tempfile::tempdir().unwrap(),
            dll: exe.clone(),
            asi: exe,
            interposer: None,
        };
        let old = read_manifest(dir);
        publish(
            cache,
            dir,
            "winmm.dll",
            "v1.8.0",
            &package,
            old.as_ref(),
            Some(&release),
            None,
        )
        .unwrap();
        assert!(fs::read_to_string(dir.join(INI_FILE))
            .unwrap()
            .contains("nightly sentinel"));
        assert!(dir.join("optiscaler/runtime.dll").is_file());
        assert_layout(dir);
    }

    fn assert_layout(dir: &Path) {
        assert_eq!(
            fs::read_dir(dir.join("optiscaler/plugins"))
                .unwrap()
                .count(),
            1
        );
        assert!(dir.join(PLUGIN).is_file());
        assert_eq!(
            fs::read_dir(dir.join("optiscaler/custom")).unwrap().count(),
            0
        );
        for rel in [
            SL,
            "optiscaler/streamline/nvngx_dlss.dll",
            "optiscaler/libxess_fg.dll",
        ] {
            assert!(dir.join(rel).is_file(), "{rel}");
        }
        assert_config(dir);
    }

    #[test]
    fn scene_legacy_repair() {
        let d = game();
        let dir = d.path();
        fixture(dir);
        let mut m = installed(dir).unwrap();
        for f in &m.installed_files {
            if !["winmm.dll", PLUGIN, INI_FILE].contains(&f.as_str()) {
                fs::remove_file(dir.join(f)).unwrap();
            }
        }
        m.installed_files = vec![
            "winmm.dll".into(),
            PLUGIN.into(),
            INI_FILE.into(),
            LEGACY_VERSION.into(),
        ];
        fs::write(dir.join(LEGACY_VERSION), "v1.8.0").unwrap();
        fs::write(dir.join(INI_FILE), "old").unwrap();
        write_manifest(dir, &m).unwrap();
        assert!(legacy(&installed(dir).unwrap()));
        fixture(dir);
        assert!(!legacy(&installed(dir).unwrap()));
    }

    #[test]
    fn scene_update_transaction() {
        assert!(version("v1.8.10").unwrap() > version("v1.8.9").unwrap());
        assert!(version("v1.9.0-beta").is_err());
        let d = game();
        let dir = d.path();
        let exe = dir.join("SampleGame.exe");
        fixture(dir);
        let old = installed(dir).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let dll = tmp.path().join("new.dll");
        let asi = tmp.path().join("new.asi");

        let sl = tmp.path().join("sl.dll");
        let original = fs::read(&exe).unwrap();
        for (i, p) in [&dll, &asi, &sl].into_iter().enumerate() {
            let mut data = original.clone();
            data.push(i as u8);
            fs::write(p, data).unwrap();
        }
        let package = Package {
            _tmp: tmp,
            dll,
            asi,
            interposer: Some(sl),
        };
        fs::write(dir.join(INI_FILE), b"; custom ini\r\nFGInput=plugin").unwrap();
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let _locked = fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(dir.join("winmm.dll"))
                .unwrap();
            assert!(publish(
                dir,
                dir,
                "winmm.dll",
                "v1.8.1",
                &package,
                Some(&old),
                None,
                None
            )
            .is_err());
            for rel in [PLUGIN, SL, "winmm.dll"] {
                assert_eq!(fs::read(dir.join(rel)).unwrap(), original);
            }
            assert_eq!(installed(dir).unwrap().version, "Scene Feed v1.8.0");
        }
        publish(
            dir,
            dir,
            "winmm.dll",
            "v1.8.1",
            &package,
            Some(&old),
            None,
            None,
        )
        .unwrap();
        assert_eq!(installed(dir).unwrap().version, "Scene Feed v1.8.1");
        assert_eq!(
            fs::read(dir.join(INI_FILE)).unwrap(),
            b"; custom ini\r\nFGInput=plugin"
        );
        for (rel, new) in [
            (PLUGIN, &package.asi),
            (SL, package.interposer.as_ref().unwrap()),
            ("winmm.dll", &package.dll),
        ] {
            assert_eq!(fs::read(dir.join(rel)).unwrap(), fs::read(new).unwrap());
        }
        assert!(!dir.join("dxgi.dll").exists());
        assert!(publish(
            dir,
            dir,
            "winmm.dll",
            "v1.8.2",
            &package,
            Some(&old),
            None,
            None
        )
        .is_err());
    }

    #[test]
    fn scene_detection_and_conflicts() {
        assert!(nvidia(&["Intel UHD".into(), "NVIDIA GeForce".into()]));
        assert!(!nvidia(&["AMD Radeon".into(), "Intel Arc".into()]));
        let d = game();
        let dir = d.path();
        let path = display_path(dir);
        assert!(inspect(&path).unwrap().scene_feed_available);
        for name in [
            "UnityPlayer.dll",
            "nvngx_dlss.dll",
            "nvngx_dlssg.dll",
            "libxess.dll",
        ] {
            fs::write(dir.join(name), b"test").unwrap();
            assert!(!inspect(&path).unwrap().scene_feed_available, "{name}");
            fs::remove_file(dir.join(name)).unwrap();
        }
        let exe = dir.join("SampleGame.exe");
        fs::write(dir.join("dxgi.dll"), b"original").unwrap();
        assert!(preflight(dir, "dxgi.dll").is_err());
        assert_eq!(fs::read(dir.join("dxgi.dll")).unwrap(), b"original");
        fixture(dir);
        assert!(dir.join(SL).is_file());
        let unrelated = dir.join("optiscaler/plugins/custom.ini");
        fs::write(&unrelated, b"keep").unwrap();
        assert!(protect(dir).is_err());
        assert_config(dir);
        uninstall_optiscaler_impl(&display_path(&exe)).unwrap();
        assert_eq!(fs::read(unrelated).unwrap(), b"keep");
        assert!(!dir.join(SL).exists());
        assert!(!dir.join(PLUGIN).exists() && !dir.join("winmm.dll").exists());
        assert_eq!(fs::read(dir.join("dxgi.dll")).unwrap(), b"original");
        fs::write(&exe, b"not a game").unwrap();
        assert!(!inspect(&path).unwrap().scene_feed_available);
    }
    fn assert_config(dir: &Path) {
        let cfg = parse_optiscaler_ini(&fs::read_to_string(dir.join(INI_FILE)).unwrap());
        assert_eq!(cfg.fg_input, "plugin");
        assert_eq!(cfg.fg_output, "dlssg");
        assert_eq!(cfg.fg_nvgx, "MFGUnlocker");
        assert!(cfg.load_asi_plugins);
    }
    #[test]
    #[ignore = "Uses local Nightly and Scene Feed caches"]
    fn scene_real_cache() {
        let base = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap())
            .join("studio.crocodilegena.desktop");
        let (releases, _) = load_cached_releases(&base, "nightly").unwrap();
        let release = releases
            .iter()
            .find(|r| archive_cache_path(&base, "nightly", &r.asset_name).is_file())
            .unwrap();
        let assets = base.join("optiscaler/archives/scene-feed");
        let sandbox = tempfile::tempdir().unwrap();
        for rel in ["optiscaler/streamline", "optiscaler/libxess_fg"] {
            for entry in WalkDir::new(base.join(rel))
                .into_iter()
                .flatten()
                .filter(|e| e.file_type().is_file())
            {
                let dst = sandbox
                    .path()
                    .join(entry.path().strip_prefix(&base).unwrap());
                fs::create_dir_all(dst.parent().unwrap()).unwrap();
                fs::copy(entry.path(), dst).unwrap();
            }
        }
        let cached = archive_cache_path(sandbox.path(), "nightly", &release.asset_name);
        fs::create_dir_all(cached.parent().unwrap()).unwrap();
        fs::copy(
            archive_cache_path(&base, "nightly", &release.asset_name),
            cached,
        )
        .unwrap();
        let base = sandbox.path();
        let find = |dll: bool| {
            fs::read_dir(&assets)
                .unwrap()
                .flatten()
                .map(|e| e.path())
                .find(|p| p.is_file() && x64(p) == dll)
                .unwrap()
        };
        let tmp = tempfile::tempdir().unwrap();
        let asi = tmp.path().join("MFGUnlocker.asi");
        extract(&find(false), "MFGUnlocker.dll", &asi).unwrap();
        let sl = tmp.path().join("sl.interposer.dll");
        extract(&find(false), RTX_FILE, &sl).unwrap();
        let package = Package {
            _tmp: tmp,
            dll: find(true),
            interposer: Some(sl),
            asi,
        };
        let d = game();
        let dir = d.path();
        publish(
            &base,
            dir,
            "winmm.dll",
            "v1.8.1",
            &package,
            None,
            Some(release),
            None,
        )
        .unwrap();
        assert_layout(dir);
        assert_eq!(
            fs::read(dir.join(SL)).unwrap(),
            fs::read(package.interposer.as_ref().unwrap()).unwrap()
        );
        assert_eq!(
            fs::read(dir.join("winmm.dll")).unwrap(),
            fs::read(&package.dll).unwrap()
        );
        let m = installed(dir).unwrap();
        println!(
            "{}: {:?}, INI {} bytes",
            release.tag,
            m.installed_files,
            dir.join(INI_FILE).metadata().unwrap().len()
        );
        uninstall_optiscaler_impl(&display_path(&dir.join("SampleGame.exe"))).unwrap();
        assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
    }
    #[test]
    #[ignore = "Downloads the matched GitHub release assets"]
    fn scene_download_roundtrip() {
        let cache = tempfile::tempdir().unwrap();
        let dir_cache = cache.path();
        let d = game();
        let dir = d.path();
        let exe = dir.join("SampleGame.exe");
        run_quick_preset(
            dir_cache,
            &display_path(dir),
            Some(&display_path(&exe)),
            "scene_feed",
            "auto",
            None,
        )
        .unwrap();
        assert_config(dir);
        let m = read_manifest(dir).unwrap();
        assert_eq!(m.channel, CHANNEL);
        assert_layout(dir);
        assert!(x64(&dir.join(PLUGIN)) && x64(&dir.join(&m.proxy_dll)));
        let mut previous = m.clone();
        previous.version = "Scene Feed v0.0.1".into();
        write_manifest(dir, &previous).unwrap();

        fs::rename(dir.join("dxgi.dll"), dir.join("winmm.dll")).unwrap();
        let before = fs::read(dir.join(INI_FILE)).unwrap();
        let run = || {
            run_quick_update(
                dir_cache,
                &display_path(dir),
                Some(&display_path(&exe)),
                None,
            )
            .unwrap()
        };
        assert!(run().rows[0].updated);
        assert!(!run().rows[0].updated);
        assert_eq!(installed(dir).unwrap().proxy_dll, "winmm.dll");
        assert_eq!(installed(dir).unwrap().version, m.version);
        assert_eq!(fs::read(dir.join(INI_FILE)).unwrap(), before);
        uninstall_optiscaler_impl(&display_path(&exe)).unwrap();
        assert_eq!(
            WalkDir::new(dir)
                .into_iter()
                .flatten()
                .filter(|e| e.file_type().is_file())
                .count(),
            1
        );
    }
}
