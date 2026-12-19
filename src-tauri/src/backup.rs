//! Standalone SQLite snapshots. Only complete files are visible to rotation.
//! A restore is staged locally before creating the safety copy, then installed
//! on the next launch, before any other connection opens the library.

pub const PREFERENCE_KEYS: [&str; 6] = ["aion.theme", "aion.motion", "aion.backdrop", "aion.reader", "aion.keys", "aion.fit"];
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result, ensure};
use rusqlite::Connection;
use serde::Serialize;

use crate::db;

pub mod mirror;
pub mod portable;
pub mod recovery;
pub mod selective;
pub mod timeline;
const READY: &str = "restore-ready";

#[cfg(test)]
pub const KEEP: usize = 10;
const EVERY_SECS: i64 = 86_400;
const PENDING: &str = "restore-pending.db";
const LEGACY: &str = "restore-pending";

// Scheduled copies have their own connection and can race manual snapshots.
static WRITER: Mutex<()> = Mutex::new(());

pub fn keep(conn: &Connection) -> usize {
    db::get_setting(conn, "backups_keep").ok().flatten().and_then(|v| v.parse().ok()).unwrap_or(0)
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Backup {
    pub name: String,
    pub made_at: i64,
    pub size: u64,
    #[serde(flatten)]
    pub details: timeline::Details,
}

pub fn dir(data_dir: &Path) -> PathBuf {
    data_dir.join("backups")
}

fn timestamp(name: &str) -> Option<i64> {
    let digits = name.strip_prefix("library-")?.strip_suffix(".db")?;
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

pub fn list(dir: &Path) -> Result<Vec<Backup>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let mut out = Vec::new();
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(made_at) = timestamp(&name)
            && entry.file_type()?.is_file()
        {
            out.push(Backup {
                name,
                made_at,
                size: entry.metadata()?.len(),
                details: timeline::read(&entry.path()).unwrap_or_else(|_| timeline::unreadable()),
            });
        }
    }
    out.sort_by_key(|b| std::cmp::Reverse(b.made_at));
    Ok(out)
}

pub fn local(data: &Path, name: &str) -> Result<PathBuf> {
    ensure!(timestamp(name).is_some(), "Choose a library backup.");
    let path = dir(data).join(name);
    ensure!(path.symlink_metadata().is_ok_and(|m| m.is_file()), "This backup is no longer available.");
    Ok(path)
}

fn verify(path: &Path) -> Result<()> {
    ensure!(path.metadata()?.len() > 0, "This backup is empty.");
    let conn = db::open_readonly(path)?;
    let result: String = conn.query_row("PRAGMA integrity_check(1)", [], |r| r.get(0))?;
    ensure!(result == "ok", "The backup failed its integrity check. {result}");
    let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    ensure!((0..=db::SCHEMA_VERSION as i64).contains(&version), "Update AionComics before restoring this backup.");
    // Check the original tables before migrations can create an empty library.
    conn.prepare(
        "SELECT settings.key, settings.value, comics.rel_path, comics.current_page,
                  series.collection_id, collections.name FROM settings, comics, series, collections LIMIT 0",
    )
    .context("This file isn't an AionComics library.")?;
    if version == db::SCHEMA_VERSION as i64 {
        db::check_backup_schema(&conn)?;
    }
    Ok(())
}

fn sync(path: &Path) -> Result<()> {
    File::options().write(true).open(path)?.sync_all()?;
    Ok(())
}

pub fn make(conn: &Connection, dir: &Path, now: i64) -> Result<Backup> {
    create(conn, dir, now, "Manual")
}

pub fn create(conn: &Connection, dir: &Path, now: i64, reason: &str) -> Result<Backup> {
    let _guard = WRITER.lock().unwrap();
    let saved = snapshot(conn, dir, now, reason)?;
    prune(dir, keep(conn))?;
    Ok(saved)
}

