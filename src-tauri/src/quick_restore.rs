//! Per-game restore for the smart menu. Only the current process owns a preview or undo.
use super::*;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::sync::Mutex;

type ResultOf<T> = Result<T, String>;
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

pub(crate) struct Game {
    pub name: String,
    pub id: Option<u64>,
    pub dir: Option<PathBuf>,
}

fn component_ok(s: &str) -> bool {
    !s.is_empty()
        && !s.ends_with(['.', ' '])
        && !s.contains([':', '/', '\\', '\0'])
        && !matches!(
            s.split('.')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase()
                .as_str(),
            "con" | "nul" | "aux" | "prn" | "com1" | "lpt1"
        )
}

fn safe_path(path: &Path) -> ResultOf<()> {
    if !path.is_absolute()
        || path.components().any(|c| match c {
            std::path::Component::Normal(n) => !component_ok(&n.to_string_lossy()),
            std::path::Component::ParentDir | std::path::Component::CurDir => true,
            _ => false,
        })
    {
        return Err("Недопустимый путь сохранения".into());
    }
    for p in path.ancestors() {
        match fs::symlink_metadata(p) {
            Ok(m) => {
                #[cfg(windows)]
                let link = {
                    use std::os::windows::fs::MetadataExt;
                    m.file_attributes() & 0x400 != 0
                };
                #[cfg(not(windows))]
                let link = m.is_symlink();
                if link {
                    return Err(format!("Ссылка в пути: {}", p.display()));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(err(e)),
        }
    }
    Ok(())
}

impl Game {
    fn accepts(&self, p: &Path) -> bool {
        let id = self
            .id
            .or_else(|| self.dir.as_deref().and_then(read_steam_appid_from_dir))
            .map(|n| n.to_string());
        let keys = build_game_match_keys(&self.name, self.dir.as_deref());
        let mut roots = vec![];
        if let Some(home) = env_path("USERPROFILE") {
            roots.extend([home.join("Documents"), home.join("Saved Games")]);
        }
        if let Some(one) = env_path("OneDrive") {
            roots.push(one.join("Documents"))
        }
        if let Some(local) = env_path("LOCALAPPDATA") {
            if let Some(parent) = local.parent() {
                roots.push(parent.join("LocalLow"))
            }
            roots.push(local)
        }
        if let Some(app) = env_path("APPDATA") {
            roots.push(app)
        }
        for root in roots {
            if let Ok(rel) = p.strip_prefix(&root) {
                let mut parts: Vec<_> = rel.iter().filter_map(OsStr::to_str).collect();
                if parts.iter().any(|n| {
                    matches!(
                        n.to_ascii_lowercase().as_str(),
                        "microsoft" | "windows" | "startup" | "crocodile gena backups"
                    )
                }) {
                    return false;
                }
                if let Some(id) = &id {
                    if parts.len() == 2 && known_emulator_name(parts[0]) && parts[1] == id {
                        return true;
                    }
                }
                if parts.len() >= 3
                    && parts[parts.len() - 2].eq_ignore_ascii_case("saved")
                    && matches!(
                        parts.last().unwrap().to_ascii_lowercase().as_str(),
                        "savegames" | "saves" | "savegame"
                    )
                {
                    parts.truncate(parts.len() - 2);
                }
                if (1..=3).contains(&parts.len())
                    && keys.contains(&normalize_game_token(parts.last().unwrap()))
                {
                    return true;
                }
            }
        }
        let Some(id) = id else { return false };
        for steam in crate::luatools::resolve_steam_path(None)
            .into_iter()
            .chain(env_path("ProgramFiles(x86)").map(|r| r.join("Steam")))
        {
            if let Ok(rel) = p.strip_prefix(steam.join("userdata")) {
                let parts: Vec<_> = rel.iter().filter_map(OsStr::to_str).collect();
                if (parts.len() == 2 || (parts.len() == 3 && parts[2] == "remote"))
                    && parts[0].parse::<u64>().is_ok()
                    && parts[1] == id
                {
                    return true;
                }
            }
        }
        let public = env_path("PUBLIC").map(|v| v.join("Documents"));
        let data = env_path("PROGRAMDATA").map(|v| v.join("Steam"));
        [public, data].into_iter().flatten().any(|root| {
            let Ok(rel) = p.strip_prefix(root) else {
                return false;
            };
            let parts: Vec<_> = rel.iter().filter_map(OsStr::to_str).collect();
            matches!(parts.as_slice(),[vendor,n]|["Steam",vendor,n]
                if *n==id && (known_emulator_name(vendor) || matches!(*vendor,"RLD!"|"Player")))
        })
    }

    pub fn list(&self) -> Vec<Value> {
        let base = game_backup_dir(&self.name);
        if safe_path(&base).is_err() {
            return vec![];
        }
        let mut rows = vec![];
        for entry in fs::read_dir(base).into_iter().flatten().flatten() {
            let path = entry.path();
            if !path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("zip"))
                || !entry.file_type().is_ok_and(|t| t.is_file())
            {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            let date = meta
                .modified()
                .ok()
                .and_then(|v| v.duration_since(UNIX_EPOCH).ok())
                .map(|v| v.as_secs())
                .unwrap_or(0);
            rows.push((date, path, meta.len()));
        }
        rows.sort_by_key(|v| std::cmp::Reverse(v.0));
        rows.into_iter()
            .take(MAX_GAME_BACKUPS)
            .map(|(date, path, size)| {
                let mut count = 0;
                if let Ok(zip) = File::open(&path)
                    .map_err(err)
                    .and_then(|f| zip::ZipArchive::new(f).map_err(err))
                {
                    count = zip
                        .file_names()
                        .filter(|n| n.contains('/') && !n.ends_with('/'))
                        .count()
                }
                json!({"path":path,"date":date,"size":size,"count":count})
            })
            .collect()
    }
}

struct Change {
    target: PathBuf,
    source: Option<PathBuf>,
    before: Option<String>,
    after: Option<String>,
}
struct Plan {
    _stage: Option<tempfile::TempDir>,
    changes: Vec<Change>,
    token: String,
    undo: bool,
    exe: String,
}
static PENDING: Mutex<Option<Plan>> = Mutex::new(None);

pub(crate) fn clear_preview() {
    if let Ok(mut pending) = PENDING.try_lock() {
        pending.take();
    }
}

fn hash(p: &Path) -> ResultOf<Option<String>> {
    let mut f = match File::open(p) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(err(e)),
    };
    let mut h = Sha256::new();
    std::io::copy(&mut f, &mut h).map_err(err)?;
    Ok(Some(format!("{:x}", h.finalize())))
}

fn preview(game: &Game, archive: &Path, exe: &str) -> ResultOf<(Plan, Value)> {
    if !archive
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("zip"))
    {
        return Err("Выберите ZIP-архив сохранений CGS".into());
    }
    let stage = tempfile::tempdir().map_err(err)?;
    let mut zip = zip::ZipArchive::new(File::open(archive).map_err(err)?).map_err(err)?;
    if zip.len() > MAX_RESTORE_FILES {
        return Err("Слишком много файлов".into());
    }
    let manifest: SaveManifest = {
        let mut data = Vec::new();
        zip.by_name(SAVE_MANIFEST_NAME)
            .map_err(|_| "Нет описания сохранений CGS")?
            .take(1024 * 1024)
            .read_to_end(&mut data)
            .map_err(err)?;
        serde_json::from_slice(&data).map_err(err)?
    };
    if manifest.schema_version != 1 || manifest.items.is_empty() || manifest.items.len() > 256 {
        return Err("Неизвестный формат копии".into());
    }
    let mut targets = BTreeMap::new();
    for item in manifest.items {
        let dest =
            expand_portable_path(&item.target).ok_or("Не удалось определить путь сохранений")?;
        if !component_ok(&item.folder)
            || !valid_manifest_folder(&item.folder)
            || !game.accepts(&dest)
        {
            return Err(format!(
                "Путь не соответствует игре «{}»: {}",
                game.name, item.target
            ));
        }
        safe_path(&dest)?;
        if targets.insert(item.folder, (dest, 0usize)).is_some() {
            return Err("Повтор папки в архиве".into());
        }
    }
    let mut total = 0u64;
    let mut changes = BTreeMap::new();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(err)?;
        if f.is_dir() || matches!(f.name(), SAVE_MANIFEST_NAME | "backup-info.txt") {
            continue;
        }
        let (dir, rel) = f.name().split_once('/').ok_or("Некорректный путь в ZIP")?;
        if !rel.split('/').all(component_ok)
            || f.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000)
        {
            return Err("Небезопасный путь в ZIP".into());
        }
        let (root, count) = targets.get_mut(dir).ok_or("Неизвестная папка в архиве")?;
        let target = root.join(rel);
        safe_path(&target)?;
        let ext = target
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        if matches!(
            ext.as_str(),
            "exe"
                | "dll"
                | "asi"
                | "cmd"
                | "bat"
                | "lnk"
                | "ps1"
                | "vbs"
                | "js"
                | "scr"
                | "url"
                | "msi"
                | "hta"
                | "com"
                | "reg"
        ) {
            return Err("Архив содержит исполняемые файлы".into());
        }
        let size = f.size();
        total = total.saturating_add(size);
        if total > MAX_RESTORE_BYTES {
            return Err("Архив превышает 10 ГБ".into());
        }
        let source = stage.path().join(i.to_string());
        let mut out = File::create(&source).map_err(err)?;
        if std::io::copy(&mut f.by_ref().take(size + 1), &mut out).map_err(err)? != size {
            return Err("Ошибка размера файла".into());
        }
        drop(out);
        let change = Change {
            before: hash(&target)?,
            after: hash(&source)?,
            source: Some(source),
            target,
        };
        if changes
            .insert(normalized_path(&change.target), change)
            .is_some()
        {
            return Err("Повтор файла в архиве".into());
        }
        *count += 1;
    }
    if targets.values().any(|(_, n)| *n == 0) {
        return Err("В копии отсутствуют файлы".into());
    }
    let token = stage
        .path()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let folders: Vec<_> = targets.values().map(|(p, _)| p).collect();
    let summary = json!({"token":token,"count":changes.len(),"folders":folders,"size":total,"date":manifest.created_unix,"replace":changes.values().filter(|c|c.before.is_some()).count()});
    Ok((
        Plan {
            _stage: Some(stage),
            changes: changes.into_values().collect(),
            token,
            undo: false,
            exe: exe.into(),
        },
        summary,
    ))
}

