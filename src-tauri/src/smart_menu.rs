use super::*;
use serde_json::{json, Value};

// Each smart menu owns a separate process. Keep it alive while files are changing.
static RUNNING: AtomicBool = AtomicBool::new(false);

struct OperationGuard;
impl Drop for OperationGuard {
    fn drop(&mut self) {
        RUNNING.store(false, Ordering::Release);
    }
}

fn operation(id: &str, dir: String) -> Result<OptiQuickAction, String> {
    let (mode, preset) = match id {
        "sceneFeed" => ("preset", Some("scene_feed")),
        "noFg" => ("preset", Some("no_fg")),
        "withFg" => ("preset", Some("with_fg")),
        "update" => ("update", None),
        "uninstall" => ("uninstall", None),
        "backupSaves" => ("backup_saves", None),
        "hvAdd" => ("hv_add_shortcut", None),
        _ => return Err("Неизвестная команда".into()),
    };
    Ok(OptiQuickAction {
        mode: mode.into(),
        preset: preset.map(str::to_owned),
        dir,
        proxy: "auto".into(),
    })
}

#[tauri::command]
pub(crate) async fn smart_operation(
    app: AppHandle,
    state: tauri::State<'_, OptiQuickState>,
    id: String,
    resolved: String,
    exe: Option<String>,
) -> Result<OptiQuickResult, String> {
    let action = operation(&id, target(&state)?)?;
    RUNNING
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .map_err(|_| "Операция уже выполняется")?;
    let _guard = OperationGuard;
    execute_quick_action(app, action, Some((resolved, exe))).await
}

#[tauri::command]
pub(crate) async fn smart_rr_apply(
    app: AppHandle,
    state: tauri::State<'_, OptiQuickState>,
    resolved: String,
    exe: String,
    tool: ray_reconstruction::Tool,
    remove: bool,
) -> Result<(), String> {
    let raw = target(&state)?;
    RUNNING
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .map_err(|_| "Операция уже выполняется")?;
    let _guard = OperationGuard;
    let checked = tauri::async_runtime::spawn_blocking(move || {
        if resolve_shortcut_if_needed(&raw)? != resolved
            || inspect_game_impl(&resolved)?.selected_exe.as_ref() != Some(&exe)
        {
            return Err(String::from("Путь к игре изменился. Откройте меню заново."));
        }
        Ok(exe)
    })
    .await
    .map_err(|e| e.to_string())??;
    ray_reconstruction::rr_apply(app, checked, tool, remove).await
}

struct AnchorBottom(bool);

#[tauri::command]
pub(crate) async fn smart_height(window: WebviewWindow, height: u32) -> Result<(), String> {
    if window.label() != "smart-menu" {
        return Err("Invalid window".into());
    }
    let resize = || -> tauri::Result<()> {
        let Some(m) = window.current_monitor()? else {
            return Ok(());
        };
        let area = m.work_area();
        let size = window.inner_size()?;
        let h = ((height.clamp(250, 620) as f64 * m.scale_factor()).round() as u32)
            .min(area.size.height);
        if h == size.height {
            return Ok(());
        }
        let mut pos = window.outer_position()?;
        let offset = if window.try_state::<AnchorBottom>().is_some_and(|a| a.0) {
            size.height as i32 - h as i32
        } else {
            0
        };
        let y = (pos.y + offset).clamp(
            area.position.y,
            area.position.y + (area.size.height - h) as i32,
        );
        if y != pos.y {
            pos.y = y;
            window.set_position(pos)?;
        }
        window.set_size(tauri::PhysicalSize::new(size.width, h))
    };
    resize().map_err(|e| e.to_string())
}

