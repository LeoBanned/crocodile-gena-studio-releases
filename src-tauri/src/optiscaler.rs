//! Module 09 — OptiScaler manager (stable & nightly GitHub releases, local archives,
//! proxy DLL installation, OptiScaler.ini configuration, and manifest-backed rollback).

use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        Mutex,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
use walkdir::WalkDir;

#[path = "opti_profiles.rs"]
mod profiles;
use profiles::Profile;
#[path = "opti_cache.rs"]
mod cache;
pub(crate) fn init_cache(base: PathBuf) { cache::set_base(base); }

static INSTALL_CANCELLED: AtomicBool = AtomicBool::new(false);
const STREAMLINE_ARCHIVE_URL: &str =
    "https://github.com/LeoBanned/crocodile-gena-studio-releases/releases/download/optiscaler-assets/streamline.zip";
const LIBXESS_FG_ARCHIVE_URL: &str =
    "https://github.com/LeoBanned/crocodile-gena-studio-releases/releases/download/optiscaler-assets/libxess_fg.zip";
const EMBEDDED_OPTIPATCHER_ASI: &[u8] = include_bytes!("../resources/optiscaler/OptiPatcher.asi");
const OPTIPATCHER_ASI_NAME: &str = "OptiPatcher.asi";
const PARALLEL_WORKERS: usize = 8;
const PARALLEL_CHUNK_BYTES: u64 = 2 * 1024 * 1024;
const PARALLEL_MIN_BYTES: u64 = 4 * 1024 * 1024;

const MANIFEST_FILE: &str = ".cgs-optiscaler.json";
const BACKUP_DIR: &str = ".cgs-optiscaler-backup";
const INI_FILE: &str = "OptiScaler.ini";
const MAX_RELEASE_JSON_BYTES: usize = 2 * 1024 * 1024;
const MAX_ARCHIVE_BYTES: u64 = 160 * 1024 * 1024;

pub(crate) const SUPPORTED_PROXIES: &[&str] = &[
    "dxgi.dll",
    "winmm.dll",
];

const SKIP_DIRS: &[&str] = &[
    "_redist",
    "__redist",
    "__installer",
    "__overlay",
    "_support",
    "redistributables",
    "prerequisites",
    ".backup_orig",
    ".cgs-optiscaler-backup",
    "_commonredist",
    "redist",
    "directx",
    "installers",
    "crashreport",
    "crashhandler",
    "easyanticheat",
    "battleye",
    "__pycache__",
    "engine",
];

const SKIP_EXE_PREFIXES: &[&str] = &[
    "unins",
    "crash",
    "redist",
    "vc_redist",
    "dxsetup",
    "ueprereqsetup",
    "easyanticheat",
    "beservice",
    "beclient",
    "unitycrashhandler",
    "zfgamebrowser",
    "epicwebhelper",
    "unrealcefsubprocess",
    "cefprocess",
    "steamerrorreporter",
    "bugsplat",
    "crs-handler",
    "crs-uploader",
];

const DEFAULT_OPTISCALER_INI: &str = r#"[Upscalers]
Dx12Upscaler=auto
Dx11Upscaler=auto
VulkanUpscaler=auto

[Spoofing]
Dxgi=auto

[Menu]
OverlayMenu=true
ShortcutKey=0x2D
ShowFps=false

