//! Keep a second copy on a user-selected drive. The destination belongs to
//! this installation and never travels with a restored library.
use super::*;
use serde::Deserialize;
use std::sync::OnceLock;
use std::sync::mpsc::{SyncSender, sync_channel};

const CONFIG: &str = "backup-folder.json";
static COPYING: Mutex<()> = Mutex::new(());

#[derive(Serialize, Deserialize)]
struct Destination {
    folder: PathBuf,
    since: i64,
    // Rotate only the files we published in this folder.
    copies: Vec<i64>,
}

#[derive(Serialize)]
pub struct Status {
    folder: Option<PathBuf>,
    latest: Option<i64>,
    error: Option<String>,
}

#[derive(Default)]
pub struct Worker {
    signal: OnceLock<SyncSender<()>>,
    error: Mutex<Option<String>>,
}

impl Worker {
    pub fn wake(&self) {
        if let Some(signal) = self.signal.get() {
            let _ = signal.try_send(());
        }
    }

    pub fn status(&self, data: &Path) -> Result<Status> {
        let config = read(data)?;
        Ok(Status {
            latest: config.as_ref().and_then(|c| c.copies.last().copied()),
            folder: config.map(|c| c.folder),
            error: self.error.lock().unwrap().clone(),
        })
    }

    pub fn configure(&self, data: &Path, parent: Option<PathBuf>, since: i64) -> Result<()> {
        let _guard = COPYING.lock().unwrap();
        if let Some(parent) = parent {
            ensure!(parent.is_absolute() && parent.is_dir(), "Choose a folder on an available drive.");
            ensure!(!parent.canonicalize()?.starts_with(data.canonicalize()?), "Choose a folder outside AionComics data.");
            let folder = tempfile::Builder::new().prefix("AionComics backups ").tempdir_in(parent)?;
            save(data, &Destination { folder: folder.path().to_owned(), since, copies: Vec::new() })?;
            let _ = folder.keep();
        } else if data.join(CONFIG).try_exists()? {
            fs::remove_file(data.join(CONFIG))?;
        }
        *self.error.lock().unwrap() = None;
        self.wake();
        Ok(())
    }
}

fn read(data: &Path) -> Result<Option<Destination>> {
    match fs::read(data.join(CONFIG)) {
        Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn save(data: &Path, dest: &Destination) -> Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(data)?;
    serde_json::to_writer(&mut tmp, dest)?;
    tmp.as_file().sync_all()?;
    tmp.persist(data.join(CONFIG))?;
    Ok(())
}

fn copy_pending(data: &Path, limit: usize) -> Result<()> {
    let Some(mut dest) = read(data)? else { return Ok(()) };
    // Never recreate a missing folder on a different drive with the same letter.
    ensure!(dest.folder.is_dir(), "Reconnect the drive or choose another folder.");
    let all = list(&dir(data))?;
    // An empty or partially lost local folder must not erase the surviving copies.
    let mut history = all.clone();
    for owned in list(&dest.folder)? {
        if dest.copies.contains(&owned.made_at) && !all.iter().any(|b| b.made_at == owned.made_at) {
            history.push(owned);
        }
    }
    history.sort_by_key(|b| std::cmp::Reverse(b.made_at));
    let kept = timeline::retained(&history, limit);
    for b in all.iter().filter(|b| !b.details.failed && kept.contains(&b.made_at) && b.made_at >= dest.since) {
        let target = dest.folder.join(&b.name);
        if dest.copies.contains(&b.made_at) && target.try_exists()? {
            ensure!(
                target.metadata()?.len() == b.size,
                "The size of {} has changed. Move it out of the backup folder to retry.",
                b.name
            );
            if timeline::read(&target).ok().as_ref() != Some(&b.details) {
                timeline::write(&target, &b.details)?;
            }
            continue;
        }
        export(data, &b.name, &target)?;
        if !dest.copies.contains(&b.made_at) {
            dest.copies.push(b.made_at);
            dest.copies.sort_unstable();
            save(data, &dest)?;
        }
        timeline::write(&target, &b.details)?;
    }
    if kept.is_empty() {
        return Ok(());
    }
    while let Some(index) = dest.copies.iter().position(|t| !kept.contains(t)) {
        let path = dest.folder.join(format!("library-{}.db", dest.copies[index]));
        if path.try_exists()? {
            fs::remove_file(&path)?;
            let _ = fs::remove_file(path.with_extension("json"));
        }
        dest.copies.remove(index);
        save(data, &dest)?;
    }
    Ok(())
}

/// A slow or disconnected drive must never hold the database writer or
/// prevent the next local backup. One queued wake covers a burst of changes.
pub fn start(app: crate::AppHandle, state: crate::Shared) {
    use tauri::Emitter;
    let (tx, rx) = sync_channel(1);
    if state.mirror.signal.set(tx).is_err() {
        return;
    }
    std::thread::spawn(move || {
        loop {
            let limit = keep(&state.read());
            {
                let _guard = COPYING.lock().unwrap();
                let error = copy_pending(&state.data_dir, limit).err().map(crate::err);
                let mut last = state.mirror.error.lock().unwrap();
                if let Some(e) = &error
                    && last.is_none()
                {
                    crate::backup_warning(
                        &app,
                        format!("Couldn't save the second copy. Local backups continue. AionComics will try again in an hour.\n\n{e}"),
                    );
                }
                *last = error;
            }
            let _ = app.emit("backups-changed", ());
            let _ = rx.recv_timeout(std::time::Duration::from_secs(3600));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_drive_retries_and_rotates_only_its_own_files() -> Result<()> {
        let home = tempfile::tempdir()?;
        let data = home.path();
        let drive = tempfile::tempdir()?;
        let worker = Worker::default();
        let conn = db::open(&data.join("library.db"))?;
        let local = dir(data);
        make(&conn, &local, 1)?;
        assert!(worker.configure(data, Some(local.clone()), 2).is_err());
        worker.configure(data, Some(drive.path().to_owned()), 2)?;
        let folder = worker.status(data)?.folder.unwrap();
        let unrelated = folder.join("library-0.db");
        fs::write(&unrelated, "other file")?;
        make(&conn, &local, 2)?;
        copy_pending(data, 2)?;
        assert!(!folder.join("library-1.db").exists());
        assert_eq!(worker.status(data)?.latest, Some(2));
        let offline = drive.path().join("offline");
        fs::rename(&folder, &offline)?;
        make(&conn, &local, 3)?;
        assert!(copy_pending(data, 2).is_err());
        assert!(!folder.exists());
        assert!(local.join("library-3.db").is_file());
        fs::rename(&offline, &folder)?;
        make(&conn, &local, 4)?;
        copy_pending(data, 2)?;
        assert_eq!(worker.status(data)?.latest, Some(4));
        assert!(!folder.join("library-2.db").exists());
        assert_eq!(fs::read_to_string(&unrelated)?, "other file");
        for name in ["library-3.db", "library-4.db"] {
            assert_eq!(fs::read(folder.join(name))?, fs::read(local.join(name))?);
        }
        worker.configure(data, None, 0)?;
        assert!(worker.status(data)?.folder.is_none());
        assert!(folder.join("library-4.db").is_file());
        Ok(())
    }
}
