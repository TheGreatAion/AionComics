use super::*;
use crate::{AppHandle, CmdResult, Shared, State, err, scan};
use std::sync::atomic::{AtomicUsize, Ordering};
use tauri::Manager;

pub struct Recovery {
    pub data: PathBuf,
    pub failure: Option<String>,
    prepared: Mutex<Option<Prepared>>,
}

struct Prepared {
    temp: tempfile::TempDir,
    token: usize,
    comparison: Option<selective::Comparison>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    token: usize,
    source: String,
    backup: timeline::Counts,
    comparison: Option<selective::Comparison>,
    root: Option<String>,
    artwork: usize,
    preferences: bool,
}

impl Recovery {
    pub fn new(data: PathBuf, failure: Option<String>) -> Self {
        Self { data, failure, prepared: Mutex::default() }
    }

    fn prepare(&self, name: Option<String>, path: Option<PathBuf>, password: String) -> Result<Preview> {
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        let mut slot = self.prepared.lock().unwrap();
        *slot = None;
        let temp = tempfile::tempdir_in(&self.data)?;
        let db = temp.path().join("library.db");
        let mut artwork = 0;
        let source = match (name.clone(), path) {
            (Some(name), None) => {
                let path = local(&self.data, &name)?;
                copy_to(&path, &db)?;
                name
            }
            (None, Some(path)) => {
                ensure!(path.is_absolute() && path.is_file(), "Choose a backup file.");
                if path.extension().is_some_and(|v| v.eq_ignore_ascii_case("aionbackup")) {
                    artwork = portable::unpack(&path, temp.path(), password)?;
                } else {
                    copy_to(&external_source(&self.data, path.clone())?, &db)?;
                }
                path.display().to_string()
            }
            _ => anyhow::bail!("Choose one backup."),
        };
        if let Err(e) = verify(&db) {
            if let Some(name) = &name {
                let _ = timeline::checked(&self.data, name, None);
            }
            return Err(e);
        }
        let c = db::open(&db)?;
        db::check_backup_schema(&c)?;
        let root = db::get_setting(&c, "library_root")?;
        let preferences = db::get_setting(&c, selective::PREFS)?.is_some();
        let backup = timeline::counts(&c)?;
        if let Some(name) = &name {
            let _ = timeline::checked(&self.data, name, Some(backup.clone()));
        }
        c.execute_batch("PRAGMA journal_mode=DELETE")?;
        c.close().map_err(|(_, e)| e)?;
        let comparison = if self.failure.is_none() { Some(selective::compare(&self.data.join("library.db"), &db)?) } else { None };
        let token = NEXT.fetch_add(1, Ordering::Relaxed);
        *slot = Some(Prepared { temp, token, comparison: comparison.clone() });
        Ok(Preview { token, source, backup, comparison, root, artwork, preferences })
    }
}

#[tauri::command(async)]
pub fn preview_backup(
    state: State<Recovery>,
    name: Option<String>,
    path: Option<PathBuf>,
    password: Option<String>,
) -> CmdResult<Preview> {
    state.prepare(name, path, password.unwrap_or_default()).map_err(err)
}

#[tauri::command(async)]
pub fn cancel_preview(state: State<Recovery>, token: usize) {
    let mut slot = state.prepared.lock().unwrap();
    if slot.as_ref().is_some_and(|p| p.token == token) {
        *slot = None;
    }
}

#[tauri::command(async)]
pub fn recovery_info(state: State<Recovery>) -> CmdResult<(String, Vec<Backup>)> {
    Ok((state.failure.clone().unwrap_or_default(), list(&dir(&state.data)).map_err(err)?))
}

#[tauri::command(async)]
pub fn latest_verified(state: State<Recovery>) -> CmdResult<Preview> {
    for b in list(&dir(&state.data)).map_err(err)? {
        if let Ok(preview) = state.prepare(Some(b.name), None, String::new()) {
            return Ok(preview);
        }
    }
    Err("No usable local backups found. Choose a backup file.".into())
}