[Log]
LogToFile=false
"#;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OptiRelease {
    pub tag: String,
    pub name: String,
    pub channel: String,
    pub published_at: String,
    pub prerelease: bool,
    pub asset_name: String,
    pub download_url: String,
    pub size: u64,
    pub cached: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OptiReleasesResponse {
    pub channel: String,
    pub releases: Vec<OptiRelease>,
    pub source: &'static str,
    pub stale: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OptiConfig {
    #[serde(default = "default_auto")]
    pub gpu_preset: String,
    #[serde(default = "default_auto")]
    pub upscaler: String,
    #[serde(default = "default_spoofing")]
    pub spoofing: String,
    #[serde(default = "default_shortcut")]
    pub shortcut_key: String,
    #[serde(default = "default_true")]
    pub overlay_menu: bool,
    #[serde(default)]
    pub show_fps: bool,
    #[serde(default = "default_auto")]
    pub fg_enabled: String,
    #[serde(default = "default_auto")]
    pub fg_input: String,
    #[serde(default = "default_auto")]
    pub fg_output: String,
    #[serde(default = "default_auto")]
    pub fg_nvgx: String,
    #[serde(default)]
    pub load_asi_plugins: bool,
    #[serde(default)]
    pub log_to_file: bool,
}

fn default_auto() -> String {
    "auto".to_string()
}
fn default_spoofing() -> String {
    "auto".to_string()
}
fn default_shortcut() -> String {
    "0x2D".to_string()
}
fn default_true() -> bool {
    true
}

impl Default for OptiConfig {
    fn default() -> Self {
        Self {
            gpu_preset: "auto".to_string(),
            upscaler: "auto".to_string(),
            spoofing: "auto".to_string(),
            shortcut_key: "0x2D".to_string(),
            overlay_menu: true,
            show_fps: false,
            fg_enabled: "auto".to_string(),
            fg_input: "auto".to_string(),
            fg_output: "auto".to_string(),
            fg_nvgx: "auto".to_string(),
            load_asi_plugins: false,
            log_to_file: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OptiManifest {
    pub version: String,
    pub channel: String,
    pub proxy_dll: String,
    pub installed_files: Vec<String>,
    pub backed_up_files: Vec<String>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub bridge_version: Option<String>,
    pub installed_at: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OptiExeCandidate {
    pub path: String,
    pub relative_path: String,
    pub install_dir: String,
    pub has_optiscaler: bool,
    pub installed_version: Option<String>,
    pub installed_proxy: Option<String>,
    pub existing_proxies: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OptiInspectResult {
    profile: Option<Profile>,
    pub game_dir: String,
    pub game_name: String,
    pub engine: String,
    pub exes: Vec<OptiExeCandidate>,
    pub selected_exe: Option<String>,
    pub detected_upscalers: Vec<String>,
    pub scene_feed_available: bool,
    pub is_vulkan: bool,
    pub installed: bool,
    pub managed: bool,
    pub installed_version: Option<String>,
    pub installed_channel: Option<String>,
    pub installed_proxy: Option<String>,
    pub fg_plugins_installed: bool,
    pub bridge_version: Option<String>,
    pub unity_bridge_installed: bool,
    pub mfg_unlocker_installed: bool,
    pub mfg_unlocker_version: Option<String>,
    pub xefg_installed: bool,
    pub xefg_version: Option<String>,
    pub xefg_dll_name: Option<String>,
    pub config: OptiConfig,
    pub raw_ini: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OptiInstallRequest {
    pub exe_path: String,
    pub channel: String,
    pub version: String,
    pub asset_name: Option<String>,
    pub download_url: Option<String>,
    pub local_archive_path: Option<String>,
    pub proxy_dll: String,
    #[serde(default)]
    pub config: OptiConfig,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OptiSaveConfigRequest {
    pub exe_path: String,
    pub config: Option<OptiConfig>,
    pub raw_ini: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OptiActionResult {
    pub success: bool,
    pub message: String,
    pub logs: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct OptiProgressEvent {
    phase: String,
    message: String,
    downloaded: u64,
    total: u64,
    percent: f64,
    speed_bps: f64,
}

fn emit_progress(
    app: Option<&AppHandle>,
    phase: &str,
    message: impl Into<String>,
    downloaded: u64,
    total: u64,
    speed_bps: f64,
) {
    let Some(app) = app else {
        return;
    };
    let percent = if total > 0 {
        ((downloaded as f64 / total as f64) * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };
    let _ = app.emit(
        "optiscaler:progress",
        OptiProgressEvent {
            phase: phase.to_string(),
            message: message.into(),
            downloaded,
            total,
            percent,
            speed_bps,
        },
    );
}

fn check_cancelled() -> Result<(), String> {
    if INSTALL_CANCELLED.load(Ordering::SeqCst) {
        return Err("Установка отменена пользователем".into());
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OptiLauncherGame {
    pub launcher: String,
    pub launcher_name: String,
    pub name: String,
    pub game_dir: String,
    pub app_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OptiGameBadge {
    pub bridge_version: Option<String>,
    pub scene_feed_disabled: bool,
    pub scene_feed_available: bool,
    pub game_dir: String,
    pub installed: bool,
    pub version: Option<String>,
    pub channel: Option<String>,
    pub proxy_dll: Option<String>,
    pub mfg_version: Option<String>,
    pub xefg_version: Option<String>,
    pub upscalers: Vec<String>,
    pub is_vulkan: bool,
}

#[derive(Deserialize)]
struct GitHubRelease {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

#[derive(Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
    size: u64,
}

fn display_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    if let Some(unc) = text.strip_prefix("\\\\?\\UNC\\") {
        format!("\\\\{unc}")
    } else {
        text.strip_prefix("\\\\?\\").unwrap_or(&text).to_string()
    }
}

fn normalize_channel(channel: &str) -> &'static str {
    if channel.eq_ignore_ascii_case("nightly") {
        "nightly"
    } else {
        "stable"
    }
}

pub(crate) fn validate_proxy_name(proxy: &str) -> Result<&'static str, String> {
    let trimmed = proxy.trim();
    SUPPORTED_PROXIES
        .iter()
        .copied()
        .find(|allowed| allowed.eq_ignore_ascii_case(trimmed))
        .ok_or_else(|| format!("Неподдерживаемое имя proxy DLL: {trimmed}"))
}

fn is_allowed_download_url(value: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(value) else {
        return false;
    };
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    matches!(
        host.as_str(),
        "github.com"
            | "api.github.com"
            | "objects.githubusercontent.com"
            | "release-assets.githubusercontent.com"
            | "github-releases.githubusercontent.com"
    )
}

fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "optiscaler.7z".to_string()
    } else {
        cleaned
    }
}

fn archive_cache_path(base_dir: &Path, channel: &str, asset_name: &str) -> PathBuf {
    base_dir
        .join("optiscaler")
        .join("archives")
        .join(normalize_channel(channel))
        .join(sanitize_filename(asset_name))
}

fn releases_cache_path(base_dir: &Path, channel: &str) -> PathBuf {
    base_dir
        .join("optiscaler")
        .join(format!("releases-{}.json", normalize_channel(channel)))
}

fn pick_best_asset(assets: &[GitHubAsset]) -> Option<&GitHubAsset> {
    let candidates: Vec<&GitHubAsset> = assets
        .iter()
        .filter(|asset| {
            let lower = asset.name.to_ascii_lowercase();
            (lower.ends_with(".7z") || lower.ends_with(".zip"))
                && !lower.contains("source")
                && !lower.contains("pdb")
                && asset.size > 10_000
                && asset.size <= MAX_ARCHIVE_BYTES
                && is_allowed_download_url(&asset.browser_download_url)
        })
        .collect();
    if candidates.is_empty() {
        return None;
    }
    candidates
        .iter()
        .copied()
        .max_by_key(|asset| {
            let lower = asset.name.to_ascii_lowercase();
            let mut score = 0i32;
            if lower.contains("optiscaler") {
                score += 40;
            }
            if lower.ends_with(".7z") {
                score += 10;
            }
            if lower.ends_with(".zip") {
                score += 5;
            }
            if lower.contains("debug") {
                score -= 20;
            }
            score
        })
}

fn http_client(timeout_secs: u64) -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(timeout_secs))
        .https_only(true)
        .user_agent(concat!("CrocodileGenaStudio/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("Не удалось создать HTTP-клиент: {e}"))
}

fn fetch_github_releases(channel: &str, base_dir: &Path) -> Result<Vec<OptiRelease>, String> {
    let channel = normalize_channel(channel);
    let repo = if channel == "nightly" {
        "optiscaler/OptiScaler-nightly"
    } else {
        "optiscaler/OptiScaler"
    };
    let url = format!("https://api.github.com/repos/{repo}/releases?per_page=20");
    let client = http_client(15)?;
    let response = client
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("Не удалось получить релизы GitHub ({repo}): {e}"))?;

    let mut bytes = Vec::new();
    response
        .take(MAX_RELEASE_JSON_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Ошибка чтения ответа GitHub: {e}"))?;
    if bytes.len() > MAX_RELEASE_JSON_BYTES {
        return Err("Ответ GitHub превышает допустимый размер".into());
    }

    let raw: Vec<GitHubRelease> =
        serde_json::from_slice(&bytes).map_err(|e| format!("Некорректный JSON релизов: {e}"))?;

    let mut releases = Vec::new();
    for item in raw {
        if item.draft {
            continue;
        }
        let Some(asset) = pick_best_asset(&item.assets) else {
            continue;
        };
        let cache_file = archive_cache_path(base_dir, channel, &asset.name);
        releases.push(OptiRelease {
            tag: item.tag_name.clone(),
            name: item
                .name
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| item.tag_name.clone()),
            channel: channel.to_string(),
            published_at: item.published_at.unwrap_or_default(),
            prerelease: item.prerelease || channel == "nightly",
            asset_name: asset.name.clone(),
            download_url: asset.browser_download_url.clone(),
            size: asset.size,
            cached: cache_file.is_file(),
        });
    }
    Ok(releases)
}

fn load_cached_releases(base_dir: &Path, channel: &str) -> Option<(Vec<OptiRelease>, bool)> {
    let path = releases_cache_path(base_dir, channel);
    let meta = fs::metadata(&path).ok()?;
    let fresh = meta
        .modified()
        .ok()
        .and_then(|m| m.elapsed().ok())
        .is_some_and(|age| age < Duration::from_secs(15 * 60));
    let content = fs::read_to_string(&path).ok()?;
    let mut releases: Vec<OptiRelease> = serde_json::from_str(&content).ok()?;
    for item in &mut releases {
        item.cached = archive_cache_path(base_dir, channel, &item.asset_name).is_file();
    }
    Some((releases, fresh))
}

fn save_cached_releases(base_dir: &Path, channel: &str, releases: &[OptiRelease]) {
    let path = releases_cache_path(base_dir, channel);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
        if let Ok(mut temp) = tempfile::NamedTempFile::new_in(parent) {
            if let Ok(json) = serde_json::to_vec_pretty(releases) {
                if temp.write_all(&json).is_ok() {
                    let _ = temp.persist(&path);
                }
            }
        }
    }
}

fn load_releases_impl(base_dir: &Path, channel: &str, refresh: bool) -> OptiReleasesResponse {
    let channel = normalize_channel(channel);
    if !refresh {
        if let Some((cached, fresh)) = load_cached_releases(base_dir, channel) {
            if fresh && !cached.is_empty() {
                return OptiReleasesResponse {
                    channel: channel.to_string(),
                    releases: cached,
                    source: "cache",
                    stale: false,
                    error: None,
                };
            }
        }
    }
    match fetch_github_releases(channel, base_dir) {
        Ok(releases) => {
            save_cached_releases(base_dir, channel, &releases);
            OptiReleasesResponse {
                channel: channel.to_string(),
                releases,
                source: "github",
                stale: false,
                error: None,
            }
        }
        Err(error) => {
            if let Some((cached, _)) = load_cached_releases(base_dir, channel) {
                return OptiReleasesResponse {
                    channel: channel.to_string(),
                    releases: cached,
                    source: "cache",
                    stale: true,
                    error: Some(error),
                };
            }
            OptiReleasesResponse {
                channel: channel.to_string(),
                releases: Vec::new(),
                source: "none",
                stale: true,
                error: Some(error),
            }
        }
    }
}

fn read_manifest(dir: &Path) -> Option<OptiManifest> {
    let content = fs::read_to_string(dir.join(MANIFEST_FILE)).ok()?;
    let mut manifest: OptiManifest = serde_json::from_str(&content).ok()?;
    // Resolve a manual rename in memory. Scanning must not write into the game.
    if let Some(name) = renamed_proxy(dir, &manifest) {
        for file in &mut manifest.installed_files {
            if file.eq_ignore_ascii_case(&manifest.proxy_dll) {
                *file = name.into();
            }
        }
        manifest.proxy_dll = name.into();
    }
    Some(manifest)
}

fn renamed_proxy(dir: &Path, manifest: &OptiManifest) -> Option<&'static str> {
    let original = validate_proxy_name(&manifest.proxy_dll).ok()?;
    if !manifest.installed_files.iter().any(|f| f.eq_ignore_ascii_case(original))
        || dir.join(original).try_exists().ok()?
        || dir.join(format!("{original}.cgs-disabled")).try_exists().ok()? {
        return None;
    }
    let mut found = None;
    for &name in SUPPORTED_PROXIES {
        if name == original { continue; }
        let active = dir.join(name);
        let disabled = dir.join(format!("{name}.cgs-disabled"));
        let path = match (active.try_exists().ok()?, disabled.try_exists().ok()?) {
            (true, false) => active,
            (false, true) => disabled,
            (true, true) => return None,
            _ => continue,
        };
        let meta = fs::symlink_metadata(&path).ok()?;
        if !meta.is_file() || meta.len() > 128 * 1024 * 1024 { continue; }
        let bytes = fs::read(path).ok()?;
        if bytes.starts_with(b"MZ") && contains_bytes(&bytes, b"O\0p\0t\0i\0S\0c\0a\0l\0e\0r\0.\0d\0l\0l\0") {
            if found.is_some() { return None; }
            found = Some(name);
        }
    }
    found
}

fn write_manifest(dir: &Path, manifest: &OptiManifest) -> Result<(), String> {
    let target = dir.join(MANIFEST_FILE);
    let mut temp = tempfile::NamedTempFile::new_in(dir)
        .map_err(|e| format!("Не удалось создать временный манифест: {e}"))?;
    let json = serde_json::to_vec_pretty(manifest)
        .map_err(|e| format!("Ошибка сериализации манифеста: {e}"))?;
    temp.write_all(&json)
        .map_err(|e| format!("Ошибка записи манифеста: {e}"))?;
    temp.persist(&target)
        .map_err(|e| format!("Не удалось сохранить манифест: {e}"))?;
    Ok(())
}

fn is_skipped_dir(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    SKIP_DIRS.iter().any(|skip| *skip == lower)
}

fn is_skipped_exe(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let stem = lower.strip_suffix(".exe").unwrap_or(&lower);
    let key = exe_key(stem);
    matches!(key.as_str(),
        "crocodilehv" | "activationui" | "overlayinjector" | "quicksfv"
        | "languageselector" | "languagechanger" | "languageswitcher" | "langselector"
        | "nvprofilefixer" | "crsvideo" | "setup" | "installer" | "install"
        | "dxsetup" | "ealink" | "ealauncher" | "eadesktop" | "easteamproxy"
        | "eaclauncher" | "startprotectedgame" | "ue4prereqsetupx64"
        | "dotnetfx" | "oalinst" | "steamservice" | "unitycrashhandler64"
        | "vcdeploy" | "bugreporter" | "dxwebsetup" | "dotnet" | "vcinstall"
        | "vcredistx64" | "vcredistx86" | "epicwebhelper" | "aceservice64" | "acesetup64")
        || key.ends_with("crashhandler")
        || key.ends_with("crashuploader")
        || key.ends_with("dedicatedserver")
        || key.starts_with("eosbootstrapper")
        || key.starts_with("eosoverlayrenderer")
        || SKIP_EXE_PREFIXES.iter().any(|p| lower.starts_with(p))
        || lower.contains("uninstall")
        || lower.contains("crashreport")
        || lower.contains("crashpad")
        || lower.contains("webhelper")
        || lower.contains("cefsubprocess")
        || lower.contains("dxwebsetup")
        || lower.contains("vcredist")
        || lower.contains("prereq")
        || lower.contains("bugsplat")
        || lower.contains("reportbug")
        || lower.contains("updater")
        || lower.contains("benchmark")
        || (lower.contains("launcher") && lower.contains("prereq"))
}

fn exe_key(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn matches_game_title(root: &Path, exe: &Path) -> bool {
    let Some(title) = root.file_name().and_then(|v| v.to_str()) else { return false };
    let Some(stem) = exe.file_stem().and_then(|v| v.to_str()) else { return false };
    let title = exe_key(title);
    let key = exe_key(stem);
    !title.is_empty() && key.strip_prefix(&title).is_some_and(|tail|
        matches!(tail, "" | "x64" | "win64" | "dx11" | "dx12" | "win64shipping" | "wingdkshipping"))
}

fn score_exe(root: &Path, rel_path: &str, file_size: u64, has_optiscaler: bool) -> i64 {
    let lower = rel_path.to_ascii_lowercase();
    let depth = rel_path.matches(['\\', '/']).count() as i64;
    let mut score: i64 = (file_size / (1024 * 1024)).min(500) as i64;
    if has_optiscaler {
        score += 10_000;
    }
    let path = Path::new(rel_path);
    if matches_game_title(root, path) {
        score += 1_800;
    }
    if let (Some(dir), Some(stem)) = (path.parent(), path.file_stem()) {
        let mut data = stem.to_os_string();
        data.push("_Data");
        if root.join(dir).join(data).is_dir() {
            score += 2_500;
        }
    }
    if lower.ends_with("-win64-shipping.exe") || lower.ends_with("-wingdk-shipping.exe") {
        score += 2_000;
    } else if lower.contains("binaries\\win64\\") || lower.contains("binaries/win64/") {
        score += 1_200;
    }
    if lower.contains("launcher") {
        score -= 400;
    }
    if lower.contains("setup") || lower.contains("config") || lower.contains("tool") {
        score -= 600;
    }
    score - depth * 40
}

fn detect_engine(game_dir: &Path, exes: &[OptiExeCandidate]) -> String {
    if exes.iter().any(|e| {
        let l = e.relative_path.to_ascii_lowercase();
        l.contains("binaries\\win64\\")
            || l.contains("binaries/win64/")
            || l.ends_with("-shipping.exe")
    }) || game_dir.join("Engine").join("Binaries").is_dir()
    {
        return "Unreal Engine".to_string();
    }
    if game_dir.join("UnityPlayer.dll").is_file() {
        return "Unity".to_string();
    }
    "Standard".to_string()
}

fn detect_upscaler_tags(game_dir: &Path) -> Vec<String> {
    scan_upscaler_dlls(game_dir, false).0
}

#[path = "opti_unity.rs"]
mod unity;
#[path = "opti_scene.rs"]
mod scene;
#[path = "ray_reconstruction.rs"]
pub(crate) mod ray_reconstruction;

#[path = "fg_evidence.rs"]
mod fg_evidence;
use fg_evidence::FgEvidence;

fn scan_upscaler_dlls(game_dir: &Path, _check_fg: bool) -> (Vec<String>, FgEvidence) {
    cache::analysis(cache::base(),game_dir,"dll",|stamps| {
        let result=scan_native_dlls(game_dir,stamps);
        let complete=!result.1.incomplete;
        (result,complete)
    })
}

fn scan_native_dlls(game_dir:&Path, stamps:&mut Vec<cache::Stamp>) -> (Vec<String>,FgEvidence) {
    let mut fg = FgEvidence::default();
    let mut has_dlss = false;
    let mut has_fsr = false;
    let mut has_xess = false;

    for entry in WalkDir::new(game_dir)
        .max_depth(9)
        .into_iter()
        .filter_entry(|e| {
            if !e.file_type().is_dir() {
                return true;
            }
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            // Skip heavy non-binary asset folders & OptiScaler's own folder so we only detect native game upscalers
            if matches!(
                name.as_str(),
                "content"
                    | "paks"
                    | "movies"
                    | "saved"
                    | "localization"
                    | "audio"
                    | "sound"
                    | "textures"
                    | "optiscaler"
                    | ".cgs-optiscaler-backup"
            ) {
                return false;
            }
            // Do not skip "engine" when scanning for upscaler DLLs (UE plugins sit under Engine/Plugins/...)
            name == "engine" || !is_skipped_dir(&name)
        })
    {
        let Ok(entry) = entry else { fg.incomplete = true; continue; };
        if entry.file_type().is_dir() {
            if entry.depth()==9 {fg.incomplete=true;}
            if let Some(stamp)=cache::stamp(entry.path()){stamps.push(stamp)}else{fg.incomplete=true;}
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let lower = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if !lower.ends_with(".dll") {
            continue;
        }
        if let Some(stamp)=cache::stamp(entry.path()){stamps.push(stamp)}else{fg.incomplete=true;}
        fg.observe_dll(game_dir,entry.path(),&lower);
        if lower.contains("nvngx_dlss")
            || lower.starts_with("sl.dlss")
            || lower == "sl.interposer.dll"
        {
            has_dlss = true;
        }
        if lower.contains("fidelityfx")
            || lower.contains("ffx_fsr")
            || lower.contains("ffx_backend")
            || lower.starts_with("fsr2")
            || lower.starts_with("fsr3")
            || lower.starts_with("fsr4")
        {
            has_fsr = true;
        }
        if lower.contains("libxess")
            || lower == "xess.dll"
            || lower.starts_with("xess_")
        {
            has_xess = true;
        }
        if has_dlss && has_fsr && has_xess && fg.has_dlss_fg() {
            break;
        }
    }

    let mut tags = Vec::new();
    if has_dlss {
        tags.push("DLSS".to_string());
    }
    if has_fsr {
        tags.push("FSR".to_string());
    }
    if has_xess {
        tags.push("XeSS".to_string());
    }
    (tags, fg)
}

fn infer_upscaler_scan_root(exe_path: &Path, initial_dir: &Path) -> PathBuf {
    let mut cur = if initial_dir.is_file() {
        initial_dir.parent().unwrap_or(initial_dir).to_path_buf()
    } else {
        initial_dir.to_path_buf()
    };
    if let Some(exe_parent) = exe_path.parent() {
        if cur == exe_parent || cur.starts_with(exe_parent) {
            cur = exe_parent.to_path_buf();
        }
    }
    game_root_from_directory(cur)
}

fn game_root_from_directory(mut cur: PathBuf) -> PathBuf {
    // If pointing inside UE/game binary subfolder (e.g. Game/Game/Binaries/Win64), climb up to the game root
    // so Engine/Plugins/... and <Project>/Plugins/DLSS/... are always discovered.
    for _ in 0..3 {
        let name = cur
            .file_name()
            .and_then(|n| n.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        let is_bin_leaf = matches!(
            name.as_str(),
            "win64" | "win32" | "win64_shipping" | "x64" | "x86" | "binaries" | "bin" | "retail"
        );
        if is_bin_leaf {
            if let Some(parent) = cur.parent() {
                cur = parent.to_path_buf();
                continue;
            }
        }
        if let Some(parent) = cur.parent() {
            if parent.join("Engine").is_dir() && cur.join("Binaries").is_dir() {
                cur = parent.to_path_buf();
            }
        }
        break;
    }
    cur
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || needle.len() > haystack.len() {
        return false;
    }
    memchr::memmem::find(haystack, needle).is_some()
}

/// Streams a game executable in 1 MiB chunks looking for unambiguous statically-linked
/// DLSS / FSR / XeSS SDK symbols or DLL references (catches games that compile FSR2/FSR3 statically).
fn detect_upscalers_in_exe(exe_path: &Path, mut fg: Option<&mut FgEvidence>) -> (bool, bool, bool) {
    const DLSS_SIGS: &[&[u8]] = &[
        b"NVSDK_NGX_D3D12_Init",
        b"NVSDK_NGX_D3D11_Init",
        b"NVSDK_NGX_VULKAN_Init",
        b"NVSDK_NGX_Parameter_Set",
        b"nvngx_dlss.dll",
        b"sl.dlss.dll",
        b"slGetFeatureFunction",
    ];
    const FSR_SIGS: &[&[u8]] = &[
        b"ffxFsr2ContextCreate",
        b"ffxFsr2ContextDispatch",
        b"ffxFsr3ContextCreate",
        b"ffxFsr3UpscalerContextCreate",
        b"ffxCreateContext",
        b"FfxFsr2",
        b"FfxFsr3",
        b"amd_fidelityfx_dx12",
        b"amd_fidelityfx_vk",
        b"ffx_fsr2",
        b"ffx_fsr3",
        b"FFX_FSR2_",
        b"FFX_FSR3_",
    ];
    const XESS_SIGS: &[&[u8]] = &[
        b"xessD3D12CreateContext",
        b"xessD3D11CreateContext",
        b"xessVKCreateContext",
        b"xessExecute",
        b"libxess.dll",
        b"libxess_dx11.dll",
    ];

    let Ok(mut file) = fs::File::open(exe_path) else {
        if let Some(fg) = fg { fg.incomplete = true; }
        return (false, false, false);
    };
    const CHUNK: usize = 1024 * 1024;
    const OVERLAP: usize = 128;
    const MAX_SCAN: u64 = 512 * 1024 * 1024;

    let mut buf = vec![0u8; OVERLAP + CHUNK];
    let mut tail_len = 0usize;
    let mut total_read = 0u64;
    let mut has_dlss = false;
    let mut has_fsr = false;
    let mut has_xess = false;

    let expected_len = file.metadata().map(|m| m.len()).unwrap_or(u64::MAX);
    while total_read < MAX_SCAN {
        let Ok(n) = file.read(&mut buf[tail_len..tail_len + CHUNK]) else {
            break;
        };
        if n == 0 {
            break;
        }
        total_read += n as u64;
        let slice_len = tail_len + n;
        let slice = &buf[..slice_len];

        if !has_dlss && DLSS_SIGS.iter().any(|sig| contains_bytes(slice, sig)) {
            has_dlss = true;
        }
        if !has_fsr && FSR_SIGS.iter().any(|sig| contains_bytes(slice, sig)) {
            has_fsr = true;
        }
        if !has_xess && XESS_SIGS.iter().any(|sig| contains_bytes(slice, sig)) {
            has_xess = true;
        }
        if let Some(evidence) = fg.as_deref_mut() {
            evidence.observe_exe(slice);
        }
        if has_dlss && has_fsr && has_xess && fg.is_none() {
            break;
        }

        let keep = OVERLAP.min(slice_len);
        buf.copy_within(slice_len - keep..slice_len, 0);
        tail_len = keep;
    }

    if let Some(evidence) = fg {
        evidence.incomplete |= total_read == 0 || total_read < expected_len;
    }
    (has_dlss, has_fsr, has_xess)
}

fn detect_upscalers_deep(initial_dir: &Path, exe_path: &Path) -> Vec<String> {
    scan_game_graphics(initial_dir, exe_path, false).0
}

fn scan_game_graphics(initial_dir: &Path, exe_path: &Path, check_fg: bool) -> (Vec<String>, FgEvidence) {
    // Cache the expensive executable pass separately from directory changes.
    let scan_root = infer_upscaler_scan_root(exe_path, initial_dir);
    let (mut tags, mut fg) = scan_upscaler_dlls(&scan_root, check_fg);
    let mut has_dlss = tags.iter().any(|t| t == "DLSS");
    let mut has_fsr = tags.iter().any(|t| t == "FSR");
    let mut has_xess = tags.iter().any(|t| t == "XeSS");

    let needs_fg = check_fg && !fg.has_dlss_fg();
    if needs_fg || !(has_dlss && has_fsr && has_xess) {
        let ((exe_dlss,exe_fsr,exe_xess),evidence)=cache::analysis(cache::base(),exe_path,"exe",|stamps|{
            if let Some(stamp)=cache::stamp(exe_path){stamps.push(stamp)}
            let mut evidence=FgEvidence::default();
            let tags=detect_upscalers_in_exe(exe_path,Some(&mut evidence));
            let complete=!evidence.incomplete;
            ((tags,evidence),complete)
        });
        if needs_fg { fg.merge_exe(evidence); }
        has_dlss |= exe_dlss;
        has_fsr |= exe_fsr;
        has_xess |= exe_xess;
    }

    tags.clear();
    if has_dlss {
        tags.push("DLSS".to_string());
    }
    if has_fsr {
        tags.push("FSR".to_string());
    }
    if has_xess {
        tags.push("XeSS".to_string());
    }
    (tags, fg)
}

fn detect_upscalers(game_dir: &Path) -> Vec<String> {
    detect_upscaler_tags(game_dir)
}

fn read_u16_le(buf: &[u8], off: usize) -> Option<u16> {
    let b = buf.get(off..off + 2)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

fn read_u32_le(buf: &[u8], off: usize) -> Option<u32> {
    let b = buf.get(off..off + 4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// Reads the PE Import Directory of an executable (fast, only touches headers + import directory)
/// and returns true if it imports `vulkan-1.dll` without importing `d3d12.dll` / `d3d11.dll` / `d3d9.dll`.
fn pe_imports_vulkan_only(exe_path: &Path) -> bool {
    use std::io::{Seek, SeekFrom};
    let Ok(mut file) = fs::File::open(exe_path) else {
        return false;
    };
    let mut header = vec![0u8; 4096];
    let Ok(n) = file.read(&mut header) else {
        return false;
    };
    header.truncate(n);
    if header.len() < 0x40 || &header[0..2] != b"MZ" {
        return false;
    }
    let Some(pe_off) = read_u32_le(&header, 0x3C).map(|v| v as usize) else {
        return false;
    };
    if header.get(pe_off..pe_off + 4) != Some(b"PE\0\0") {
        return false;
    }
    let Some(num_sections) = read_u16_le(&header, pe_off + 6).map(|v| v as usize) else {
        return false;
    };
    let Some(opt_size) = read_u16_le(&header, pe_off + 20).map(|v| v as usize) else {
        return false;
    };
    let opt_off = pe_off + 24;
    let Some(magic) = read_u16_le(&header, opt_off) else {
        return false;
    };
    // PE32 (0x10B) data dir at opt_off + 96, PE32+ (0x20B) at opt_off + 112.
    // Import Table is DataDirectory[1] (offset + 8).
    let dd_off = match magic {
        0x10B => opt_off + 96,
        0x20B => opt_off + 112,
        _ => return false,
    };
    let Some(import_rva) = read_u32_le(&header, dd_off + 8) else {
        return false;
    };
    if import_rva == 0 {
        return false;
    }

    let sec_off = opt_off + opt_size;
    let sec_end = sec_off.saturating_add(num_sections.saturating_mul(40));
    if sec_end > header.len() {
        if file.seek(SeekFrom::Start(0)).is_err() {
            return false;
        }
        header.resize(sec_end.min(65536), 0);
        if file.read(&mut header).is_err() {
            return false;
        }
    }

    let mut sections: Vec<(u32, u32, u32)> = Vec::with_capacity(num_sections);
    for i in 0..num_sections {
        let off = sec_off + i * 40;
        let (Some(vsize), Some(vaddr), Some(rsize), Some(rptr)) = (
            read_u32_le(&header, off + 8),
            read_u32_le(&header, off + 12),
            read_u32_le(&header, off + 16),
            read_u32_le(&header, off + 20),
        ) else {
            break;
        };
        let span = vsize.max(rsize);
        sections.push((vaddr, span, rptr));
    }

    let rva_to_offset = |rva: u32| -> Option<u64> {
        for &(vaddr, span, rptr) in &sections {
            if rva >= vaddr && rva < vaddr.saturating_add(span) {
                return Some((rptr as u64) + (rva - vaddr) as u64);
            }
        }
        None
    };

    let Some(import_file_off) = rva_to_offset(import_rva) else {
        return false;
    };
    if file.seek(SeekFrom::Start(import_file_off)).is_err() {
        return false;
    }
    let mut desc_buf = vec![0u8; 4096];
    let Ok(dn) = file.read(&mut desc_buf) else {
        return false;
    };
    desc_buf.truncate(dn);

    let mut imports_vulkan = false;
    let mut imports_dx = false;
    let mut name_buf = [0u8; 64];

    for idx in 0..(desc_buf.len() / 20) {
        let base = idx * 20;
        let Some(name_rva) = read_u32_le(&desc_buf, base + 12) else {
            break;
        };
        let Some(first_thunk) = read_u32_le(&desc_buf, base + 16) else {
            break;
        };
        if name_rva == 0 && first_thunk == 0 {
            break;
        }
        if name_rva == 0 {
            continue;
        }
        let Some(name_off) = rva_to_offset(name_rva) else {
            continue;
        };
        if file.seek(SeekFrom::Start(name_off)).is_err() {
            continue;
        }
        let Ok(rn) = file.read(&mut name_buf) else {
            continue;
        };
        let nul = name_buf[..rn].iter().position(|&b| b == 0).unwrap_or(rn);
        let dll = String::from_utf8_lossy(&name_buf[..nul]).to_ascii_lowercase();
        if dll == "vulkan-1.dll" {
            imports_vulkan = true;
        } else if matches!(dll.as_str(), "d3d12.dll" | "d3d11.dll" | "d3d9.dll") {
            imports_dx = true;
        }
    }

    imports_vulkan && !imports_dx
}

fn detect_vulkan_game(game_dir: &Path, selected_exe: Option<&Path>) -> bool {
    let kind=selected_exe.map(|p|format!("vk-{}",cache::key(p.to_string_lossy().as_bytes()))).unwrap_or_else(||"vk".into());
    cache::analysis(cache::base(),game_dir,&kind,|stamps|{
        let mut complete=true;
        let found=scan_vulkan_game(game_dir,selected_exe,stamps,&mut complete);
        (found,complete)
    })
}

fn scan_vulkan_game(game_dir:&Path,selected_exe:Option<&Path>,stamps:&mut Vec<cache::Stamp>,complete:&mut bool)->bool{
    if let Some(exe) = selected_exe {
        if let Some(stamp)=cache::stamp(exe){stamps.push(stamp)}else{*complete=false;}
        if let Some(name) = exe.file_name().and_then(|n| n.to_str()) {
            let lower = name.to_ascii_lowercase();
            if lower.contains("vulkan") || lower.ends_with("_vk.exe") || lower.ends_with("x64vk.exe") {
                return true;
            }
        }
        if pe_imports_vulkan_only(exe) {
            return true;
        }
    }

    if !game_dir.is_dir() {
        return false;
    }
    for entry in WalkDir::new(game_dir)
        .max_depth(4)
        .into_iter()
        .filter_entry(|e| {
            if !e.file_type().is_dir() {
                return true;
            }
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            name != "optiscaler"
                && !is_skipped_dir(&name)
                && !matches!(
                    name.as_str(),
                    "content" | "paks" | "movies" | "saved" | "localization" | "audio" | "sound" | "textures"
                )
        })
    {
        let Ok(entry)=entry else{*complete=false;continue};
        if entry.file_type().is_dir() || entry.path().extension().is_some_and(|ext|ext.eq_ignore_ascii_case("exe")){
            if let Some(stamp)=cache::stamp(entry.path()){stamps.push(stamp)}else{*complete=false;}
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let lower = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if lower == "vulkan-1.dll"
            || lower == "sl.vk.dll"
            || lower == "vk_swiftshader.dll"
            || lower.starts_with("ffx_backend_vk")
            || lower.starts_with("vklayer_")
            || (lower.ends_with(".exe")
                && (lower.contains("vulkan") || lower.ends_with("_vk.exe") || lower.ends_with("x64vk.exe")))
        {
            return true;
        }
        if lower.ends_with(".exe")
            && !is_skipped_exe(&lower)
            && entry.metadata().map(|m| m.len() >= 256 * 1024).unwrap_or(false)
            && pe_imports_vulkan_only(entry.path())
        {
            return true;
        }
    }

    false
}

fn existing_foreign_proxies(dir: &Path, manifest: Option<&OptiManifest>) -> Vec<String> {
    let managed_proxy = manifest.map(|m| m.proxy_dll.to_ascii_lowercase());
    let mut out = Vec::new();
    for proxy in SUPPORTED_PROXIES {
        if managed_proxy.as_deref() == Some(*proxy) {
            continue;
        }
        if dir.join(proxy).is_file() {
            out.push((*proxy).to_string());
        }
    }
    out
}

pub(crate) fn parse_optiscaler_ini(content: &str) -> OptiConfig {
    let mut config = OptiConfig::default();
    let mut section = String::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            section = trimmed[1..trimmed.len() - 1].trim().to_ascii_lowercase();
            continue;
        }
        let Some((k, v)) = trimmed.split_once('=') else {
            continue;
        };
        let key = k.trim().to_ascii_lowercase();
        let value = v
            .split([';', '#'])
            .next()
            .unwrap_or("")
            .trim()
            .to_string();
        if value.is_empty() {
            continue;
        }
        match (section.as_str(), key.as_str()) {
            ("spoofing", "dxgi") => {
                config.spoofing = value.to_ascii_lowercase();
            }
            ("menu", "shortcutkey") => {
                config.shortcut_key = value;
            }
            ("menu", "overlaymenu") => {
                config.overlay_menu = !value.eq_ignore_ascii_case("false");
            }
            ("menu", "showfps") | ("overlay", "showfps") | ("menu", "fpsoverlay") => {
                config.show_fps = value.eq_ignore_ascii_case("true");
            }
            ("framegen", "enabled") => {
                config.fg_enabled = value.to_ascii_lowercase();
            }
            ("framegen", "fginput") => {
                config.fg_input = value.to_ascii_lowercase();
            }
            ("framegen", "fgoutput") => {
                config.fg_output = value.to_ascii_lowercase();
            }
            ("framegen", "fgnvngxreplacement") | ("framegen", "fgnvgx") => {
                config.fg_nvgx = match value.to_ascii_lowercase().as_str() {
                    "mfgunlocker" => "MFGUnlocker".to_string(),
                    "auto" => "auto".to_string(),
                    _ => value,
                };
            }
            ("plugins", "loadasiplugins") => {
                config.load_asi_plugins = value.eq_ignore_ascii_case("true");
            }
            ("log", "logtofile") => {
                config.log_to_file = value.eq_ignore_ascii_case("true");
            }
            _ => {}
        }
    }
    config.upscaler = "auto".to_string();
    config.gpu_preset = "auto".to_string();
    config
}

pub(crate) fn patch_optiscaler_ini(base_content: &str, config: &OptiConfig) -> String {
    let source = if base_content.trim().is_empty() {
        DEFAULT_OPTISCALER_INI
    } else {
        base_content
    };

    let spoofing_val = if config.spoofing.trim().is_empty() {
        "auto"
    } else {
        config.spoofing.trim()
    };
    let fg_enabled_val = if config.fg_enabled.trim().is_empty() {
        "auto"
    } else {
        config.fg_enabled.trim()
    };
    let fg_input_val = if config.fg_input.trim().is_empty() {
        "auto"
    } else {
        config.fg_input.trim()
    };
    let fg_output_val = if config.fg_output.trim().is_empty() {
        "auto"
    } else {
        config.fg_output.trim()
    };
    let fg_nvgx_val = if config.fg_nvgx.trim().is_empty() {
        "auto"
    } else {
        config.fg_nvgx.trim()
    };

    let mut desired: BTreeMap<&str, Vec<(&str, String)>> = BTreeMap::new();
    desired.insert(
        "Upscalers",
        vec![
            ("Dx12Upscaler", "auto".to_string()),
            ("Dx11Upscaler", "auto".to_string()),
            ("VulkanUpscaler", "auto".to_string()),
        ],
    );
    desired.insert("Spoofing", vec![("Dxgi", spoofing_val.to_string())]);
    desired.insert(
        "FrameGen",
        vec![
            ("Enabled", fg_enabled_val.to_string()),
            ("FGInput", fg_input_val.to_string()),
            ("FGOutput", fg_output_val.to_string()),
            ("FGNvngxReplacement", fg_nvgx_val.to_string()),
        ],
    );
    if config.load_asi_plugins {
        desired.insert("Plugins", vec![("LoadAsiPlugins", "true".to_string())]);
    }
    desired.insert(
        "Log",
        vec![(
            "LogToFile",
            if config.log_to_file { "true" } else { "false" }.to_string(),
        )],
    );
    desired.insert(
        "Menu",
        vec![
            (
                "OverlayMenu",
                if config.overlay_menu { "true" } else { "false" }.to_string(),
            ),
            ("ShortcutKey", config.shortcut_key.trim().to_string()),
            (
                "ShowFps",
                if config.show_fps { "true" } else { "false" }.to_string(),
            ),
        ],
    );

    patch_ini_fields(source, desired)
}

fn patch_ini_fields(source: &str, desired: BTreeMap<&str, Vec<(&str, String)>>) -> String {
    let mut applied: HashSet<(String, String)> = HashSet::new();
    let mut output: Vec<String> = Vec::new();
    let mut current_section = String::new();

    let flush_missing = |section_name: &str,
                         desired: &BTreeMap<&str, Vec<(&str, String)>>,
                         applied: &mut HashSet<(String, String)>,
                         output: &mut Vec<String>| {
        for (sec, entries) in desired {
            if sec.eq_ignore_ascii_case(section_name) {
                for (key, val) in entries {
                    let marker = (sec.to_ascii_lowercase(), key.to_ascii_lowercase());
                    if !applied.contains(&marker) {
                        output.push(format!("{key}={val}"));
                        applied.insert(marker);
                    }
                }
            }
        }
    };

    for line in source.lines() {
        let trimmed = line.trim_start_matches('\u{feff}').trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if !current_section.is_empty() {
                flush_missing(&current_section, &desired, &mut applied, &mut output);
            }
            current_section = trimmed[1..trimmed.len() - 1].trim().to_string();
            output.push(line.to_string());
            continue;
        }
        if !trimmed.is_empty() && !trimmed.starts_with(';') && !trimmed.starts_with('#') {
            if let Some((k, _)) = trimmed.split_once('=') {
                let key_trim = k.trim();
                let mut replaced = false;
                for (sec, entries) in &desired {
                    if sec.eq_ignore_ascii_case(&current_section) {
                        for (target_key, val) in entries {
                            if target_key.eq_ignore_ascii_case(key_trim) {
                                output.push(format!("{key_trim}={val}"));
                                applied.insert((
                                    sec.to_ascii_lowercase(),
                                    target_key.to_ascii_lowercase(),
                                ));
                                replaced = true;
                                break;
                            }
                        }
                    }
                    if replaced {
                        break;
                    }
                }
                if replaced {
                    continue;
                }
            }
        }
        output.push(line.to_string());
    }

    if !current_section.is_empty() {
        flush_missing(&current_section, &desired, &mut applied, &mut output);
    }

    for (sec, entries) in &desired {
        let missing: Vec<(&str, &String)> = entries
            .iter()
            .filter(|(k, _)| !applied.contains(&(sec.to_ascii_lowercase(), k.to_ascii_lowercase())))
            .map(|(k, v)| (*k, v))
            .collect();
        if !missing.is_empty() {
            if !output.last().is_some_and(|l| l.is_empty()) {
                output.push(String::new());
            }
            output.push(format!("[{sec}]"));
            for (k, v) in missing {
                output.push(format!("{k}={v}"));
            }
        }
    }

    let mut joined = output.join("\r\n");
    if !joined.ends_with("\r\n") {
        joined.push_str("\r\n");
    }
    joined
}

// The launcher, its versioned updater directory and the UE bootstrapper are
// separate from the rendering process. Only follow the known client layout.
fn silver_palace_client(input: &Path) -> Option<(PathBuf, PathBuf)> {
    let mut root = input;
    if input.is_file() {
        let name = input.file_name()?.to_str()?.to_ascii_lowercase();
        root = input.parent()?;
        match name.as_str() {
            "silverpalacelauncherglobal.exe" => {
                let version = root.file_name()?.to_str()?;
                if version.split('.').all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())) {
                    root = root.parent()?;
                }
            }
            "launcher.exe" | "silverpalaceclient.exe" => {}
            _ => return None,
        }
    }
    let client = Path::new("SilverPalace/Binaries/Win64/SilverPalaceClient-Win64-Shipping.exe");
    let dir = if root.join("Launcher.exe").is_file()
        && root.file_name()?.eq_ignore_ascii_case("SilverPalaceLauncherGlobal") {
        root.join("Silver Palace")
    } else {
        root.to_path_buf()
    };
    let exe = dir.join(client);
    (exe.is_file() && dir.join("SilverPalaceClient.exe").is_file()).then_some((dir, exe))
}

fn inspect_game_impl(input_path: &str) -> Result<OptiInspectResult, String> {
    let raw = PathBuf::from(input_path.trim());
    if !raw.exists() {
        return Err("Указанный путь не существует".into());
    }

    let (game_dir, explicit_exe) = if let Some((dir, client)) = silver_palace_client(&raw) {
        (dir, Some(client))
    } else if raw.is_file() {
        let parent = raw
            .parent()
            .ok_or("Не удалось определить папку выбранного EXE")?
            .to_path_buf();
        (parent, Some(raw))
    } else {
        (raw, None)
    };

    let mut scored: Vec<(i64, OptiExeCandidate)> = Vec::new();
    for entry in WalkDir::new(&game_dir)
        .max_depth(6)
        .into_iter()
        .filter_entry(|e| {
            if e.depth() == 0 || !e.file_type().is_dir() { return true; }
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            !is_skipped_dir(&name) && !matches!(name.as_str(),
                "support" | "installscript" | "directxredist" | "vcredist" |
                "optiscaler" | "crashreports" | "dotnetredist" | "_installer")
        })
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        {
            continue;
        }
        let file_name = entry.file_name().to_string_lossy();
        if explicit_exe.as_deref() != Some(path) && is_skipped_exe(&file_name) {
            continue;
        }
        let Some(install_dir) = path.parent() else {
            continue;
        };
        let rel = path
            .strip_prefix(&game_dir)
            .unwrap_or(path)
            .to_string_lossy()
            .to_string();
        let manifest = read_manifest(install_dir);
        let has_ini = install_dir.join(INI_FILE).is_file();
        let has_opti = manifest.is_some() || has_ini;
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        let mut s = score_exe(&game_dir, &rel, size, has_opti);
        if unity::game(path) { s += 20_000; }
        if explicit_exe.as_deref() == Some(path) {
            s += 50_000;
        }
        let candidate = OptiExeCandidate {
            path: display_path(path),
            relative_path: rel,
            install_dir: display_path(install_dir),
            has_optiscaler: has_opti,
            installed_version: manifest.as_ref().map(|m| m.version.clone()),
            installed_proxy: manifest.as_ref().map(|m| m.proxy_dll.clone()),
            existing_proxies: existing_foreign_proxies(install_dir, manifest.as_ref()),
        };
        scored.push((s, candidate));
    }

    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.path.cmp(&b.1.path)));
    let mut exes: Vec<OptiExeCandidate> = scored.into_iter().map(|(_, c)| c).collect();

    // For Unreal Engine games with a real Win64/WinGDK Shipping executable, drop root bootstrap stubs
    // (like MyGame.exe in the root folder) unless the user explicitly picked that EXE or OptiScaler is already there.
    let has_ue_shipping = exes.iter().any(|e| {
        let l = e.relative_path.to_ascii_lowercase();
        l.ends_with("-win64-shipping.exe")
            || l.ends_with("-wingdk-shipping.exe")
    });
    if has_ue_shipping {
        let explicit_str = explicit_exe.as_ref().map(|p| display_path(p));
        let filtered: Vec<OptiExeCandidate> = exes
            .iter()
            .filter(|e| {
                if explicit_str.as_deref() == Some(e.path.as_str()) || e.has_optiscaler {
                    return true;
                }
                let is_root_stub = !e.relative_path.contains(['\\', '/']);
                !is_root_stub
            })
            .cloned()
            .collect();
        if !filtered.is_empty() {
            exes = filtered;
        }
    }

    let selected = exes.first().cloned();
    let engine = if selected.as_ref().is_some_and(|e| unity::directory(Path::new(&e.install_dir))) {
        "Unity".into()
    } else { detect_engine(&game_dir, &exes) };
    let detected_upscalers = detect_upscalers(&game_dir);
    let selected_exe_path = selected.as_ref().map(|s| PathBuf::from(&s.path));
    let is_vulkan = detect_vulkan_game(&game_dir, selected_exe_path.as_deref());

    let active_dir = selected
        .as_ref()
        .map(|e| PathBuf::from(&e.install_dir))
        .unwrap_or_else(|| game_dir.clone());
    let manifest = read_manifest(&active_dir);
    let ini_path = active_dir.join(INI_FILE);
    let raw_ini = fs::read_to_string(&ini_path).unwrap_or_else(|_| DEFAULT_OPTISCALER_INI.to_string());
    let config = parse_optiscaler_ini(&raw_ini);
    let installed = manifest.is_some() || ini_path.is_file();
    let plugins_dir = active_dir.join("optiscaler").join("plugins");
    let mfg_unlocker_installed = plugins_dir.join("MFGUnlocker.asi").is_file();
    let mfg_unlocker_version = if mfg_unlocker_installed {
        scene::installed_tag(&active_dir)
            .or_else(|| fs::read_to_string(plugins_dir.join(".mfg-unlocker-version")).ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    } else {
        None
    };
    let has_fg_asi = plugins_dir.is_dir()
        && fs::read_dir(&plugins_dir)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| {
                let path = e.path();
                let is_asi = path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("asi"));
                let is_bundled_patcher = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case(OPTIPATCHER_ASI_NAME));
                is_asi && !is_bundled_patcher && !is_legacy_babaneural(&path)
            });
    let fg_plugins_installed = mfg_unlocker_installed
        || has_fg_asi
        || active_dir.join("dlssg_to_fsr3_amd_is_better.dll").is_file()
        || active_dir.join("dlss-enabler-headless.dll").is_file();

    let xefg_dir = active_dir
        .join("optiscaler")
        .join("custom")
        .join("FakeMichau")
        .join("dlssg");
    let xefg_dll_name = if xefg_dir.is_dir() {
        fs::read_dir(&xefg_dir)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .find_map(|e| {
                let p = e.path();
                if p.is_file() && p.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("dll")) {
                    p.file_name().and_then(|n| n.to_str()).map(|s| s.to_string())
                } else {
                    None
                }
            })
    } else {
        None
    };
    let xefg_installed = xefg_dll_name.is_some();
    let fg_plugins_installed = fg_plugins_installed || xefg_installed;
    let xefg_version = if xefg_installed {
        fs::read_to_string(xefg_dir.join(".xefg-version"))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    } else {
        None
    };

    let game_name = game_dir
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| display_path(&game_dir));

    Ok(OptiInspectResult {
        profile: if installed || engine=="Unity" || !detected_upscalers.is_empty() {
            Some(Profile::select(engine=="Unity",manifest.as_ref().is_some_and(|m| m.channel==scene::CHANNEL)))
        } else {None},
        game_dir: display_path(&game_dir),
        game_name,
        engine,
        selected_exe: selected.map(|s| s.path),
        exes,
        detected_upscalers,
        scene_feed_available: false,
        is_vulkan,
        installed,
        managed: manifest.is_some(),
        installed_version: manifest.as_ref().map(|m| m.version.clone()),
        installed_channel: manifest.as_ref().map(|m| m.channel.clone()),
        installed_proxy: manifest.as_ref().map(|m| m.proxy_dll.clone()),
        fg_plugins_installed,
        bridge_version: manifest.as_ref().and_then(|m|m.bridge_version.clone()),
        unity_bridge_installed: plugins_dir.join("UnityUpscalerBridge.asi").is_file() && plugins_dir.join("UnityUpscalerBridge.ini").is_file(),
        mfg_unlocker_installed,
        mfg_unlocker_version,
        xefg_installed,
        xefg_version,
        xefg_dll_name,
        config,
        raw_ini,
    })
}

fn read_addon_versions_in_dir(install_dir: &Path) -> (Option<String>, Option<String>) {
    let plugins_dir = install_dir.join("optiscaler").join("plugins");
    let mfg_version = if plugins_dir.join("MFGUnlocker.asi").is_file() {
        scene::installed_tag(&install_dir)
            .or_else(|| fs::read_to_string(plugins_dir.join(".mfg-unlocker-version")).ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    } else {
        None
    };

    let xefg_dir = install_dir
        .join("optiscaler")
        .join("custom")
        .join("FakeMichau")
        .join("dlssg");
    let has_xefg_dll = xefg_dir.is_dir()
        && fs::read_dir(&xefg_dir)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| {
                let p = e.path();
                p.is_file() && p.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("dll"))
            });
    let xefg_version = if has_xefg_dll {
        fs::read_to_string(xefg_dir.join(".xefg-version"))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    } else {
        None
    };

    (mfg_version, xefg_version)
}

fn scan_badges_impl(game_dirs: &[String]) -> Vec<OptiGameBadge> {
    game_dirs
        .iter()
        .map(|dir_str| {
            let root = Path::new(dir_str);
            let mut found_manifest: Option<(OptiManifest, PathBuf)> = None;
            let mut found_unmanaged_dir: Option<PathBuf> = None;
            let mut upscalers = if root.is_dir() {
                detect_upscaler_tags(root)
            } else {
                Vec::new()
            };
            let is_vulkan = detect_vulkan_game(root, None);
            if root.is_dir() {
                for entry in WalkDir::new(root)
                    .max_depth(5)
                    .into_iter()
                    .filter_entry(|e| {
                        !e.file_type().is_dir() || !is_skipped_dir(&e.file_name().to_string_lossy())
                    })
                    .flatten()
                {
                    if !entry.file_type().is_file() {
                        continue;
                    }
                    let name = entry.file_name().to_string_lossy();
                    if (name.eq_ignore_ascii_case("UnityPlayer.dll") ||
                        (name.to_ascii_lowercase().ends_with(".exe") && unity::game(entry.path())))
                        && !upscalers.iter().any(|v| v=="Unity") {
                        upscalers.push("Unity".into());
                    }
                    if name.eq_ignore_ascii_case(MANIFEST_FILE) {
                        let dir = entry.path().parent().unwrap_or(root);
                        if let Some(m) = read_manifest(dir) {
                            if unity::directory(dir) && !upscalers.iter().any(|v| v=="Unity") {
                                upscalers.push("Unity".into());
                            }
                            found_manifest = Some((m, dir.to_path_buf()));
                            break;
                        }
                    } else if name.eq_ignore_ascii_case(INI_FILE) && found_unmanaged_dir.is_none() {
                        found_unmanaged_dir = Some(entry.path().parent().unwrap_or(root).to_path_buf());
                    }
                }
            }
            let mut scene_feed_available=false;
            if upscalers.is_empty() && found_manifest.is_none() && found_unmanaged_dir.is_none() {
                if let Ok(game) = scene::inspect(dir_str) {
                    scene_feed_available = game.scene_feed_available;
                    upscalers = game.detected_upscalers;
                }
            }
            if let Some((m, install_dir)) = found_manifest {
                let (mfg_version, xefg_version) = read_addon_versions_in_dir(&install_dir);
                OptiGameBadge {
                    bridge_version:m.bridge_version.clone(),
                    scene_feed_disabled: m.channel==scene::CHANNEL && smart_menu::ensure_active(&install_dir,&m).is_err(),
                    scene_feed_available,
                    game_dir: dir_str.clone(),
                    installed: true,
                    version: Some(m.version),
                    channel: Some(m.channel),
                    proxy_dll: Some(m.proxy_dll),
                    mfg_version,
                    xefg_version,
                    upscalers,
                    is_vulkan,
                }
            } else if let Some(install_dir) = found_unmanaged_dir {
                let (mfg_version, xefg_version) = read_addon_versions_in_dir(&install_dir);
                OptiGameBadge {
                    bridge_version:None,
                    scene_feed_disabled:false,
                    scene_feed_available,
                    game_dir: dir_str.clone(),
                    installed: true,
                    version: None,
                    channel: None,
                    proxy_dll: None,
                    mfg_version,
                    xefg_version,
                    upscalers,
                    is_vulkan,
                }
            } else {
                OptiGameBadge {
                    bridge_version:None,
                    scene_feed_disabled:false,
                    scene_feed_available,
                    game_dir: dir_str.clone(),
                    installed: false,
                    version: None,
                    channel: None,
                    proxy_dll: None,
                    mfg_version: None,
                    xefg_version: None,
                    upscalers,
                    is_vulkan,
                }
            }
        })
        .collect()
}