pub(crate) fn show(app: &AppHandle) -> tauri::Result<()> {
    let cursor = app.cursor_position().ok();
    let origin = cursor
        .and_then(|pt| {
            let monitor = app.monitor_from_point(pt.x, pt.y).ok()??;
            let area = monitor.work_area();
            let x = if pt.x + 6. + 354. * monitor.scale_factor()
                > f64::from(area.position.x) + f64::from(area.size.width)
            {
                "right"
            } else {
                "left"
            };
            let y = if pt.y + 6. + 518. * monitor.scale_factor()
                > f64::from(area.position.y) + f64::from(area.size.height)
            {
                "bottom"
            } else {
                "top"
            };
            Some(format!("{x} {y}"))
        })
        .unwrap_or_default();
    let w = tauri::WebviewWindowBuilder::new(
        app,
        "smart-menu",
        tauri::WebviewUrl::App("smart-menu.html".into()),
    )
    .title("Crocodile Gena Studio")
    .initialization_script(format!("window.menuOrigin='{origin}'"))
    .inner_size(354., 518.)
    .visible(false)
    .decorations(false)
    .shadow(false)
    .resizable(false)
    .skip_taskbar(true)
    .always_on_top(true)
    .build()?;
    if let Some((p, m)) = cursor.and_then(|p| {
        w.monitor_from_point(p.x, p.y)
            .ok()
            .flatten()
            .map(|m| (p, m))
    }) {
        let area = m.work_area();
        let scale = m.scale_factor();
        let width = (354. * scale).round().min(area.size.width as f64) as i32;
        let height = (518. * scale).round().min(area.size.height as f64) as i32;
        let fit = |x: i32, start: i32, span: u32, len: i32| {
            let end = start + span as i32 - len;
            (if x + 6 > end { x - len - 6 } else { x + 6 }).clamp(start, end)
        };
        w.set_position(tauri::PhysicalPosition::new(
            fit(p.x as i32, area.position.x, area.size.width, width),
            fit(p.y as i32, area.position.y, area.size.height, height),
        ))?;
        w.set_size(tauri::PhysicalSize::new(width as u32, height as u32))?;
    } else {
        w.center()?;
    }
    let above = cursor.is_some_and(|p| w.outer_position().is_ok_and(|pos| pos.y < p.y as i32));
    app.manage(AnchorBottom(above));
    w.on_window_event(|event| {
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            if RUNNING.load(Ordering::Acquire) {
                api.prevent_close();
            } else {
                crate::saves::quick_restore::clear_preview();
            }
        }
    });
    w.show()?;
    w.set_focus()?;
    Ok(())
}

fn target(state: &OptiQuickState) -> Result<String, String> {
    state
        .0
        .lock()
        .ok()
        .and_then(|v| {
            v.as_ref()
                .filter(|a| a.mode == "smart")
                .map(|a| a.dir.clone())
        })
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Не выбран EXE, ярлык или папка".into())
}

fn actions(
    cfg: &OptiContextMenuConfig,
    folder: bool,
    installed: bool,
    supported: bool,
    exe: bool,
) -> Vec<String> {
    if folder && !exe {
        return Vec::new();
    }
    normalize_ctx_order(&cfg.item_order)
        .into_iter()
        .filter(|id| match id.as_str() {
            "noFg" => {
                !installed
                    && supported
                    && if folder {
                        cfg.folder_no_fg
                    } else {
                        cfg.shortcut_no_fg
                    }
            }
            "withFg" => {
                !installed
                    && supported
                    && if folder {
                        cfg.folder_with_fg
                    } else {
                        cfg.shortcut_with_fg
                    }
            }
            "update" => {
                installed
                    && if folder {
                        cfg.folder_update
                    } else {
                        cfg.shortcut_update
                    }
            }
            "uninstall" => {
                installed
                    && if folder {
                        cfg.folder_uninstall
                    } else {
                        cfg.shortcut_uninstall
                    }
            }
            "hvAdd" => exe && cfg.shortcut_hv_add,
            "backupSaves" => cfg.shortcut_backup_saves,
            "openGameDir" => cfg.shortcut_open_game_dir,
            _ => false,
        })
        .collect()
}

fn managed_paths(dir: &Path, m: &OptiManifest) -> Option<(PathBuf, PathBuf)> {
    let name = validate_proxy_name(&m.proxy_dll).ok()?;
    if !m
        .installed_files
        .iter()
        .any(|f| f.eq_ignore_ascii_case(name))
    {
        return None;
    }
    Some((dir.join(name), dir.join(format!("{name}.cgs-disabled"))))
}

pub(super) fn ensure_active(dir: &Path, m: &OptiManifest) -> Result<(), String> {
    if managed_paths(dir, m).is_some_and(|(_, off)| off.exists()) {
        return Err("Сначала включите OptiScaler в умном ПКМ. Отключённый файл сохранён.".into());
    }
    Ok(())
}