fn write_change(change: &Change) -> ResultOf<()> {
    safe_path(&change.target)?;
    if hash(&change.target)? != change.before {
        return Err(format!(
            "Файл изменился после проверки: {}",
            change.target.display()
        ));
    }
    if let Some(src) = &change.source {
        let parent = change.target.parent().ok_or("Нет папки назначения")?;
        fs::create_dir_all(parent).map_err(err)?;
        let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(err)?;
        std::io::copy(&mut File::open(src).map_err(err)?, tmp.as_file_mut()).map_err(err)?;
        tmp.as_file().sync_all().map_err(err)?;
        if hash(tmp.path())? != change.after {
            return Err("Ошибка проверки копии".into());
        }
        tmp.persist(&change.target).map_err(err)?;
    } else if change.before.is_some() {
        fs::remove_file(&change.target).map_err(err)?
    }
    Ok(())
}

fn execute(plan: &Plan, base: &Path, progress: impl Fn(usize, usize)) -> ResultOf<(Plan, PathBuf)> {
    safe_path(base)?;
    fs::create_dir_all(base).map_err(err)?;
    let _lock = tempfile::Builder::new()
        .prefix(".restore-lock")
        .rand_bytes(0)
        .tempfile_in(base)
        .map_err(|_| "Не удалось заблокировать папку восстановления")?;
    let backup = tempfile::Builder::new()
        .prefix(&format!("{}_", format_utc_stamp()))
        .tempdir_in(base)
        .map_err(err)?;
    let mut reverse = Vec::new();
    let mut index = Vec::new();
    for (i, c) in plan.changes.iter().enumerate() {
        safe_path(&c.target)?;
        if hash(&c.target)? != c.before {
            return Err(format!(
                "Прогресс изменился. Повторите проверку: {}",
                c.target.display()
            ));
        }
        let old = if c.before.is_some() {
            let old = backup.path().join(i.to_string());
            fs::copy(&c.target, &old).map_err(err)?;
            if hash(&old)? != c.before {
                return Err("Страховочная копия не прошла проверку".into());
            }
            Some(old)
        } else {
            None
        };
        index.push(json!({"file":old.as_ref().and_then(|v|v.file_name()).map(|s|s.to_string_lossy()),"target":c.target,"originalHash":c.before,"restoredHash":c.after}));
        reverse.push(Change {
            target: c.target.clone(),
            source: old,
            before: c.after.clone(),
            after: c.before.clone(),
        });
        progress(i + 1, plan.changes.len() * 2);
    }
    fs::write(
        backup.path().join("restore.json"),
        serde_json::to_vec_pretty(&index).map_err(err)?,
    )
    .map_err(err)?;
    let saved = backup.keep();
    for (i, c) in plan.changes.iter().enumerate() {
        let result = write_change(c).and_then(|_| {
            if hash(&c.target)? != c.after {
                return Err("Ошибка проверки восстановленного файла".into());
            }
            Ok(())
        });
        if let Err(e) = result {
            let mut failed = false;
            for rev in reverse[..=i].iter().rev() {
                if hash(&rev.target).is_ok_and(|v| v == rev.after) {
                    continue;
                }
                if write_change(rev).is_err() {
                    failed = true
                }
            }
            let status = if failed {
                "Не все файлы удалось вернуть"
            } else {
                "Изменения отменены"
            };
            return Err(format!("{e}\n{status}. Копия: {}", saved.display()));
        }
        progress(plan.changes.len() + i + 1, plan.changes.len() * 2);
    }
    let token = saved.file_name().unwrap().to_string_lossy().into_owned();
    Ok((
        Plan {
            _stage: None,
            changes: reverse,
            token,
            undo: true,
            exe: plan.exe.clone(),
        },
        saved,
    ))
}