#[tauri::command(async)]
pub fn restore_backup(
    app: AppHandle,
    state: State<Recovery>,
    token: usize,
    selection: Option<selective::Selection>,
    root: Option<PathBuf>,
) -> CmdResult<()> {
    let result = (|| -> Result<()> {
        let mut slot = state.prepared.lock().unwrap();
        let p = slot.as_ref().filter(|p| p.token == token).context("Preview this backup again.")?;
        let db = p.temp.path().join("library.db");
        let shared = app.try_state::<Shared>();
        ensure!(shared.is_some() == state.failure.is_none(), "Restart AionComics and try again.");
        if let Some(s) = &shared {
            ensure!(
                !s.jobs.busy.load(Ordering::SeqCst) && !s.scanning.load(Ordering::SeqCst),
                "Wait for the scan or file job to finish."
            );
            ensure!(
                p.comparison.as_ref() == Some(&selective::compare(&s.db_path, &db)?),
                "Your library changed. Preview this backup again."
            );
        }
        if let Some(root) = root {
            ensure!(selection.is_none() && root.is_absolute() && root.is_dir(), "Choose the folder containing your comics.");
            let c = Connection::open(&db)?;
            db::set_setting(&c, "library_root", &root.to_string_lossy())?;
            c.execute_batch(
                "DELETE FROM settings WHERE key IN ('library_drive','new_root','yac_write_back');DELETE FROM yac_outbox;",
            )?;
        }
        let conn = shared.as_ref().map(|s| s.conn.lock().unwrap());
        publish(conn.as_deref(), &state.data, &p.temp, selection.as_ref(), scan::now(), crate::system::relaunch)?;
        *slot = None;
        Ok(())
    })();
    result.map_err(err)?;
    app.exit(0);
    Ok(())
}

/// A damaged library may be impossible to open for VACUUM. Keep the original
/// and every journal together before detaching any of them.
pub fn replace_damaged(data: &Path, db: &Path, staged: &Path) -> Result<()> {
    let temp = tempfile::Builder::new().prefix("Damaged library ").tempdir_in(data)?;
    let mut sides = Vec::new();
    for ext in ["db", "db-wal", "db-shm", "db-journal"] {
        let path = db.with_extension(ext);
        if !path.try_exists()? {
            continue;
        }
        let target = temp.path().join(path.file_name().unwrap());
        copy_to(&path, &target)?;
        if ext != "db" {
            sides.push(path);
        }
    }
    let saved = temp.keep();
    let replacement = (|| -> Result<()> {
        for side in &sides {
            fs::remove_file(side)?;
        }
        fs::rename(staged, db)?;
        Ok(())
    })();
    if replacement.is_err() {
        for side in &sides {
            if !side.try_exists()? {
                copy_to(&saved.join(side.file_name().unwrap()), side)?;
            }
        }
    }
    replacement
}

#[test]
fn selective_restore_is_staged_and_reversible() -> Result<()> {
    let home = tempfile::tempdir()?;
    let d = home.path();
    let live = d.join("library.db");
    let conn = db::open(&live)?;
    db::set_setting(&conn, selective::PREFS, "old")?;
    let b = make(&conn, &dir(d), 1)?;
    db::set_setting(&conn, selective::PREFS, "current")?;
    db::set_setting(&conn, "library_root", "current root")?;
    let state = Recovery::new(d.into(), None);
    state.prepare(Some(b.name), None, String::new())?;
    let slot = state.prepared.lock().unwrap();
    let temp = &slot.as_ref().unwrap().temp;
    let sel = selective::Selection { preferences: true, ..Default::default() };
    assert!(publish(Some(&conn), d, temp, Some(&sel), 2, || anyhow::bail!("restart failed")).is_err());
    assert!(!pending(d));
    publish(Some(&conn), d, temp, Some(&sel), 3, || Ok(()))?;
    drop(conn);
    assert!(apply_pending(d, &live)?);
    let c = db::open_readonly(&live)?;
    assert_eq!(db::get_setting(&c, selective::PREFS)?.as_deref(), Some("old"));
    assert_eq!(db::get_setting(&c, "library_root")?.as_deref(), Some("current root"));
    let undo = db::open_readonly(&dir(d).join("library-3.db"))?;
    assert_eq!(db::get_setting(&undo, selective::PREFS)?.as_deref(), Some("current"));
    Ok(())
}

#[test]
fn recovery_finds_older_snapshot_and_keeps_original() -> Result<()> {
    let home = tempfile::tempdir()?;
    let d = home.path();
    let live = d.join("library.db");
    make(&db::open(&live)?, &dir(d), 10)?;
    fs::write(dir(d).join("library-11.db"), "damaged")?;
    fs::write(&live, "original")?;
    fs::write(live.with_extension("db-wal"), "journal")?;
    let state = Recovery::new(d.into(), Some("damaged".into()));
    assert!(state.prepare(Some("library-11.db".into()), None, String::new()).is_err());
    assert!(list(&dir(d))?[0].details.failed);
    let preview = state.prepare(Some("library-10.db".into()), None, String::new())?;
    assert!(preview.comparison.is_none());
    let slot = state.prepared.lock().unwrap();
    publish(None, d, &slot.as_ref().unwrap().temp, None, 20, || Ok(()))?;
    assert!(apply_pending(d, &live)?);
    verify(&live)?;
    let saved = fs::read_dir(d)?.flatten().find(|e| e.file_name().to_string_lossy().starts_with("Damaged library ")).unwrap().path();
    assert_eq!(fs::read(saved.join("library.db"))?, b"original");
    assert_eq!(fs::read(saved.join("library.db-wal"))?, b"journal");
    Ok(())
}