pub(super) fn steam_status(id: &str) -> Option<&'static str> {
    let dir = steam_opti_dir(id, false).ok()?;
    let game = inspect_menu_target(&dir).ok()?;
    if !game.installed { return Some("absent"); }
    if game.managed && proxy_state(game.selected_exe.as_deref()?)?.2 {
        return Some("disabled");
    }
    if let Some(base) = std::env::var_os("LOCALAPPDATA") {
        let base = PathBuf::from(base).join("studio.crocodilegena.desktop");
        if let Some((versions, _)) = load_cached_releases(&base, "nightly") {
            if let (Some(latest), Some(installed)) = (versions.first(), game.installed_version) {
                if installed.starts_with("nightly-") && latest.tag > installed {
                    return Some("update");
                }
            }
        }
    }
    Some("active")
}

fn proxy_state(exe: &str) -> Option<(PathBuf, PathBuf, bool)> {
    let dir = Path::new(exe).parent()?;
    let (active, off) = managed_paths(dir, &read_manifest(dir)?)?;
    let disabled = off.exists();
    if disabled == active.exists() {
        return None;
    }
    let source = if disabled { &off } else { &active };
    let meta = fs::symlink_metadata(source).ok()?;
    if !meta.is_file() || meta.len() > 128 * 1024 * 1024 {
        return None;
    }
    // Avoid moving a replacement DLL merely because an old manifest remains.
    let bytes = fs::read(source).ok()?;
    if !bytes.starts_with(b"MZ")
        || !bytes
            .windows(10)
            .any(|s| s.eq_ignore_ascii_case(b"OptiScaler"))
    {
        return None;
    }
    Some((active, off, disabled))
}

#[cfg(windows)]
fn toggle_proxy(exe: &str, enable: bool) -> Result<(), String> {
    use windows::{core::HSTRING, Win32::Storage::FileSystem::MoveFileW};
    let (active, off, disabled) =
        proxy_state(exe).ok_or("Не удалось подтвердить файл OptiScaler. Проверьте папку игры.")?;
    if enable != disabled {
        return Err("Состояние уже изменилось".into());
    }
    let (from, to) = if enable { (off, active) } else { (active, off) };
    // MoveFileW fails if the destination already exists.
    unsafe {
        MoveFileW(
            &HSTRING::from(from.as_os_str()),
            &HSTRING::from(to.as_os_str()),
        )
    }
    .map_err(|e| format!("Закройте игру и проверьте доступ к файлу: {e}"))
}

// Avoid combining an EXE from one title with graphics DLLs from another.
pub(super) fn inspect_menu_target(resolved: &str) -> Result<OptiInspectResult, String> {
    let root = Path::new(resolved);
    if root.is_dir() && (root.parent().is_none() || root.join("steamapps").is_dir()
        || root.join("libraryfolders.vdf").is_file()
        || (root.ends_with("common") && root.parent().is_some_and(|p| p.ends_with("steamapps"))))
    {
        return Err("Выберите папку конкретной игры.".into());
    }
    let game = inspect_game_impl(resolved)?;
    // A single matching executable at the game's root outranks unknown helpers
    // in child folders. Keep the ambiguity check for independent game installs.
    let named_root = game.exes.first().is_some_and(|exe| {
        let rel = Path::new(&exe.relative_path);
        rel.components().count() == 1 && matches_game_title(root, rel)
    });
    if root.is_dir() {
        let mut branches = game.exes.iter().filter_map(|exe| {
            let path = Path::new(&exe.relative_path);
            let name = path.file_name()?.to_str()?.to_ascii_lowercase();
            if name.contains("launcher") || name.contains("setup") || name.contains("config") {
                return None;
            }
            if named_root && !exe.has_optiscaler
                && !path.parent().is_some_and(|dir| matches_game_title(dir, path))
                && !matches_game_title(root, path)
                && !name.ends_with("-shipping.exe")
            {
                return None;
            }
            let mut parts = path.components();
            let branch = parts.next()?;
            if parts.next().is_some() {
                Some(branch)
            } else {
                named_root.then_some(std::path::Component::CurDir)
            }
        });
        if let Some(first) = branches.next() {
            if branches.any(|branch| branch != first) {
                return Err("Найдено несколько папок с EXE. Выберите папку нужной игры.".into());
            }
        }
    }
    Ok(game)
}