fn parse_content_range_total(header: &str) -> Option<u64> {
    let (_, total) = header.trim().rsplit_once('/')?;
    total.trim().parse::<u64>().ok()
}

fn download_archive_single(
    client: &reqwest::blocking::Client,
    url: &str,
    dest: &Path,
    parent: &Path,
    app: Option<&AppHandle>,
    label: &str,
) -> Result<(), String> {
    let mut response = client
        .get(url)
        .header("Accept-Encoding", "identity")
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("Ошибка загрузки архива OptiScaler: {e}"))?;

    let expected_total = response.content_length().unwrap_or(0);
    if expected_total > MAX_ARCHIVE_BYTES {
        return Err("Размер архива OptiScaler превышает 160 МБ".into());
    }

    let mut temp = tempfile::NamedTempFile::new_in(parent)
        .map_err(|e| format!("Не удалось создать временный файл загрузки: {e}"))?;
    let mut total: u64 = 0;
    let mut buf = [0u8; 64 * 1024];
    let started = Instant::now();
    let mut last_emit = Instant::now() - Duration::from_secs(1);

    loop {
        check_cancelled()?;
        let read = response
            .read(&mut buf)
            .map_err(|e| format!("Ошибка чтения потока загрузки: {e}"))?;
        if read == 0 {
            break;
        }
        total += read as u64;
        if total > MAX_ARCHIVE_BYTES {
            return Err("Размер архива OptiScaler превышает 160 МБ".into());
        }
        temp.write_all(&buf[..read])
            .map_err(|e| format!("Ошибка записи архива: {e}"))?;

        if last_emit.elapsed() >= Duration::from_millis(120) {
            let elapsed = started.elapsed().as_secs_f64().max(0.05);
            emit_progress(
                app,
                "download",
                format!("Загрузка {label}…"),
                total,
                expected_total,
                total as f64 / elapsed,
            );
            last_emit = Instant::now();
        }
    }
    check_cancelled()?;
    let elapsed = started.elapsed().as_secs_f64().max(0.05);
    emit_progress(
        app,
        "download",
        format!("Загрузка {label} завершена"),
        total,
        expected_total.max(total),
        total as f64 / elapsed,
    );

    temp.as_file()
        .sync_all()
        .map_err(|e| format!("Ошибка синхронизации архива на диск: {e}"))?;
    temp.persist(dest)
        .map_err(|e| format!("Не удалось сохранить архив в кэш: {e}"))?;
    Ok(())
}

fn write_all_at_offset(file: &fs::File, mut offset: u64, mut data: &[u8]) -> Result<(), String> {
    while !data.is_empty() {
        #[cfg(windows)]
        let written = {
            use std::os::windows::fs::FileExt;
            file.seek_write(data, offset)
                .map_err(|e| format!("Ошибка записи сегмента загрузки: {e}"))?
        };
        #[cfg(unix)]
        let written = {
            use std::os::unix::fs::FileExt;
            file.write_at(data, offset)
                .map_err(|e| format!("Ошибка записи сегмента загрузки: {e}"))?
        };
        if written == 0 {
            return Err("Не удалось записать данные на диск".into());
        }
        offset += written as u64;
        data = &data[written..];
    }
    Ok(())
}

fn download_archive(url: &str, dest: &Path, app: Option<&AppHandle>, label: &str) -> Result<(), String> {
    check_cancelled()?;
    if !is_allowed_download_url(url) {
        return Err("Недопустимый URL загрузки OptiScaler".into());
    }
    let parent = dest.parent().ok_or("Некорректный путь кэша архива")?;
    fs::create_dir_all(parent).map_err(|e| format!("Не удалось создать папку кэша: {e}"))?;

    emit_progress(app, "download", format!("Подключение к GitHub ({label})…"), 0, 0, 0.0);

    let client = http_client(900)?;

    // Probe Range support and resolve redirect URL for parallel work-stealing download
    let probe = client
        .get(url)
        .header("Range", "bytes=0-0")
        .header("Accept-Encoding", "identity")
        .send();

    let (resolved_url, total_size) = match probe {
        Ok(resp) if resp.status() == reqwest::StatusCode::PARTIAL_CONTENT => {
            let final_url = resp.url().to_string();
            let total = resp
                .headers()
                .get(reqwest::header::CONTENT_RANGE)
                .and_then(|h| h.to_str().ok())
                .and_then(parse_content_range_total)
                .unwrap_or(0);
            (final_url, total)
        }
        _ => (String::new(), 0),
    };

    if total_size < PARALLEL_MIN_BYTES || total_size > MAX_ARCHIVE_BYTES || !is_allowed_download_url(&resolved_url) {
        return download_archive_single(&client, url, dest, parent, app, label);
    }

    let final_file = tempfile::NamedTempFile::new_in(parent)
        .map_err(|e| format!("Не удалось создать файл загрузки: {e}"))?;
    final_file
        .as_file()
        .set_len(total_size)
        .map_err(|e| format!("Не удалось зарезервировать место для архива: {e}"))?;

    let mut chunks: Vec<(u64, u64)> = Vec::new();
    let mut offset = 0u64;
    while offset < total_size {
        let end = (offset + PARALLEL_CHUNK_BYTES - 1).min(total_size - 1);
        chunks.push((offset, end));
        offset = end + 1;
    }

    let next_chunk = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    let downloaded = AtomicU64::new(0);
    let started = Instant::now();
    // Rolling speed tracker: (last_emit_time, last_sample_time, last_sample_bytes, smoothed_bps)
    let progress_state = Mutex::new((
        Instant::now() - Duration::from_secs(1),
        Instant::now(),
        0u64,
        0.0f64,
    ));

    let worker_count = PARALLEL_WORKERS.min(chunks.len());
    let worker_client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(45))
        .https_only(true)
        .user_agent(concat!("CrocodileGenaStudio/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("Не удалось создать HTTP-клиент: {e}"))?;

    let results: Vec<Result<(), String>> = std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(worker_count);
        for _ in 0..worker_count {
            let client_ref = &worker_client;
            let url_ref = &resolved_url;
            let chunks_ref = &chunks;
            let next_ref = &next_chunk;
            let failed_ref = &failed;
            let downloaded_ref = &downloaded;
            let progress_ref = &progress_state;
            let file_ref = final_file.as_file();
            handles.push(scope.spawn(move || -> Result<(), String> {
                let mut buf = [0u8; 64 * 1024];
                loop {
                    check_cancelled()?;
                    if failed_ref.load(Ordering::Relaxed) {
                        return Ok(());
                    }
                    let idx = next_ref.fetch_add(1, Ordering::Relaxed);
                    if idx >= chunks_ref.len() {
                        return Ok(());
                    }
                    let (start, end) = chunks_ref[idx];
                    let expected = end - start + 1;

                    let mut attempt = 0u8;
                    let mut chunk_ok = false;
                    let mut last_err = String::new();
                    while attempt < 3 && !chunk_ok {
                        attempt += 1;
                        check_cancelled()?;
                        let mut got = 0u64;
                        let resp_res = client_ref
                            .get(url_ref)
                            .header("Range", format!("bytes={start}-{end}"))
                            .header("Accept-Encoding", "identity")
                            .send()
                            .and_then(|r| r.error_for_status());
                        let mut resp = match resp_res {
                            Ok(r) if r.status() == reqwest::StatusCode::PARTIAL_CONTENT => r,
                            Ok(_) => {
                                last_err = "Сервер не вернул диапазон байтов".into();
                                continue;
                            }
                            Err(e) => {
                                last_err = format!("Ошибка сегмента: {e}");
                                continue;
                            }
                        };

                        let mut write_pos = start;
                        let mut io_failed = false;
                        loop {
                            check_cancelled()?;
                            if failed_ref.load(Ordering::Relaxed) {
                                return Ok(());
                            }
                            match resp.read(&mut buf) {
                                Ok(0) => break,
                                Ok(read) => {
                                    write_all_at_offset(file_ref, write_pos, &buf[..read])?;
                                    write_pos += read as u64;
                                    got += read as u64;
                                    let agg = downloaded_ref.fetch_add(read as u64, Ordering::Relaxed)
                                        + read as u64;
                                    if let Ok(mut guard) = progress_ref.try_lock() {
                                        let now = Instant::now();
                                        if now.duration_since(guard.0) >= Duration::from_millis(120) {
                                            let dt = now.duration_since(guard.1).as_secs_f64();
                                            let speed = if dt >= 0.45 {
                                                let inst = agg.saturating_sub(guard.2) as f64 / dt;
                                                let smooth = if guard.3 > 0.0 {
                                                    guard.3 * 0.45 + inst * 0.55
                                                } else {
                                                    inst
                                                };
                                                guard.1 = now;
                                                guard.2 = agg;
                                                guard.3 = smooth;
                                                smooth
                                            } else if guard.3 > 0.0 {
                                                guard.3
                                            } else {
                                                agg as f64 / started.elapsed().as_secs_f64().max(0.05)
                                            };
                                            emit_progress(
                                                app,
                                                "download",
                                                format!("Загрузка {label} ({worker_count} потоков)…"),
                                                agg.min(total_size),
                                                total_size,
                                                speed,
                                            );
                                            guard.0 = now;
                                        }
                                    }
                                }
                                Err(e) => {
                                    last_err = format!("Сбой чтения сегмента: {e}");
                                    io_failed = true;
                                    break;
                                }
                            }
                        }
                        if !io_failed && got == expected {
                            chunk_ok = true;
                        } else if got > 0 {
                            // Roll back progress counter for retried chunk
                            downloaded_ref.fetch_sub(got.min(downloaded_ref.load(Ordering::Relaxed)), Ordering::Relaxed);
                        }
                    }

                    if !chunk_ok {
                        failed_ref.store(true, Ordering::Relaxed);
                        return Err(last_err);
                    }
                }
            }));
        }
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or_else(|_| Err("Поток загрузки аварийно завершился".into())))
            .collect()
    });

    check_cancelled()?;
    if results.into_iter().any(|r| r.is_err()) {
        drop(final_file);
        return download_archive_single(&client, url, dest, parent, app, label);
    }

    let elapsed = started.elapsed().as_secs_f64().max(0.05);
    emit_progress(
        app,
        "download",
        format!("Загрузка {label} завершена"),
        total_size,
        total_size,
        total_size as f64 / elapsed,
    );

    final_file
        .as_file()
        .sync_all()
        .map_err(|e| format!("Ошибка синхронизации архива на диск: {e}"))?;
    final_file
        .persist(dest)
        .map_err(|e| format!("Не удалось сохранить архив в кэш: {e}"))?;
    Ok(())
}

fn ensure_local_streamline_dir(base_dir: &Path, app: Option<&AppHandle>) -> Result<PathBuf, String> {
    let opti_root = base_dir.join("optiscaler");
    let streamline_dir = opti_root.join("streamline");
    if streamline_dir.join("sl.interposer.dll").is_file()
        && streamline_dir.join("nvngx_dlss.dll").is_file()
    {
        return Ok(streamline_dir);
    }

    fs::create_dir_all(&streamline_dir)
        .map_err(|e| format!("Не удалось создать папку кэша streamline: {e}"))?;

    let zip_path = opti_root.join("streamline.zip");
    if !zip_path.is_file() {
        download_archive(STREAMLINE_ARCHIVE_URL, &zip_path, app, "streamline.zip")?;
    }

    check_cancelled()?;
    emit_progress(app, "extract", "Распаковка архива streamline.zip…", 0, 0, 0.0);

    let file = fs::File::open(&zip_path)
        .map_err(|e| format!("Не удалось открыть архив streamline.zip: {e}"))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| format!("Повреждённый архив streamline.zip: {e}"))?;
    for idx in 0..archive.len() {
        check_cancelled()?;
        let mut entry = archive
            .by_index(idx)
            .map_err(|e| format!("Ошибка чтения streamline.zip: {e}"))?;
        let Some(rel) = entry.enclosed_name().map(PathBuf::from) else {
            continue;
        };
        if !is_safe_relative_path(&rel) {
            continue;
        }
        let stripped = rel
            .strip_prefix("streamline")
            .or_else(|_| rel.strip_prefix("Streamline"))
            .unwrap_or(&rel);
        if stripped.as_os_str().is_empty() {
            continue;
        }
        let target = streamline_dir.join(stripped);
        if entry.is_dir() {
            fs::create_dir_all(&target)
                .map_err(|e| format!("Ошибка создания папки streamline: {e}"))?;
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Ошибка создания папки streamline: {e}"))?;
            }
            let mut out = fs::File::create(&target)
                .map_err(|e| format!("Ошибка распаковки streamline: {e}"))?;
            std::io::copy(&mut entry, &mut out)
                .map_err(|e| format!("Ошибка записи файла streamline: {e}"))?;
        }
    }
    let _ = fs::remove_file(&zip_path);
    Ok(streamline_dir)
}

fn ensure_local_libxess_fg_file(base_dir: &Path, app: Option<&AppHandle>) -> Result<PathBuf, String> {
    let opti_root = base_dir.join("optiscaler");
    let cache_dir = opti_root.join("libxess_fg");
    let cached_dll = cache_dir.join("libxess_fg.dll");
    if cached_dll.is_file() {
        return Ok(cached_dll);
    }

    fs::create_dir_all(&cache_dir)
        .map_err(|e| format!("Не удалось создать папку кэша libxess_fg: {e}"))?;

    let zip_path = opti_root.join("libxess_fg.zip");
    if !zip_path.is_file() {
        download_archive(LIBXESS_FG_ARCHIVE_URL, &zip_path, app, "libxess_fg.zip")?;
    }

    check_cancelled()?;
    emit_progress(app, "extract", "Распаковка архива libxess_fg.zip…", 0, 0, 0.0);

    let file = fs::File::open(&zip_path)
        .map_err(|e| format!("Не удалось открыть архив libxess_fg.zip: {e}"))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| format!("Повреждённый архив libxess_fg.zip: {e}"))?;
    let mut extracted = false;
    for idx in 0..archive.len() {
        check_cancelled()?;
        let mut entry = archive
            .by_index(idx)
            .map_err(|e| format!("Ошибка чтения libxess_fg.zip: {e}"))?;
        if entry.is_dir() {
            continue;
        }
        let Some(rel) = entry.enclosed_name().map(PathBuf::from) else {
            continue;
        };
        if !is_safe_relative_path(&rel) {
            continue;
        }
        let is_dll = rel
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("dll"));
        if !is_dll {
            continue;
        }
        let mut out = Vec::new();
        entry
            .read_to_end(&mut out)
            .map_err(|e| format!("Ошибка распаковки libxess_fg.zip: {e}"))?;
        fs::write(&cached_dll, &out)
            .map_err(|e| format!("Ошибка записи libxess_fg.dll: {e}"))?;
        extracted = true;
        break;
    }

    let _ = fs::remove_file(&zip_path);
    if !extracted || !cached_dll.is_file() {
        return Err("В архиве libxess_fg.zip не найден файл libxess_fg.dll".into());
    }
    Ok(cached_dll)
}

fn ensure_local_optipatcher_file(base_dir: &Path) -> Result<PathBuf, String> {
    let plugins_cache = base_dir.join("optiscaler").join("plugins");
    fs::create_dir_all(&plugins_cache)
        .map_err(|e| format!("Не удалось создать папку кэша плагинов OptiScaler: {e}"))?;
    let target = plugins_cache.join(OPTIPATCHER_ASI_NAME);
    let needs_write = match fs::metadata(&target) {
        Ok(meta) => meta.len() != EMBEDDED_OPTIPATCHER_ASI.len() as u64,
        Err(_) => true,
    };
    if needs_write {
        fs::write(&target, EMBEDDED_OPTIPATCHER_ASI)
            .map_err(|e| format!("Не удалось распаковать встроенный {OPTIPATCHER_ASI_NAME}: {e}"))?;
    }
    Ok(target)
}

fn is_safe_relative_path(path: &Path) -> bool {
    !path.is_absolute()
        && path
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

fn extract_zip_safe(archive_path: &Path, dest: &Path) -> Result<(), String> {
    let file =
        fs::File::open(archive_path).map_err(|e| format!("Не удалось открыть ZIP-архив: {e}"))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("Повреждённый ZIP-архив: {e}"))?;
    for idx in 0..archive.len() {
        let mut entry = archive
            .by_index(idx)
            .map_err(|e| format!("Ошибка чтения записи ZIP: {e}"))?;
        let Some(rel) = entry.enclosed_name().map(PathBuf::from) else {
            continue;
        };
        if !is_safe_relative_path(&rel) {
            continue;
        }
        let target = dest.join(&rel);
        if entry.is_dir() {
            fs::create_dir_all(&target).map_err(|e| format!("Ошибка создания папки: {e}"))?;
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("Ошибка создания папки: {e}"))?;
            }
            let mut out =
                fs::File::create(&target).map_err(|e| format!("Ошибка извлечения файла: {e}"))?;
            std::io::copy(&mut entry, &mut out)
                .map_err(|e| format!("Ошибка записи извлечённого файла: {e}"))?;
        }
    }
    Ok(())
}

fn extract_7z_safe(archive_path: &Path, dest: &Path) -> Result<(), String> {
    sevenz_rust2::decompress_file(archive_path, dest)
        .map_err(|e| format!("Не удалось распаковать 7z-архив: {e}"))?;
    Ok(())
}

fn extract_archive(archive_path: &Path, dest: &Path) -> Result<(), String> {
    let lower = archive_path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match lower.as_str() {
        "zip" => extract_zip_safe(archive_path, dest),
        "7z" => extract_7z_safe(archive_path, dest),
        _ => Err("Поддерживаются только архивы .7z и .zip".into()),
    }
}

fn find_optiscaler_root(staging: &Path) -> Result<(PathBuf, PathBuf), String> {
    let mut legacy_nvngx: Option<(PathBuf, PathBuf)> = None;
    for entry in WalkDir::new(staging).max_depth(5).into_iter().flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy();
        if name.eq_ignore_ascii_case("OptiScaler.dll") {
            let root = entry
                .path()
                .parent()
                .unwrap_or(staging)
                .to_path_buf();
            return Ok((root, entry.path().to_path_buf()));
        }
        if name.eq_ignore_ascii_case("nvngx.dll") && legacy_nvngx.is_none() {
            let root = entry
                .path()
                .parent()
                .unwrap_or(staging)
                .to_path_buf();
            legacy_nvngx = Some((root, entry.path().to_path_buf()));
        }
    }
    legacy_nvngx.ok_or_else(|| {
        "В архиве не найден файл OptiScaler.dll (или nvngx.dll). Проверьте, что это релиз OptiScaler.".into()
    })
}

// Older archives can bundle the standalone plugin alongside the built-in feature.
fn is_legacy_babaneural(path: &Path) -> bool {
    path.file_name().is_some_and(|name| {
        name.eq_ignore_ascii_case("BabaNeural.asi") || name.eq_ignore_ascii_case("BabaNeural.log")
    })
}

fn should_skip_package_file(rel: &Path) -> bool {
    let lower = rel.to_string_lossy().to_ascii_lowercase();
    if is_legacy_babaneural(rel)
        || lower.ends_with(".bat")
        || lower.ends_with(".cmd")
        || lower.ends_with(".ps1")
        || lower.ends_with(".sh")
        || lower.ends_with(".md")
        || lower.ends_with(".txt") && !lower.contains("license")
    {
        return true;
    }
    false
}

fn is_fg_addon_rel_path(rel_str: &str) -> bool {
    let lower = rel_str.replace('\\', "/").to_ascii_lowercase();
    lower == "optiscaler/plugins/mfgunlocker.asi"
        || lower == "optiscaler/plugins/.mfg-unlocker-version"
        || lower.starts_with("optiscaler/custom/fakemichau/dlssg/")
}

fn uninstall_in_dir(
    install_dir: &Path,
    preserve_addons: bool,
    logs: &mut Vec<String>,
) -> Result<Vec<String>, String> {
    let Some(manifest) = read_manifest(install_dir) else {
        return Ok(Vec::new());
    };

    smart_menu::ensure_active(install_dir, &manifest)?;
    if install_dir.join(".cgs-rr-lock").exists() {
        return Err("Дождитесь завершения операции Ray Reconstruction".into());
    }
    if !preserve_addons {
        ray_reconstruction::remove_managed(install_dir)?;
    }
    let mut preserved = Vec::new();
    for rel_str in &manifest.installed_files {
        let rel = Path::new(rel_str);
        if !is_safe_relative_path(rel) {
            continue;
        }
        if preserve_addons && is_fg_addon_rel_path(rel_str) {
            if install_dir.join(rel).is_file() {
                preserved.push(rel_str.clone());
            }
            continue;
        }
        let target = install_dir.join(rel);
        if target.is_file() {
            fs::remove_file(&target)
                .map_err(|e| format!("Не удалось удалить {}: {e}", rel_str))?;
            logs.push(format!("Удалён файл {rel_str}"));
        }
    }

    let backup_root = install_dir.join(BACKUP_DIR);
    for rel_str in &manifest.backed_up_files {
        let rel = Path::new(rel_str);
        if !is_safe_relative_path(rel) {
            continue;
        }
        let backup = backup_root.join(rel);
        let target = install_dir.join(rel);
        if backup.is_file() {
            if let Some(parent) = target.parent() {
                let _ = fs::create_dir_all(parent);
            }
            fs::copy(&backup, &target)
                .map_err(|e| format!("Не удалось восстановить бэкап {}: {e}", rel_str))?;
            let _ = fs::remove_file(&backup);
            logs.push(format!("Восстановлен оригинал {rel_str}"));
        }
    }

    if manifest.channel == scene::CHANNEL {
        let _ = fs::remove_dir(install_dir.join("optiscaler/custom"));
    }
    // Clean up empty directories we created and backup/manifest files
    for rel_str in &manifest.installed_files {
        if preserve_addons && is_fg_addon_rel_path(rel_str) {
            continue;
        }
        let mut cur = Path::new(rel_str).parent();
        while let Some(parent) = cur {
            if parent.as_os_str().is_empty() {
                break;
            }
            let _ = fs::remove_dir(install_dir.join(parent));
            cur = parent.parent();
        }
    }
    if manifest.channel != scene::CHANNEL && backup_root.is_dir() {
        let _ = fs::remove_dir_all(&backup_root);
    }
    let manifest_path = install_dir.join(MANIFEST_FILE);
    if manifest_path.is_file() {
        let _ = fs::remove_file(&manifest_path);
    }
    if !preserve_addons && manifest.channel != scene::CHANNEL {
        let log_file = install_dir.join("OptiScaler.log");
        if log_file.is_file() {
            let _ = fs::remove_file(&log_file);
        }
        // Remove the entire optiscaler/ folder (including runtime logs/files created inside
        // optiscaler/custom, optiscaler/plugins, etc.) unless an original game file was backed up there.
        let had_optiscaler_backup = manifest.backed_up_files.iter().any(|f| {
            f.replace('\\', "/")
                .to_ascii_lowercase()
                .starts_with("optiscaler/")
        });
        let optiscaler_dir = install_dir.join("optiscaler");
        if !had_optiscaler_backup && optiscaler_dir.is_dir() {
            let _ = fs::remove_dir_all(&optiscaler_dir);
            logs.push("Удалена папка optiscaler\\".into());
        }
    }

    Ok(preserved)
}

fn install_optiscaler_impl(
    base_dir: &Path,
    request: &OptiInstallRequest,
    app: Option<&AppHandle>,
) -> Result<OptiActionResult, String> {
    INSTALL_CANCELLED.store(false,Ordering::SeqCst);
    let exe=Path::new(request.exe_path.trim());
    if exe.is_file() {
        let dir=exe.parent().ok_or("Нет папки установки")?;
        if let Some(old)=read_manifest(dir) {
            if old.proxy_dll.eq_ignore_ascii_case(validate_proxy_name(&request.proxy_dll)?) && request.local_archive_path.is_none() {
                if unity::directory(dir) && !unity::game(exe) && fs::read_dir(dir).map_err(cache::err)?.flatten().any(|e| unity::game(&e.path())) {
                    return Err("Для Unity выберите основной EXE игры".into());
                }
                return profiles::upgrade(base_dir,dir,&old,request,app);
            }
        }
    }
    install_package(base_dir, request, app, None)
}