pub(crate) fn run(
    game: Game,
    exe: &str,
    action: &str,
    value: &str,
    progress: impl Fn(usize, usize),
) -> ResultOf<Value> {
    let mut pending = PENDING.lock().map_err(|_| "Откройте меню заново")?;
    #[cfg(windows)]
    let check = || -> ResultOf<()> {
        let name = Path::new(exe)
            .file_name()
            .and_then(OsStr::to_str)
            .ok_or("Нет игрового EXE")?;
        if crate::hypervisor::process_name_running(name)? {
            return Err("Закройте игру перед восстановлением".into());
        }
        Ok(())
    };
    #[cfg(not(windows))]
    let check = || -> ResultOf<()> {
        Err("Восстановление через ПКМ доступно в Windows".into())
    };
    check()?;
    if action == "preview" {
        *pending = None;
        let (plan, summary) = preview(&game, Path::new(value), exe)?;
        *pending = Some(plan);
        return Ok(summary);
    }
    let plan = pending
        .as_ref()
        .filter(|p| {
            p.exe == exe && p.token == value && action == if p.undo { "undo" } else { "restore" }
        })
        .ok_or("Проверьте архив заново")?;
    let base = env_path("LOCALAPPDATA")
        .ok_or("Нет LocalAppData")?
        .join("CrocodileGenaStudio/save-restore-backups")
        .join(sanitize_backup_name(&game.name));
    let (undo, saved) = execute(plan, &base, progress)?;
    let summary = json!({"count":plan.changes.len(),"backup":saved,"token":undo.token});
    *pending = if plan.undo { None } else { Some(undo) };
    Ok(summary)
}
#[cfg(test)]
mod tests {
    use super::*;