fn restore_game(raw: &str) -> Result<crate::saves::quick_restore::Game, String> {
    let (name, id, dir) = shortcut_save_target(raw)?;
    let steam = dir.as_deref().and_then(crate::steam_library::installed_game_for_path);
    Ok(crate::saves::quick_restore::Game { name, id: id.or_else(|| steam.map(|s| s.appid)), dir })
}

#[tauri::command]
pub(crate) async fn smart_restore(
    app: AppHandle,
    state: tauri::State<'_, OptiQuickState>,
    resolved: String,
    exe: String,
    action: String,
    value: String,
) -> Result<Value, String> {
    let raw = target(&state)?;
    RUNNING.compare_exchange(false,true,Ordering::AcqRel,Ordering::Acquire)
        .map_err(|_| "Операция уже выполняется")?;
    let _guard = OperationGuard;
    tauri::async_runtime::spawn_blocking(move || {
        if resolve_shortcut_if_needed(&raw)? != resolved {
            return Err("Путь к игре изменился. Откройте меню заново.".into());
        }
        checked_quick_game(&resolved, Some(&exe))?;
        let last = std::cell::Cell::new(0);
        crate::saves::quick_restore::run(restore_game(&raw)?, &exe, &action, &value, |n,total| {
            let percent = n * 100 / total;
            if percent != last.replace(percent) {
                let msg = if n <= total / 2 { "Страховочная копия…" } else { "Восстановление файлов…" };
                emit_progress(Some(&app), "restore", msg, n as u64, total as u64, 0.0);
            }
        })
    }).await.map_err(|e|e.to_string())?
}

#[tauri::command]
pub(crate) async fn optiscaler_fg_change(
    state: tauri::State<'_, OptiQuickState>,
    exe: String, resolved: Option<String>, field: String, value: String
) -> Result<String,String> {
    let target_path = if resolved.is_some() { Some(target(&state)?) } else { None };
    RUNNING.compare_exchange(false,true,Ordering::AcqRel,Ordering::Acquire)
        .map_err(|_| "Операция уже выполняется")?;
    let _guard = OperationGuard;
    tauri::async_runtime::spawn_blocking(move || {
        if let (Some(raw),Some(path))=(target_path,resolved) {
            if resolve_shortcut_if_needed(&raw)? != path || inspect_menu_target(&path)?.selected_exe.as_ref()!=Some(&exe) {
                return Err("Путь к игре изменился. Откройте меню заново.".into());
            }
        }
        let exe=Path::new(&exe);
        if !exe.is_file() || !exe.extension().is_some_and(|x|x.eq_ignore_ascii_case("exe")) {
            return Err("EXE не найден".into());
        }
        let file=exe.parent().ok_or("Папка игры не найдена")?.join(INI_FILE);
        let source=fs::read_to_string(&file).map_err(|e|e.to_string())?;
        if unity::directory(file.parent().unwrap()) && !unity::PROFILE.contains(&(field.as_str(),value.as_str())) {
            return Err("Unity: Upscaler → DLSS-G → MFGUnlocker".into());
        }
        scene::protect(file.parent().unwrap())?;
        let next=fg_change(&source,&field,&value)?;
        let mut staged=tempfile::NamedTempFile::new_in(file.parent().unwrap()).map_err(|e|e.to_string())?;
        staged.write_all(next.as_bytes()).map_err(|e|e.to_string())?;
        staged.persist(file).map_err(|e|e.to_string())?;
        Ok(next)
    }).await.map_err(|e|e.to_string())?
}

fn fg_change(source:&str,field:&str,value:&str)->Result<String,String>{
    let (key,choices):(&str,&[&str])=match field {
        "fgInput"=>("FGInput",&["upscaler","dlssg","nvngxfg"]),
        "fgOutput"=>("FGOutput",&["dlssg","flipmeter"]),
        "fgNvgx"=>("FGNvngxReplacement",&["MFGUnlocker"]),
        _=>return Err("Неизвестный параметр FG".into())
    };
    if !choices.contains(&value){return Err("Недопустимое значение FG".into())}
    let fields=vec![(key,value.to_owned())];
    Ok(patch_ini_fields(source,BTreeMap::from([("FrameGen",fields)])))
}