// Scene Feed uses the normal Nightly layout in a temporary game directory.
fn install_package(
    base_dir: &Path,
    request: &OptiInstallRequest,
    app: Option<&AppHandle>,
    stage: Option<(&Path,Profile)>,
) -> Result<OptiActionResult, String> {
    let scene_layout = stage.is_some_and(|(_,p)| p==Profile::SceneFeed);
    let proxy_dll = validate_proxy_name(&request.proxy_dll)?;
    let exe_path = PathBuf::from(request.exe_path.trim());
    let install_dir = if let Some((stage,_)) = stage {
        stage.to_path_buf()
    } else {
        if !exe_path.is_file() {
            return Err("Выбранный исполняемый файл игры не найден".into());
        }
        exe_path.parent().ok_or("Не удалось определить папку установки")?.to_path_buf()
    };

    let mut logs = Vec::new();

    scene::protect(&install_dir)?;
    // Resolve archive (local file or cached/downloaded GitHub release)
    let archive_path = if let Some(local) = &request.local_archive_path {
        let path = PathBuf::from(local.trim());
        if !path.is_file() {
            return Err("Указанный локальный архив не найден".into());
        }
        logs.push(format!("Используется локальный архив: {}", display_path(&path)));
        path
    } else {
        let asset_name = request
            .asset_name
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .ok_or("Не указано имя архива релиза")?;
        let url = request
            .download_url
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .ok_or("Не указана ссылка загрузки релиза")?;
        let cached = archive_cache_path(base_dir, &request.channel, asset_name);
        if cached.is_file() {
            logs.push(format!("Найден кэшированный архив: {asset_name}"));
            emit_progress(app, "extract", format!("Используем кэш: {asset_name}"), 100, 100, 0.0);
        } else {
            logs.push(format!("Загрузка {asset_name}…"));
            download_archive(url, &cached, app, asset_name)?;
            logs.push(format!("Архив сохранён в кэш: {asset_name}"));
        }
        cached
    };

    check_cancelled()?;
    emit_progress(app, "extract", "Распаковка архива OptiScaler…", 0, 0, 0.0);

    // Extract to temporary staging directory
    let staging = cache::unpack(Some(base_dir), &archive_path, if request.channel=="nightly" {"nightly"} else {"other"})?;
    check_cancelled()?;

    let (pkg_root, core_dll) = find_optiscaler_root(staging.path())?;
    let profile=stage.map(|(_,p)|p).unwrap_or_else(||Profile::select(unity::directory(&install_dir),false));
    let unity_game=profile==Profile::Unity;
    if stage.is_none() && unity_game && !unity::game(&exe_path) && fs::read_dir(&install_dir).into_iter().flatten().flatten().any(|e| {
        let path=e.path();
        path.extension().is_some_and(|x|x.eq_ignore_ascii_case("exe")) && unity::game(&path)
    }) {
        return Err("Для Unity выберите EXE, рядом с которым находится одноимённая папка _Data.".into());
    }
    // Resolve and validate every required download before touching the current installation.
    let bundle = unity::Bundle::prepare(unity_game, app)?;
    let bridge_ini = install_dir.join("optiscaler/plugins/UnityUpscalerBridge.ini");
    let previous_bridge = if unity_game && bridge_ini.is_file() {
        Some(fs::read(&bridge_ini).map_err(|e| e.to_string())?)
    } else { None };
    let local_streamline = ensure_local_streamline_dir(base_dir, app)?;
    let local_libxess_fg = ensure_local_libxess_fg_file(base_dir, app)?;
    check_cancelled()?;
    logs.push(format!(
        "Найден основной модуль: {}",
        core_dll
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
    ));

    emit_progress(app, "install", format!("Копирование файлов ({proxy_dll})…"), 0, 0, 0.0);

    // Preserve existing OptiScaler.ini if upgrading an existing installation
    let existing_ini_before_uninstall = fs::read_to_string(install_dir.join(INI_FILE)).ok();

    // Cleanly remove previous managed installation first (preserving installed FG add-ons)
    let mut preserved_addons = Vec::new();
    if read_manifest(&install_dir).is_some() {
        logs.push("Удаление предыдущей установленной версии OptiScaler…".into());
        preserved_addons = uninstall_in_dir(&install_dir, true, &mut logs)?;
    }

    let backup_root = install_dir.join(BACKUP_DIR);
    let mut installed_files = Vec::new();
    let mut backed_up_files = Vec::new();

    fn backup_if_exists(
        install_dir: &Path,
        backup_root: &Path,
        rel: &Path,
        backed_up_files: &mut Vec<String>,
        logs: &mut Vec<String>,
    ) -> Result<(), String> {
        let target = install_dir.join(rel);
        if target.is_file() {
            let backup = backup_root.join(rel);
            if let Some(parent) = backup.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Не удалось создать папку бэкапа: {e}"))?;
            }
            fs::copy(&target, &backup)
                .map_err(|e| format!("Не удалось создать бэкап {}: {e}", rel.display()))?;
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            backed_up_files.push(rel_str.clone());
            logs.push(format!("Создан бэкап существующего файла: {rel_str}"));
        }
        Ok(())
    }

    // 1. Install renamed core DLL as proxy_dll
    let proxy_rel = PathBuf::from(proxy_dll);
    backup_if_exists(
        &install_dir,
        &backup_root,
        &proxy_rel,
        &mut backed_up_files,
        &mut logs,
    )?;
    fs::copy(&core_dll, install_dir.join(&proxy_rel))
        .map_err(|e| format!("Не удалось установить {proxy_dll}: {e}"))?;
    installed_files.push(proxy_dll.to_string());
    logs.push(format!("Установлен proxy DLL: {proxy_dll}"));

    // 2. Copy companion files from package root (skipping core dll, setup scripts, and OptiScaler.ini which we patch)
    let mut bundled_ini: Option<String> = None;
    for entry in WalkDir::new(&pkg_root).max_depth(4).into_iter().flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let src = entry.path();
        if src == core_dll {
            continue;
        }
        let Ok(rel) = src.strip_prefix(&pkg_root) else {
            continue;
        };
        if !is_safe_relative_path(rel) || should_skip_package_file(rel) {
            continue;
        }
        if rel.components().count() == 1
            && rel
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case(INI_FILE))
        {
            bundled_ini = fs::read_to_string(src).ok();
            continue;
        }
        let lower = rel.to_string_lossy().replace('\\', "/").to_ascii_lowercase();
        if profile.skip(&lower)
            || lower.ends_with("unityupscalerbridge.asi") || lower.ends_with("unityupscalerbridge.ini") { continue; }
        // Skip duplicate nvngx.dll if OptiScaler.dll was the core DLL
        if rel.components().count() == 1
            && rel
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("OptiScaler.dll"))
        {
            continue;
        }
        let rel_norm = rel.to_string_lossy().replace('\\', "/");
        if rel_norm.eq_ignore_ascii_case(proxy_dll) {
            continue;
        }
        backup_if_exists(
            &install_dir,
            &backup_root,
            rel,
            &mut backed_up_files,
            &mut logs,
        )?;
        let target = install_dir.join(rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Не удалось создать папку {}: {e}", parent.display()))?;
        }
        fs::copy(src, &target)
            .map_err(|e| format!("Не удалось скопировать {}: {e}", rel_norm))?;
        installed_files.push(rel_norm);
    }

    // 3. Install bundled mandatory OptiPatcher.asi into optiscaler/plugins/
    if scene_layout {
        fs::create_dir_all(install_dir.join("optiscaler/plugins")).map_err(|e| e.to_string())?;
        if bundled_ini.as_ref().is_none_or(|ini| ini.trim().is_empty()) {
            return Err("В архиве Nightly отсутствует корректный OptiScaler.ini".into());
        }
    } else if !unity_game {
        let local_optipatcher = ensure_local_optipatcher_file(base_dir)?;
        let patcher_rel = Path::new("optiscaler").join("plugins").join(OPTIPATCHER_ASI_NAME);
        let patcher_rel_norm = patcher_rel.to_string_lossy().replace('\\', "/");
        backup_if_exists(
            &install_dir,
            &backup_root,
            &patcher_rel,
            &mut backed_up_files,
            &mut logs,
        )?;
        let patcher_target = install_dir.join(&patcher_rel);
        if let Some(parent) = patcher_target.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Не удалось создать папку {}: {e}", parent.display()))?;
        }
        fs::copy(&local_optipatcher, &patcher_target)
            .map_err(|e| format!("Не удалось скопировать {OPTIPATCHER_ASI_NAME}: {e}"))?;
        if !installed_files
            .iter()
            .any(|f| f.eq_ignore_ascii_case(&patcher_rel_norm))
        {
            installed_files.push(patcher_rel_norm);
        }
        logs.push(format!(
            "Установлен встроенный плагин optiscaler\\plugins\\{OPTIPATCHER_ASI_NAME}"
        ));
    }

    // 4. Enable ASI loading for the plugins selected for this engine.
    let ini_rel = PathBuf::from(INI_FILE);
    backup_if_exists(
        &install_dir,
        &backup_root,
        &ini_rel,
        &mut backed_up_files,
        &mut logs,
    )?;
    let base_ini = if unity_game {
        existing_ini_before_uninstall.or(bundled_ini)
    } else {
        bundled_ini.or(existing_ini_before_uninstall)
    }.unwrap_or_else(|| DEFAULT_OPTISCALER_INI.to_string());
    let mut effective_config = request.config.clone();
    profile.configure(&mut effective_config);
    let patched_ini = patch_optiscaler_ini(&base_ini, &effective_config);
    fs::write(install_dir.join(&ini_rel), patched_ini.as_bytes())
        .map_err(|e| format!("Не удалось записать {INI_FILE}: {e}"))?;
    installed_files.push(INI_FILE.to_string());
    logs.push(format!("Настроен и записан {INI_FILE}"));

    // 5. After OptiScaler is installed, fetch (once) & install optiscaler/streamline/
    if local_streamline.is_dir() {
        emit_progress(app, "install", "Копирование папки optiscaler\\streamline…", 0, 0, 0.0);
        let mut copied_streamline = 0usize;
        for entry in WalkDir::new(&local_streamline).max_depth(3).into_iter().flatten() {
            check_cancelled()?;
            if !entry.file_type().is_file() {
                continue;
            }
            let src = entry.path();
            let Ok(sub_rel) = src.strip_prefix(&local_streamline) else {
                continue;
            };
            let rel = Path::new("optiscaler").join("streamline").join(sub_rel);
            if !is_safe_relative_path(&rel) || is_legacy_babaneural(&rel) {
                continue;
            }
            let rel_norm = rel.to_string_lossy().replace('\\', "/");
            if installed_files.iter().any(|f| f.eq_ignore_ascii_case(&rel_norm)) {
                continue;
            }
            backup_if_exists(
                &install_dir,
                &backup_root,
                &rel,
                &mut backed_up_files,
                &mut logs,
            )?;
            let target = install_dir.join(&rel);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Не удалось создать папку {}: {e}", parent.display()))?;
            }
            fs::copy(src, &target)
                .map_err(|e| format!("Не удалось скопировать {}: {e}", rel_norm))?;
            installed_files.push(rel_norm);
            copied_streamline += 1;
        }
        if copied_streamline > 0 {
            logs.push(format!(
                "Установлена папка optiscaler\\streamline ({copied_streamline} файлов)"
            ));
        }
    }

    // 6. Fetch (once) & install optiscaler/libxess_fg.dll, replacing any older copy in optiscaler/
    if local_libxess_fg.is_file() {
        emit_progress(app, "install", "Установка libxess_fg.dll в optiscaler\\…", 0, 0, 0.0);
        let rel = Path::new("optiscaler").join("libxess_fg.dll");
        let rel_norm = "optiscaler/libxess_fg.dll".to_string();
        let already_ours = installed_files
            .iter()
            .any(|f| f.eq_ignore_ascii_case(&rel_norm));
        if !already_ours {
            backup_if_exists(
                &install_dir,
                &backup_root,
                &rel,
                &mut backed_up_files,
                &mut logs,
            )?;
        }
        let target = install_dir.join(&rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Не удалось создать папку {}: {e}", parent.display()))?;
        }
        fs::copy(&local_libxess_fg, &target)
            .map_err(|e| format!("Не удалось скопировать optiscaler\\libxess_fg.dll: {e}"))?;
        if !already_ours {
            installed_files.push(rel_norm);
        }
        logs.push("Установлен/обновлён файл optiscaler\\libxess_fg.dll".into());
    }

    for (rel, src) in &bundle.files {
        let target = install_dir.join(rel);
        fs::create_dir_all(target.parent().unwrap()).map_err(|e| e.to_string())?;
        if !preserved_addons.iter().any(|v| v.eq_ignore_ascii_case(rel)) {
            backup_if_exists(&install_dir, &backup_root, Path::new(rel), &mut backed_up_files, &mut logs)?;
        }
        if let Some(bytes) = previous_bridge.as_ref().filter(|_| rel=="optiscaler/plugins/UnityUpscalerBridge.ini") {
            fs::write(&target, bytes).map_err(|e| format!("{rel}: {e}"))?;
        } else {
            fs::copy(src,&target).map_err(|e| format!("{rel}: {e}"))?;
        }
        installed_files.push(rel.clone());
    }
    logs.extend(bundle.versions);
    for rel_item in preserved_addons {
        if !installed_files
            .iter()
            .any(|f| f.eq_ignore_ascii_case(&rel_item))
        {
            installed_files.push(rel_item);
        }
    }

    // Older, unmanaged copies survive updates. Keep them in the normal
    // backup so uninstall can restore the user's original files.
    let plugins = install_dir.join("optiscaler/plugins");
    for entry in fs::read_dir(&plugins).map_err(|e| format!("{}: {e}", plugins.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        if !is_legacy_babaneural(&entry.path())
            || !entry.file_type().map_err(|e| e.to_string())?.is_file()
        {
            continue;
        }
        let rel = Path::new("optiscaler/plugins").join(entry.file_name());
        backup_if_exists(&install_dir, &backup_root, &rel, &mut backed_up_files, &mut logs)?;
        fs::remove_file(entry.path())
            .map_err(|e| format!("Не удалось отключить {}: {e}", rel.display()))?;
    }

    // Write manifest
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let manifest = OptiManifest {
        version: request.version.clone(),
        channel: request.channel.clone(),
        proxy_dll: proxy_dll.to_string(),
        installed_files,
        backed_up_files,
        bridge_version: bundle.bridge_version,
        installed_at: now,
    };
    write_manifest(&install_dir, &manifest)?;

    Ok(OptiActionResult {
        success: true,
        message: format!(
            "OptiScaler {} установлен как {}",
            request.version, proxy_dll
        ),
        logs,
    })
}

fn save_config_impl(request: &OptiSaveConfigRequest) -> Result<OptiActionResult, String> {
    let exe_path = PathBuf::from(request.exe_path.trim());
    let install_dir = if exe_path.is_file() {
        exe_path
            .parent()
            .ok_or("Не удалось определить папку установки")?
            .to_path_buf()
    } else if exe_path.is_dir() {
        exe_path
    } else {
        return Err("Указанный путь игры не найден".into());
    };

    let ini_path = install_dir.join(INI_FILE);
    let next_content = if let Some(raw) = &request.raw_ini {
        raw.clone()
    } else if let Some(config) = &request.config {
        let base = fs::read_to_string(&ini_path)
            .unwrap_or_else(|_| DEFAULT_OPTISCALER_INI.to_string());
        patch_optiscaler_ini(&base, config)
    } else {
        return Err("Не переданы настройки для сохранения".into());
    };

    fs::write(&ini_path, next_content.as_bytes())
        .map_err(|e| format!("Не удалось сохранить {INI_FILE}: {e}"))?;

    Ok(OptiActionResult {
        success: true,
        message: format!("Настройки {INI_FILE} сохранены"),
        logs: vec![format!("Обновлён файл {}", display_path(&ini_path))],
    })
}

fn uninstall_optiscaler_impl(exe_path: &str) -> Result<OptiActionResult, String> {
    let path = PathBuf::from(exe_path.trim());
    let install_dir = if path.is_file() {
        path.parent()
            .ok_or("Не удалось определить папку установки")?
            .to_path_buf()
    } else if path.is_dir() {
        path
    } else {
        return Err("Указанный путь игры не найден".into());
    };

    let mut logs = Vec::new();
    if read_manifest(&install_dir).is_some() {
        uninstall_in_dir(&install_dir, false, &mut logs)?;
        return Ok(OptiActionResult {
            success: true,
            message: "OptiScaler удалён, оригинальные файлы восстановлены".into(),
            logs,
        });
    }

    // Fallback for unmanaged manual OptiScaler installation
    let ini_path = install_dir.join(INI_FILE);
    let log_path = install_dir.join("OptiScaler.log");
    let raw_dll = install_dir.join("OptiScaler.dll");
    let mut removed_any = false;
    for candidate in [ini_path, log_path, raw_dll] {
        if candidate.is_file() {
            fs::remove_file(&candidate)
                .map_err(|e| format!("Не удалось удалить {}: {e}", candidate.display()))?;
            logs.push(format!(
                "Удалён файл {}",
                candidate.file_name().unwrap_or_default().to_string_lossy()
            ));
            removed_any = true;
        }
    }
    if removed_any {
        Ok(OptiActionResult {
            success: true,
            message: "Файлы ручной установки OptiScaler удалены (если переименованный proxy DLL остался, проверьте папку игры)".into(),
            logs,
        })
    } else {
        Err("Установленный OptiScaler в этой папке не найден".into())
    }
}

#[tauri::command]
pub(crate) async fn optiscaler_releases(
    app: AppHandle,
    channel: String,
    refresh: bool,
) -> Result<OptiReleasesResponse, String> {
    let base_dir = app
        .path()
        .app_local_data_dir()
        .map_err(|e| format!("Не удалось определить папку данных приложения: {e}"))?;
    tauri::async_runtime::spawn_blocking(move || load_releases_impl(&base_dir, &channel, refresh))
        .await
        .map_err(|e| format!("Ошибка фоновой задачи: {e}"))
}

#[tauri::command]
pub(crate) async fn optiscaler_scene_latest() -> Result<String,String> {
    tauri::async_runtime::spawn_blocking(scene::latest_tag).await.map_err(|e|e.to_string())?
}

#[tauri::command]
pub(crate) async fn optiscaler_bridge_latest()->Result<String,String>{
    tauri::async_runtime::spawn_blocking(||unity::release_asset("cdozdil/UnityUpscalerBridge","latest","UnityUpscalerBridge-",".zip").map(|v|v.0)).await.map_err(cache::err)?
}

#[tauri::command]
pub(crate) async fn optiscaler_scene_update(app:AppHandle, exe:String) -> Result<OptiQuickResult,String> {
    tauri::async_runtime::spawn_blocking(move || {
        INSTALL_CANCELLED.store(false,Ordering::SeqCst);
        let game=inspect_game_impl(&exe)?;
        if game.selected_exe.as_deref()!=Some(&exe) || game.installed_channel.as_deref()!=Some(scene::CHANNEL) {
            return Err("Выбранный EXE или комплект изменился. Обновите список игр.".into());
        }
        scene::update(&app.path().app_local_data_dir().map_err(|e| e.to_string())?,&game,Some(&app))
    }).await.map_err(|e|e.to_string())?
}

#[tauri::command]
pub(crate) async fn optiscaler_scene_feed(app: AppHandle, exe: String, proxy: String) -> Result<OptiQuickResult,String> {
    tauri::async_runtime::spawn_blocking(move || {
        INSTALL_CANCELLED.store(false, Ordering::SeqCst);
        let game=inspect_game_impl(&exe)?;
        if game.selected_exe.as_deref()!=Some(&exe) {return Err("Проверьте выбранный EXE.".into())}
        scene::install(&app.path().app_local_data_dir().map_err(|e| e.to_string())?,&game,&proxy,Some(&app))
    }).await.map_err(|e|e.to_string())?
}

#[tauri::command]
pub(crate) async fn optiscaler_inspect(path: String) -> Result<OptiInspectResult, String> {
    tauri::async_runtime::spawn_blocking(move || scene::inspect(&path))
        .await
        .map_err(|e| format!("Ошибка фоновой задачи: {e}"))?
}

fn push_launcher_game(
    out: &mut Vec<OptiLauncherGame>,
    seen: &mut HashSet<String>,
    launcher: &str,
    launcher_name: &str,
    name: String,
    dir: PathBuf,
    app_id: Option<String>,
) {
    if !dir.is_dir() {
        return;
    }
    let clean_dir = display_path(&dir).trim_end_matches(['\\', '/']).to_string();
    if clean_dir.is_empty() {
        return;
    }
    let key = clean_dir.to_ascii_lowercase();
    if !seen.insert(key) {
        return;
    }
    let clean_name = name.trim().to_string();
    let final_name = if clean_name.is_empty() {
        dir.file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| clean_dir.clone())
    } else {
        clean_name
    };
    out.push(OptiLauncherGame {
        launcher: launcher.to_string(),
        launcher_name: launcher_name.to_string(),
        name: final_name,
        game_dir: clean_dir,
        app_id,
    });
}

fn available_drive_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for letter in b'C'..=b'Z' {
        let p = PathBuf::from(format!("{}:\\", letter as char));
        if p.is_dir() {
            roots.push(p);
        }
    }
    roots
}

fn scan_epic_games(out: &mut Vec<OptiLauncherGame>, seen: &mut HashSet<String>) {
    let program_data = std::env::var("PROGRAMDATA").unwrap_or_else(|_| "C:\\ProgramData".into());
    let manifests_dir = PathBuf::from(program_data)
        .join("Epic")
        .join("EpicGamesLauncher")
        .join("Data")
        .join("Manifests");
    let Ok(entries) = fs::read_dir(&manifests_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("item"))
        {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        if val
            .get("bIsIncompleteInstall")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            continue;
        }
        let app_name = val.get("AppName").and_then(|v| v.as_str()).unwrap_or("");
        let main_app = val
            .get("MainGameAppName")
            .and_then(|v| v.as_str())
            .unwrap_or(app_name);
        if !app_name.is_empty() && !main_app.is_empty() && !app_name.eq_ignore_ascii_case(main_app) {
            continue;
        }
        let Some(install_loc) = val.get("InstallLocation").and_then(|v| v.as_str()) else {
            continue;
        };
        let display_name = val
            .get("DisplayName")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        push_launcher_game(
            out,
            seen,
            "epic",
            "Epic Games",
            display_name,
            PathBuf::from(install_loc),
            if app_name.is_empty() {
                None
            } else {
                Some(app_name.to_string())
            },
        );
    }
}

fn parse_xbox_display_name(dir: &Path) -> Option<String> {
    let cfg_path = dir.join("MicrosoftGame.config");
    let text = fs::read_to_string(cfg_path).ok()?;
    for attr in ["DefaultDisplayName=\"", "DisplayName=\""] {
        if let Some(pos) = text.find(attr) {
            let rest = &text[pos + attr.len()..];
            if let Some(end) = rest.find('"') {
                let name = rest[..end].trim();
                if !name.is_empty() && !name.starts_with("ms-resource:") {
                    return Some(name.to_string());
                }
            }
        }
    }
    None
}

fn scan_xbox_games(drives: &[PathBuf], out: &mut Vec<OptiLauncherGame>, seen: &mut HashSet<String>) {
    for drive in drives {
        let xbox_root = drive.join("XboxGames");
        let Ok(entries) = fs::read_dir(&xbox_root) else {
            continue;
        };
        for entry in entries.flatten() {
            let folder = entry.path();
            if !folder.is_dir() {
                continue;
            }
            let content_dir = folder.join("Content");
            let target_dir = if content_dir.is_dir() {
                content_dir
            } else {
                folder.clone()
            };
            let folder_name = folder
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let name = parse_xbox_display_name(&target_dir).unwrap_or(folder_name);
            push_launcher_game(out, seen, "xbox", "Xbox / Game Pass", name, target_dir, None);
        }
    }
}

fn scan_dir_children_as_launcher(
    parent: &Path,
    launcher: &str,
    launcher_name: &str,
    out: &mut Vec<OptiLauncherGame>,
    seen: &mut HashSet<String>,
) {
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || is_skipped_dir(&name) {
            continue;
        }
        push_launcher_game(out, seen, launcher, launcher_name, name, path, None);
    }
}

#[cfg(windows)]
fn scan_registry_launchers(out: &mut Vec<OptiLauncherGame>, seen: &mut HashSet<String>) {
    use winreg::enums::HKEY_LOCAL_MACHINE;
    use winreg::RegKey;

    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);

    // GOG Galaxy
    for key_path in [
        "SOFTWARE\\WOW6432Node\\GOG.com\\Games",
        "SOFTWARE\\GOG.com\\Games",
    ] {
        if let Ok(games_key) = hklm.open_subkey(key_path) {
            for sub in games_key.enum_keys().flatten() {
                if let Ok(item) = games_key.open_subkey(&sub) {
                    let path_str: String = item.get_value("path").unwrap_or_default();
                    if path_str.trim().is_empty() {
                        continue;
                    }
                    let name: String = item
                        .get_value("gameName")
                        .or_else(|_| item.get_value("GAMENAME"))
                        .unwrap_or_default();
                    let game_id: Option<String> = item.get_value("gameID").ok();
                    push_launcher_game(
                        out,
                        seen,
                        "gog",
                        "GOG Galaxy",
                        name,
                        PathBuf::from(path_str),
                        game_id,
                    );
                }
            }
        }
    }

    // Ubisoft Connect
    if let Ok(ubi_key) = hklm.open_subkey("SOFTWARE\\WOW6432Node\\Ubisoft\\Launcher\\Installs") {
        for sub in ubi_key.enum_keys().flatten() {
            if let Ok(item) = ubi_key.open_subkey(&sub) {
                let path_str: String = item.get_value("InstallDir").unwrap_or_default();
                if path_str.trim().is_empty() {
                    continue;
                }
                let dir = PathBuf::from(path_str.trim());
                let name = dir
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                push_launcher_game(out, seen, "ubisoft", "Ubisoft Connect", name, dir, Some(sub));
            }
        }
    }

    // EA App / Origin
    for key_path in [
        "SOFTWARE\\WOW6432Node\\Electronic Arts",
        "SOFTWARE\\Electronic Arts",
        "SOFTWARE\\EA Games",
    ] {
        if let Ok(ea_key) = hklm.open_subkey(key_path) {
            for sub in ea_key.enum_keys().flatten() {
                if let Ok(item) = ea_key.open_subkey(&sub) {
                    let path_str: String = item
                        .get_value("Install Dir")
                        .or_else(|_| item.get_value("InstallDir"))
                        .unwrap_or_default();
                    if path_str.trim().is_empty() {
                        continue;
                    }
                    let name: String = item.get_value("DisplayName").unwrap_or(sub);
                    push_launcher_game(
                        out,
                        seen,
                        "ea",
                        "EA App",
                        name,
                        PathBuf::from(path_str.trim()),
                        None,
                    );
                }
            }
        }
    }

    // Rockstar Games
    if let Ok(rs_key) = hklm.open_subkey("SOFTWARE\\WOW6432Node\\Rockstar Games") {
        for sub in rs_key.enum_keys().flatten() {
            let lower = sub.to_ascii_lowercase();
            if lower.contains("launcher") || lower.contains("social club") {
                continue;
            }
            if let Ok(item) = rs_key.open_subkey(&sub) {
                let path_str: String = item
                    .get_value("InstallFolder")
                    .or_else(|_| item.get_value("InstallFolderSteam"))
                    .unwrap_or_default();
                if path_str.trim().is_empty() {
                    continue;
                }
                push_launcher_game(
                    out,
                    seen,
                    "rockstar",
                    "Rockstar Games",
                    sub,
                    PathBuf::from(path_str.trim()),
                    None,
                );
            }
        }
    }
}

fn scan_launchers_impl(extra_library: Option<&str>) -> Vec<OptiLauncherGame> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let drives = available_drive_roots();

    scan_epic_games(&mut out, &mut seen);
    #[cfg(windows)]
    scan_registry_launchers(&mut out, &mut seen);
    scan_xbox_games(&drives, &mut out, &mut seen);

    // Fallback well-known launcher folders across all drives
    for drive in &drives {
        scan_dir_children_as_launcher(&drive.join("GOG Games"), "gog", "GOG Galaxy", &mut out, &mut seen);
        scan_dir_children_as_launcher(&drive.join("EA Games"), "ea", "EA App", &mut out, &mut seen);
        scan_dir_children_as_launcher(&drive.join("Origin Games"), "ea", "EA App", &mut out, &mut seen);
        scan_dir_children_as_launcher(
            &drive.join("Program Files").join("EA Games"),
            "ea",
            "EA App",
            &mut out,
            &mut seen,
        );
        scan_dir_children_as_launcher(
            &drive.join("Ubisoft"),
            "ubisoft",
            "Ubisoft Connect",
            &mut out,
            &mut seen,
        );
        scan_dir_children_as_launcher(
            &drive
                .join("Program Files (x86)")
                .join("Ubisoft")
                .join("Ubisoft Game Launcher")
                .join("games"),
            "ubisoft",
            "Ubisoft Connect",
            &mut out,
            &mut seen,
        );
    }

    if let Some(extra) = extra_library.map(str::trim).filter(|s| !s.is_empty()) {
        let extra_path = PathBuf::from(extra);
        // Steam roots (including steamapps/common) have already been filtered by app type.
        if extra_path.is_dir() && crate::steam_library::normalized_library(&extra_path).is_none() {
            scan_dir_children_as_launcher(&extra_path, "custom", "Папка пользователя", &mut out, &mut seen);
        }
    }

    out.sort_by(|a, b| {
        a.launcher_name
            .cmp(&b.launcher_name)
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });
    out
}

#[tauri::command]
pub(crate) async fn optiscaler_scan_launchers(
    extra_library: Option<String>,
) -> Result<Vec<OptiLauncherGame>, String> {
    tauri::async_runtime::spawn_blocking(move || scan_launchers_impl(extra_library.as_deref()))
        .await
        .map_err(|e| format!("Ошибка фоновой задачи: {e}"))
}

#[tauri::command]
pub(crate) async fn optiscaler_scan_badges(game_dirs: Vec<String>) -> Result<Vec<OptiGameBadge>, String> {
    tauri::async_runtime::spawn_blocking(move || scan_badges_impl(&game_dirs))
        .await
        .map_err(|e| format!("Ошибка фоновой задачи: {e}"))
}

#[tauri::command]
pub(crate) async fn optiscaler_install(
    app: AppHandle,
    request: OptiInstallRequest,
) -> Result<OptiActionResult, String> {
    let base_dir = app
        .path()
        .app_local_data_dir()
        .map_err(|e| format!("Не удалось определить папку данных приложения: {e}"))?;
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        install_optiscaler_impl(&base_dir, &request, Some(&app_handle))
    })
    .await
    .map_err(|e| format!("Ошибка фоновой задачи: {e}"))?
}

#[tauri::command]
pub(crate) fn optiscaler_cancel_install() -> Result<(), String> {
    INSTALL_CANCELLED.store(true, Ordering::SeqCst);
    Ok(())
}

#[tauri::command]
pub(crate) async fn optiscaler_save_config(
    request: OptiSaveConfigRequest,
) -> Result<OptiActionResult, String> {
    tauri::async_runtime::spawn_blocking(move || save_config_impl(&request))
        .await
        .map_err(|e| format!("Ошибка фоновой задачи: {e}"))?
}

#[tauri::command]
pub(crate) async fn optiscaler_uninstall(exe_path: String) -> Result<OptiActionResult, String> {
    tauri::async_runtime::spawn_blocking(move || uninstall_optiscaler_impl(&exe_path))
        .await
        .map_err(|e| format!("Ошибка фоновой задачи: {e}"))?
}

fn set_load_asi_plugins_in_ini(ini_path: &Path, enabled: bool) -> Result<(), String> {
    let base = fs::read_to_string(ini_path).unwrap_or_else(|_| DEFAULT_OPTISCALER_INI.to_string());
    let target_val = if enabled { "true" } else { "auto" };
    let mut output: Vec<String> = Vec::new();
    let mut replaced = false;
    let mut in_plugins_section = false;

    for line in base.lines() {
        let trimmed = line.trim_start_matches('\u{feff}').trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if in_plugins_section && !replaced {
                output.push(format!("LoadAsiPlugins={target_val}"));
                replaced = true;
            }
            let section_name = trimmed[1..trimmed.len() - 1].trim();
            in_plugins_section = section_name.eq_ignore_ascii_case("Plugins");
            output.push(line.to_string());
            continue;
        }
        if in_plugins_section && !trimmed.is_empty() && !trimmed.starts_with(';') && !trimmed.starts_with('#') {
            if let Some((k, _)) = trimmed.split_once('=') {
                if k.trim().eq_ignore_ascii_case("LoadAsiPlugins") {
                    output.push(format!("LoadAsiPlugins={target_val}"));
                    replaced = true;
                    continue;
                }
            }
        }
        output.push(line.to_string());
    }

    if in_plugins_section && !replaced {
        output.push(format!("LoadAsiPlugins={target_val}"));
        replaced = true;
    }

    if !replaced {
        if !output.last().is_some_and(|l| l.is_empty()) {
            output.push(String::new());
        }
        output.push("[Plugins]".to_string());
        output.push(format!("LoadAsiPlugins={target_val}"));
    }

    let mut joined = output.join("\r\n");
    if !joined.ends_with("\r\n") {
        joined.push_str("\r\n");
    }
    fs::write(ini_path, joined.as_bytes())
        .map_err(|e| format!("Не удалось обновить {INI_FILE}: {e}"))
}