    fn fake(target: &Path) -> Game {
        Game {
            name: target.file_name().unwrap().to_string_lossy().into(),
            id: None,
            dir: None,
        }
    }

    #[cfg(windows)]
    #[test]
    fn zip_restore_and_undo() {
        // Only ephemeral test files under the current user's local app data.
        let local = env_path("LOCALAPPDATA").unwrap();
        let tmp = tempfile::Builder::new()
            .prefix("CGSRestoreTest")
            .tempdir_in(local)
            .unwrap();
        let root = tmp.path();
        let stage = tempfile::tempdir().unwrap();
        let save = root.join("slot.sav");
        fs::write(&save, b"original").unwrap();
        let src = stage.path().join("01_game");
        fs::create_dir(&src).unwrap();
        fs::write(src.join("slot.sav"), b"restored").unwrap();
        fs::write(src.join("new.sav"), b"extra").unwrap();
        let manifest = SaveManifest {
            schema_version: 1,
            created_unix: 1,
            items: vec![SaveManifestItem {
                folder: "01_game".into(),
                target: portable_path(root),
            }],
        };
        fs::write(
            stage.path().join(SAVE_MANIFEST_NAME),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let archive = scratch.path().join("test.zip");
        create_zip(stage.path(), &archive).unwrap();
        assert!(preview(&fake(Path::new("other-title")), &archive, "game").is_err());
        let (plan, meta) = preview(&fake(root), &archive, "game").unwrap();
        assert_eq!(meta["replace"], 1);
        let base = scratch.path().join("safety");
        let (undo, _) = execute(&plan, &base, |_, _| {}).unwrap();
        assert_eq!(fs::read(&save).unwrap(), b"restored");
        assert!(root.join("new.sav").exists());
        fs::write(&save, b"later").unwrap();
        assert!(execute(&undo, &base, |_, _| {}).is_err());
        assert_eq!(fs::read(&save).unwrap(), b"later");
        fs::write(&save, b"restored").unwrap();
        execute(&undo, &base, |_, _| {}).unwrap();
        assert_eq!(fs::read(&save).unwrap(), b"original");
        assert!(!root.join("new.sav").exists());
        // Simulate a missing staged file after the first write.
        fs::remove_file(plan.changes[1].source.as_ref().unwrap()).unwrap();
        assert!(execute(&plan, &base, |_, _| {}).is_err());
        assert_eq!(fs::read(&save).unwrap(), b"original");
        assert!(!root.join("new.sav").exists());
        fs::write(&archive, b"broken").unwrap();
        assert!(preview(&fake(root), &archive, "game").is_err());
    }

    #[cfg(windows)]
    #[test]
    fn missing_game_dir_can_be_recreated_but_not_shared_roots() {
        let game = fake(Path::new("Titanfall 2"));
        let user = env_path("USERPROFILE").unwrap();
        assert!(game.accepts(&user.join("Documents/Respawn/Titanfall2")));
        assert!(!game.accepts(&user.join("Documents/My games")));
        assert!(!game.accepts(&user.join("Documents/Another Game")));
        assert!(safe_path(&user.join("Documents/../outside")).is_err());
    }

    #[test]
    #[ignore]
    fn local_archive_preview() {
        let game = Game {
            name: std::env::var("CGS_TEST_TITLE").unwrap(),
            id: Some(std::env::var("CGS_TEST_ID").unwrap().parse().unwrap()),
            dir: None,
        };
        let entries = game.list();
        assert!(!entries.is_empty());
        let (_, summary) = preview(
            &game,
            Path::new(entries[0]["path"].as_str().unwrap()),
            "test",
        )
        .unwrap();
        println!("Verified files: {}", summary["count"]);
    }
}