#[tauri::command]
pub(crate) async fn smart_info(
    app: AppHandle,
    state: tauri::State<'_, OptiQuickState>,
) -> Result<Value, String> {
    let raw = target(&state)?;
    tauri::async_runtime::spawn_blocking(move||{
        let path=Path::new(&raw);
        let resolved=resolve_shortcut_if_needed(&raw)?;
        let game=inspect_menu_target(&resolved)?;
        let scene_installed=game.installed && Profile::game(&game)==Profile::SceneFeed;
        let (tags,fg)=match game.selected_exe.as_deref(){
            Some(exe) if !game.installed => scan_game_graphics(Path::new(&game.game_dir),Path::new(exe),true),
            _=>(game.detected_upscalers.clone(),FgEvidence::default()),
        };
        let latest=app.path().app_local_data_dir().ok().and_then(|d|load_cached_releases(&d,"nightly"))
            .filter(|(_,fresh)|*fresh).and_then(|(v,_)|v.into_iter().next()).map(|r|r.tag);
        let disabled=game.selected_exe.as_deref().filter(|_|game.managed)
            .and_then(proxy_state).map(|(_,_,off)|off);
        let steam_source = raw.starts_with("steam-app:");
        let mut ids=actions(&context_menu_config_impl(),path.is_dir(),game.installed,(game.engine=="Unity" || !tags.is_empty()) && game.selected_exe.is_some(),game.selected_exe.is_some());
        if steam_source {
            ids = if game.installed { vec!["update".into(), "uninstall".into()] }
                else if game.selected_exe.is_some() && (game.engine=="Unity" || !tags.is_empty()) {
                    vec!["withFg".into(),"noFg".into()]
                } else { vec![] };
        }
        let scene_available=scene::eligible(&game,&tags,&fg);
        if scene_available {ids.insert(0,"sceneFeed".into());}
        let profile=Profile::select(game.engine=="Unity",scene_installed || scene_available);
        let backups = if game.selected_exe.is_some() && ids.iter().any(|id| id=="backupSaves") {
            restore_game(&raw).map(|g|g.list()).unwrap_or_default()
        } else { vec![] };
        Ok(json!({"profile":profile,"backups":backups,"fg":fg.assessment(),"spatialFsr":fg.spatial_fsr,"disabled":disabled,"name":if steam_source || path.is_dir(){game.game_name}else{path.file_stem().unwrap_or_default().to_string_lossy().into_owned()},
            "fgConfig":{"fgInput":game.config.fg_input,"fgOutput":game.config.fg_output,"fgNvgx":game.config.fg_nvgx},
            "xefg":game.xefg_installed,"unityBridge":game.unity_bridge_installed,"mfg":game.mfg_unlocker_installed,
            "engine":game.engine,"managed":game.managed,"proxy":game.installed_proxy,
            "exe":game.selected_exe,"installed":game.installed && game.selected_exe.is_some(),"version":game.installed_version,
            "latest":latest.filter(|_|!scene_installed),"sceneInstalled":scene_installed,"tags":tags,"vulkan":game.is_vulkan,"actions":ids,"resolved":resolved}))
    }).await.map_err(|e|e.to_string())?
}