fn mfg_releases_cache_path(base_dir: &Path) -> PathBuf {
    base_dir.join("optiscaler").join("releases-mfg-unlocker.json")
}

fn fetch_mfg_github_releases(base_dir: &Path) -> Result<Vec<OptiRelease>, String> {
    let url = "https://api.github.com/repos/dashdogy/MFG-Unlocker/releases?per_page=20";
    let client = http_client(15)?;
    let response = client
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("Не удалось получить релизы MFG-Unlocker с GitHub: {e}"))?;

    let mut bytes = Vec::new();
    response
        .take(MAX_RELEASE_JSON_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Ошибка чтения ответа GitHub: {e}"))?;
    if bytes.len() > MAX_RELEASE_JSON_BYTES {
        return Err("Ответ GitHub превышает допустимый размер".into());
    }

    let raw: Vec<GitHubRelease> =
        serde_json::from_slice(&bytes).map_err(|e| format!("Некорректный JSON MFG-Unlocker: {e}"))?;
    let plugins_cache = base_dir.join("optiscaler").join("plugins");

    let mut releases = Vec::new();
    for item in raw {
        if item.draft {
            continue;
        }
        let Some(asset) = item.assets.iter().find(|a| {
            let lower = a.name.to_ascii_lowercase();
            (lower.ends_with(".zip") || lower.ends_with(".7z"))
                && !lower.contains("source")
                && is_allowed_download_url(&a.browser_download_url)
        }) else {
            continue;
        };
        let cached = plugins_cache.join(sanitize_filename(&asset.name)).is_file();
        releases.push(OptiRelease {
            tag: item.tag_name.clone(),
            name: item
                .name
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| item.tag_name.clone()),
            channel: "mfg".to_string(),
            published_at: item.published_at.unwrap_or_default(),
            prerelease: item.prerelease,
            asset_name: asset.name.clone(),
            download_url: asset.browser_download_url.clone(),
            size: asset.size,
            cached,
        });
    }
    Ok(releases)
}

fn load_cached_mfg_releases(base_dir: &Path) -> Option<(Vec<OptiRelease>, bool)> {
    let path = mfg_releases_cache_path(base_dir);
    let meta = fs::metadata(&path).ok()?;
    let fresh = meta
        .modified()
        .ok()
        .and_then(|m| m.elapsed().ok())
        .is_some_and(|age| age < Duration::from_secs(15 * 60));
    let content = fs::read_to_string(&path).ok()?;
    let mut releases: Vec<OptiRelease> = serde_json::from_str(&content).ok()?;
    let plugins_cache = base_dir.join("optiscaler").join("plugins");
    for item in &mut releases {
        item.cached = plugins_cache.join(sanitize_filename(&item.asset_name)).is_file();
    }
    Some((releases, fresh))
}

fn save_cached_mfg_releases(base_dir: &Path, releases: &[OptiRelease]) {
    let path = mfg_releases_cache_path(base_dir);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
        if let Ok(mut temp) = tempfile::NamedTempFile::new_in(parent) {
            if let Ok(json) = serde_json::to_vec_pretty(releases) {
                if temp.write_all(&json).is_ok() {
                    let _ = temp.persist(&path);
                }
            }
        }
    }
}

fn load_mfg_releases_impl(base_dir: &Path, refresh: bool) -> OptiReleasesResponse {
    if !refresh {
        if let Some((cached, fresh)) = load_cached_mfg_releases(base_dir) {
            if fresh && !cached.is_empty() {
                return OptiReleasesResponse {
                    channel: "mfg".to_string(),
                    releases: cached,
                    source: "cache",
                    stale: false,
                    error: None,
                };
            }
        }
    }
    match fetch_mfg_github_releases(base_dir) {
        Ok(releases) => {
            if !releases.is_empty() {
                save_cached_mfg_releases(base_dir, &releases);
            }
            OptiReleasesResponse {
                channel: "mfg".to_string(),
                releases,
                source: "github",
                stale: false,
                error: None,
            }
        }
        Err(err) => {
            if let Some((cached, _)) = load_cached_mfg_releases(base_dir) {
                if !cached.is_empty() {
                    return OptiReleasesResponse {
                        channel: "mfg".to_string(),
                        releases: cached,
                        source: "cache",
                        stale: true,
                        error: Some(err),
                    };
                }
            }
            OptiReleasesResponse {
                channel: "mfg".to_string(),
                releases: Vec::new(),
                source: "error",
                stale: true,
                error: Some(err),
            }
        }
    }
}

fn fetch_latest_mfg_unlocker_asset() -> Result<(String, String, String), String> {
    let url = "https://api.github.com/repos/dashdogy/MFG-Unlocker/releases?per_page=5";
    let client = http_client(15)?;
    let response = client
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("Не удалось получить релиз MFG-Unlocker с GitHub: {e}"))?;
    let mut bytes = Vec::new();
    response
        .take(MAX_RELEASE_JSON_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Ошибка чтения ответа GitHub: {e}"))?;
    let releases: Vec<GitHubRelease> =
        serde_json::from_slice(&bytes).map_err(|e| format!("Некорректный JSON MFG-Unlocker: {e}"))?;
    for rel in releases {
        if rel.draft {
            continue;
        }
        if let Some(asset) = rel.assets.iter().find(|a| {
            let lower = a.name.to_ascii_lowercase();
            (lower.ends_with(".zip") || lower.ends_with(".7z"))
                && !lower.contains("source")
                && is_allowed_download_url(&a.browser_download_url)
        }) {
            return Ok((
                rel.tag_name,
                asset.name.clone(),
                asset.browser_download_url.clone(),
            ));
        }
    }
    Err("Не найден архив релиза MFG-Unlocker на GitHub".into())
}

fn install_mfg_unlocker_from_archive(
    install_dir: &Path,
    archive_path: &Path,
    version_label: &str,
) -> Result<OptiActionResult, String> {
    if let Some(old)=read_manifest(install_dir){
        return profiles::addon(install_dir,&old,archive_path,version_label,true);
    }
    let staging = cache::unpack(cache::base(), archive_path, "mfg")?;

    let dll_path = unity::exact(staging.path(), &["MFGUnlocker.dll","MFGUnlocker.asi"])?;
    let asi_name = "MFGUnlocker.asi";
    let plugins_dir = install_dir.join("optiscaler").join("plugins");
    fs::create_dir_all(&plugins_dir)
        .map_err(|e| format!("Не удалось создать папку optiscaler\\plugins: {e}"))?;
    let dest_asi = plugins_dir.join(asi_name);
    fs::copy(&dll_path, &dest_asi)
        .map_err(|e| format!("Не удалось скопировать {asi_name}: {e}"))?;
    let ver_file = plugins_dir.join(".mfg-unlocker-version");
    fs::write(&ver_file, version_label.trim().as_bytes()).map_err(cache::err)?;

    let ini_path = install_dir.join(INI_FILE);
    set_load_asi_plugins_in_ini(&ini_path, true)?;

    Ok(OptiActionResult {
        success: true,
        message: format!("MFG Unlocker {version_label} установлен как {asi_name} (LoadAsiPlugins=true)"),
        logs: vec![
            format!("Установлен плагин: optiscaler\\plugins\\{asi_name}"),
            "Включён LoadAsiPlugins=true в OptiScaler.ini".into(),
        ],
    })
}

fn install_mfg_unlocker_impl(
    base_dir: &Path,
    exe_path: &str,
    version: Option<String>,
    asset_name_opt: Option<String>,
    download_url_opt: Option<String>,
    app: Option<&AppHandle>,
) -> Result<OptiActionResult, String> {
    unity::reject_single(Path::new(exe_path.trim()))?;
    INSTALL_CANCELLED.store(false, Ordering::SeqCst);
    let path = PathBuf::from(exe_path.trim());
    let install_dir = if path.is_file() {
        path.parent()
            .ok_or("Не удалось определить папку установки")?
            .to_path_buf()
    } else if path.is_dir() {
        path
    } else {
        return Err("Указанный путь игры не найден".into());
    };

    let plugins_cache = base_dir.join("optiscaler").join("plugins");
    fs::create_dir_all(&plugins_cache)
        .map_err(|e| format!("Не удалось создать папку кэша плагинов: {e}"))?;

    let (tag, asset_name, url) = match (asset_name_opt, download_url_opt) {
        (Some(an), Some(u)) if !an.trim().is_empty() && is_allowed_download_url(&u) => {
            (version.filter(|v| !v.trim().is_empty()).unwrap_or_else(|| an.clone()), an, u)
        }
        _ => {
            emit_progress(app, "download", "Поиск последнего релиза MFG-Unlocker…", 0, 0, 0.0);
            match fetch_latest_mfg_unlocker_asset() {
                Ok(res) => res,
                Err(err) => {
                    let cached = fs::read_dir(&plugins_cache)
                        .ok()
                        .into_iter()
                        .flatten()
                        .flatten()
                        .map(|e| e.path())
                        .find(|p| {
                            p.is_file()
                                && p.file_name()
                                    .and_then(|n| n.to_str())
                                    .is_some_and(|n| n.to_ascii_lowercase().starts_with("mfgunlocker"))
                        });
                    if let Some(local_zip) = cached {
                        return install_mfg_unlocker_from_archive(&install_dir, &local_zip, "(кэш)");
                    }
                    return Err(err);
                }
            }
        }
    };

    let cached_zip = plugins_cache.join(sanitize_filename(&asset_name));
    if !cached_zip.is_file() {
        download_archive(&url, &cached_zip, app, &asset_name)?;
    }
    emit_progress(app, "install", format!("Установка MFGUnlocker.asi ({tag})…"), 0, 0, 0.0);
    install_mfg_unlocker_from_archive(&install_dir, &cached_zip, &tag)
}

fn uninstall_mfg_unlocker_impl(exe_path: &str) -> Result<OptiActionResult, String> {
    unity::reject_single(Path::new(exe_path.trim()))?;
    let path = PathBuf::from(exe_path.trim());
    let install_dir = if path.is_file() {
        path.parent()
            .ok_or("Не удалось определить папку установки")?
            .to_path_buf()
    } else if path.is_dir() {
        path
    } else {
        return Err("Указанный путь игры не найден".into());
    };

    let plugins_dir = install_dir.join("optiscaler").join("plugins");
    let target = plugins_dir.join("MFGUnlocker.asi");
    if target.is_file() {
        fs::remove_file(&target)
            .map_err(|e| format!("Не удалось удалить MFGUnlocker.asi: {e}"))?;
    }
    let ver_file = plugins_dir.join(".mfg-unlocker-version");
    if ver_file.is_file() {
        let _ = fs::remove_file(&ver_file);
    }
    let has_other_asi = plugins_dir.is_dir()
        && fs::read_dir(&plugins_dir)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| {
                e.path()
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("asi"))
            });
    if !has_other_asi {
        let _ = fs::remove_dir(&plugins_dir);
        let ini_path = install_dir.join(INI_FILE);
        if ini_path.is_file() {
            let _ = set_load_asi_plugins_in_ini(&ini_path, false);
        }
    }
    if let Some(mut manifest) = read_manifest(&install_dir) {
        manifest.installed_files.retain(|f| {
            !f.eq_ignore_ascii_case("optiscaler/plugins/MFGUnlocker.asi")
                && !f.eq_ignore_ascii_case("optiscaler/plugins/.mfg-unlocker-version")
        });
        let _ = write_manifest(&install_dir, &manifest);
    }

    Ok(OptiActionResult {
        success: true,
        message: "Плагин MFG Unlocker удалён".into(),
        logs: vec!["Удалён файл optiscaler\\plugins\\MFGUnlocker.asi".into()],
    })
}

#[tauri::command]
pub(crate) async fn optiscaler_mfg_releases(
    app: AppHandle,
    refresh: bool,
) -> Result<OptiReleasesResponse, String> {
    let base_dir = app
        .path()
        .app_local_data_dir()
        .map_err(|e| format!("Не удалось определить папку данных приложения: {e}"))?;
    tauri::async_runtime::spawn_blocking(move || load_mfg_releases_impl(&base_dir, refresh))
        .await
        .map_err(|e| format!("Ошибка фоновой задачи: {e}"))
}

#[tauri::command]
pub(crate) async fn optiscaler_install_mfg_unlocker(
    app: AppHandle,
    exe_path: String,
    version: Option<String>,
    asset_name: Option<String>,
    download_url: Option<String>,
) -> Result<OptiActionResult, String> {
    let base_dir = app
        .path()
        .app_local_data_dir()
        .map_err(|e| format!("Не удалось определить папку данных приложения: {e}"))?;
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        install_mfg_unlocker_impl(&base_dir, &exe_path, version, asset_name, download_url, Some(&app_handle))
    })
    .await
    .map_err(|e| format!("Ошибка фоновой задачи: {e}"))?
}

#[tauri::command]
pub(crate) async fn optiscaler_uninstall_mfg_unlocker(
    exe_path: String,
) -> Result<OptiActionResult, String> {
    tauri::async_runtime::spawn_blocking(move || uninstall_mfg_unlocker_impl(&exe_path))
        .await
        .map_err(|e| format!("Ошибка фоновой задачи: {e}"))?
}

fn xefg_releases_cache_path(base_dir: &Path) -> PathBuf {
    base_dir
        .join("optiscaler")
        .join("cache")
        .join("xefg-releases.json")
}

fn fetch_xefg_github_releases(base_dir: &Path) -> Result<Vec<OptiRelease>, String> {
    let url = "https://api.github.com/repos/FakeMichau/dlssg-to-xefg/releases?per_page=15";
    let client = http_client(15)?;
    let response = client
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("Не удалось получить релизы dlssg-to-xefg с GitHub: {e}"))?;
    let mut bytes = Vec::new();
    response
        .take(MAX_RELEASE_JSON_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Ошибка чтения ответа GitHub: {e}"))?;
    if bytes.len() > MAX_RELEASE_JSON_BYTES {
        return Err("Ответ GitHub слишком большой".into());
    }
    let parsed: Vec<GitHubRelease> = serde_json::from_slice(&bytes)
        .map_err(|e| format!("Некорректный JSON dlssg-to-xefg: {e}"))?;
    let xefg_cache = base_dir.join("optiscaler").join("xefg");
    let mut releases = Vec::new();
    for item in parsed {
        if item.draft {
            continue;
        }
        let Some(asset) = item.assets.iter().find(|a| {
            let lower = a.name.to_ascii_lowercase();
            (lower.ends_with(".zip") || lower.ends_with(".7z"))
                && !lower.contains("source")
                && is_allowed_download_url(&a.browser_download_url)
        }) else {
            continue;
        };
        let cached = xefg_cache.join(sanitize_filename(&asset.name)).is_file();
        releases.push(OptiRelease {
            tag: item.tag_name.clone(),
            name: item
                .name
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| item.tag_name.clone()),
            channel: "xefg".to_string(),
            published_at: item.published_at.unwrap_or_default(),
            prerelease: item.prerelease,
            asset_name: asset.name.clone(),
            download_url: asset.browser_download_url.clone(),
            size: asset.size,
            cached,
        });
    }
    Ok(releases)
}

fn load_cached_xefg_releases(base_dir: &Path) -> Option<(Vec<OptiRelease>, bool)> {
    let path = xefg_releases_cache_path(base_dir);
    let meta = fs::metadata(&path).ok()?;
    let fresh = meta
        .modified()
        .ok()
        .and_then(|m| m.elapsed().ok())
        .is_some_and(|age| age < Duration::from_secs(15 * 60));
    let content = fs::read_to_string(&path).ok()?;
    let mut releases: Vec<OptiRelease> = serde_json::from_str(&content).ok()?;
    let xefg_cache = base_dir.join("optiscaler").join("xefg");
    for item in &mut releases {
        item.cached = xefg_cache.join(sanitize_filename(&item.asset_name)).is_file();
    }
    Some((releases, fresh))
}

fn save_cached_xefg_releases(base_dir: &Path, releases: &[OptiRelease]) {
    let path = xefg_releases_cache_path(base_dir);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
        if let Ok(mut temp) = tempfile::NamedTempFile::new_in(parent) {
            if let Ok(json) = serde_json::to_vec_pretty(releases) {
                if temp.write_all(&json).is_ok() {
                    let _ = temp.persist(&path);
                }
            }
        }
    }
}

fn load_xefg_releases_impl(base_dir: &Path, refresh: bool) -> OptiReleasesResponse {
    if !refresh {
        if let Some((cached, fresh)) = load_cached_xefg_releases(base_dir) {
            if fresh && !cached.is_empty() {
                return OptiReleasesResponse {
                    channel: "xefg".to_string(),
                    releases: cached,
                    source: "cache",
                    stale: false,
                    error: None,
                };
            }
        }
    }
    match fetch_xefg_github_releases(base_dir) {
        Ok(releases) => {
            if !releases.is_empty() {
                save_cached_xefg_releases(base_dir, &releases);
            }
            OptiReleasesResponse {
                channel: "xefg".to_string(),
                releases,
                source: "github",
                stale: false,
                error: None,
            }
        }
        Err(err) => {
            if let Some((cached, _)) = load_cached_xefg_releases(base_dir) {
                if !cached.is_empty() {
                    return OptiReleasesResponse {
                        channel: "xefg".to_string(),
                        releases: cached,
                        source: "cache",
                        stale: true,
                        error: Some(err),
                    };
                }
            }
            OptiReleasesResponse {
                channel: "xefg".to_string(),
                releases: Vec::new(),
                source: "error",
                stale: true,
                error: Some(err),
            }
        }
    }
}

fn fetch_latest_xefg_asset() -> Result<(String, String, String), String> {
    let url = "https://api.github.com/repos/FakeMichau/dlssg-to-xefg/releases?per_page=5";
    let client = http_client(15)?;
    let response = client
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("Не удалось получить релиз dlssg-to-xefg с GitHub: {e}"))?;
    let mut bytes = Vec::new();
    response
        .take(MAX_RELEASE_JSON_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Ошибка чтения ответа GitHub: {e}"))?;
    let releases: Vec<GitHubRelease> = serde_json::from_slice(&bytes)
        .map_err(|e| format!("Некорректный JSON dlssg-to-xefg: {e}"))?;
    for rel in releases {
        if rel.draft {
            continue;
        }
        if let Some(asset) = rel.assets.iter().find(|a| {
            let lower = a.name.to_ascii_lowercase();
            (lower.ends_with(".zip") || lower.ends_with(".7z"))
                && !lower.contains("source")
                && is_allowed_download_url(&a.browser_download_url)
        }) {
            return Ok((
                rel.tag_name,
                asset.name.clone(),
                asset.browser_download_url.clone(),
            ));
        }
    }
    Err("Не найден архив релиза dlssg-to-xefg на GitHub".into())
}

fn install_xefg_from_archive(
    install_dir: &Path,
    archive_path: &Path,
    version_label: &str,
) -> Result<OptiActionResult, String> {
    if let Some(old)=read_manifest(install_dir){
        return profiles::addon(install_dir,&old,archive_path,version_label,false);
    }
    let staging = cache::unpack(cache::base(), archive_path, "xefg")?;

    let mut dll_paths: Vec<PathBuf> = Vec::new();
    for entry in WalkDir::new(staging.path()).max_depth(6).into_iter().flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("dll"))
        {
            dll_paths.push(path.to_path_buf());
        }
    }
    if dll_paths.is_empty() {
        return Err("В архиве dlssg-to-xefg не найден файл DLL".into());
    }

    let target_dir = install_dir
        .join("optiscaler")
        .join("custom")
        .join("FakeMichau")
        .join("dlssg");
    fs::create_dir_all(&target_dir)
        .map_err(|e| format!("Не удалось создать папку optiscaler\\custom\\FakeMichau\\dlssg: {e}"))?;

    let mut installed_names = Vec::new();
    for src in &dll_paths {
        let Some(name) = src.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let dest = target_dir.join(name);
        fs::copy(src, &dest).map_err(|e| format!("Не удалось скопировать {name}: {e}"))?;
        installed_names.push(name.to_string());
    }

    let ver_file = target_dir.join(".xefg-version");
    fs::write(&ver_file, version_label.trim().as_bytes()).map_err(cache::err)?;

    let names_joined = installed_names.join(", ");
    Ok(OptiActionResult {
        success: true,
        message: format!("dlssg-to-xefg {version_label} установлен ({names_joined})"),
        logs: vec![format!(
            "Установлен DLL: optiscaler\\custom\\FakeMichau\\dlssg\\{names_joined}"
        )],
    })
}

fn install_xefg_impl(
    base_dir: &Path,
    exe_path: &str,
    version: Option<String>,
    asset_name_opt: Option<String>,
    download_url_opt: Option<String>,
    app: Option<&AppHandle>,
) -> Result<OptiActionResult, String> {
    unity::reject_single(Path::new(exe_path.trim()))?;
    INSTALL_CANCELLED.store(false, Ordering::SeqCst);
    let path = PathBuf::from(exe_path.trim());
    let install_dir = if path.is_file() {
        path.parent()
            .ok_or("Не удалось определить папку установки")?
            .to_path_buf()
    } else if path.is_dir() {
        path
    } else {
        return Err("Указанный путь игры не найден".into());
    };

    let xefg_cache = base_dir.join("optiscaler").join("xefg");
    fs::create_dir_all(&xefg_cache)
        .map_err(|e| format!("Не удалось создать папку кэша dlssg-to-xefg: {e}"))?;

    let (tag, asset_name, url) = match (asset_name_opt, download_url_opt) {
        (Some(an), Some(u)) if !an.trim().is_empty() && is_allowed_download_url(&u) => (
            version
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| an.clone()),
            an,
            u,
        ),
        _ => {
            emit_progress(app, "download", "Поиск последнего релиза dlssg-to-xefg…", 0, 0, 0.0);
            match fetch_latest_xefg_asset() {
                Ok(res) => res,
                Err(err) => {
                    let cached = fs::read_dir(&xefg_cache)
                        .ok()
                        .into_iter()
                        .flatten()
                        .flatten()
                        .map(|e| e.path())
                        .find(|p| {
                            p.is_file()
                                && p.file_name()
                                    .and_then(|n| n.to_str())
                                    .is_some_and(|n| n.to_ascii_lowercase().contains("dlssg-to-xefg"))
                        });
                    if let Some(local_zip) = cached {
                        return install_xefg_from_archive(&install_dir, &local_zip, "(кэш)");
                    }
                    return Err(err);
                }
            }
        }
    };

    let cached_zip = xefg_cache.join(sanitize_filename(&asset_name));
    if !cached_zip.is_file() {
        download_archive(&url, &cached_zip, app, &asset_name)?;
    }
    emit_progress(app, "install", format!("Установка dlssg-to-xefg ({tag})…"), 0, 0, 0.0);
    install_xefg_from_archive(&install_dir, &cached_zip, &tag)
}

fn uninstall_xefg_impl(exe_path: &str) -> Result<OptiActionResult, String> {
    let path = PathBuf::from(exe_path.trim());
    let install_dir = if path.is_file() {
        path.parent()
            .ok_or("Не удалось определить папку установки")?
            .to_path_buf()
    } else if path.is_dir() {
        path
    } else {
        return Err("Указанный путь игры не найден".into());
    };

    let custom_dir = install_dir.join("optiscaler").join("custom");
    let author_dir = custom_dir.join("FakeMichau");
    let target_dir = author_dir.join("dlssg");
    if target_dir.is_dir() {
        let _ = fs::remove_dir_all(&target_dir);
    }
    let _ = fs::remove_dir(&author_dir);
    let _ = fs::remove_dir(&custom_dir);

    if let Some(mut manifest) = read_manifest(&install_dir) {
        manifest.installed_files.retain(|f| {
            !f.to_ascii_lowercase()
                .starts_with("optiscaler/custom/fakemichau/dlssg/")
        });
        let _ = write_manifest(&install_dir, &manifest);
    }

    Ok(OptiActionResult {
        success: true,
        message: "DLL dlssg-to-xefg удалён".into(),
        logs: vec!["Удалена папка optiscaler\\custom\\FakeMichau\\dlssg".into()],
    })
}

#[tauri::command]
pub(crate) async fn optiscaler_xefg_releases(
    app: AppHandle,
    refresh: bool,
) -> Result<OptiReleasesResponse, String> {
    let base_dir = app
        .path()
        .app_local_data_dir()
        .map_err(|e| format!("Не удалось определить папку данных приложения: {e}"))?;
    tauri::async_runtime::spawn_blocking(move || load_xefg_releases_impl(&base_dir, refresh))
        .await
        .map_err(|e| format!("Ошибка фоновой задачи: {e}"))
}

#[tauri::command]
pub(crate) async fn optiscaler_install_xefg(
    app: AppHandle,
    exe_path: String,
    version: Option<String>,
    asset_name: Option<String>,
    download_url: Option<String>,
) -> Result<OptiActionResult, String> {
    let base_dir = app
        .path()
        .app_local_data_dir()
        .map_err(|e| format!("Не удалось определить папку данных приложения: {e}"))?;
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        install_xefg_impl(&base_dir, &exe_path, version, asset_name, download_url, Some(&app_handle))
    })
    .await
    .map_err(|e| format!("Ошибка фоновой задачи: {e}"))?
}

