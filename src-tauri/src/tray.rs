use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::menu::{MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager};

pub const TRAY_ID: &str = "main-tray";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TraySettings {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub hide_tray_icon: bool,
    #[serde(default = "default_true")]
    pub close_to_tray: bool,
    #[serde(default)]
    pub start_minimized: bool,
}

fn default_true() -> bool {
    true
}

impl Default for TraySettings {
    fn default() -> Self {
        Self {
            enabled: true,
            hide_tray_icon: false,
            close_to_tray: true,
            start_minimized: false,
        }
    }
}

pub struct TrayState {
    settings: Mutex<TraySettings>,
    quitting: AtomicBool,
}

impl TrayState {
    pub fn new(settings: TraySettings) -> Self {
        Self {
            settings: Mutex::new(settings),
            quitting: AtomicBool::new(false),
        }
    }

    pub fn get(&self) -> TraySettings {
        self.settings
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn set(&self, next: TraySettings) {
        if let Ok(mut g) = self.settings.lock() {
            *g = next;
        }
    }

    pub fn mark_quitting(&self) {
        self.quitting.store(true, Ordering::SeqCst);
    }

    pub fn is_quitting(&self) -> bool {
        self.quitting.load(Ordering::SeqCst)
    }
}

fn settings_file_path(app: &AppHandle) -> Option<PathBuf> {
    app.path()
        .app_local_data_dir()
        .ok()
        .map(|dir| dir.join("tray-settings.json"))
}

pub fn load_settings(app: &AppHandle) -> TraySettings {
    let Some(path) = settings_file_path(app) else {
        return TraySettings::default();
    };
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<TraySettings>(&raw).ok())
        .unwrap_or_default()
}

fn save_settings(app: &AppHandle, settings: &TraySettings) -> Result<(), String> {
    let Some(path) = settings_file_path(app) else {
        return Err("Не удалось определить папку настроек".into());
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let body = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    std::fs::write(path, body).map_err(|e| e.to_string())
}

pub fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_always_on_top(true);
        let _ = window.set_always_on_top(false);
        let _ = window.set_focus();
    }
}

pub fn should_hide_on_close(app: &AppHandle) -> bool {
    let state = app.state::<TrayState>();
    if state.is_quitting() {
        return false;
    }
    let cfg = state.get();
    cfg.enabled && cfg.close_to_tray
}

pub fn quit_app(app: &AppHandle) {
    let state = app.state::<TrayState>();
    state.mark_quitting();
    crate::archive_install::clear_sessions();
    app.exit(0);
}

pub fn sync_tray_icon(app: &AppHandle, cfg: &TraySettings) -> Result<(), String> {
    let show_icon = cfg.enabled && !cfg.hide_tray_icon;
    if !show_icon {
        let _ = app.remove_tray_by_id(TRAY_ID);
        return Ok(());
    }

    if app.tray_by_id(TRAY_ID).is_some() {
        return Ok(());
    }

    let show_item = MenuItemBuilder::with_id("tray_show", "Открыть Crocodile Gena Studio")
        .build(app)
        .map_err(|e| e.to_string())?;
    let nav_lua = MenuItemBuilder::with_id("tray_nav_lua", "CrocLua")
        .build(app)
        .map_err(|e| e.to_string())?;
    let nav_opti = MenuItemBuilder::with_id("tray_nav_optiscaler", "OptiScaler")
        .build(app)
        .map_err(|e| e.to_string())?;
    let nav_saves = MenuItemBuilder::with_id("tray_nav_saves", "Сохранения")
        .build(app)
        .map_err(|e| e.to_string())?;
    let nav_hv = MenuItemBuilder::with_id("tray_nav_hypervisor", "Гипервизор")
        .build(app)
        .map_err(|e| e.to_string())?;
    let restart_steam = MenuItemBuilder::with_id("tray_restart_steam", "Перезапустить Steam")
        .build(app)
        .map_err(|e| e.to_string())?;
    let check_updates = MenuItemBuilder::with_id("tray_check_updates", "Проверить обновления")
        .build(app)
        .map_err(|e| e.to_string())?;
    let quit_item = MenuItemBuilder::with_id("tray_quit", "Выйти")
        .build(app)
        .map_err(|e| e.to_string())?;

    let menu = MenuBuilder::new(app)
        .item(&show_item)
        .separator()
        .item(&nav_lua)
        .item(&nav_opti)
        .item(&nav_saves)
        .item(&nav_hv)
        .separator()
        .item(&restart_steam)
        .item(&check_updates)
        .separator()
        .item(&quit_item)
        .build()
        .map_err(|e| e.to_string())?;

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .menu(&menu)
        .tooltip("Crocodile Gena Studio")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "tray_show" => show_main_window(app),
            "tray_nav_lua" => {
                show_main_window(app);
                let _ = app.emit("cgs-tray-action", "nav:lua");
            }
            "tray_nav_optiscaler" => {
                show_main_window(app);
                let _ = app.emit("cgs-tray-action", "nav:optiscaler");
            }
            "tray_nav_saves" => {
                show_main_window(app);
                let _ = app.emit("cgs-tray-action", "nav:saves");
            }
            "tray_nav_hypervisor" => {
                show_main_window(app);
                let _ = app.emit("cgs-tray-action", "nav:hypervisor");
            }
            "tray_restart_steam" => {
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = crate::luatools::luatools_restart_steam(None).await;
                    let _ = handle.emit("cgs-tray-action", "steam-restarted");
                });
            }
            "tray_check_updates" => {
                show_main_window(app);
                let _ = app.emit("cgs-tray-action", "check-updates");
            }
            "tray_quit" => quit_app(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    builder.build(app).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(target_os = "windows")]