#[tauri::command]
pub(crate) async fn smart_action(
    state: tauri::State<'_, OptiQuickState>,
    id: String,
    resolved: String,
    exe: Option<String>,
) -> Result<(), String> {
    let raw = target(&state)?;
    tauri::async_runtime::spawn_blocking(move || {
        if id != "studio" {
            if resolve_shortcut_if_needed(&raw)? != resolved {
                return Err("Ярлык изменился. Откройте меню заново.".into());
            }
            match id.as_str() {
                "openGameDir" => {
                    let target = Path::new(&resolved);
                    let folder = if target.is_dir() {
                        target.to_path_buf()
                    } else {
                        game_root_from_directory(target.parent().ok_or("Папка игры не найдена")?.to_path_buf())
                    };
                    return open_game_folder(&folder);
                }
                #[cfg(windows)]
                "enable" | "disable" => {
                    let game = checked_quick_game(&resolved, Some(exe.as_deref().ok_or("EXE не найден")?))?;
                    toggle_proxy(
                        game.selected_exe.as_deref().ok_or("EXE не найден")?,
                        id == "enable",
                    )?;
                    return Ok(());
                }
                _ => return Err("Неизвестная команда".into()),
            }
        }
        std::process::Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fg_edit_only_patches_selected_key() {
        let raw="[Upscalers]\r\nDx12Upscaler=fsr31\r\n[FrameGen]\r\nFGInput=auto\r\nFGOutput=dlssg\r\nFGNvngxReplacement=None\r\n";
        assert!(fg_change(raw,"fgInput","plugin").is_err());
        let result=fg_change(raw,"fgInput","upscaler").unwrap();
        assert_eq!(result,raw.replace("FGInput=auto","FGInput=upscaler"));
        assert!(fg_change(raw,"fgOutput","plugin").is_err());
        assert!(fg_change(raw,"fgNvgx","MFGUnlocker\n[X]").is_err());
        assert!(fg_change(raw,"fgNvgx","MFGUnlocker").unwrap().contains("FGNvngxReplacement=MFGUnlocker"));
    }

    #[test]
    fn manual_proxy_rename_tracks_active_and_disabled_files() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let exe = dir.join("Game.exe");
        fs::write(&exe, b"MZ").unwrap();
        let exe = exe.to_str().unwrap();
        let bytes: Vec<u8> = b"MZOptiScaler".iter().copied()
            .chain("OptiScaler.dll".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        for (old, new) in [("dxgi.dll", "winmm.dll"), ("winmm.dll", "dxgi.dll")] {
            let m = OptiManifest { version: "test".into(), channel: "nightly".into(),
                proxy_dll: old.into(), installed_files: vec![old.into()],
                backed_up_files: vec![old.into()], bridge_version:None, installed_at: 0 };
            write_manifest(dir, &m).unwrap();
            fs::write(dir.join(new), b"MZsomething else").unwrap();
            assert!(proxy_state(exe).is_none());
            fs::write(dir.join(new), &bytes).unwrap();
            let actual = read_manifest(dir).unwrap();
            assert_eq!(actual.proxy_dll, new);
            assert_eq!(actual.installed_files, [new]);
            assert_eq!(actual.backed_up_files, [old]);
            assert_eq!(inspect_menu_target(exe).unwrap().installed_proxy.as_deref(), Some(new));
            assert!(!proxy_state(exe).unwrap().2);
            let off = dir.join(format!("{new}.cgs-disabled"));
            fs::rename(dir.join(new), &off).unwrap();
            assert!(proxy_state(exe).unwrap().2);
            assert!(ensure_active(dir, &read_manifest(dir).unwrap()).is_err());
            fs::remove_file(off).unwrap();
        }
    }

    #[test]
    #[ignore]
    fn inspect_local_proxy() {
        let path = std::env::var("CGS_TEST_FOLDER").unwrap();
        let game = inspect_menu_target(&path).unwrap();
        let exe = game.selected_exe.unwrap();
        let (active, _, disabled) = proxy_state(&exe).unwrap();
        assert_eq!(active.file_name().unwrap(), game.installed_proxy.unwrap().as_str());
        println!("Proxy={} disabled={disabled}", active.display());
    }

    #[test]
    fn silver_palace_targets_shipping_from_launcher_and_bootstrap() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("SilverPalaceLauncherGlobal");
        let game = root.join("Silver Palace");
        let shipping = game.join("SilverPalace/Binaries/Win64/SilverPalaceClient-Win64-Shipping.exe");
        let launcher = root.join("Launcher.exe");
        let versioned = root.join("1.2.8.2345/SilverPalaceLauncherGlobal.exe");
        let stub = game.join("SilverPalaceClient.exe");
        let other = game.join("Other.exe");
        for file in [&shipping, &launcher, &versioned, &stub, &other,
                     &game.join("Installer/VC_redist.x64.exe"), &root.join("1.2.8.2345/Update.exe")] {
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, b"MZ").unwrap();
        }
        for input in [&root, &game, &launcher, &versioned, &stub, &shipping, &other] {
            let result = inspect_menu_target(&display_path(input)).unwrap();
            let expected = if input == &other { &other } else { &shipping };
            assert_eq!(result.selected_exe.as_deref().map(Path::new), Some(expected.as_path()));
        }
        assert!(silver_palace_client(tmp.path()).is_none());
    }

    #[test]
    fn standalone_folder_backup_keeps_the_title() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("Games").join("Titanfall 2");
        fs::create_dir_all(&root).unwrap();
        let (name, id, dir) = shortcut_save_target(&display_path(&root)).unwrap();
        assert_eq!(name, "Titanfall 2");
        assert_eq!(id, None);
        assert_eq!(dir.as_ref(), Some(&root));
    }

    #[test]
    fn folder_save_target_uses_game_root() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("steamapps").join("common").join("Example.Game");
        let bin = root.join("Binaries").join("Win64");
        fs::create_dir_all(&bin).unwrap();
        fs::write(temp.path().join("steamapps/appmanifest_123.acf"),
            r#""AppState" { "appid" "123" "name" "Example Game" "StateFlags" "4" "installdir" "Example.Game" }"#).unwrap();
        for path in [&root, &bin] {
            let (name, id, dir) = shortcut_save_target(&display_path(path)).unwrap();
            assert_eq!(name, "Example Game");
            assert_eq!(id, Some(123));
            assert_eq!(dir.as_ref(), Some(&root));
        }
    }

    #[test]
    fn game_exe_beats_auxiliary_programs() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("Titanfall 2");
        fs::create_dir(&root).unwrap();
        let inspect = || inspect_menu_target(&display_path(&root)).unwrap();
        for file in ["Crocodile-HV.exe", "Language Selector.exe", "unins000.exe",
            "Core/ActivationUI.exe", "_Redist/dxwebsetup.exe", "_Redist/QuickSFV.EXE",
            "__overlay/overlayinjector.exe"] {
            let path = root.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"helper").unwrap();
        }
        assert!(inspect().selected_exe.is_none());
        let exe = root.join("Titanfall2.exe");
        fs::write(&exe, b"game").unwrap();
        assert_eq!(inspect().exes.len(), 1);
        for dir in ["Vendor", "Services"] {
            fs::create_dir(root.join(dir)).unwrap();
            fs::File::create(root.join(dir).join("Extra.exe")).unwrap().set_len(64 << 20).unwrap();
        }
        assert_eq!(inspect().selected_exe, Some(display_path(&exe)));
        let expected = display_path(&exe);
        assert_eq!(checked_quick_game(&display_path(&root), Some(&expected)).unwrap().selected_exe, Some(expected.clone()));
        fs::write(root.join("Vendor/Vendor.exe"), b"another title").unwrap();
        assert!(inspect_menu_target(&display_path(&root)).is_err());
        assert!(checked_quick_game(&display_path(&root), Some(&expected)).is_err());
    }

    #[test]
    fn folder_targets_and_recheck() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("Test Game");
        let bin = root.join("Game/Binaries/Win64");
        let engine = root.join("Engine/Plugins/DLSS");
        fs::create_dir_all(&bin).unwrap();
        fs::create_dir_all(&engine).unwrap();
        fs::write(root.join("Launcher.exe"), b"stub").unwrap();
        fs::write(engine.join("nvngx_dlss.dll"), b"test").unwrap();
        let exe = bin.join("Game-Win64-Shipping.exe");
        fs::write(&exe, b"test").unwrap();
        for folder in [&root, &bin] {
            let path = display_path(folder);
            let game = inspect_menu_target(&path).unwrap();
            assert_eq!(Path::new(game.selected_exe.as_ref().unwrap()), exe);
            assert!(scan_game_graphics(folder, &exe, true).0.contains(&"DLSS".to_string()));
            assert!(checked_quick_game(&path, Some("wrong.exe")).is_err());
        }
        fs::create_dir(root.join("Another")).unwrap();
        fs::write(root.join("Another/Other.exe"), b"other").unwrap();
        assert!(inspect_menu_target(&display_path(&root)).is_err());
    }

    #[test]
    #[ignore]
    fn inspect_local_folder() {
        let path = std::env::var("CGS_TEST_FOLDER").unwrap();
        let (name, id, dir) = shortcut_save_target(&path).unwrap();
        let saves = crate::saves::find_game_save_dirs(&name, id, dir.as_deref());
        println!("Game={name} Save folders={} AppID={id:?}", saves.len());
        for path in &saves { println!("Found {}", path.display()); }
        let game = inspect_menu_target(&path).unwrap();
        let Some(exe) = game.selected_exe else {
            assert!(actions(&OptiContextMenuConfig::default(),true,game.installed,false,false).is_empty());
            println!("EXE=none");
            return;
        };
        let (tags, fg) = scan_game_graphics(Path::new(&game.game_dir), Path::new(&exe), true);
        println!("EXE={exe} tags={tags:?} FG={} spatial_fsr={}", fg.assessment(), fg.spatial_fsr);
    }
    #[cfg(windows)]
    #[test]
    fn proxy_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let exe = dir.join("Test.exe");
        let exe = exe.to_str().unwrap();
        let m = OptiManifest {
            version: "test".into(),
            channel: "nightly".into(),
            proxy_dll: "dxgi.dll".into(),
            installed_files: vec!["dxgi.dll".into()],
            backed_up_files: vec![],
            bridge_version:None, installed_at: 0,
        };
        write_manifest(dir, &m).unwrap();
        let dll = dir.join("dxgi.dll");
        fs::write(&dll, b"MZother").unwrap();
        assert!(toggle_proxy(exe, false).is_err());
        fs::write(&dll, b"MZOptiScaler").unwrap();
        toggle_proxy(exe, false).unwrap();
        assert!(ensure_active(dir, &m).is_err());
        fs::write(&dll, b"other").unwrap();
        assert!(toggle_proxy(exe, true).is_err());
        assert_eq!(fs::read(&dll).unwrap(), b"other");
        fs::remove_file(&dll).unwrap();
        toggle_proxy(exe, true).unwrap();
        assert_eq!(fs::read(&dll).unwrap(), b"MZOptiScaler");
    }
    #[test]
    fn inline_operations_keep_the_shortcut_and_profile() {
        for (id, mode, preset) in [
            ("noFg", "preset", Some("no_fg")),
            ("withFg", "preset", Some("with_fg")),
            ("update", "update", None),
            ("uninstall", "uninstall", None),
            ("backupSaves", "backup_saves", None),
            ("hvAdd", "hv_add_shortcut", None),
        ] {
            let action = operation(id, "Game.url".into()).unwrap();
            assert_eq!(action.mode, mode);
            assert_eq!(action.preset.as_deref(), preset);
            assert_eq!(action.dir, "Game.url");
            assert_eq!(action.proxy, "auto");
        }
        assert!(operation("unknown", "Game.url".into()).is_err());
    }

    #[test]
    fn ignores_mod_copies_and_checks_streamline_components() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        for path in [
            "OptiScaler/streamline",
            "Mods/Streamline",
            ".cgs-optiscaler-backup",
            "backup",
        ] {
            let dir = root.join(path);
            fs::create_dir_all(&dir).unwrap();
            for name in ["sl.interposer.dll", "sl.dlss_g.dll", "nvngx_dlssg.dll"] {
                fs::write(dir.join(name), b"test").unwrap();
            }
        }
        let dir = root.join("Engine/Plugins/Runtime/Nvidia/Streamline/Binaries/ThirdParty/Win64");
        fs::create_dir_all(&dir).unwrap();
        for name in [
            "nvngx_dlss.dll",
            "libxess_fg.dll",
            "ffx_fsr3.dll",
            "sl.interposer.dll",
            "nvngx_dlssg.dll",
        ] {
            fs::write(dir.join(name), b"test").unwrap();
        }
        assert!(!scan_upscaler_dlls(root, true).1.has_dlss_fg());
        fs::write(dir.join("sl.dlss_g.dll"), b"test").unwrap();
        assert!(scan_upscaler_dlls(root, true).1.has_dlss_fg());
    }

    #[test]
    fn menu_filters() {
        let mut cfg = OptiContextMenuConfig::default();
        assert!(actions(&cfg, true, true, false, false).is_empty());
        assert_eq!(actions(&cfg, true, false, true, true), ["noFg", "withFg", "hvAdd", "backupSaves", "openGameDir"]);
        assert_eq!(
            actions(&cfg, true, true, false, true),
            ["update", "uninstall", "hvAdd", "backupSaves", "openGameDir"]
        );
        assert_eq!(actions(&cfg, true, false, false, true), ["hvAdd", "backupSaves", "openGameDir"]);
        cfg.shortcut_hv_add = false;
        assert_eq!(actions(&cfg, true, false, false, true), ["backupSaves", "openGameDir"]);
        cfg.item_order = vec!["openGameDir".into(), "backupSaves".into()];
        assert_eq!(actions(&cfg, false, false, false, true), ["openGameDir", "backupSaves"]);
        cfg.shortcut_open_game_dir = false;
        assert_eq!(
            actions(&cfg, false, false, false, true),
            ["backupSaves"]
        );
        assert_eq!(
            actions(&cfg, false, true, true, true),
            ["backupSaves", "update", "uninstall"]
        );
    }
}