#[tauri::command]
pub(crate) async fn optiscaler_uninstall_xefg(
    exe_path: String,
) -> Result<OptiActionResult, String> {
    tauri::async_runtime::spawn_blocking(move || uninstall_xefg_impl(&exe_path))
        .await
        .map_err(|e| format!("Ошибка фоновой задачи: {e}"))?
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OptiCacheInfo {
    pub bytes: u64,
    pub files: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OptiClearCacheResult {
    pub freed_bytes: u64,
    pub freed_files: usize,
    pub remaining_bytes: u64,
    pub remaining_files: usize,
}

fn cache_info_impl(base_dir: &Path) -> OptiCacheInfo {
    let root = base_dir.join("optiscaler");
    if !root.is_dir() {
        return OptiCacheInfo { bytes: 0, files: 0 };
    }
    let mut bytes = 0u64;
    let mut files = 0usize;
    for entry in WalkDir::new(&root).into_iter().filter_entry(|e| e.file_name()!="scene-ini-backups").flatten() {
        if entry.file_type().is_file() {
            files += 1;
            if let Ok(meta) = entry.metadata() {
                bytes = bytes.saturating_add(meta.len());
            }
        }
    }
    OptiCacheInfo { bytes, files }
}

fn clear_cache_impl(base_dir: &Path) -> Result<OptiClearCacheResult, String> {
    let root = base_dir.join("optiscaler");
    let before = cache_info_impl(base_dir);
    if !root.is_dir() {
        return Ok(OptiClearCacheResult {
            freed_bytes: 0,
            freed_files: 0,
            remaining_bytes: 0,
            remaining_files: 0,
        });
    }
    let entries = fs::read_dir(&root)
        .map_err(|e| format!("Не удалось открыть папку кэша OptiScaler: {e}"))?;
    for entry in entries.flatten() {
        if entry.file_name()=="scene-ini-backups" { continue; }
        let path = entry.path();
        let res = if path.is_dir() {
            fs::remove_dir_all(&path)
        } else {
            fs::remove_file(&path)
        };
        if let Err(e) = res {
            if e.kind() != std::io::ErrorKind::NotFound {
                return Err(format!("Не удалось очистить {}: {e}", path.display()));
            }
        }
    }
    let after = cache_info_impl(base_dir);
    Ok(OptiClearCacheResult {
        freed_bytes: before.bytes.saturating_sub(after.bytes),
        freed_files: before.files.saturating_sub(after.files),
        remaining_bytes: after.bytes,
        remaining_files: after.files,
    })
}

#[tauri::command]
pub(crate) async fn optiscaler_cache_info(app: AppHandle) -> Result<OptiCacheInfo, String> {
    let base_dir = app
        .path()
        .app_local_data_dir()
        .map_err(|e| format!("Не удалось определить папку данных приложения: {e}"))?;
    tauri::async_runtime::spawn_blocking(move || cache_info_impl(&base_dir))
        .await
        .map_err(|e| format!("Ошибка фоновой задачи: {e}"))
}

#[tauri::command]
pub(crate) async fn optiscaler_clear_cache(
    app: AppHandle,
) -> Result<OptiClearCacheResult, String> {
    let base_dir = app
        .path()
        .app_local_data_dir()
        .map_err(|e| format!("Не удалось определить папку данных приложения: {e}"))?;
    tauri::async_runtime::spawn_blocking(move || clear_cache_impl(&base_dir))
        .await
        .map_err(|e| format!("Ошибка фоновой задачи: {e}"))?
}

#[cfg(windows)]
const CTX_MENU_KEY: &str = "CrocodileGenaOptiScaler";

#[cfg(windows)]
const CTX_HV_EXE_KEY: &str = "Software\\Classes\\*\\shell\\CrocodileGenaHypervisor";

#[cfg(windows)]
const CTX_HV_EXE_LEGACY_KEY: &str = "Software\\Classes\\exefile\\shell\\CrocodileGenaHypervisor";

#[cfg(windows)]
const CTX_SMART_EXE_KEY: &str = r"Software\Classes\exefile\shell\CrocodileGenaShortcut";

#[cfg(windows)]
const CTX_SHORTCUT_ROOTS: &[&str] = &[
    "Software\\Classes\\InternetShortcut\\shell\\CrocodileGenaShortcut",
    "Software\\Classes\\lnkfile\\shell\\CrocodileGenaShortcut",
];

#[cfg(windows)]
const CTX_MENU_ROOTS: &[(&str, &str)] = &[
    ("Software\\Classes\\Directory\\Background\\shell", "%V"),
    ("Software\\Classes\\Directory\\shell", "%1"),
];

const DEFAULT_CTX_ORDER: &[&str] = &[
    "noFg",
    "withFg",
    "update",
    "uninstall",
    "hvAdd",
    "backupSaves",
    "openGameDir",
];

fn default_ctx_order() -> Vec<String> {
    DEFAULT_CTX_ORDER.iter().map(|s| (*s).to_string()).collect()
}

fn normalize_ctx_order(input: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(DEFAULT_CTX_ORDER.len());
    for item in input {
        if DEFAULT_CTX_ORDER.contains(&item.as_str()) && !out.contains(item) {
            out.push(item.clone());
        }
    }
    for &def in DEFAULT_CTX_ORDER {
        if !out.iter().any(|s| s == def) {
            out.push(def.to_string());
        }
    }
    out
}

fn ctx_action_group(action: &str) -> u8 {
    match action {
        "noFg" | "withFg" => 1,
        "update" | "uninstall" => 2,
        _ => 3,
    }
}

fn ctx_action_to_suffix(action: &str) -> Option<&'static str> {
    match action {
        "noFg" => Some("no_fg"),
        "withFg" => Some("with_fg"),
        "update" => Some("update"),
        "uninstall" => Some("uninstall"),
        "hvAdd" => Some("hv_add"),
        "backupSaves" => Some("backup_saves"),
        "openGameDir" => Some("open_game_dir"),
        _ => None,
    }
}

fn ctx_suffix_to_action(suffix: &str) -> Option<&'static str> {
    match suffix {
        "no_fg" => Some("noFg"),
        "with_fg" => Some("withFg"),
        "update" => Some("update"),
        "uninstall" => Some("uninstall"),
        "hv_add" => Some("hvAdd"),
        "backup_saves" => Some("backupSaves"),
        "open_game_dir" => Some("openGameDir"),
        _ => None,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OptiContextMenuConfig {
    #[serde(default)]
    pub smart: bool,
    pub optiscaler_folder: bool,
    pub desktop_shortcuts: bool,
    #[serde(default = "default_true")]
    pub folder_no_fg: bool,
    #[serde(default = "default_true")]
    pub folder_with_fg: bool,
    #[serde(default = "default_true")]
    pub folder_update: bool,
    #[serde(default = "default_true")]
    pub folder_uninstall: bool,
    #[serde(default = "default_true")]
    pub shortcut_no_fg: bool,
    #[serde(default = "default_true")]
    pub shortcut_with_fg: bool,
    #[serde(default = "default_true")]
    pub shortcut_update: bool,
    #[serde(default = "default_true")]
    pub shortcut_uninstall: bool,
    #[serde(default = "default_true")]
    pub shortcut_hv_add: bool,
    #[serde(default = "default_true")]
    pub shortcut_backup_saves: bool,
    #[serde(default = "default_true")]
    pub shortcut_open_game_dir: bool,
    #[serde(default = "default_ctx_order")]
    pub item_order: Vec<String>,
}

impl Default for OptiContextMenuConfig {
    fn default() -> Self {
        Self {
            smart: false,
            optiscaler_folder: false,
            desktop_shortcuts: false,
            folder_no_fg: true,
            folder_with_fg: true,
            folder_update: true,
            folder_uninstall: true,
            shortcut_no_fg: true,
            shortcut_with_fg: true,
            shortcut_update: true,
            shortcut_uninstall: true,
            shortcut_hv_add: true,
            shortcut_backup_saves: true,
            shortcut_open_game_dir: true,
            item_order: default_ctx_order(),
        }
    }
}

#[cfg(windows)]
fn read_submenu_actions(hkcu: &winreg::RegKey, base: &str) -> Vec<String> {
    let Ok(shell) = hkcu.open_subkey(format!("{base}\\shell")) else {
        return Vec::new();
    };
    let mut keys: Vec<String> = shell.enum_keys().filter_map(Result::ok).collect();
    keys.sort();
    let mut actions = Vec::new();
    for key in keys {
        // Strip leading "NN_" index prefix (e.g. "01_no_fg" -> "no_fg")
        let suffix = key
            .split_once('_')
            .filter(|(prefix, _)| prefix.len() == 2 && prefix.chars().all(|c| c.is_ascii_digit()))
            .map(|(_, rest)| rest)
            .unwrap_or(key.as_str());
        if let Some(act) = ctx_suffix_to_action(suffix) {
            if !actions.iter().any(|a| a == act) {
                actions.push(act.to_string());
            }
        }
    }
    actions
}

#[cfg(windows)]
fn context_menu_config_impl() -> OptiContextMenuConfig {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let folder_base = format!("Software\\Classes\\Directory\\Background\\shell\\{CTX_MENU_KEY}");
    let optiscaler_folder = hkcu.open_subkey(&folder_base).is_ok();
    let sc_root = CTX_SHORTCUT_ROOTS
        .iter()
        .find(|&&r| hkcu.open_subkey(r).is_ok())
        .copied();
    let desktop_shortcuts = sc_root.is_some();
    for root in sc_root.into_iter().chain(std::iter::once(folder_base.as_str())) {
        if let Some(mut cfg) = hkcu.open_subkey(root).ok()
            .and_then(|k| k.get_value::<String, _>("SmartConfig").ok())
            .and_then(|s| serde_json::from_str::<OptiContextMenuConfig>(&s).ok()) {
            cfg.smart = true;
            cfg.desktop_shortcuts = desktop_shortcuts;
            // Restore missing folder registrations from the saved smart menu settings.
            cfg.optiscaler_folder = optiscaler_folder || (cfg.optiscaler_folder &&
                (cfg.folder_no_fg || cfg.folder_with_fg || cfg.folder_update || cfg.folder_uninstall || cfg.shortcut_hv_add || cfg.shortcut_backup_saves));
            return cfg;
        }
    }

    let folder_actions = if optiscaler_folder {
        read_submenu_actions(&hkcu, &folder_base)
    } else {
        Vec::new()
    };
    let sc_actions = sc_root
        .map(|base| read_submenu_actions(&hkcu, base))
        .unwrap_or_default();

    let has = |list: &[String], act: &str| list.iter().any(|a| a == act);

    let (folder_no_fg, folder_with_fg, folder_update, folder_uninstall) = if optiscaler_folder {
        (
            has(&folder_actions, "noFg"),
            has(&folder_actions, "withFg"),
            has(&folder_actions, "update"),
            has(&folder_actions, "uninstall"),
        )
    } else {
        (true, true, true, true)
    };

    let (
        shortcut_no_fg,
        shortcut_with_fg,
        shortcut_update,
        shortcut_uninstall,
        shortcut_hv_add,
        shortcut_backup_saves,
        shortcut_open_game_dir,
    ) = if desktop_shortcuts {
        (
            has(&sc_actions, "noFg"),
            has(&sc_actions, "withFg"),
            has(&sc_actions, "update"),
            has(&sc_actions, "uninstall"),
            has(&sc_actions, "hvAdd"),
            has(&sc_actions, "backupSaves"),
            has(&sc_actions, "openGameDir"),
        )
    } else {
        (true, true, true, true, true, true, true)
    };

    let raw_order = if !sc_actions.is_empty() {
        sc_actions
    } else {
        folder_actions
    };
    let item_order = normalize_ctx_order(&raw_order);

    OptiContextMenuConfig {
        smart: false,
        optiscaler_folder,
        desktop_shortcuts,
        folder_no_fg,
        folder_with_fg,
        folder_update,
        folder_uninstall,
        shortcut_no_fg,
        shortcut_with_fg,
        shortcut_update,
        shortcut_uninstall,
        shortcut_hv_add,
        shortcut_backup_saves,
        shortcut_open_game_dir,
        item_order,
    }
}

#[cfg(not(windows))]
fn context_menu_config_impl() -> OptiContextMenuConfig {
    OptiContextMenuConfig::default()
}

#[cfg(windows)]
fn delete_reg_tree_if_exists(hkcu: &winreg::RegKey, path: &str) -> Result<(), String> {
    if let Err(e) = hkcu.delete_subkey_all(path) {
        if e.kind() != std::io::ErrorKind::NotFound {
            return Err(format!("Не удалось удалить пункт контекстного меню: {e}"));
        }
    }
    Ok(())
}

#[cfg(windows)]
fn write_submenu(
    hkcu: &winreg::RegKey,
    base_path: &str,
    title: &str,
    icon_val: &str,
    items: &[(String, &str, String, bool)],
) -> Result<(), String> {
    let _ = hkcu.delete_subkey_all(base_path);
    let (parent, _) = hkcu
        .create_subkey(base_path)
        .map_err(|e| format!("Не удалось записать контекстное меню в реестр: {e}"))?;
    let _ = parent.set_value("MUIVerb", &title);
    let _ = parent.set_value("Icon", &icon_val);
    let _ = parent.set_value("SubCommands", &"");

    for (sub_id, label, cmd, separator_before) in items {
        let sub_path = format!("{base_path}\\shell\\{sub_id}");
        let (sub_key, _) = hkcu
            .create_subkey(&sub_path)
            .map_err(|e| format!("Не удалось создать подпункт меню: {e}"))?;
        let _ = sub_key.set_value("MUIVerb", label);
        let _ = sub_key.set_value("Icon", &icon_val);
        if *separator_before {
            let _ = sub_key.set_value("CommandFlags", &0x20u32);
        }
        let (cmd_key, _) = hkcu
            .create_subkey(format!("{sub_path}\\command"))
            .map_err(|e| format!("Не удалось записать команду меню: {e}"))?;
        cmd_key
            .set_value("", cmd)
            .map_err(|e| format!("Не удалось сохранить команду меню: {e}"))?;
    }
    Ok(())
}

#[cfg(windows)]
fn set_context_menu_config_impl(cfg: &OptiContextMenuConfig) -> Result<OptiContextMenuConfig, String> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let exe_path = std::env::current_exe()
        .map_err(|e| format!("Не удалось определить путь программы: {e}"))?;
    let exe_str = display_path(&exe_path);
    let icon_val = format!("{exe_str},0");
    let order = normalize_ctx_order(&cfg.item_order);

    let write_smart = |root: &str, arg: &str| -> Result<(), String> {
        delete_reg_tree_if_exists(&hkcu, root)?;
        let write = || -> std::io::Result<()> {
            let (key, _) = hkcu.create_subkey(root)?;
            key.set_value("MUIVerb", &"Crocodile Gena Studio")?;
            key.set_value("Icon", &icon_val)?;
            key.set_value("MultiSelectModel", &"Single")?;
            key.set_value("SmartConfig", &serde_json::to_string(cfg)?)?;
            let (cmd, _) = key.create_subkey("command")?;
            cmd.set_value("", &format!("\"{exe_str}\" --smart-menu \"{arg}\""))
        };
        write().map_err(|e| format!("Ошибка записи меню: {e}"))
    };

    // 1. Folder right-click submenu (OptiScaler)
    let any_folder_item =
        cfg.folder_no_fg || cfg.folder_with_fg || cfg.folder_update || cfg.folder_uninstall
            || (cfg.smart && (cfg.shortcut_hv_add || cfg.shortcut_backup_saves));
    if cfg.optiscaler_folder && any_folder_item {
        for (root, dir_arg) in CTX_MENU_ROOTS {
            let base_path = format!("{root}\\{CTX_MENU_KEY}");
            if cfg.smart { write_smart(&base_path, dir_arg)?; continue; }
            let mut items: Vec<(String, &str, String, bool)> = Vec::new();
            let mut prev_group: Option<u8> = None;
            for action in &order {
                let (enabled, label, cmd) = match action.as_str() {
                    "noFg" => (
                        cfg.folder_no_fg,
                        "Установить: БЕЗ FG",
                        format!("\"{exe_str}\" --opti-preset no_fg --proxy auto --dir \"{dir_arg}\""),
                    ),
                    "withFg" => (
                        cfg.folder_with_fg,
                        "Установить: С FG",
                        format!("\"{exe_str}\" --opti-preset with_fg --proxy auto --dir \"{dir_arg}\""),
                    ),
                    "update" => (
                        cfg.folder_update,
                        "Проверить и обновить OptiScaler / FG",
                        format!("\"{exe_str}\" --opti-update --dir \"{dir_arg}\""),
                    ),
                    "uninstall" => (
                        cfg.folder_uninstall,
                        "Удалить OptiScaler и восстановить файлы",
                        format!("\"{exe_str}\" --opti-uninstall --dir \"{dir_arg}\""),
                    ),
                    _ => continue,
                };
                if enabled {
                    if let Some(suffix) = ctx_action_to_suffix(action) {
                        let group = ctx_action_group(action);
                        let sep = prev_group.is_some_and(|g| g != group);
                        prev_group = Some(group);
                        let idx = items.len() + 1;
                        items.push((format!("{idx:02}_{suffix}"), label, cmd, sep));
                    }
                }
            }
            write_submenu(&hkcu, &base_path, "OptiScaler (Crocodile Gena)", &icon_val, &items)?;
        }
    } else {
        for (root, _) in CTX_MENU_ROOTS {
            delete_reg_tree_if_exists(&hkcu, &format!("{root}\\{CTX_MENU_KEY}"))?;
        }
    }

    delete_reg_tree_if_exists(&hkcu, CTX_HV_EXE_LEGACY_KEY)?;
    if cfg.desktop_shortcuts && cfg.shortcut_hv_add {
        let (key, _) = hkcu.create_subkey(CTX_HV_EXE_KEY).map_err(|e| e.to_string())?;
        key.set_value("MUIVerb", &"Добавить в Гипервизор (Crocodile-HV)").map_err(|e| e.to_string())?;
        key.set_value("Icon", &icon_val).map_err(|e| e.to_string())?;
        key.set_value("AppliesTo", &r#"System.FileExtension:=".exe""#).map_err(|e| e.to_string())?;
        key.set_value("MultiSelectModel", &"Single").map_err(|e| e.to_string())?;
        let (cmd, _) = key.create_subkey("command").map_err(|e| e.to_string())?;
        cmd.set_value("", &format!("\"{exe_str}\" --hv-add-exe \"%1\"")).map_err(|e| e.to_string())?;
    } else {
        delete_reg_tree_if_exists(&hkcu, CTX_HV_EXE_KEY)?;
    }

    // 3. Desktop game shortcuts (.url Steam & .lnk) -> Crocodile Gena Studio submenu
    let any_shortcut_item = cfg.shortcut_no_fg
        || cfg.shortcut_with_fg
        || cfg.shortcut_update
        || cfg.shortcut_uninstall
        || cfg.shortcut_hv_add
        || cfg.shortcut_backup_saves
        || cfg.shortcut_open_game_dir;
    if cfg.smart && cfg.desktop_shortcuts && any_shortcut_item {
        write_smart(CTX_SMART_EXE_KEY, "%1")?;
    } else {
        delete_reg_tree_if_exists(&hkcu, CTX_SMART_EXE_KEY)?;
    }
    if cfg.desktop_shortcuts && any_shortcut_item {
        let mut items: Vec<(String, &str, String, bool)> = Vec::new();
        let mut prev_group: Option<u8> = None;
        for action in &order {
            let (enabled, label, cmd) = match action.as_str() {
                "noFg" => (
                    cfg.shortcut_no_fg,
                    "OptiScaler: БЕЗ FG",
                    format!("\"{exe_str}\" --opti-preset no_fg --proxy auto --shortcut \"%1\""),
                ),
                "withFg" => (
                    cfg.shortcut_with_fg,
                    "OptiScaler: С FG",
                    format!("\"{exe_str}\" --opti-preset with_fg --proxy auto --shortcut \"%1\""),
                ),
                "update" => (
                    cfg.shortcut_update,
                    "Проверить и обновить OptiScaler / FG",
                    format!("\"{exe_str}\" --opti-update --shortcut \"%1\""),
                ),
                "uninstall" => (
                    cfg.shortcut_uninstall,
                    "Удалить OptiScaler и восстановить файлы",
                    format!("\"{exe_str}\" --opti-uninstall --shortcut \"%1\""),
                ),
                "hvAdd" => (
                    cfg.shortcut_hv_add,
                    "Добавить в Гипервизор (Crocodile-HV)",
                    format!("\"{exe_str}\" --hv-add-shortcut \"%1\""),
                ),
                "backupSaves" => (
                    cfg.shortcut_backup_saves,
                    "Сделать бэкап сейвов",
                    format!("\"{exe_str}\" --backup-saves-shortcut \"%1\""),
                ),
                "openGameDir" => (
                    cfg.shortcut_open_game_dir,
                    "Открыть папку игры",
                    format!("\"{exe_str}\" --open-game-dir \"%1\""),
                ),
                _ => continue,
            };
            if enabled {
                if let Some(suffix) = ctx_action_to_suffix(action) {
                    let group = ctx_action_group(action);
                    let sep = prev_group.is_some_and(|g| g != group);
                    prev_group = Some(group);
                    let idx = items.len() + 1;
                    items.push((format!("{idx:02}_{suffix}"), label, cmd, sep));
                }
            }
        }
        for root_path in CTX_SHORTCUT_ROOTS {
            if cfg.smart { write_smart(root_path, "%1")?; continue; }
            write_submenu(&hkcu, root_path, "Crocodile Gena Studio", &icon_val, &items)?;
        }
    } else {
        for root_path in CTX_SHORTCUT_ROOTS {
            delete_reg_tree_if_exists(&hkcu, root_path)?;
        }
    }

    Ok(context_menu_config_impl())
}

#[cfg(not(windows))]
fn set_context_menu_config_impl(_cfg: &OptiContextMenuConfig) -> Result<OptiContextMenuConfig, String> {
    Err("Контекстное меню Проводника доступно только в Windows".into())
}

#[cfg(windows)]
fn reg_icon_matches(hkcu: &winreg::RegKey, key_path: &str, expected_icon: &str) -> bool {
    hkcu.open_subkey(key_path)
        .ok()
        .and_then(|k| k.get_value::<String, _>("Icon").ok())
        .is_some_and(|val| val.eq_ignore_ascii_case(expected_icon))
}

#[cfg(windows)]
fn context_menu_needs_refresh(cfg: &OptiContextMenuConfig) -> bool {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let Ok(exe_path) = std::env::current_exe() else {
        return false;
    };
    let expected_icon = format!("{},0", display_path(&exe_path));
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);

    if cfg.optiscaler_folder {
        for (root, arg) in CTX_MENU_ROOTS {
            let base = format!("{root}\\{CTX_MENU_KEY}");
            if cfg.smart {
                let cmd = hkcu.open_subkey(format!("{base}\\command")).ok()
                    .and_then(|k| k.get_value::<String, _>("").ok());
                if cmd != Some(format!("\"{}\" --smart-menu \"{arg}\"", display_path(&exe_path))) {
                    return true;
                }
            }
            if !reg_icon_matches(&hkcu, &base, &expected_icon) {
                return true;
            }
        }
    }

    if cfg.smart && cfg.desktop_shortcuts {
        let cmd = hkcu.open_subkey(format!(r"{CTX_SMART_EXE_KEY}\command")).ok()
            .and_then(|k| k.get_value::<String, _>("").ok());
        if cmd != Some(format!("\"{}\" --smart-menu \"%1\"", display_path(&exe_path)))
            || !reg_icon_matches(&hkcu, CTX_SMART_EXE_KEY, &expected_icon) {
            return true;
        }
    } else if hkcu.open_subkey(CTX_SMART_EXE_KEY).is_ok() {
        return true;
    }
    let hv_enabled = cfg.desktop_shortcuts && cfg.shortcut_hv_add;
    let hv = hkcu.open_subkey(CTX_HV_EXE_KEY).ok();
    if hkcu.open_subkey(CTX_HV_EXE_LEGACY_KEY).is_ok() || hv_enabled != hv.is_some() {
        return true;
    }
    if let Some(key) = hv {
        let cmd = key.open_subkey("command").ok().and_then(|k| k.get_value::<String, _>("").ok());
        if cmd != Some(format!("\"{}\" --hv-add-exe \"%1\"", display_path(&exe_path)))
            || key.get_value::<String, _>("AppliesTo").ok().as_deref() != Some(r#"System.FileExtension:=".exe""#) {
            return true;
        }
    }

    if cfg.desktop_shortcuts {
        let multi_group = (cfg.shortcut_no_fg || cfg.shortcut_with_fg)
            && (cfg.shortcut_update || cfg.shortcut_uninstall || cfg.shortcut_hv_add || cfg.shortcut_backup_saves || cfg.shortcut_open_game_dir);
        for root in CTX_SHORTCUT_ROOTS {
            if !reg_icon_matches(&hkcu, root, &expected_icon) {
                return true;
            }
            if multi_group && !cfg.smart {
                let has_sep = hkcu
                    .open_subkey(format!("{root}\\shell"))
                    .ok()
                    .map(|sh| {
                        sh.enum_keys()
                            .filter_map(Result::ok)
                            .any(|k| {
                                sh.open_subkey(k)
                                    .ok()
                                    .and_then(|sk| sk.get_value::<u32, _>("CommandFlags").ok())
                                    .is_some()
                            })
                    })
                    .unwrap_or(false);
                if !has_sep {
                    return true;
                }
            }
        }
    }

    false
}

#[cfg(not(windows))]
fn context_menu_needs_refresh(_cfg: &OptiContextMenuConfig) -> bool {
    false
}

pub(crate) fn refresh_context_menu_if_enabled() {
    let cfg = context_menu_config_impl();
    if (cfg.optiscaler_folder || cfg.desktop_shortcuts)
        && context_menu_needs_refresh(&cfg)
    {
        let _ = set_context_menu_config_impl(&cfg);
    }
}

#[tauri::command]
pub(crate) fn optiscaler_context_menu_config() -> OptiContextMenuConfig {
    context_menu_config_impl()
}

#[tauri::command]
pub(crate) fn optiscaler_set_context_menu_config(
    config: OptiContextMenuConfig,
) -> Result<OptiContextMenuConfig, String> {
    set_context_menu_config_impl(&config)
}

#[tauri::command]
pub(crate) fn optiscaler_context_menu_status() -> bool {
    let cfg = context_menu_config_impl();
    cfg.optiscaler_folder || cfg.desktop_shortcuts
}

#[tauri::command]
pub(crate) fn optiscaler_set_context_menu(enabled: bool) -> Result<bool, String> {
    let cfg = OptiContextMenuConfig {
        optiscaler_folder: enabled,
        desktop_shortcuts: enabled,
        ..OptiContextMenuConfig::default()
    };
    let next = set_context_menu_config_impl(&cfg)?;
    Ok(next.optiscaler_folder || next.desktop_shortcuts)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OptiQuickAction {
    pub mode: String,
    pub preset: Option<String>,
    pub proxy: String,
    pub dir: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OptiQuickRow {
    pub label: String,
    pub value: String,
    pub updated: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OptiQuickResult {
    pub success: bool,
    pub badge: String,
    pub title: String,
    pub subtitle: String,
    pub rows: Vec<OptiQuickRow>,
    pub install_dir: Option<String>,
    pub reveal_path: Option<String>,
    pub error: Option<String>,
}

pub(crate) struct OptiQuickState(pub Mutex<Option<OptiQuickAction>>);

/// Handles instant headless CLI actions (like `--open-game-dir`) without spinning up WebView2.
/// Returns `true` if handled and the process should exit immediately; returns `false` to continue
/// into normal or quick-window startup (e.g. to display an error in the styled mini-window).
pub(crate) fn try_handle_instant_cli_action() -> bool {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--steam-opti-status") {
        if let Some(base)=std::env::var_os("LOCALAPPDATA"){
            init_cache(PathBuf::from(base).join("studio.crocodilegena.desktop"));
        }
        let status = args.get(1).and_then(|id| smart_menu::steam_status(id));
        println!("{}", status.unwrap_or("unknown"));
        return true;
    }
    let Some(pos) = args.iter().position(|a| a == "--open-game-dir") else {
        return false;
    };
    let Some(raw) = args.get(pos + 1) else {
        return false;
    };
    let Ok(resolved) = resolve_shortcut_if_needed(raw) else {
        return false;
    };
    let target = Path::new(&resolved);
    let folder = if target.is_file() {
        target.parent().unwrap_or(target)
    } else {
        target
    };
    open_game_folder(folder).is_ok()
}

fn open_game_folder(folder: &Path) -> Result<(), String> {
    if !folder.is_dir() || !folder.is_absolute() {
        return Err("Папка игры не найдена".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("explorer.exe")
            .arg(folder)
            .creation_flags(0x08000000)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Не удалось открыть папку игры: {e}"))
    }
    #[cfg(not(windows))]
    {
        Err("Проводник доступен только в Windows".into())
    }
}

#[path = "smart_menu.rs"]
pub(crate) mod smart_menu;

pub(crate) fn parse_cli_quick_action() -> Option<OptiQuickAction> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        return None;
    }

    if args.first().is_some_and(|s| s == "--smart-menu") {
        return Some(OptiQuickAction {
            mode: "smart".into(), dir: args.get(1)?.clone(),
            preset: None, proxy: "auto".into(),
        });
    }
    let mut preset: Option<String> = None;
    let mut proxy = "dxgi.dll".to_string();
    let mut dir: Option<String> = None;
    let mut shortcut: Option<String> = None;
    let mut uninstall = false;
    let mut update = false;
    let mut hv_exe: Option<String> = None;
    let mut hv_shortcut: Option<String> = None;
    let mut backup_shortcut: Option<String> = None;
    let mut open_game_dir: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--opti-preset" => {
                if let Some(val) = args.get(i + 1) {
                    preset = Some(val.clone());
                    i += 1;
                }
            }
            "--proxy" => {
                if let Some(val) = args.get(i + 1) {
                    proxy = val.clone();
                    i += 1;
                }
            }
            "--dir" => {
                if let Some(val) = args.get(i + 1) {
                    dir = Some(val.trim().trim_matches('"').to_string());
                    i += 1;
                }
            }
            "--shortcut" => {
                if let Some(val) = args.get(i + 1) {
                    shortcut = Some(val.trim().trim_matches('"').to_string());
                    i += 1;
                }
            }
            "--opti-uninstall" => {
                uninstall = true;
            }
            "--opti-update" => {
                update = true;
            }
            "--hv-add-exe" => {
                if let Some(val) = args.get(i + 1) {
                    hv_exe = Some(val.trim().trim_matches('"').to_string());
                    i += 1;
                }
            }
            "--hv-add-shortcut" => {
                if let Some(val) = args.get(i + 1) {
                    hv_shortcut = Some(val.trim().trim_matches('"').to_string());
                    i += 1;
                }
            }
            "--backup-saves-shortcut" => {
                if let Some(val) = args.get(i + 1) {
                    backup_shortcut = Some(val.trim().trim_matches('"').to_string());
                    i += 1;
                }
            }
            "--open-game-dir" => {
                if let Some(val) = args.get(i + 1) {
                    open_game_dir = Some(val.trim().trim_matches('"').to_string());
                    i += 1;
                }
            }
            _ => {}
        }
        i += 1;
    }

    if let Some(exe) = hv_exe {
        return Some(OptiQuickAction {
            mode: "hv_add".to_string(),
            preset: None,
            proxy,
            dir: exe,
        });
    }

    if let Some(sc) = hv_shortcut {
        return Some(OptiQuickAction {
            mode: "hv_add_shortcut".to_string(),
            preset: None,
            proxy,
            dir: sc,
        });
    }

    if let Some(sc) = backup_shortcut {
        return Some(OptiQuickAction {
            mode: "backup_saves".to_string(),
            preset: None,
            proxy,
            dir: sc,
        });
    }

    if let Some(sc) = open_game_dir {
        return Some(OptiQuickAction {
            mode: "open_game_dir".to_string(),
            preset: None,
            proxy,
            dir: sc,
        });
    }

    if preset.is_none() && !uninstall && !update {
        return None;
    }

    let target = shortcut.or(dir).unwrap_or_default();
    Some(OptiQuickAction {
        mode: if uninstall {
            "uninstall".to_string()
        } else if update {
            "update".to_string()
        } else {
            "preset".to_string()
        },
        preset,
        proxy,
        dir: target,
    })
}

fn parse_steam_url_appid(content: &str) -> Option<u64> {
    for line in content.lines() {
        let trimmed = line.trim();
        let lower = trimmed.to_ascii_lowercase();
        for prefix in ["url=steam://rungameid/", "url=steam://launch/"] {
            if let Some(rest) = lower.strip_prefix(prefix) {
                let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
                if let Ok(id) = digits.parse::<u64>() {
                    if id > 0 {
                        return Some(id);
                    }
                }
            }
        }
    }
    None
}