fn snapshot(conn: &Connection, dir: &Path, now: i64, reason: &str) -> Result<Backup> {
    fs::create_dir_all(dir)?;
    let temp = tempfile::tempdir_in(dir)?;
    let path = temp.path().join("snapshot.db");
    conn.execute("VACUUM INTO ?1", [path.to_string_lossy()])?;
    verify(&path)?;
    sync(&path)?;
    let size = path.metadata()?.len();
    let mut at = now;
    while dir.join(format!("library-{at}.db")).try_exists()? {
        at += 1;
    }
    let name = format!("library-{at}.db");
    let details = timeline::Details {
        reason: reason.into(),
        counts: Some(timeline::counts(&db::open_readonly(&path)?)?),
        verified_at: Some(now),
        ..Default::default()
    };
    timeline::write(&dir.join(&name), &details)?;
    fs::rename(path, dir.join(&name))?;
    Ok(Backup { name, made_at: at, size, details })
}

pub fn prune(dir: &Path, limit: usize) -> Result<()> {
    let all = list(dir)?;
    let kept = timeline::retained(&all, limit);
    for old in all.into_iter().filter(|b| !kept.contains(&b.made_at)) {
        let meta = dir.join(&old.name).with_extension("json");
        fs::remove_file(dir.join(old.name)).context("Backup saved, but an older copy couldn't be removed.")?;
        let _ = fs::remove_file(meta);
    }
    Ok(())
}

pub fn due(dir: &Path, now: i64) -> Result<bool> {
    Ok(list(dir)?.iter().find(|b| !b.details.failed).is_none_or(|b| now - b.made_at >= EVERY_SECS))
}

fn copy_to(src: &Path, dest: &Path) -> Result<()> {
    let mut out = File::create_new(dest)?;
    std::io::copy(&mut File::open(src)?, &mut out)?;
    out.sync_all()?;
    Ok(())
}

/// Verify the bytes on the destination volume before publishing a new file.
/// Exports may never replace an existing database, including the live one.
pub fn export(data: &Path, name: &str, dest: &Path) -> Result<()> {
    let src = local(data, name)?;
    ensure!(dest.is_absolute() && dest.extension().is_some_and(|e| e.eq_ignore_ascii_case("db")), "Choose a .db file.");
    ensure!(!dest.try_exists()?, "That file already exists. Choose a new name.");
    let parent = dest.parent().context("Choose a destination folder.")?;
    ensure!(!parent.canonicalize()?.starts_with(data.canonicalize()?), "Choose a folder outside AionComics data.");
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    std::io::copy(&mut File::open(src)?, &mut tmp)?;
    tmp.as_file().sync_all()?;
    let path = tmp.into_temp_path();
    verify(&path)?;
    path.persist_noclobber(dest)?;
    Ok(())
}

pub fn external_source(data: &Path, path: PathBuf) -> Result<PathBuf> {
    ensure!(
        path.is_absolute() && path.is_file() && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("db")),
        "Choose a .db backup file."
    );
    ensure!(
        !data.join("library.db").exists() || path.canonicalize()? != data.join("library.db").canonicalize()?,
        "Choose a backup instead of the open library."
    );
    for suffix in ["-wal", "-journal"] {
        let mut log = path.as_os_str().to_owned();
        log.push(suffix);
        ensure!(!Path::new(&log).try_exists()?, "Choose a standalone backup. This database has a separate write log.");
    }
    Ok(path)
}

#[cfg(test)]
fn schedule(conn: &Connection, data: &Path, src: &Path, now: i64, restart: impl FnOnce() -> Result<()>) -> Result<()> {
    let temp = tempfile::tempdir_in(data)?;
    copy_to(src, &temp.path().join("library.db"))?;
    publish(Some(conn), data, &temp, None, now, restart)
}