mod single_instance {
    use super::show_main_window;
    use tauri::AppHandle;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
    use windows::Win32::System::Threading::{
        CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE,
        INFINITE,
    };

    const MUTEX_NAME: &str = "Local\\CrocodileGenaStudio_SingleInstance_Mutex";
    const WAKEUP_EVENT_NAME: &str = "Local\\CrocodileGenaStudio_SingleInstance_Wakeup";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub struct SingleInstanceGuard {
        mutex: isize,
        wakeup_event: isize,
    }

    unsafe impl Send for SingleInstanceGuard {}

    pub fn acquire(wait_for_relaunch: bool) -> Option<SingleInstanceGuard> {
        let mutex_w = wide(MUTEX_NAME);
        let event_w = wide(WAKEUP_EVENT_NAME);
        let attempts = if wait_for_relaunch { 60 } else { 1 };

        for attempt in 0..attempts {
            unsafe {
                let handle = match CreateMutexW(None, false, PCWSTR(mutex_w.as_ptr())) {
                    Ok(h) => h,
                    Err(_) => return Some(SingleInstanceGuard { mutex: 0, wakeup_event: 0 }),
                };
                if GetLastError() == ERROR_ALREADY_EXISTS {
                    let _ = CloseHandle(handle);
                    if attempt + 1 < attempts {
                        std::thread::sleep(std::time::Duration::from_millis(50));
                        continue;
                    }
                    if let Ok(ev) = OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(event_w.as_ptr())) {
                        let _ = SetEvent(ev);
                        let _ = CloseHandle(ev);
                    }
                    return None;
                }

                let ev = CreateEventW(None, false, false, PCWSTR(event_w.as_ptr()))
                    .map(|h| h.0 as isize)
                    .unwrap_or(0);
                return Some(SingleInstanceGuard {
                    mutex: handle.0 as isize,
                    wakeup_event: ev,
                });
            }
        }
        None
    }

    pub fn spawn_wakeup_listener(guard: SingleInstanceGuard, app: AppHandle) {
        if guard.wakeup_event == 0 {
            // Keep mutex alive for process lifetime.
            let _ = Box::leak(Box::new(guard));
            return;
        }
        std::thread::spawn(move || {
            let _keep_mutex = guard.mutex;
            let ev = HANDLE(guard.wakeup_event as *mut core::ffi::c_void);
            loop {
                let waited = unsafe { WaitForSingleObject(ev, INFINITE) };
                if waited.0 == 0 {
                    show_main_window(&app);
                } else {
                    break;
                }
            }
        });
    }
}

#[cfg(not(target_os = "windows"))]
mod single_instance {
    use tauri::AppHandle;
    pub struct SingleInstanceGuard;
    pub fn acquire(_wait_for_relaunch: bool) -> Option<SingleInstanceGuard> {
        Some(SingleInstanceGuard)
    }
    pub fn spawn_wakeup_listener(_guard: SingleInstanceGuard, _app: AppHandle) {}
}

pub use single_instance::{acquire as acquire_single_instance, spawn_wakeup_listener};

#[tauri::command]
pub fn tray_get_settings(app: AppHandle) -> TraySettings {
    app.state::<TrayState>().get()
}

#[tauri::command]
pub fn tray_set_settings(app: AppHandle, settings: TraySettings) -> Result<TraySettings, String> {
    let normalized = TraySettings {
        enabled: settings.enabled,
        hide_tray_icon: settings.hide_tray_icon,
        close_to_tray: settings.close_to_tray,
        start_minimized: settings.start_minimized,
    };
    sync_tray_icon(&app, &normalized)?;
    save_settings(&app, &normalized)?;
    app.state::<TrayState>().set(normalized.clone());
    Ok(normalized)
}

#[tauri::command]
pub fn exit_app(app: AppHandle) {
    quit_app(&app);
}