#[cfg(windows)]
fn resolve_lnk_target(lnk_path: &Path) -> Result<PathBuf, String> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows::{
        core::{Interface, PCWSTR},
        Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER,
            COINIT_APARTMENTTHREADED, STGM_READ,
        },
        Win32::UI::Shell::{IShellLinkW, ShellLink, SLGP_RAWPATH},
    };

    let wide_path: Vec<u16> = lnk_path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let should_uninit = hr.is_ok();
        let result = (|| -> Result<PathBuf, String> {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("Не удалось открыть ярлык: {e}"))?;
            let persist: IPersistFile = link
                .cast()
                .map_err(|e| format!("Не удалось прочитать ярлык: {e}"))?;
            persist
                .Load(PCWSTR(wide_path.as_ptr()), STGM_READ)
                .map_err(|e| format!("Не удалось загрузить файл ярлыка: {e}"))?;
            let mut buf = [0u16; 1024];
            link.GetPath(&mut buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)
                .map_err(|e| format!("Не удалось получить путь из ярлыка: {e}"))?;
            let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let target = std::ffi::OsString::from_wide(&buf[..len]);
            let target_path = PathBuf::from(target);
            if target_path.as_os_str().is_empty() {
                return Err("Ярлык не указывает на файл или папку игры.".into());
            }
            Ok(target_path)
        })();
        if should_uninit {
            CoUninitialize();
        }
        result
    }
}

#[cfg(not(windows))]
fn resolve_lnk_target(_lnk_path: &Path) -> Result<PathBuf, String> {
    Err("Чтение .lnk ярлыков доступно только в Windows".into())
}

fn steam_opti_dir(id: &str, check_running: bool) -> Result<String, String> {
    let appid = id.parse::<u32>().ok().filter(|n| *n != 0 && n.to_string() == id)
        .ok_or("Недопустимый AppID Steam")?;
    #[cfg(windows)]
    if check_running {
        let running = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
            .open_subkey(format!(r"Software\Valve\Steam\Apps\{appid}"))
            .and_then(|key| key.get_value::<u32,_>("Running")).unwrap_or(0);
        if running != 0 { return Err("Сначала закройте игру в Steam.".into()); }
    }
    let steam = crate::luatools::resolve_steam_path(None);
    let game = crate::steam_library::scan_libraries(steam.as_deref(), None)?
        .games.into_iter().find(|g| g.appid == u64::from(appid))
        .ok_or_else(|| format!("Игра Steam {appid} не установлена."))?;
    let root = Path::new(&game.game_dir).canonicalize().map_err(|e| e.to_string())?;
    let named = |p: &Path, name: &str| p.file_name().is_some_and(|s| s.eq_ignore_ascii_case(name));
    if !root.is_dir() || !root.parent().is_some_and(|p| named(p,"common") &&
        p.parent().is_some_and(|p| named(p,"steamapps"))) {
        return Err("Не удалось подтвердить папку игры Steam.".into());
    }
    Ok(game.game_dir)
}

/// Resolves a `.url` (Steam) or `.lnk` desktop shortcut into the underlying game folder or EXE path.
fn resolve_shortcut_if_needed(raw_path: &str) -> Result<String, String> {
    if let Some(id) = raw_path.strip_prefix("steam-app:") {
        return steam_opti_dir(id, true);
    }
    let trimmed = raw_path.trim().trim_matches('"');
    let path = Path::new(trimmed);
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    if path.is_dir() { return Ok(trimmed.to_string()); }
    if ext == "url" {
        let content = fs::read_to_string(path)
            .map_err(|e| format!("Не удалось прочитать ярлык .url: {e}"))?;
        let appid = parse_steam_url_appid(&content).ok_or(
            "Этот .url ярлык не связан с игрой Steam (не найдена ссылка steam://rungameid/...).",
        )?;
        let steam = crate::luatools::resolve_steam_path(None);
        let scan = crate::steam_library::scan_libraries(steam.as_deref(), None)?;
        let game = scan
            .games
            .into_iter()
            .find(|g| g.appid == appid)
            .ok_or_else(|| format!("Установленная игра Steam (AppID {appid}) не найдена в библиотеках."))?;
        return Ok(game.game_dir);
    }

    if ext == "lnk" {
        let target = resolve_lnk_target(path)?;
        if !target.exists() {
            return Err(format!("Цель ярлыка не найдена: {}", display_path(&target)));
        }
        return Ok(display_path(&target));
    }

    Ok(trimmed.to_string())
}

fn checked_quick_game(dir: &str, expected: Option<&str>) -> Result<OptiInspectResult, String> {
    let game = if expected.is_some() { smart_menu::inspect_menu_target(dir)? } else { inspect_game_impl(dir)? };
    if expected.is_some() && game.selected_exe.as_deref() != expected {
        return Err("Игровой EXE изменился. Откройте меню заново.".into());
    }
    Ok(game)
}

fn run_quick_preset(
    base_dir: &Path,
    dir: &str,
    expected: Option<&str>,
    preset: &str,
    proxy: &str,
    app: Option<&AppHandle>,
) -> Result<OptiQuickResult, String> {
    if !matches!(preset, "no_fg" | "with_fg" | "scene_feed") {
        return Err(format!("Неизвестный профиль: {preset}"));
    }
    emit_progress(app, "inspect", "Поиск исполняемого файла игры…", 0, 0, 0.0);
    let inspected = checked_quick_game(dir, expected)?;
    let exe_path = inspected
        .selected_exe
        .clone()
        .ok_or("В выбранной папке не найден исполняемый файл игры (.exe).")?;

    emit_progress(app, "inspect", "Проверка встроенных апскейлеров (DLSS / FSR / XeSS)…", 0, 0, 0.0);
    let detected_upscalers = if preset=="scene_feed" {Vec::new()} else {
        detect_upscalers_deep(Path::new(&inspected.game_dir), Path::new(&exe_path))
    };
    if preset != "scene_feed" && inspected.engine != "Unity" && !inspected.installed && detected_upscalers.is_empty() {
        return Err(
            "В этой игре не найдено ни одного встроенного апскейлера (DLSS, FSR или XeSS — проверены все DLL и исполняемый файл). Попробуйте профиль Scene Feed для игр без апскейлера."
                .into(),
        );
    }

    let (resolved_proxy, proxy_reason): (String, Option<&'static str>) =
        if proxy.eq_ignore_ascii_case("auto") {
            let selected_exe_obj = inspected
                .exes
                .iter()
                .find(|e| e.path == exe_path)
                .or_else(|| inspected.exes.first());
            let foreign_dxgi = selected_exe_obj.is_some_and(|e| {
                e.existing_proxies
                    .iter()
                    .any(|p| p.eq_ignore_ascii_case("dxgi.dll"))
            });
            if inspected.is_vulkan {
                ("winmm.dll".into(), Some("авто: Vulkan"))
            } else if foreign_dxgi {
                ("winmm.dll".into(), Some("авто: dxgi.dll занят"))
            } else {
                ("dxgi.dll".into(), Some("авто: DirectX"))
            }
        } else {
            (proxy.to_string(), None)
        };

    if preset == "scene_feed" {
        INSTALL_CANCELLED.store(false, Ordering::SeqCst);
        return scene::install(base_dir,&inspected,&resolved_proxy,app);
    }
    emit_progress(app, "download", "Проверка последних релизов на GitHub…", 0, 0, 0.0);
    let nightly_res = load_releases_impl(base_dir, "nightly", true);
    let latest_opti = nightly_res
        .releases
        .first()
        .cloned()
        .ok_or("Не удалось получить последнюю Nightly-сборку OptiScaler с GitHub.")?;

    if Profile::game(&inspected)==Profile::Unity {
        return unity::quick(base_dir,&inspected,&latest_opti,resolved_proxy,app);
    }
    let mfg_res = load_mfg_releases_impl(base_dir, true);
    let latest_mfg = mfg_res.releases.first().cloned();

    let xefg_res = load_xefg_releases_impl(base_dir, true);
    let latest_xefg = xefg_res.releases.first().cloned();

    let mut cfg = inspected.config.clone();
    cfg.fg_input = if preset == "no_fg" {
        "upscaler".into()
    } else {
        "nvngxfg".into()
    };
    cfg.fg_output = if preset == "no_fg" {
        "dlssg".into()
    } else {
        "auto".into()
    };
    cfg.fg_nvgx = "MFGUnlocker".into();
    cfg.load_asi_plugins = true;

    let label = if preset == "no_fg" { "БЕЗ FG" } else { "С FG" };
    emit_progress(
        app,
        "install",
        format!("(1/3) Установка OptiScaler {}…", latest_opti.tag),
        0,
        0,
        0.0,
    );
    let req = OptiInstallRequest {
        exe_path: exe_path.clone(),
        channel: "nightly".into(),
        version: latest_opti.tag.clone(),
        asset_name: Some(latest_opti.asset_name.clone()),
        download_url: Some(latest_opti.download_url.clone()),
        local_archive_path: None,
        proxy_dll: resolved_proxy.clone(),
        config: cfg.clone(),
    };
    install_optiscaler_impl(base_dir, &req, app)?;

    emit_progress(app, "install", "(2/3) Установка MFG Unlocker…", 0, 0, 0.0);
    install_mfg_unlocker_impl(
        base_dir,
        &exe_path,
        latest_mfg.as_ref().map(|r| r.tag.clone()),
        latest_mfg.as_ref().map(|r| r.asset_name.clone()),
        latest_mfg.as_ref().map(|r| r.download_url.clone()),
        app,
    )?;

    emit_progress(app, "install", "(3/3) Установка dlssg-to-xefg…", 0, 0, 0.0);
    install_xefg_impl(
        base_dir,
        &exe_path,
        latest_xefg.as_ref().map(|r| r.tag.clone()),
        latest_xefg.as_ref().map(|r| r.asset_name.clone()),
        latest_xefg.as_ref().map(|r| r.download_url.clone()),
        app,
    )?;

    save_config_impl(&OptiSaveConfigRequest {
        exe_path: exe_path.clone(),
        config: Some(cfg),
        raw_ini: None,
    })?;

    let install_dir = Path::new(&exe_path)
        .parent()
        .map(display_path)
        .unwrap_or_else(|| dir.to_string());

    let proxy_display = match proxy_reason {
        Some(reason) => format!("{resolved_proxy} ({reason})"),
        None => resolved_proxy.clone(),
    };
    let mut rows = vec![
        OptiQuickRow {
            label: "OptiScaler".into(),
            value: latest_opti.tag,
            updated: true,
        },
        OptiQuickRow {
            label: "Proxy DLL".into(),
            value: proxy_display,
            updated: true,
        },
    ];
    if !detected_upscalers.is_empty() {
        rows.push(OptiQuickRow {
            label: "Апскейлеры".into(),
            value: detected_upscalers.join(", "),
            updated: false,
        });
    }
    if let Some(m) = latest_mfg {
        rows.push(OptiQuickRow {
            label: "MFG Unlocker".into(),
            value: m.tag,
            updated: true,
        });
    }
    if let Some(x) = latest_xefg {
        rows.push(OptiQuickRow {
            label: "dlssg-to-xefg".into(),
            value: x.tag,
            updated: true,
        });
    }

    Ok(OptiQuickResult {
        success: true,
        badge: "OptiScaler".into(),
        title: format!("Профиль «{label}» установлен"),
        subtitle: "Все последние компоненты загружены и настроены.".into(),
        rows,
        install_dir: Some(install_dir),
        reveal_path: None,
        error: None,
    })
}

fn run_quick_update(
    base_dir: &Path,
    dir: &str,
    expected: Option<&str>,
    app: Option<&AppHandle>,
) -> Result<OptiQuickResult, String> {
    emit_progress(app, "inspect", "Проверка установленных версий…", 0, 0, 0.0);
    let inspected = checked_quick_game(dir, expected)?;
    if Profile::game(&inspected)==Profile::SceneFeed {
        INSTALL_CANCELLED.store(false,Ordering::SeqCst);
        return scene::update(base_dir,&inspected,app);
    }
    if !inspected.installed {
        return Err("OptiScaler в этой папке не установлен. Сначала выберите «Установить: БЕЗ FG» или «С FG».".into());
    }
    let exe_path = inspected
        .selected_exe
        .clone()
        .ok_or("В выбранной папке не найден исполняемый файл игры (.exe).")?;
    let install_dir = Path::new(&exe_path)
        .parent()
        .map(display_path)
        .unwrap_or_else(|| dir.to_string());

    emit_progress(app, "download", "Проверка обновлений на GitHub…", 0, 0, 0.0);
    let nightly_res = load_releases_impl(base_dir, "nightly", true);
    let latest_opti = nightly_res
        .releases
        .first()
        .cloned()
        .ok_or("Не удалось получить список релизов OptiScaler с GitHub.")?;
    if Profile::game(&inspected)==Profile::Unity {
        let proxy=inspected.installed_proxy.clone().unwrap_or_else(||"dxgi.dll".into());
        return unity::quick(base_dir,&inspected,&latest_opti,proxy,app);
    }
    let latest_mfg = load_mfg_releases_impl(base_dir, true).releases.first().cloned();
    let latest_xefg = load_xefg_releases_impl(base_dir, true).releases.first().cloned();

    let cur_opti = inspected.installed_version.clone().unwrap_or_default();
    let cur_mfg = inspected.mfg_unlocker_version.clone().unwrap_or_default();
    let cur_xefg = inspected.xefg_version.clone().unwrap_or_default();

    let need_opti = !cur_opti.is_empty() && !cur_opti.eq_ignore_ascii_case(&latest_opti.tag);
    let need_mfg = inspected.mfg_unlocker_installed
        && latest_mfg
            .as_ref()
            .is_some_and(|r| !cur_mfg.is_empty() && !cur_mfg.eq_ignore_ascii_case(&r.tag));
    let need_xefg = inspected.xefg_installed
        && latest_xefg
            .as_ref()
            .is_some_and(|r| !cur_xefg.is_empty() && !cur_xefg.eq_ignore_ascii_case(&r.tag));

    let proxy = inspected
        .installed_proxy
        .clone()
        .filter(|p| validate_proxy_name(p).is_ok())
        .unwrap_or_else(|| {
            if inspected.is_vulkan {
                "winmm.dll".into()
            } else {
                "dxgi.dll".into()
            }
        });

    if !need_opti && !need_mfg && !need_xefg {
        let mut rows = vec![OptiQuickRow {
            label: "OptiScaler".into(),
            value: if cur_opti.is_empty() {
                format!("установлен ({proxy})")
            } else {
                format!("{cur_opti} · актуально")
            },
            updated: false,
        }];
        if inspected.mfg_unlocker_installed {
            rows.push(OptiQuickRow {
                label: "MFG Unlocker".into(),
                value: if cur_mfg.is_empty() {
                    "установлен".into()
                } else {
                    format!("{cur_mfg} · актуально")
                },
                updated: false,
            });
        }
        if inspected.xefg_installed {
            rows.push(OptiQuickRow {
                label: "dlssg-to-xefg".into(),
                value: if cur_xefg.is_empty() {
                    "установлен".into()
                } else {
                    format!("{cur_xefg} · актуально")
                },
                updated: false,
            });
        }
        return Ok(OptiQuickResult {
            success: true,
            badge: "OptiScaler".into(),
            title: "Обновлений нет — всё актуально".into(),
            subtitle: "Установлены последние версии всех компонентов.".into(),
            rows,
            install_dir: Some(install_dir),
            reveal_path: None,
            error: None,
        });
    }

    let mut cfg = inspected.config.clone();
    cfg.load_asi_plugins = true;

    if need_opti {
        emit_progress(
            app,
            "install",
            format!("Обновление OptiScaler: {cur_opti} → {}…", latest_opti.tag),
            0,
            0,
            0.0,
        );
        install_optiscaler_impl(
            base_dir,
            &OptiInstallRequest {
                exe_path: exe_path.clone(),
                channel: "nightly".into(),
                version: latest_opti.tag.clone(),
                asset_name: Some(latest_opti.asset_name.clone()),
                download_url: Some(latest_opti.download_url.clone()),
                local_archive_path: None,
                proxy_dll: proxy.clone(),
                config: cfg.clone(),
            },
            app,
        )?;
    }

    if need_mfg {
        if let Some(m) = &latest_mfg {
            emit_progress(
                app,
                "install",
                format!("Обновление MFG Unlocker: {cur_mfg} → {}…", m.tag),
                0,
                0,
                0.0,
            );
            install_mfg_unlocker_impl(
                base_dir,
                &exe_path,
                Some(m.tag.clone()),
                Some(m.asset_name.clone()),
                Some(m.download_url.clone()),
                app,
            )?;
        }
    }

    if need_xefg {
        if let Some(x) = &latest_xefg {
            emit_progress(
                app,
                "install",
                format!("Обновление dlssg-to-xefg: {cur_xefg} → {}…", x.tag),
                0,
                0,
                0.0,
            );
            install_xefg_impl(
                base_dir,
                &exe_path,
                Some(x.tag.clone()),
                Some(x.asset_name.clone()),
                Some(x.download_url.clone()),
                app,
            )?;
        }
    }

    if !inspected.managed && (need_mfg || need_xefg) {
        save_config_impl(&OptiSaveConfigRequest {
            exe_path: exe_path.clone(),
            config: Some(cfg),
            raw_ini: None,
        })?;
    }

    let mut rows = vec![OptiQuickRow {
        label: "OptiScaler".into(),
        value: if need_opti {
            format!("{cur_opti} → {}", latest_opti.tag)
        } else {
            format!("{cur_opti} · без изменений")
        },
        updated: need_opti,
    }];
    if inspected.mfg_unlocker_installed {
        let new_tag = latest_mfg.as_ref().map(|r| r.tag.as_str()).unwrap_or(&cur_mfg);
        rows.push(OptiQuickRow {
            label: "MFG Unlocker".into(),
            value: if need_mfg {
                format!("{cur_mfg} → {new_tag}")
            } else {
                format!("{cur_mfg} · без изменений")
            },
            updated: need_mfg,
        });
    }
    if inspected.xefg_installed {
        let new_tag = latest_xefg.as_ref().map(|r| r.tag.as_str()).unwrap_or(&cur_xefg);
        rows.push(OptiQuickRow {
            label: "dlssg-to-xefg".into(),
            value: if need_xefg {
                format!("{cur_xefg} → {new_tag}")
            } else {
                format!("{cur_xefg} · без изменений")
            },
            updated: need_xefg,
        });
    }

    Ok(OptiQuickResult {
        success: true,
        badge: "OptiScaler".into(),
        title: "Обновления установлены!".into(),
        subtitle: "Настройки FG (OptiScaler.ini) и Proxy DLL сохранены.".into(),
        rows,
        install_dir: Some(install_dir),
        reveal_path: None,
        error: None,
    })
}

fn run_quick_uninstall(dir: &str, expected: Option<&str>, app: Option<&AppHandle>) -> Result<OptiQuickResult, String> {
    emit_progress(app, "install", "Удаление OptiScaler и восстановление файлов…", 0, 0, 0.0);
    let target = match checked_quick_game(dir, expected) {
        Err(e) if expected.is_some() => return Err(e),
        Ok(inspected) => inspected.selected_exe.unwrap_or_else(|| dir.to_string()),
        Err(_) => dir.to_string(),
    };
    let install_dir = Path::new(&target)
        .parent()
        .filter(|_| Path::new(&target).is_file())
        .map(display_path)
        .unwrap_or_else(|| dir.to_string());
    let res = uninstall_optiscaler_impl(&target)?;
    Ok(OptiQuickResult {
        success: true,
        badge: "OptiScaler".into(),
        title: "OptiScaler удалён".into(),
        subtitle: res.message,
        rows: Vec::new(),
        install_dir: Some(install_dir),
        reveal_path: None,
        error: None,
    })
}

fn run_quick_hv_add(app: AppHandle, exe_path: &str) -> Result<OptiQuickResult, String> {
    emit_progress(Some(&app), "install", "Добавление игры в Гипервизор и создание ярлыка…", 0, 0, 0.0);
    let view = crate::hypervisor::add_game(app, exe_path.to_string(), None)?;
    let added = view
        .games
        .iter()
        .find(|g| view.selected_id.as_deref() == Some(g.id.as_str()))
        .or_else(|| view.games.last());

    let mut rows = Vec::new();
    let mut dir_out = Path::new(exe_path).parent().map(display_path);
    if let Some(g) = added {
        rows.push(OptiQuickRow {
            label: "Игра".into(),
            value: g.name.clone(),
            updated: true,
        });
        let shortcut_name = Path::new(&g.shortcut_path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Ярлык на рабочем столе")
            .to_string();
        rows.push(OptiQuickRow {
            label: "Ярлык".into(),
            value: shortcut_name,
            updated: true,
        });
        dir_out = Some(g.dir_path.clone());
    }

    Ok(OptiQuickResult {
        success: true,
        badge: "Гипервизор".into(),
        title: "Игра добавлена в Гипервизор".into(),
        subtitle: "Crocodile-HV.exe размещён рядом с игрой, ярлык создан на рабочем столе.".into(),
        rows,
        install_dir: dir_out,
        reveal_path: None,
        error: None,
    })
}

fn format_bytes_short(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.2} МБ", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{} КБ", (bytes / 1024).max(1))
    } else {
        format!("{bytes} Б")
    }
}