/// Publish all restore inputs in a single rename, after the safety copy is complete.
pub fn publish(
    conn: Option<&Connection>,
    data: &Path,
    temp: &tempfile::TempDir,
    selection: Option<&selective::Selection>,
    now: i64,
    restart: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let _guard = WRITER.lock().unwrap();
    ensure!(!pending(data), "A restore is already waiting. Restart AionComics.");
    let staged = temp.path().join("library.db");
    verify(&staged)?;
    let mut partial = None;
    if let Some(c) = conn {
        let saved = snapshot(c, &dir(data), now, "Before restore")?;
        if let Some(sel) = selection {
            let merged = tempfile::tempdir_in(data)?;
            let target = merged.path().join("library.db");
            copy_to(&dir(data).join(saved.name), &target)?;
            selective::merge(&target, &staged, sel)?;
            sync(&target)?;
            fs::write(merged.path().join("partial"), [])?;
            partial = Some(merged);
        }
    } else {
        ensure!(selection.is_none(), "Recovery requires a full restore.");
        fs::write(temp.path().join("recovery"), [])?;
    }
    sync(&staged)?;
    let ready = data.join(READY);
    let prepared = partial.as_ref().unwrap_or(temp);
    fs::rename(prepared.path(), &ready)?;
    if let Err(e) = restart() {
        fs::rename(ready, prepared.path())?;
        return Err(e);
    }
    Ok(())
}

pub fn pending(data: &Path) -> bool {
    data.join(READY).exists() || data.join(PENDING).exists() || data.join(LEGACY).exists()
}