fn run_quick_backup_saves(
    shortcut_path: &str,
    app: Option<&AppHandle>,
) -> Result<OptiQuickResult, String> {
    emit_progress(app, "inspect", "Поиск папок сохранений игры…", 0, 0, 0.0);
    let (game_name, appid, game_dir) = shortcut_save_target(shortcut_path)?;
    emit_progress(
        app,
        "install",
        format!("Архивация сохранений «{game_name}»…"),
        0,
        0,
        0.0,
    );
    let summary = crate::saves::backup_game_saves(&game_name, appid, game_dir.as_deref())?;
    let archive_file_name = Path::new(&summary.archive_path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("backup.zip")
        .to_string();

    let rows = vec![
        OptiQuickRow {
            label: "Игра".into(),
            value: summary.game_name,
            updated: true,
        },
        OptiQuickRow {
            label: "Сохранения".into(),
            value: format!(
                "{} папк. · {} файл. ({})",
                summary.folder_count,
                summary.file_count,
                format_bytes_short(summary.archive_bytes)
            ),
            updated: true,
        },
        OptiQuickRow {
            label: "Архив".into(),
            value: archive_file_name,
            updated: false,
        },
    ];

    Ok(OptiQuickResult {
        success: true,
        badge: "Сохранения".into(),
        title: "Бэкап сейвов создан".into(),
        subtitle: "Архив можно восстановить в 1 клик во вкладке «Сохранения» (хранится до 5 копий).".into(),
        rows,
        install_dir: Some(summary.backup_dir),
        reveal_path: Some(summary.archive_path),
        error: None,
    })
}

#[tauri::command]
pub(crate) fn optiscaler_get_quick_action(
    state: tauri::State<'_, OptiQuickState>,
) -> Option<OptiQuickAction> {
    state.0.lock().ok().and_then(|g| g.clone())
}

#[tauri::command]
pub(crate) async fn optiscaler_run_quick_action(
    app: AppHandle,
    state: tauri::State<'_, OptiQuickState>,
) -> Result<OptiQuickResult, String> {
    let action = state
        .0
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .ok_or("Не переданы параметры быстрого действия")?;
    if action.mode == "smart" { return Err("Выберите действие в меню".into()); }
    execute_quick_action(app, action, None).await
}

async fn execute_quick_action(
    app: AppHandle,
    action: OptiQuickAction,
    expected_target: Option<(String, Option<String>)>,
) -> Result<OptiQuickResult, String> {
    if action.dir.trim().is_empty() {
        return Err("Не передан путь к игре.".into());
    }
    let badge = if action.mode == "hv_add" || action.mode == "hv_add_shortcut" {
        "Гипервизор".to_string()
    } else if action.mode == "backup_saves" {
        "Сохранения".to_string()
    } else {
        "OptiScaler".to_string()
    };
    let base_dir = app
        .path()
        .app_local_data_dir()
        .map_err(|e| format!("Не удалось определить папку данных приложения: {e}"))?;
    let app_handle = app.clone();
    let res = tauri::async_runtime::spawn_blocking(move || {
        let resolved_target = if action.mode == "backup_saves" && expected_target.is_none() {
            return run_quick_backup_saves(&action.dir, Some(&app_handle));
        } else {
            resolve_shortcut_if_needed(&action.dir)?
        };
        if expected_target.as_ref().is_some_and(|(path, _)| path != &resolved_target) {
            return Err("Ярлык изменился. Откройте меню заново.".into());
        }
        let expected = expected_target.as_ref().and_then(|(_, exe)| exe.as_deref());
        if expected_target.is_some() && expected.is_none()
            && matches!(action.mode.as_str(), "uninstall" | "update" | "preset" | "hv_add_shortcut") {
            return Err("Не найден игровой EXE.".into());
        }
        if action.mode == "open_game_dir" {
            return Err("Не удалось открыть папку игры.".into());
        }
        match action.mode.as_str() {
            "backup_saves" => run_quick_backup_saves(&action.dir, Some(&app_handle)),
            "uninstall" => run_quick_uninstall(&resolved_target, expected, Some(&app_handle)),
            "update" => run_quick_update(&base_dir, &resolved_target, expected, Some(&app_handle)),
            "hv_add" => run_quick_hv_add(app_handle, &resolved_target),
            "hv_add_shortcut" => {
                let path = Path::new(&resolved_target);
                let exe_str = if path.is_file()
                    && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                {
                    resolved_target
                } else {
                    let inspected = checked_quick_game(&resolved_target, expected)?;
                    inspected
                        .selected_exe
                        .ok_or("Не удалось найти исполняемый файл игры (.exe).")?
                };
                run_quick_hv_add(app_handle, &exe_str)
            }
            "preset" => {
                let preset = action.preset.as_deref().unwrap_or("no_fg");
                run_quick_preset(&base_dir, &resolved_target, expected, preset, &action.proxy, Some(&app_handle))
            }
            _ => Err("Неизвестная команда".into()),
        }
    })
    .await
    .map_err(|e| format!("Ошибка фоновой задачи: {e}"))?;

    match res {
        Ok(ok) => Ok(ok),
        Err(err) => Ok(OptiQuickResult {
            success: false,
            badge,
            title: "Не удалось выполнить операцию".into(),
            subtitle: String::new(),
            rows: Vec::new(),
            install_dir: None,
            reveal_path: None,
            error: Some(err),
        }),
    }
}

#[tauri::command]
pub(crate) async fn optiscaler_pick_archive(window: WebviewWindow) -> Result<Option<String>, String> {
    #[cfg(windows)]
    let owner = window.hwnd().map_err(|error| error.to_string())?.0 as isize;
    #[cfg(not(windows))]
    let _ = window;
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(windows)]
        {
            crate::native_dialog::pick_file("Выберите архив OptiScaler (.7z / .zip)", &["7z", "zip"], owner)
        }
        #[cfg(not(windows))]
        {
            Ok(crate::native_dialog::pick_file(
                "Выберите архив OptiScaler (.7z / .zip)",
                &["7z", "zip"],
            ))
        }
    })
    .await
    .map_err(|error| format!("Диалог выбора прерван: {error}"))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use zip::write::SimpleFileOptions;

    fn make_test_zip(path: &Path, dll_bytes: &[u8], ini_text: &str) {
        let file = fs::File::create(path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let opts = SimpleFileOptions::default();
        zip.start_file("OptiScaler.dll", opts).unwrap();
        zip.write_all(dll_bytes).unwrap();
        zip.start_file("OptiScaler.ini", opts).unwrap();
        zip.write_all(ini_text.as_bytes()).unwrap();
        zip.start_file("libxess.dll", opts).unwrap();
        zip.write_all(b"xess-runtime").unwrap();
        zip.start_file("setup_windows.bat", opts).unwrap();
        zip.write_all(b"@echo off").unwrap();
        for name in ["BabaNeural.asi", "BABANEURAL.LOG", "BabaNeural.ini"] {
            zip.start_file(format!("optiscaler/plugins/{name}"), opts).unwrap();
            zip.write_all(b"test plugin").unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn unity_without_upscaler_is_visible_and_uses_matching_exe() {
        let tmp=tempfile::tempdir().unwrap();
        let dir=tmp.path().join("Build");
        fs::create_dir_all(dir.join("Demo_Data")).unwrap();
        fs::write(dir.join("UnityPlayer.dll"),b"engine").unwrap();
        fs::write(dir.join("Demo.exe"),b"game").unwrap();
        fs::write(dir.join("UnityCrashHandler64.exe"),b"tool").unwrap();
        fs::write(tmp.path().join("Launcher.exe"),b"launcher").unwrap();
        let root=display_path(tmp.path());
        let info=inspect_game_impl(&root).unwrap();
        assert_eq!(info.engine,"Unity");
        assert_eq!(info.selected_exe.unwrap(),display_path(&dir.join("Demo.exe")));
        assert!(scan_badges_impl(&[root])[0].upscalers.contains(&"Unity".to_string()));
        assert!(unity::reject_single(&dir.join("Demo.exe")).is_err());
    }

    #[test]
    #[ignore = "Downloads the three official release archives, no binaries are executed"]
    fn unity_official_plugins_roundtrip() {
        let temp=tempfile::tempdir().unwrap();
        let dir=temp.path().join("game");
        fs::create_dir_all(dir.join("Demo_Data")).unwrap();
        let exe=dir.join("Demo.exe");
        fs::write(&exe,b"test").unwrap();
        fs::write(dir.join("UnityPlayer.dll"),b"test").unwrap();
        let archive=temp.path().join("opti.zip");
        make_test_zip(&archive,b"nightly-core",DEFAULT_OPTISCALER_INI);
        let sl=temp.path().join("optiscaler/streamline");
        fs::create_dir_all(&sl).unwrap();
        fs::write(sl.join("sl.interposer.dll"),b"test").unwrap();
        fs::write(sl.join("nvngx_dlss.dll"),b"test").unwrap();
        let req=OptiInstallRequest{
            exe_path:display_path(&exe),channel:"local".into(),version:"test".into(),
            asset_name:None,download_url:None,local_archive_path:Some(display_path(&archive)),
            proxy_dll:"winmm.dll".into(),config:OptiConfig{fg_input:"plugin".into(),..Default::default()}
        };
        let plugins=dir.join("optiscaler/plugins");
        let xefg=dir.join("optiscaler/custom/FakeMichau/dlssg/dlssg_to_xefg_intel_is_better.dll");
        for i in 0..2 {
            install_optiscaler_impl(temp.path(),&req,None).unwrap();
            assert_eq!(fs::read(dir.join("winmm.dll")).unwrap(),b"nightly-core");
            assert!(plugins.join("UnityUpscalerBridge.asi").is_file());
            assert!(plugins.join("MFGUnlocker.asi").is_file());
            assert!(!plugins.join("OptiPatcher.asi").exists());
            assert!(plugins.join("UnityUpscalerBridge.ini").is_file());
            if i==1 {assert_eq!(fs::read(plugins.join("UnityUpscalerBridge.ini")).unwrap(),b"personal");}
            fs::write(plugins.join("UnityUpscalerBridge.ini"),b"personal").unwrap();
            let info=inspect_game_impl(&req.exe_path).unwrap();
            assert!(info.unity_bridge_installed && info.mfg_unlocker_installed);
            assert!(xefg.is_file() && info.xefg_installed && info.xefg_version.is_some());
            assert!(dir.join("optiscaler/libxess_fg.dll").is_file());
            assert_eq!(info.config.fg_input,"upscaler");
            assert_eq!(info.config.fg_output,"dlssg");
            assert_eq!(info.config.fg_nvgx,"MFGUnlocker");
            fs::write(dir.join(INI_FILE), "[FrameGen]\nFGInput=plugin\nFGOutput=xefg\nFGNvngxReplacement=FFX\n").unwrap();
        }
        uninstall_optiscaler_impl(&req.exe_path).unwrap();
        assert!(!plugins.join("MFGUnlocker.asi").exists());
        assert!(!plugins.join("UnityUpscalerBridge.asi").exists());
        assert!(!xefg.exists());
    }

    #[test]
    fn validates_proxy_names_and_download_urls() {
        assert_eq!(validate_proxy_name("DXGI.DLL").unwrap(), "dxgi.dll");
        assert_eq!(validate_proxy_name("winmm.dll").unwrap(), "winmm.dll");
        assert!(validate_proxy_name("kernel32.dll").is_err());
        assert!(validate_proxy_name("../dxgi.dll").is_err());

        assert!(is_allowed_download_url(
            "https://github.com/optiscaler/OptiScaler/releases/download/v0.7.7/OptiScaler_0.7.7.7z"
        ));
        assert!(!is_allowed_download_url("http://github.com/optiscaler/OptiScaler/file.7z"));
        assert!(!is_allowed_download_url("https://evil.example/OptiScaler.7z"));
    }

    #[test]
    fn ini_patcher_preserves_comments_and_updates_values() {
        let input = "; User comment\n[Upscalers]\nDx12Upscaler=auto\nCustomFlag=123\n\n[Menu]\nOverlayMenu=true\nShortcutKey=0x2D\n";
        let cfg = OptiConfig {
            gpu_preset: "auto".into(),
            upscaler: "auto".into(),
            spoofing: "true".into(),
            shortcut_key: "0x24".into(),
            overlay_menu: true,
            show_fps: true,
            fg_enabled: "true".into(),
            fg_input: "upscaler".into(),
            fg_output: "fsrfg".into(),
            fg_nvgx: "Nukems".into(),
            load_asi_plugins: false,
            log_to_file: true,
        };
        let patched = patch_optiscaler_ini(input, &cfg);
        assert!(patched.contains("; User comment"));
        assert!(patched.contains("CustomFlag=123"));
        assert!(patched.contains("LogToFile=true"));
        assert!(patched.contains("Dx12Upscaler=auto"));
        assert!(patched.contains("ShortcutKey=0x24"));
        assert!(patched.contains("ShowFps=true"));
        assert!(patched.contains("[Spoofing]"));
        assert!(patched.contains("Dxgi=true"));
        assert!(patched.contains("[FrameGen]"));
        assert!(patched.contains("Enabled=true"));
        assert!(patched.contains("FGInput=upscaler"));
        assert!(patched.contains("FGOutput=fsrfg"));
        assert!(patched.contains("FGNvngxReplacement=Nukems"));

        let parsed = parse_optiscaler_ini(&patched);
        assert_eq!(parsed.upscaler, "auto");
        assert_eq!(parsed.spoofing, "true");
        assert_eq!(parsed.shortcut_key, "0x24");
        assert!(parsed.show_fps);
        assert_eq!(parsed.fg_enabled, "true");
        assert_eq!(parsed.fg_input, "upscaler");
        assert_eq!(parsed.fg_output, "fsrfg");
        assert_eq!(parsed.fg_nvgx, "Nukems");
    }

    #[test]
    fn managed_plugin_updates_preserve_custom_files(){
        let tmp=tempfile::tempdir().unwrap();
        let dir=tmp.path();
        let mut m=OptiManifest{channel:"nightly".into(),version:"v1".into(),proxy_dll:"winmm.dll".into(),installed_files:vec![INI_FILE.into(),"winmm.dll".into()],backed_up_files:vec![],bridge_version:None,installed_at:1};
        fs::write(dir.join(INI_FILE),b"[Plugins]\nLoadAsiPlugins=true").unwrap();
        fs::write(dir.join("winmm.dll"),b"proxy").unwrap();
        write_manifest(dir,&m).unwrap();
        let personal=dir.join("optiscaler/custom/FakeMichau/dlssg/other.dll");
        fs::create_dir_all(personal.parent().unwrap()).unwrap();
        fs::write(&personal,b"third party").unwrap();
        for n in 1..=2{
            let zip=dir.join("plugin.zip");
            let mut writer=zip::ZipWriter::new(fs::File::create(&zip).unwrap());
            writer.start_file("MFGUnlocker.dll",SimpleFileOptions::default()).unwrap();
            writer.write_all(&[n]).unwrap();
            writer.finish().unwrap();
            install_mfg_unlocker_from_archive(dir,&zip,&n.to_string()).unwrap();
            if n==1 {fs::write(dir.join(INI_FILE),b"; personal").unwrap();}
            let mut writer=zip::ZipWriter::new(fs::File::create(&zip).unwrap());
            writer.start_file(format!("xefg{n}.dll"),SimpleFileOptions::default()).unwrap();
            writer.write_all(&[n]).unwrap();
            writer.finish().unwrap();
            install_xefg_from_archive(dir,&zip,&n.to_string()).unwrap();
        }
        m=read_manifest(dir).unwrap();
        assert_eq!(fs::read(dir.join(INI_FILE)).unwrap(),b"; personal");
        assert_eq!(fs::read(dir.join("optiscaler/plugins/MFGUnlocker.asi")).unwrap(),[2]);
        assert_eq!(fs::read(&personal).unwrap(),b"third party");
        assert!(!personal.with_file_name("xefg1.dll").exists());
        assert_eq!(fs::read(personal.with_file_name("xefg2.dll")).unwrap(),[2]);
        assert!(m.installed_files.iter().all(|rel| dir.join(rel).is_file()));
    }

    #[test]
    fn managed_update_keeps_ini_addons_and_backups(){
        let temp=tempfile::tempdir().unwrap();
        let base=temp.path();
        let dir=&base.join("Game");
        fs::create_dir_all(dir).unwrap();
        let exe=dir.join("Game.exe");
        fs::write(&exe,b"game").unwrap();
        fs::write(dir.join("winmm.dll"),b"original").unwrap();
        for rel in ["optiscaler/streamline/sl.interposer.dll","optiscaler/streamline/nvngx_dlss.dll","optiscaler/libxess_fg/libxess_fg.dll"]{
            fs::create_dir_all(base.join(rel).parent().unwrap()).unwrap();
            fs::write(base.join(rel),b"cache").unwrap();
        }
        let install=|tag:&str|{
            let asset=format!("{tag}.zip");
            let path=archive_cache_path(base,"nightly",&asset);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            make_test_zip(&path,tag.as_bytes(),DEFAULT_OPTISCALER_INI);
            install_optiscaler_impl(base,&OptiInstallRequest{exe_path:display_path(&exe),channel:"nightly".into(),version:tag.into(),asset_name:Some(asset),download_url:Some("unused".into()),local_archive_path:None,proxy_dll:"winmm.dll".into(),config:Default::default()},None)
        };
        install("first").unwrap();
        let ini=dir.join(INI_FILE);
        fs::write(&ini,b"custom").unwrap();
        let addon=dir.join("optiscaler/plugins/extra.asi");
        fs::write(&addon,b"keep").unwrap();
        #[cfg(windows)] {
            use std::os::windows::fs::OpenOptionsExt;
            let _lock=fs::OpenOptions::new().read(true).share_mode(1).open(dir.join("winmm.dll")).unwrap();
            assert!(install("second").is_err());
            assert_eq!(read_manifest(dir).unwrap().version,"first");
            assert_eq!(fs::read(dir.join("winmm.dll")).unwrap(),b"first");
        }
        let result=install("second").unwrap();
        assert_eq!(result.logs[0],"winmm.dll");
        assert_eq!(result.logs.len(),2);
        assert_eq!(fs::read(dir.join("winmm.dll")).unwrap(),b"second");
        assert_eq!(fs::read(&ini).unwrap(),b"custom");
        assert_eq!(fs::read(&addon).unwrap(),b"keep");
        assert_eq!(install("second").unwrap().logs.len(),1);
        uninstall_optiscaler_impl(&display_path(&exe)).unwrap();
        assert_eq!(fs::read(dir.join("winmm.dll")).unwrap(),b"original");
    }

    #[test]
    fn install_switch_proxy_and_uninstall_restore_original_dll() {
        let temp = tempfile::tempdir().unwrap();
        let game_dir = temp.path().join("MyGame");
        let bin_dir = game_dir.join("Game").join("Binaries").join("Win64");
        let engine_bin = game_dir.join("Engine").join("Binaries").join("Win64");
        fs::create_dir_all(&bin_dir).unwrap();
        fs::create_dir_all(&engine_bin).unwrap();
        let exe_path = bin_dir.join("MyGame-Win64-Shipping.exe");
        fs::write(&exe_path, vec![0u8; 4096]).unwrap();
        fs::write(game_dir.join("MyGame.exe"), vec![0u8; 1024]).unwrap();
        fs::write(engine_bin.join("EpicWebHelper.exe"), vec![0u8; 1024]).unwrap();
        fs::write(bin_dir.join("dxgi.dll"), b"original-reshade-dll").unwrap();
        fs::write(bin_dir.join("nvngx_dlss.dll"), b"dlss-stub").unwrap();
        fs::write(bin_dir.join("amd_fidelityfx_dx12.dll"), b"fsr-stub").unwrap();

        let archive_path = temp.path().join("OptiScaler_0.7.7.zip");
        make_test_zip(&archive_path, b"optiscaler-v077", DEFAULT_OPTISCALER_INI);

        // Pre-seed local streamline & libxess_fg caches so offline unit test verifies copy + cleanup
        let cached_sl = temp.path().join("optiscaler").join("streamline");
        fs::create_dir_all(&cached_sl).unwrap();
        fs::write(cached_sl.join("sl.interposer.dll"), b"sl-interposer").unwrap();
        fs::write(cached_sl.join("babaneural.ASI"), b"old plugin").unwrap();
        fs::write(cached_sl.join("nvngx_dlss.dll"), b"sl-dlss").unwrap();
        let cached_xess_fg = temp.path().join("optiscaler").join("libxess_fg");
        fs::create_dir_all(&cached_xess_fg).unwrap();
        fs::write(cached_xess_fg.join("libxess_fg.dll"), b"custom-libxess-fg").unwrap();

        let inspected = inspect_game_impl(&game_dir.to_string_lossy()).unwrap();
        assert_eq!(inspected.engine, "Unreal Engine");
        assert_eq!(inspected.exes.len(), 1);
        assert_eq!(inspected.selected_exe.as_deref(), Some(display_path(&exe_path).as_str()));
        assert_eq!(inspected.detected_upscalers, vec!["DLSS".to_string(), "FSR".to_string()]);
        assert!(!inspected.installed);
        assert!(inspected.exes[0].existing_proxies.contains(&"dxgi.dll".to_string()));

        // Install as dxgi.dll (backs up existing dxgi.dll)
        let res = install_optiscaler_impl(
            temp.path(),
            &OptiInstallRequest {
                exe_path: exe_path.to_string_lossy().into(),
                channel: "local".into(),
                version: "v0.7.7".into(),
                asset_name: None,
                download_url: None,
                local_archive_path: Some(archive_path.to_string_lossy().into()),
                proxy_dll: "dxgi.dll".into(),
                config: OptiConfig {
                    spoofing: "true".into(),
                    shortcut_key: "0x24".into(),
                    overlay_menu: true,
                    show_fps: true,
                    ..OptiConfig::default()
                },
            },
            None,
        )
        .unwrap();
        assert!(res.success);
        assert_eq!(fs::read(bin_dir.join("dxgi.dll")).unwrap(), b"optiscaler-v077");
        assert!(bin_dir.join("libxess.dll").is_file());
        assert!(bin_dir.join("optiscaler").join("streamline").join("sl.interposer.dll").is_file());
        assert_eq!(
            fs::read(bin_dir.join("optiscaler").join("libxess_fg.dll")).unwrap(),
            b"custom-libxess-fg"
        );
        assert!(temp.path().join("optiscaler").join("streamline").join("sl.interposer.dll").is_file());
        assert!(bin_dir.join("optiscaler").join("plugins").join("OptiPatcher.asi").is_file());
        let plugins = bin_dir.join("optiscaler/plugins");
        assert!(!plugins.join("BabaNeural.asi").exists());
        assert!(!plugins.join("BABANEURAL.LOG").exists());
        assert!(plugins.join("BabaNeural.ini").is_file());
        assert!(!should_skip_package_file(Path::new("optiscaler/plugins/OtherPlugin.asi")));
        assert!(!bin_dir.join("optiscaler/streamline/babaneural.ASI").exists());
        assert!(fs::read_to_string(bin_dir.join(INI_FILE)).unwrap().contains("LoadAsiPlugins=true"));
        let post_install = inspect_game_impl(&game_dir.to_string_lossy()).unwrap();
        assert!(!post_install.fg_plugins_installed);
        assert!(!post_install.mfg_unlocker_installed);
        assert!(!bin_dir.join("setup_windows.bat").exists());

        // Switch proxy to winmm.dll -> restores original dxgi.dll and installs winmm.dll
        let switch_request = OptiInstallRequest {
            exe_path: exe_path.to_string_lossy().into(),
            channel: "local".into(),
            version: "v0.7.7".into(),
            asset_name: None,
            download_url: None,
            local_archive_path: Some(archive_path.to_string_lossy().into()),
            proxy_dll: "winmm.dll".into(),
            config: OptiConfig::default(),
        };
        let res2 = install_optiscaler_impl(temp.path(), &switch_request, None).unwrap();
        assert!(res2.success);
        assert_eq!(fs::read(bin_dir.join("dxgi.dll")).unwrap(), b"original-reshade-dll");
        assert_eq!(fs::read(bin_dir.join("winmm.dll")).unwrap(), b"optiscaler-v077");
        assert!(!plugins.join("BabaNeural.asi").exists());
        assert!(!plugins.join("BABANEURAL.LOG").exists());
        assert!(plugins.join("BabaNeural.ini").is_file());

        // Simulate runtime log file left behind inside optiscaler\custom\FakeMichau\dlssg\
        let xefg_runtime_dir = bin_dir
            .join("optiscaler")
            .join("custom")
            .join("FakeMichau")
            .join("dlssg");
        fs::create_dir_all(&xefg_runtime_dir).unwrap();
        fs::write(xefg_runtime_dir.join("dlssg_to_xefg_intel_is_better.log"), b"runtime-log").unwrap();

        // Uninstall -> removes winmm.dll, libxess.dll, OptiScaler.ini, manifest, and entire optiscaler\
        let unres = uninstall_optiscaler_impl(&exe_path.to_string_lossy()).unwrap();
        assert!(unres.success);
        assert!(!bin_dir.join("winmm.dll").exists());
        assert!(!bin_dir.join("libxess.dll").exists());
        assert!(!bin_dir.join("optiscaler").join("streamline").join("sl.interposer.dll").exists());
        assert!(!bin_dir.join("optiscaler").join("libxess_fg.dll").exists());
        assert!(!bin_dir.join("optiscaler").exists());
        assert!(!bin_dir.join(INI_FILE).exists());
        assert!(!bin_dir.join(MANIFEST_FILE).exists());
        assert_eq!(fs::read(bin_dir.join("dxgi.dll")).unwrap(), b"original-reshade-dll");

        // Simulate unmanaged files left by a previous installer.
        fs::create_dir_all(&plugins).unwrap();
        fs::write(plugins.join("BabaNeural.asi"), b"legacy").unwrap();
        fs::write(plugins.join("BabaNeural.log"), b"log").unwrap();
        for _ in 0..2 {
            install_optiscaler_impl(temp.path(), &switch_request, None).unwrap();
            assert!(!plugins.join("BabaNeural.asi").exists());
            assert!(!plugins.join("BabaNeural.log").exists());
            assert!(plugins.join("OptiPatcher.asi").is_file());
        }
        uninstall_optiscaler_impl(&exe_path.to_string_lossy()).unwrap();
        assert_eq!(fs::read(plugins.join("BabaNeural.asi")).unwrap(), b"legacy");
        assert_eq!(fs::read(plugins.join("BabaNeural.log")).unwrap(), b"log");
    }

    #[test]
    fn mfg_unlocker_renames_dll_to_asi_and_enables_load_asi_plugins() {
        let temp = tempfile::tempdir().unwrap();
        let game_dir = temp.path().join("MfgGame");
        fs::create_dir_all(&game_dir).unwrap();
        let exe_path = game_dir.join("Game.exe");
        fs::write(&exe_path, vec![0u8; 2048]).unwrap();
        fs::write(game_dir.join(INI_FILE), "[Plugins]\r\nLoadAsiPlugins=auto\r\n").unwrap();

        let zip_path = temp.path().join("MFGUnlocker-v1.7.3.zip");
        {
            let file = fs::File::create(&zip_path).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            zip.start_file("MFGUnlocker.dll", SimpleFileOptions::default()).unwrap();
            zip.write_all(b"mfg-unlocker-binary").unwrap();
            zip.finish().unwrap();
        }

        let res = install_mfg_unlocker_from_archive(&game_dir, &zip_path, "v1.7.3").unwrap();
        assert!(res.success);
        let asi = game_dir.join("optiscaler").join("plugins").join("MFGUnlocker.asi");
        assert_eq!(fs::read(&asi).unwrap(), b"mfg-unlocker-binary");
        let ini = fs::read_to_string(game_dir.join(INI_FILE)).unwrap();
        assert!(ini.contains("LoadAsiPlugins=true"));

        let inspected = inspect_game_impl(&game_dir.to_string_lossy()).unwrap();
        assert!(inspected.mfg_unlocker_installed);
        assert_eq!(inspected.mfg_unlocker_version.as_deref(), Some("v1.7.3"));
        assert!(inspected.fg_plugins_installed);
        assert!(inspected.config.load_asi_plugins);

        let unres = uninstall_mfg_unlocker_impl(&exe_path.to_string_lossy()).unwrap();
        assert!(unres.success);
        assert!(!asi.exists());
        assert!(!game_dir.join("optiscaler").join("plugins").join(".mfg-unlocker-version").exists());
        let ini_after = fs::read_to_string(game_dir.join(INI_FILE)).unwrap();
        assert!(ini_after.contains("LoadAsiPlugins=auto"));
    }

    #[test]
    fn xefg_install_and_uninstall_roundtrip() {
        let temp = tempfile::tempdir().unwrap();
        let game_dir = temp.path().join("XeFgGame");
        fs::create_dir_all(&game_dir).unwrap();
        let exe_path = game_dir.join("Game.exe");
        fs::write(&exe_path, vec![0u8; 2048]).unwrap();

        let zip_path = temp.path().join("dlssg-to-xefg-16.zip");
        {
            let file = fs::File::create(&zip_path).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            zip.start_file("custom/dlssg-to-xefg/LICENSE", SimpleFileOptions::default()).unwrap();
            zip.write_all(b"license").unwrap();
            zip.start_file(
                "custom/dlssg-to-xefg/dlssg/dlssg_to_xefg_intel_is_better.dll",
                SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(b"xefg-dll-binary").unwrap();
            zip.finish().unwrap();
        }

        let res = install_xefg_from_archive(&game_dir, &zip_path, "build-16").unwrap();
        assert!(res.success);
        let dll = game_dir
            .join("optiscaler")
            .join("custom")
            .join("FakeMichau")
            .join("dlssg")
            .join("dlssg_to_xefg_intel_is_better.dll");
        assert_eq!(fs::read(&dll).unwrap(), b"xefg-dll-binary");

        let inspected = inspect_game_impl(&game_dir.to_string_lossy()).unwrap();
        assert!(inspected.xefg_installed);
        assert_eq!(inspected.xefg_version.as_deref(), Some("build-16"));
        assert_eq!(
            inspected.xefg_dll_name.as_deref(),
            Some("dlssg_to_xefg_intel_is_better.dll")
        );

        let unres = uninstall_xefg_impl(&exe_path.to_string_lossy()).unwrap();
        assert!(unres.success);
        assert!(!dll.exists());
        assert!(!game_dir.join("optiscaler").join("custom").join("FakeMichau").exists());
    }

    #[test]
    fn cache_info_and_clear_cache_roundtrip() {
        let temp = tempfile::tempdir().unwrap();
        let empty = cache_info_impl(temp.path());
        assert_eq!(empty.bytes, 0);
        assert_eq!(empty.files, 0);

        let opti_root = temp.path().join("optiscaler");
        fs::create_dir_all(opti_root.join("cache")).unwrap();
        fs::create_dir_all(opti_root.join("streamline")).unwrap();
        fs::create_dir_all(opti_root.join("libxess_fg")).unwrap();
        fs::write(opti_root.join("cache").join("releases-nightly.json"), vec![b'a'; 120]).unwrap();
        fs::write(opti_root.join("streamline").join("sl.interposer.dll"), vec![b'b'; 500]).unwrap();
        fs::write(opti_root.join("libxess_fg").join("libxess_fg.dll"), vec![b'c'; 380]).unwrap();

        let backup=opti_root.join("scene-ini-backups/saved.ini");
        fs::create_dir_all(backup.parent().unwrap()).unwrap();
        fs::write(&backup,b"personal").unwrap();
        let info = cache_info_impl(temp.path());
        assert_eq!(info.files, 3);
        assert_eq!(info.bytes, 1000);

        let cleared = clear_cache_impl(temp.path()).unwrap();
        assert_eq!(fs::read(&backup).unwrap(),b"personal");
        assert_eq!(cleared.freed_files, 3);
        assert_eq!(cleared.freed_bytes, 1000);
        assert_eq!(cleared.remaining_files, 0);
        assert_eq!(cleared.remaining_bytes, 0);

        let after = cache_info_impl(temp.path());
        assert_eq!(after.files, 0);
        assert_eq!(after.bytes, 0);
    }

    #[test]
    fn detects_vulkan_game_and_ignores_optiscaler_vk_dlls() {
        let temp = tempfile::tempdir().unwrap();
        let dx_game = temp.path().join("DxGame");
        fs::create_dir_all(dx_game.join("optiscaler")).unwrap();
        fs::write(dx_game.join("DxGame.exe"), vec![0u8; 2048]).unwrap();
        // OptiScaler's own vk DLLs must NOT trigger Vulkan detection
        fs::write(dx_game.join("optiscaler").join("amd_fidelityfx_framegeneration_vk.dll"), b"opti").unwrap();
        fs::write(dx_game.join("optiscaler").join("vulkan-1.dll"), b"opti").unwrap();
        assert!(!detect_vulkan_game(&dx_game, Some(&dx_game.join("DxGame.exe"))));

        let vk_game = temp.path().join("DoomGame");
        fs::create_dir_all(&vk_game).unwrap();
        let vk_exe = vk_game.join("DOOMEternalx64vk.exe");
        fs::write(&vk_exe, vec![0u8; 2048]).unwrap();
        assert!(detect_vulkan_game(&vk_game, Some(&vk_exe)));
    }

    #[test]
    fn parses_steam_url_shortcut_appid() {
        let sample = "[InternetShortcut]\r\nURL=steam://rungameid/3124540\r\nIconIndex=0\r\n";
        assert_eq!(parse_steam_url_appid(sample), Some(3124540));
        assert_eq!(parse_steam_url_appid("URL=https://example.com\n"), None);
    }

    #[test]
    fn deep_upscaler_detection_finds_static_exe_and_blocks_none() {
        let temp = tempfile::tempdir().unwrap();

        // 1. Plain game with NO upscalers (only optiscaler/ junk shouldn't count)
        let plain = temp.path().join("PlainGame");
        fs::create_dir_all(plain.join("optiscaler")).unwrap();
        let plain_exe = plain.join("PlainGame.exe");
        fs::write(&plain_exe, b"MZ plain game binary without upscalers").unwrap();
        fs::write(plain.join("optiscaler").join("libxess.dll"), b"bundled").unwrap();
        assert!(detect_upscalers_deep(&plain, &plain_exe).is_empty());

        // 2. Statically linked FSR 2 inside the .exe (no separate DLL!)
        let static_fsr = temp.path().join("StaticFsrGame");
        fs::create_dir_all(&static_fsr).unwrap();
        let fsr_exe = static_fsr.join("FsrGame.exe");
        fs::write(&fsr_exe, b"MZ ... ffxFsr2ContextCreate ... shader").unwrap();
        assert_eq!(detect_upscalers_deep(&static_fsr, &fsr_exe), vec!["FSR".to_string()]);

        // 3. UE game launched via .lnk pointing deep into Binaries/Win64 while DLSS sits in Plugins/DLSS
        let ue_root = temp.path().join("UnrealGame");
        let ue_bin = ue_root.join("UnrealGame").join("Binaries").join("Win64");
        let ue_dlss = ue_root.join("UnrealGame").join("Plugins").join("DLSS").join("Binaries").join("Win64");
        fs::create_dir_all(ue_root.join("Engine")).unwrap();
        fs::create_dir_all(&ue_bin).unwrap();
        fs::create_dir_all(&ue_dlss).unwrap();
        let ue_exe = ue_bin.join("UnrealGame-Win64-Shipping.exe");
        fs::write(&ue_exe, b"MZ ue shipping binary").unwrap();
        fs::write(ue_dlss.join("nvngx_dlss.dll"), b"dlss").unwrap();
        assert_eq!(detect_upscalers_deep(&ue_exe, &ue_exe), vec!["DLSS".to_string()]);
    }
}

fn shortcut_save_target(shortcut_path: &str) -> Result<(String, Option<u64>, Option<PathBuf>), String> {
    let trimmed = shortcut_path.trim().trim_matches('"');
    let path = Path::new(trimmed);
    if path.is_dir() {
        // Steam's common/<game> root can be several levels above Binaries/Win64.
        let steam_root = path.ancestors().find(|dir| dir.parent().is_some_and(|p|
            p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("common"))
                && p.parent().is_some_and(|apps| apps.file_name().is_some_and(|n| n.eq_ignore_ascii_case("steamapps")))));
        if let Some(root) = steam_root {
            if let Some(game) = crate::steam_library::installed_game_for_path(root) {
                return Ok((game.name, Some(game.appid), Some(root.to_path_buf())));
            }
        }
        let root = steam_root.map(Path::to_path_buf).unwrap_or_else(|| game_root_from_directory(path.to_path_buf()));
        let name = root.file_name().ok_or("Выберите папку игры")?.to_string_lossy().into_owned();
        return Ok((name, None, Some(root)));
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    let fallback_name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Game")
        .trim()
        .to_string();

    let (game_name, appid, game_dir): (String, Option<u64>, Option<PathBuf>) = if ext == "url" {
        let content = fs::read_to_string(path)
            .map_err(|e| format!("Не удалось прочитать ярлык .url: {e}"))?;
        let appid = parse_steam_url_appid(&content);
        let mut resolved_name = fallback_name;
        let mut resolved_dir = None;
        if let Some(id) = appid {
            let steam = crate::luatools::resolve_steam_path(None);
            if let Ok(scan) = crate::steam_library::scan_libraries(steam.as_deref(), None) {
                if let Some(game) = scan.games.into_iter().find(|g| g.appid == id) {
                    if !game.name.trim().is_empty() {
                        resolved_name = game.name;
                    }
                    resolved_dir = Some(PathBuf::from(game.game_dir));
                }
            }
        }
        (resolved_name, appid, resolved_dir)
    } else if ext == "lnk" {
        let target_dir = resolve_lnk_target(path).ok().map(|target| {
            if target.is_file() {
                target.parent().map(Path::to_path_buf).unwrap_or(target)
            } else {
                target
            }
        });
        (fallback_name, None, target_dir)
    } else {
        (
            fallback_name,
            None,
            path.parent().map(Path::to_path_buf),
        )
    };

    Ok((game_name, appid, game_dir))
}