/// Close a WAL left by an interrupted shutdown through SQLite. Never discard
/// uncheckpointed changes if the replacement subsequently fails.
fn close_journal(db_path: &Path) -> Result<()> {
    let sides = ["db-wal", "db-shm", "db-journal"].map(|ext| db_path.with_extension(ext));
    if sides.iter().any(|p| p.try_exists().unwrap_or(true)) {
        let conn = Connection::open_with_flags(db_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        let busy: i64 = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?;
        conn.close().map_err(|(_, e)| e)?;
        ensure!(
            busy == 0 && !sides.iter().any(|p| p.try_exists().unwrap_or(true)),
            "Close other windows using the library and try again."
        );
    }
    Ok(())
}

#[cfg(test)]
fn apply_pending(data: &Path, db_path: &Path) -> Result<bool> {
    install(data, db_path, &data.join("thumbs"))
}

pub fn install(data: &Path, db_path: &Path, thumbs: &Path) -> Result<bool> {
    if !pending(data) {
        return Ok(false);
    }
    let temp = tempfile::tempdir_in(data)?;
    let bundle = temp.path().join("bundle");
    let staged = if data.join(READY).try_exists()? {
        fs::rename(data.join(READY), &bundle)?;
        bundle.join("library.db")
    } else {
        // Consume requests left by earlier versions once, even if validation fails.
        let legacy = temp.path().join("library.db");
        if data.join(PENDING).try_exists()? {
            fs::rename(data.join(PENDING), &legacy)?;
        } else {
            let marker = data.join(LEGACY);
            let name = fs::read_to_string(&marker)?;
            fs::remove_file(marker)?;
            copy_to(&local(data, name.trim())?, &legacy)?;
        }
        legacy
    };
    verify(&staged)?;
    let conn = db::open(&staged)?;
    db::check_backup_schema(&conn)?;
    // Old jobs must never clean up temporary files from the current library.
    conn.execute("UPDATE jobs SET part=NULL WHERE part IS NOT NULL", [])?;
    let mode: String = conn.query_row("PRAGMA journal_mode=DELETE", [], |r| r.get(0))?;
    ensure!(mode == "delete", "Couldn't finish preparing the backup.");
    conn.close().map_err(|(_, e)| e)?;
    sync(&staged)?;
    if bundle.join("recovery").exists() {
        recovery::replace_damaged(data, db_path, &staged)?;
    } else {
        close_journal(db_path)?;
        fs::rename(&staged, db_path)?;
    }
    if !bundle.join("partial").exists() {
        crate::clear_restored_thumbnails(thumbs);
        for sub in ["", "prints"] {
            let dest = thumbs.join(sub);
            let _ = fs::create_dir_all(&dest);
            for entry in fs::read_dir(bundle.join("thumbs").join(sub)).into_iter().flatten().flatten() {
                let name = entry.file_name();
                if name.to_str().and_then(|s| s.strip_suffix(".jpg")).is_some_and(|id| id.parse::<u64>().is_ok()) {
                    let _ = fs::copy(entry.path(), dest.join(name));
                }
            }
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library(data: &Path, value: &str) -> Connection {
        let conn = db::open(&data.join("library.db")).unwrap();
        db::set_setting(&conn, "test", value).unwrap();
        conn
    }

    fn value(path: &Path) -> String {
        db::get_setting(&db::open_readonly(path).unwrap(), "test").unwrap().unwrap()
    }

    #[test]
    fn exported_backup_restores_after_the_drive_is_removed() -> Result<()> {
        let home = tempfile::tempdir()?;
        let data = home.path();
        let drive = tempfile::tempdir()?;
        let dest = drive.path().join("Reading history.db");
        let live = data.join("library.db");
        let conn = library(data, "exported");
        let saved = make(&conn, &dir(data), 1)?;
        assert!(external_source(data, live.clone()).is_err());
        assert!(export(data, &saved.name, &data.join("restore-pending.db")).is_err());
        assert!(export(data, "../library-1.db", &dest).is_err());
        export(data, &saved.name, &dest)?;
        assert!(export(data, &saved.name, &dest).is_err());
        db::set_setting(&conn, "test", "current")?;
        let src = external_source(data, dest)?;
        schedule(&conn, data, &src, 2, || Ok(()))?;
        drive.close()?;
        drop(conn);
        assert!(apply_pending(data, &live)?);
        assert_eq!(value(&live), "exported");
        assert_eq!(value(&dir(data).join("library-2.db")), "current");
        Ok(())
    }

    #[test]
    fn oldest_at_capacity_restores_and_can_be_undone() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let data = temp.path();
        let live = data.join("library.db");
        let dir = dir(data);
        let conn = library(data, "oldest");
        db::set_setting(&conn, "backups_keep", "10")?;
        assert!(due(&dir, 1000)?);
        let first = make(&conn, &dir, 1000)?;
        assert!(!due(&dir, 1000 + EVERY_SECS - 1)?);
        assert!(due(&dir, 1000 + EVERY_SECS)?);
        db::set_setting(&conn, "test", "later")?;
        for _ in 1..KEEP {
            make(&conn, &dir, 1000)?;
        }
        let source = local(data, &first.name)?;
        db::set_setting(&conn, "test", "current")?;
        schedule(&conn, data, &source, 2000, || Ok(()))?;
        drop(conn);
        assert!(source.exists());
        assert!(apply_pending(data, &live)?);
        prune(&dir, KEEP)?;
        assert!(!source.exists());
        let kept = list(&dir)?;
        assert_eq!(kept.len(), KEEP);
        let safety = dir.join(&kept[0].name);
        assert_eq!(value(&safety), "current");
        assert_eq!(value(&live), "oldest");
        assert!(!apply_pending(data, &live)?);
        schedule(&db::open(&live)?, data, &safety, 2001, || Ok(()))?;
        assert!(apply_pending(data, &live)?);
        assert_eq!(value(&live), "current");
        Ok(())
    }

    #[test]
    fn reject_invalid_sources_before_rotation() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let data = temp.path();
        let conn = library(data, "current");
        let src = data.join("bad.db");
        assert!(local(data, "../library-1.db").is_err());
        for contents in ["", "not a database"] {
            fs::write(&src, contents)?;
            assert!(schedule(&conn, data, &src, 1, || panic!()).is_err());
        }
        fs::remove_file(&src)?;
        Connection::open(&src)?.execute_batch("CREATE TABLE t(v TEXT)")?;
        assert!(schedule(&conn, data, &src, 1, || panic!()).is_err());
        assert!(list(&dir(data))?.is_empty());
        assert!(!pending(data));
        Ok(())
    }

    #[test]
    fn restart_failure_and_damaged_staging_keep_live_library() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let data = temp.path();
        let live = data.join("library.db");
        let conn = library(data, "past");
        db::set_setting(&conn, "backups_keep", "1")?;
        let src = dir(data).join(make(&conn, &dir(data), 1)?.name);
        db::set_setting(&conn, "test", "current")?;
        assert!(schedule(&conn, data, &src, 2, || anyhow::bail!("restart failed")).is_err());
        assert!(!pending(data));
        assert_eq!(value(&src), "past");
        schedule(&conn, data, &src, 3, || Ok(()))?;
        drop(conn);
        fs::write(data.join(READY).join("library.db"), "truncated")?;
        assert!(apply_pending(data, &live).is_err());
        assert_eq!(value(&live), "current");
        assert!(!pending(data));
        Ok(())
    }

    #[test]
    fn busy_wal_and_invalid_legacy_request_leave_library_untouched() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let data = temp.path();
        let live = data.join("library.db");
        let conn = library(data, "old");
        let backup = make(&conn, &dir(data), 10)?;
        db::set_setting(&conn, "test", "in WAL")?;
        fs::write(data.join(LEGACY), "../library-1.db")?;
        assert!(apply_pending(data, &live).is_err());
        fs::write(data.join(LEGACY), &backup.name)?;
        assert!(apply_pending(data, &live).is_err());
        assert_eq!(value(&live), "in WAL");
        drop(conn);
        fs::write(data.join(LEGACY), &backup.name)?;
        assert!(apply_pending(data, &live)?);
        assert_eq!(value(&live), "old");
        Ok(())
    }

    #[test]
    fn restored_covers_are_rebuilt_without_removing_other_files() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let thumbs = temp.path();
        fs::create_dir(thumbs.join("prints"))?;
        fs::create_dir(thumbs.join("resume"))?;
        let cached = ["42.jpg", "prints/42.jpg", "resume/42-2.jpg"];
        for name in cached {
            fs::write(thumbs.join(name), "old cover")?;
        }
        fs::write(thumbs.join("library-42.db"), "other")?;
        crate::clear_restored_thumbnails(thumbs);
        assert!(cached.iter().all(|name| !thumbs.join(name).exists()));
        assert!(thumbs.join("library-42.db").exists());
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn failed_atomic_rename_preserves_original_bytes() -> Result<()> {
        use std::os::windows::fs::OpenOptionsExt;
        let temp = tempfile::tempdir()?;
        let data = temp.path();
        let live = data.join("library.db");
        let conn = library(data, "past");
        let src = dir(data).join(make(&conn, &dir(data), 1)?.name);
        db::set_setting(&conn, "test", "current")?;
        schedule(&conn, data, &src, 2, || Ok(()))?;
        drop(conn);
        let original = fs::read(&live)?;
        let lock = File::options().read(true).share_mode(0).open(&live)?;
        assert!(apply_pending(data, &live).is_err());
        drop(lock);
        assert_eq!(fs::read(&live)?, original);
        assert_eq!(value(&live), "current");
        assert!(!pending(data));
        Ok(())
    }

    #[test]
    fn missing_table_fails_before_replacement() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let data = temp.path();
        let conn = library(data, "current");
        let backup = make(&conn, &dir(data), 1)?;
        drop(conn);
        let damaged = dir(data).join(&backup.name);
        Connection::open(&damaged)?.execute_batch("DROP TABLE bookmarks")?;
        fs::write(data.join(LEGACY), &backup.name)?;
        assert!(apply_pending(data, &data.join("library.db")).is_err());
        assert_eq!(value(&data.join("library.db")), "current");
        Ok(())
    }
}
