//! File work as jobs: adding, deleting, moving and putting back, one at a time so they never fight
//! over the drive. Each job is written down before it starts and after every book, so a crash or a
//! closed window leaves nothing half done that can't be told apart: on the next start the one
//! unfinished file is cleaned up and the job waits for you to carry on or let it go.
//!
//! Every change itself goes through files.rs, and is written in the file log you can read (and
//! undo from) in Settings.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Condvar, Mutex};

use anyhow::{bail, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use crate::files;
use crate::intake::Source;
use crate::Shared;

pub fn migrate(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS jobs(
           id INTEGER PRIMARY KEY,
           kind TEXT NOT NULL,
           title TEXT NOT NULL,
           state TEXT NOT NULL,
           note TEXT,
           created INTEGER NOT NULL,
           finished INTEGER,
           spec TEXT NOT NULL,
           done INTEGER NOT NULL DEFAULT 0,
           total INTEGER NOT NULL DEFAULT 0,
           total_bytes INTEGER NOT NULL DEFAULT 0,
           part TEXT,
           result TEXT
         );
         CREATE TABLE IF NOT EXISTS file_log(
           id INTEGER PRIMARY KEY,
           at INTEGER NOT NULL,
           job INTEGER,
           action TEXT NOT NULL,
           path TEXT NOT NULL,
           from_path TEXT,
           size INTEGER,
           books TEXT,
           undone INTEGER NOT NULL DEFAULT 0
         );
         CREATE INDEX IF NOT EXISTS file_log_at ON file_log(at);",
    )?;
    Ok(())
}

// ---------- what a job is ----------

/// One book to add.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct AddItem {
    pub from: Source,
    /// Where it goes, inside the comics folder.
    pub dest: String,
    pub size: u64,
    /// Put the file already at `dest` in the Recycle Bin and this one in its place.
    pub replace: bool,
    /// The dropped file or folder it came from, for putting originals in the Recycle Bin after.
    pub origin: String,
    /// An older version of this book in the library (another file, the same number): once this one
    /// is in, that file goes to the Recycle Bin and its book carries on as this one.
    #[serde(default)]
    pub old: Option<i64>,
}

/// One book or series folder to move, inside the comics folder.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct MoveItem {
    pub book: Option<i64>,
    pub series: Option<i64>,
    pub from: String,
    pub to: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Spec {
    Add { items: Vec<AddItem>, originals: Vec<String> },
    Delete { books: Vec<i64>, files: Vec<String>, folders: Vec<String>, bytes: u64 },
    Move { items: Vec<MoveItem>, folders: Vec<String> },
    /// `job`: everything that job did, worked out when the undo starts (that job is stopped first,
    /// so what it does up to then is all put back).
    Undo {
        log: Vec<i64>,
        #[serde(default)]
        job: Option<i64>,
    },
}

impl Spec {
    fn total(&self) -> usize {
        match self {
            Spec::Add { items, .. } => items.len(),
            Spec::Delete { files, .. } => files.len(),
            Spec::Move { items, .. } => items.len(),
            Spec::Undo { log, .. } => log.len(),
        }
    }
    fn kind(&self) -> &'static str {
        match self {
            Spec::Add { .. } => "add",
            Spec::Delete { .. } => "delete",
            Spec::Move { .. } => "move",
            Spec::Undo { .. } => "undo",
        }
    }
}

/// Something about one book: why it was left out or failed.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub name: String,
    pub why: String,
    /// Where it is, to show it.
    pub path: Option<String>,
    /// Which item of the job, to try it again.
    pub item: Option<usize>,
}

/// How a job went.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub added: usize,
    pub moved: usize,
    pub binned: usize,
    pub restored: usize,
    pub originals_binned: usize,
    /// Files replaced by the books added: older versions, or ones of the same name.
    #[serde(default)]
    pub replaced: usize,
    pub skipped: Vec<Note>,
    pub failed: Vec<Note>,
    /// The series the books went into, for the summary.
    pub places: Vec<String>,
    /// The same, as folders inside the comics folder ("DC/Saga"), to open them.
    #[serde(default)]
    pub folders: Vec<String>,
    /// How many books went into each of those folders.
    #[serde(default)]
    pub counts: Vec<usize>,
    /// Its entries in the file log, for Undo.
    pub log: Vec<i64>,
}

impl Outcome {
    /// One more book into `folder`.
    fn went(&mut self, folder: String) {
        match self.folders.iter().position(|f| *f == folder) {
            Some(i) => {
                if let Some(n) = self.counts.get_mut(i) {
                    *n += 1;
                }
            }
            None => {
                self.places.push(folder.replace('/', " › "));
                self.folders.push(folder);
                self.counts.push(1);
            }
        }
    }
}

/// A job as the activity panel shows it.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub id: i64,
    pub kind: String,
    pub title: String,
    /// "queued", "running", "paused", "waiting", "stopped" (the app closed during it), "done",
    /// "failed" or "cancelled".
    pub state: String,
    /// Why it's paused or waiting ("drive", "space", "you", "other-window"), or why it failed.
    pub note: Option<String>,
    pub created: i64,
    pub finished: Option<i64>,
    pub done: usize,
    pub total: usize,
    pub total_bytes: u64,
    pub outcome: Outcome,
    /// For a delete: the books, so Undo can say what comes back.
    pub can_undo: bool,
}

// ---------- the queue ----------

/// How the window steers the job that's running.
#[derive(Default)]
pub struct Control {
    /// A job is being worked on (the folder watcher waits, so the library isn't rescanned mid-job).
    pub busy: AtomicBool,
    /// You paused it.
    pub paused: AtomicBool,
    /// Jobs to stop: the one running finishes the book it's on (or cleans it up) and stops.
    cancel: Mutex<HashSet<i64>>,
    wake: (Mutex<bool>, Condvar),
    /// Bytes of the book being copied, for the progress bar (not worth a database write each time).
    pub bytes: AtomicI64,
    pub current: Mutex<String>,
}

impl Control {
    pub fn poke(&self) {
        let (m, c) = &self.wake;
        *m.lock().unwrap() = true;
        c.notify_all();
    }
    fn nap(&self, secs: u64) {
        let (m, c) = &self.wake;
        let g = m.lock().unwrap();
        let (mut g, _) = c.wait_timeout_while(g, std::time::Duration::from_secs(secs), |woken| !*woken).unwrap();
        *g = false;
    }
    pub fn cancel(&self, id: i64) {
        self.cancel.lock().unwrap().insert(id);
        self.poke();
    }
    fn cancelled(&self, id: i64) -> bool {
        self.cancel.lock().unwrap().contains(&id)
    }
}

pub fn now() -> i64 {
    crate::scan::now()
}

/// Put a job in the queue. Returns its number.
pub fn queue(conn: &Connection, title: &str, spec: &Spec) -> Result<i64> {
    let total_bytes: u64 = match spec {
        Spec::Add { items, .. } => items.iter().map(|i| i.size).sum(),
        Spec::Delete { bytes, .. } => *bytes,
        _ => 0,
    };
    conn.execute(
        "INSERT INTO jobs(kind, title, state, created, spec, total, total_bytes, result) VALUES(?1, ?2, 'queued', ?3, ?4, ?5, ?6, '{}')",
        params![spec.kind(), title, now(), serde_json::to_string(spec)?, spec.total() as i64, total_bytes as i64],
    )?;
    Ok(conn.last_insert_rowid())
}

/// Jobs to show: anything not finished, and what finished in the last day.
pub fn views(conn: &Connection) -> Result<Vec<View>> {
    let mut st = conn.prepare(
        "SELECT id, kind, title, state, note, created, finished, done, total, total_bytes, result FROM jobs
         WHERE finished IS NULL OR finished > ?1 ORDER BY id DESC LIMIT 40",
    )?;
    let rows = st.query_map([now() - 86_400], |r| {
        let result: Option<String> = r.get(10)?;
        let kind: String = r.get(1)?;
        let state: String = r.get(3)?;
        let outcome: Outcome = result.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        // A job stopped partway can be undone too: what it did before it stopped.
        let can_undo = matches!(state.as_str(), "done" | "cancelled") && matches!(kind.as_str(), "delete" | "move") && !outcome.log.is_empty();
        Ok(View {
            id: r.get(0)?,
            kind,
            title: r.get(2)?,
            state,
            note: r.get(4)?,
            created: r.get(5)?,
            finished: r.get(6)?,
            done: r.get::<_, i64>(7)? as usize,
            total: r.get::<_, i64>(8)? as usize,
            total_bytes: r.get::<_, i64>(9)? as u64,
            outcome,
            can_undo,
        })
    })?;
    let mut out: Vec<View> = rows.collect::<rusqlite::Result<_>>()?;
    // Undo only while what it would bring back is all still undone.
    for v in out.iter_mut().filter(|v| v.can_undo) {
        let undone: i64 = conn.query_row(
            "SELECT COUNT(*) FROM file_log WHERE job=?1 AND undone=1",
            [v.id],
            |r| r.get(0),
        )?;
        v.can_undo = undone == 0;
    }
    Ok(out)
}

/// After a crash or the window closing mid-job: clean up the one unfinished file and leave the job
/// waiting for you. Returns the jobs that stopped.
pub fn recover(conn: &Connection, root: Option<&Path>) -> Result<Vec<i64>> {
    let open: Vec<(i64, Option<String>)> = conn
        .prepare("SELECT id, part FROM jobs WHERE state IN ('running', 'paused', 'waiting', 'queued')")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, part) in &open {
        if let (Some(part), Some(root)) = (part, root) {
            let p = PathBuf::from(part);
            let ours = part.ends_with(".aion-part") || part.ends_with(".aion-new");
            if ours && p.exists() && files::inside(root, &p).is_ok() {
                let _ = std::fs::remove_file(&p);
            }
        }
        conn.execute("UPDATE jobs SET state='stopped', note=NULL, part=NULL WHERE id=?1", [id])?;
    }
    Ok(open.into_iter().map(|(id, _)| id).collect())
}

/// Carry on with a stopped or paused job, or one that failed partway.
pub fn resume(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("UPDATE jobs SET state='queued', note=NULL, finished=NULL WHERE id=?1 AND state IN ('stopped', 'paused', 'failed')", [id])?;
    Ok(())
}

/// A new job for just the books that failed in this one ("Try again"). Returns it.
pub fn retry(conn: &Connection, id: i64) -> Result<i64> {
    let (title, spec, result): (String, String, Option<String>) =
        conn.query_row("SELECT title, spec, result FROM jobs WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    let spec: Spec = serde_json::from_str(&spec)?;
    let out: Outcome = result.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let again: HashSet<usize> = out.failed.iter().filter_map(|n| n.item).collect();
    fn keep<T>(v: Vec<T>, again: &HashSet<usize>) -> Vec<T> {
        v.into_iter().enumerate().filter(|(i, _)| again.contains(i)).map(|(_, x)| x).collect()
    }
    let spec = match spec {
        Spec::Add { items, originals } => Spec::Add { items: keep(items, &again), originals },
        Spec::Delete { books, files, folders, .. } => Spec::Delete { books, files: keep(files, &again), folders, bytes: 0 },
        Spec::Move { items, folders } => Spec::Move { items: keep(items, &again), folders },
        Spec::Undo { log, .. } => Spec::Undo { log: keep(log, &again), job: None },
    };
    if spec.total() == 0 {
        bail!("Nothing to try again");
    }
    queue(conn, &title, &spec)
}

/// Let a stopped job go without finishing it.
pub fn dismiss(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("UPDATE jobs SET state='cancelled', finished=?2 WHERE id=?1 AND state IN ('stopped', 'queued', 'paused', 'waiting')", params![id, now()])?;
    Ok(())
}

/// One entry in the file log, as Settings shows it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub id: i64,
    pub at: i64,
    pub job: Option<i64>,
    /// "added", "binned" (to the Recycle Bin), "moved", "restored" (from the Recycle Bin).
    pub action: String,
    pub path: String,
    pub from_path: Option<String>,
    pub size: Option<i64>,
    pub undone: bool,
}

pub fn log_list(conn: &Connection, limit: i64) -> Result<Vec<LogEntry>> {
    let mut st = conn.prepare("SELECT id, at, job, action, path, from_path, size, undone FROM file_log ORDER BY id DESC LIMIT ?1")?;
    let rows = st.query_map([limit], |r| {
        Ok(LogEntry {
            id: r.get(0)?,
            at: r.get(1)?,
            job: r.get(2)?,
            action: r.get(3)?,
            path: r.get(4)?,
            from_path: r.get(5)?,
            size: r.get(6)?,
            undone: r.get::<_, i64>(7)? != 0,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn log(conn: &Connection, job: i64, action: &str, path: &Path, from: Option<&Path>, size: Option<u64>, books: &[i64]) -> Result<i64> {
    conn.execute(
        "INSERT INTO file_log(at, job, action, path, from_path, size, books) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            now(),
            job,
            action,
            files::plain_path(path).to_string_lossy(),
            from.map(|p| files::plain_path(p).to_string_lossy().into_owned()),
            size.map(|s| s as i64),
            serde_json::to_string(books)?
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

// ---------- the worker ----------

/// The one thread that does file jobs, for as long as the app runs.
pub fn start(app: AppHandle, state: Shared) {
    std::thread::spawn(move || {
        let Ok(conn) = crate::db::open(&state.db_path) else { return };
        let lock_path = state.data_dir.join("files.lock");
        loop {
            let next: Option<i64> = conn
                .query_row("SELECT id FROM jobs WHERE state IN ('queued', 'waiting') ORDER BY id LIMIT 1", [], |r| r.get(0))
                .optional()
                .unwrap_or(None);
            let Some(id) = next else {
                state.jobs.nap(30);
                continue;
            };
            // Another AionComics open on the same library (the project build beside the installed
            // one, say) does its file work first; this one waits its turn.
            let lock = std::fs::File::options().create(true).truncate(false).write(true).open(&lock_path);
            let Ok(lock) = lock else {
                state.jobs.nap(3);
                continue;
            };
            if lock.try_lock().is_err() {
                let _ = conn.execute("UPDATE jobs SET state='waiting', note='other-window' WHERE id=?1 AND state='queued'", [id]);
                emit(&app, &conn);
                state.jobs.nap(3);
                continue;
            }
            // Claimed in one step, now that this window holds the lock: the other window may have
            // done it while this one waited.
            let claimed = conn
                .execute("UPDATE jobs SET state='running', note=NULL WHERE id=?1 AND state IN ('queued', 'waiting')", [id])
                .unwrap_or(0);
            if claimed == 0 {
                continue;
            }
            state.jobs.busy.store(true, Ordering::SeqCst);
            state.jobs.paused.store(false, Ordering::SeqCst);
            let _awake = files::Awake::hold();
            emit(&app, &conn);
            let result = run(&app, &state, &conn, id);
            let (st, note) = match &result {
                Ok(Finish::Done) => ("done", None),
                Ok(Finish::Cancelled) => ("cancelled", None),
                Ok(Finish::Paused(why)) => ("paused", Some(why.to_string())),
                Err(e) => ("failed", Some(e.to_string())),
            };
            let finished = matches!(st, "done" | "cancelled" | "failed").then(now);
            let _ = conn.execute(
                "UPDATE jobs SET state=?2, note=?3, finished=?4, part=NULL WHERE id=?1",
                params![id, st, note, finished],
            );
            state.jobs.cancel.lock().unwrap().remove(&id);
            // Books unpacked from archives inside archives aren't needed once it's done.
            if matches!(st, "done" | "cancelled") {
                tidy_job(&conn, id);
            }
            drop(_awake);
            drop(lock);
            *state.jobs.current.lock().unwrap() = String::new();
            state.jobs.busy.store(false, Ordering::SeqCst);
            emit(&app, &conn);
            // What changed, into the library: the scan knows moved and returning books by their numbers.
            crate::start_scan(&app, &state);
            if st == "paused" {
                // Paused for the drive or for room: look again in a while, or when you say.
                state.jobs.nap(10);
                if note.as_deref() != Some("you") {
                    let _ = conn.execute("UPDATE jobs SET state='queued' WHERE id=?1 AND state='paused'", [id]);
                }
            }
        }
    });
}

/// The scratch files an add job's books came from (see `intake::scratch_file`).
fn tidy_job(conn: &Connection, id: i64) {
    let spec: Option<String> = conn.query_row("SELECT spec FROM jobs WHERE id=?1", [id], |r| r.get(0)).ok();
    if let Some(Ok(Spec::Add { items, .. })) = spec.map(|s| serde_json::from_str::<Spec>(&s)) {
        for i in &items {
            if let Some(p) = crate::intake::scratch_file(&i.from) {
                let _ = std::fs::remove_file(p);
            }
        }
    }
}

pub fn emit(app: &AppHandle, conn: &Connection) {
    if let Ok(v) = views(conn) {
        let _ = app.emit("jobs", v);
    }
}

enum Finish {
    Done,
    Cancelled,
    Paused(&'static str),
}

/// Before each book: stop, pause, or wait for the drive and room as needed.
fn gate(state: &Shared, root: &Path, id: i64, need: u64) -> Option<Finish> {
    if state.jobs.cancelled(id) {
        return Some(Finish::Cancelled);
    }
    if state.jobs.paused.load(Ordering::SeqCst) {
        return Some(Finish::Paused("you"));
    }
    if !files::answers(root) {
        return Some(Finish::Paused("drive"));
    }
    if need > 0 && files::drive(root).is_some_and(|d| d.free < need + files::SPARE) {
        return Some(Finish::Paused("space"));
    }
    None
}

fn save(conn: &Connection, id: i64, done: usize, out: &Outcome) -> Result<()> {
    conn.execute("UPDATE jobs SET done=?2, result=?3, part=NULL WHERE id=?1", params![id, done as i64, serde_json::to_string(out)?])?;
    Ok(())
}

fn name_of(rel: &str) -> String {
    rel.rsplit(['/', '\\']).next().unwrap_or(rel).to_string()
}

fn run(app: &AppHandle, state: &Shared, conn: &Connection, id: i64) -> Result<Finish> {
    let (spec, done, result): (String, i64, Option<String>) =
        conn.query_row("SELECT spec, done, result FROM jobs WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    let spec: Spec = serde_json::from_str(&spec)?;
    let mut out: Outcome = result.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let root = state.root().ok_or_else(|| anyhow::anyhow!("No comics folder set"))?;
    let start = done as usize;
    let progress = |done: usize, current: &str| {
        *state.jobs.current.lock().unwrap() = current.to_string();
        let _ = app.emit("job-progress", serde_json::json!({ "id": id, "done": done, "current": current, "bytes": state.jobs.bytes.load(Ordering::Relaxed) }));
    };
    match spec {
        Spec::Add { items, originals } => {
            for (i, item) in items.iter().enumerate().skip(start) {
                if let Some(f) = gate(state, &root, id, item.size) {
                    return Ok(f);
                }
                let dest = root.join(&item.dest);
                let name = name_of(&item.dest);
                state.jobs.bytes.store(0, Ordering::Relaxed);
                progress(i, &name);
                let mut last = std::time::Instant::now();
                let mut noted = |p: &Path| {
                    let _ = conn.execute("UPDATE jobs SET part=?2 WHERE id=?1", params![id, p.to_string_lossy()]);
                };
                let mut moved = |n: u64| {
                    state.jobs.bytes.fetch_add(n as i64, Ordering::Relaxed);
                    if last.elapsed().as_millis() >= 200 {
                        last = std::time::Instant::now();
                        progress(i, &name);
                    }
                };
                let mut swapped = false;
                let result = files::rel_ok(&item.dest).and_then(|_| files::inside(&root, &dest)).and_then(|_| {
                    if item.replace {
                        anyhow::ensure!(!dest.is_dir(), "A folder with this name is already here.");
                        let book = replace(state, conn, id, &root, &dest, &item.from, &mut swapped, &mut noted, &mut moved)?;
                        if let Some(b) = book {
                            new_file(state, conn, b)?;
                            let _ = app.emit("book-replaced", b);
                        }
                        Ok(())
                    } else if dest.exists() {
                        bail!("Something with this name got there first")
                    } else {
                        files::write_new(&dest, &mut noted, &mut |part| crate::intake::write_book(&item.from, part, &mut moved))
                    }
                });
                match result {
                    Ok(()) => {
                        out.added += 1;
                        out.replaced += usize::from(swapped);
                        out.went(item.dest.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default());
                        out.log.push(log(conn, id, "added", &dest, Some(Path::new(&item.origin)), Some(item.size), &[])?);
                        if let Some(old) = item.old {
                            match take_over(state, conn, id, &root, old, &item.dest) {
                                Ok(log_id) => {
                                    let _ = app.emit("book-replaced", old);
                                    out.replaced += 1;
                                    out.log.extend(log_id);
                                }
                                Err(e) => out.skipped.push(Note {
                                    name: name.clone(),
                                    why: format!("Added, but the older version stays: {}", plain(&e)),
                                    path: Some(dest.to_string_lossy().into_owned()),
                                    item: None,
                                }),
                            }
                        }
                    }
                    Err(e) if e.to_string().contains("got there first") => {
                        out.skipped.push(Note { name, why: e.to_string(), path: Some(dest.to_string_lossy().into_owned()), item: None })
                    }
                    Err(e) => out.failed.push(Note { name, why: plain(&e), path: Some(item.origin.clone()), item: Some(i) }),
                }
                save(conn, id, i + 1, &out)?;
            }
            // Originals into the Recycle Bin, when you asked, and only those whose every book is in.
            let failed: HashSet<&str> = out
                .failed
                .iter()
                .filter_map(|n| n.item.and_then(|i| items.get(i)).map(|it| it.origin.as_str()))
                .collect();
            for origin in &originals {
                if failed.contains(origin.as_str()) || !items.iter().any(|it| &it.origin == origin) {
                    continue;
                }
                let p = PathBuf::from(origin);
                let size = size_of(&p);
                if !files::bin(&p).fits(size) {
                    out.skipped.push(Note { name: name_of(origin), why: "Its Recycle Bin has no room, so the original stays".into(), path: Some(origin.clone()), item: None });
                    continue;
                }
                match files::recycle(&p) {
                    Ok(()) => {
                        out.originals_binned += 1;
                        out.log.push(log(conn, id, "binned", &p, None, Some(size), &[])?);
                    }
                    Err(e) => out.skipped.push(Note { name: name_of(origin), why: plain(&e), path: Some(origin.clone()), item: None }),
                }
            }
            save(conn, id, items.len(), &out)?;
        }
        Spec::Delete { books, files: places, folders, bytes } => {
            // Checked again now: the Recycle Bin may have filled since you said yes.
            if start == 0 && !files::bin(&root).fits(bytes) {
                bail!("too-big");
            }
            for id_ in &books {
                state.archives.release(*id_);
            }
            let ids_of = |rel: &str| -> Vec<i64> {
                conn.query_row("SELECT id FROM comics WHERE rel_path=?1", [rel], |r| r.get(0)).optional().ok().flatten().into_iter().collect()
            };
            let mut stopped = false;
            for (i, rel) in places.iter().enumerate().skip(start) {
                match gate(state, &root, id, 0) {
                    // Cancelled: what went so far is tidied up below as for a finished one.
                    Some(Finish::Cancelled) => {
                        stopped = true;
                        break;
                    }
                    Some(f) => return Ok(f),
                    None => {}
                }
                progress(i, &name_of(rel));
                let p = root.join(rel);
                let r = files::rel_ok(rel).and_then(|_| files::inside(&root, &p)).and_then(|_| {
                    if !p.exists() {
                        return Ok(None);
                    }
                    let size = if p.is_dir() {
                        let pages: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM comics WHERE rel_path=?1 AND mtime<0)", [rel], |r| r.get(0))?;
                        anyhow::ensure!(pages, "This file has been replaced by a folder. Rescan before deleting.");
                        let size = files::check_page_folder(&p)?;
                        anyhow::ensure!(files::bin(&root).fits(size), "The Recycle Bin has no room for these pages.");
                        size
                    } else { p.metadata()?.len() };
                    files::recycle(&p).map(|_| Some(size))
                });
                match r {
                    Ok(Some(size)) => {
                        out.binned += 1;
                        out.log.push(log(conn, id, "binned", &p, None, Some(size), &ids_of(rel))?);
                    }
                    Ok(None) => {}
                    Err(e) => out.failed.push(Note { name: name_of(rel), why: plain(&e), path: Some(p.to_string_lossy().into_owned()), item: Some(i) }),
                }
                save(conn, id, i + 1, &out)?;
            }
            // Only on a drive that answers: on one that doesn't, every book would look gone.
            if stopped && !files::answers(&root) {
                return Ok(Finish::Cancelled);
            }
            // Folders left with nothing in them, deepest first. Never one with anything inside.
            let mut folders = folders.clone();
            folders.sort_by_key(|f| std::cmp::Reverse(f.matches('/').count()));
            for f in &folders {
                if files::rel_ok(f).is_ok() && files::inside(&root, &root.join(f)).is_ok() {
                    files::remove_if_empty(&root.join(f));
                }
            }
            // The books whose files really went, kept as missing so Undo brings them back whole.
            let gone: Vec<i64> = {
                let mut v = Vec::new();
                for b in &books {
                    let rel: Option<String> = conn.query_row("SELECT rel_path FROM comics WHERE id=?1", [b], |r| r.get(0)).optional()?;
                    if rel.is_some_and(|r| !root.join(r).exists()) {
                        v.push(*b);
                    }
                }
                v
            };
            crate::missing::set_aside(conn, &gone, "deleted", now())?;
            for b in &gone {
                state.invalidate_book(*b);
                let _ = std::fs::remove_file(state.thumbs_dir.join("prints").join(format!("{b}.jpg")));
            }
            if stopped {
                return Ok(Finish::Cancelled);
            }
            save(conn, id, places.len(), &out)?;
        }
        Spec::Move { items, folders } => {
            for (i, item) in items.iter().enumerate().skip(start) {
                if let Some(f) = gate(state, &root, id, 0) {
                    return Ok(f);
                }
                progress(i, &name_of(&item.from));
                let (from, to) = (root.join(&item.from), root.join(&item.to));
                if let Some(b) = item.book {
                    state.archives.release(b);
                }
                let r = files::rel_ok(&item.from)
                    .and_then(|_| files::rel_ok(&item.to))
                    .and_then(|_| files::inside(&root, &from))
                    .and_then(|_| files::inside(&root, &to))
                    .and_then(|_| {
                        if item.book.is_some() && from.is_dir() {
                            files::check_page_folder(&from)?;
                        }
                        if let Some(dir) = to.parent() {
                            std::fs::create_dir_all(crate::intake::as_folder(dir))?;
                        }
                        files::rename_new(&from, &to)
                    });
                match r {
                    Ok(()) => {
                        moved_in_db(conn, item)?;
                        state.invalidate_paths();
                        out.moved += 1;
                        // A whole series' folder, or the folder a book went into.
                        out.went(if item.book.is_none() { item.to.clone() } else { item.to.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default() });
                        let books: Vec<i64> = item.book.into_iter().collect();
                        out.log.push(log(conn, id, "moved", &to, Some(&from), None, &books)?);
                    }
                    Err(e) => out.failed.push(Note { name: name_of(&item.from), why: plain(&e), path: Some(from.to_string_lossy().into_owned()), item: Some(i) }),
                }
                save(conn, id, i + 1, &out)?;
            }
            for f in &folders {
                if files::rel_ok(f).is_ok() && files::inside(&root, &root.join(f)).is_ok() {
                    files::remove_if_empty(&root.join(f));
                }
            }
        }
        Spec::Undo { log: mut entries, job } => {
            // What the job did, now that it's finished or stopped; kept, so carrying on or trying
            // again works on the same list.
            if let Some(j) = job.filter(|_| entries.is_empty()) {
                entries = undoable(conn, j)?;
                if entries.is_empty() {
                    bail!("Nothing to undo");
                }
                conn.execute(
                    "UPDATE jobs SET spec=?2, total=?3 WHERE id=?1",
                    params![id, serde_json::to_string(&Spec::Undo { log: entries.clone(), job: None })?, entries.len() as i64],
                )?;
            }
            for (i, entry) in entries.iter().enumerate().skip(start) {
                if let Some(f) = gate(state, &root, id, 0) {
                    return Ok(f);
                }
                let row: Option<(String, String, Option<String>, String, i64)> = conn
                    .query_row("SELECT action, path, from_path, COALESCE(books, '[]'), undone FROM file_log WHERE id=?1", [entry], |r| {
                        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
                    })
                    .optional()?;
                let Some((action, path, from, books, undone)) = row else { continue };
                if undone != 0 {
                    continue;
                }
                progress(i, &name_of(&path));
                let p = PathBuf::from(&path);
                let r: Result<()> = match action.as_str() {
                    "binned" => match files::unrecycle(std::slice::from_ref(&p)) {
                        Ok(1) => {
                            out.restored += 1;
                            out.log.push(log(conn, id, "restored", &p, None, None, &[])?);
                            Ok(())
                        }
                        Ok(_) if p.exists() => Err(anyhow::anyhow!("Something else is at its old place now, so it stays in the Recycle Bin")),
                        Ok(_) => Err(anyhow::anyhow!("It's not in the Recycle Bin any more (it may have been emptied)")),
                        Err(e) => Err(e),
                    },
                    "moved" => (|| {
                        let back = PathBuf::from(from.clone().unwrap_or_default());
                        files::inside(&root, &p)?;
                        files::inside(&root, &back)?;
                        if let Some(dir) = back.parent() {
                            std::fs::create_dir_all(crate::intake::as_folder(dir))?;
                        }
                        let ids: Vec<i64> = serde_json::from_str(&books).unwrap_or_default();
                        for b in &ids {
                            state.archives.release(*b);
                        }
                        let rel = |q: &Path| crate::rel_of(&root, q);
                        let (Some(from_rel), Some(to_rel)) = (rel(&p), rel(&back)) else { bail!("Outside the comics folder") };
                        // A whole series' folder: its series goes back with it, keeping its number.
                        let series: Option<i64> = if ids.is_empty() {
                            conn.query_row("SELECT id FROM series WHERE rel_path=?1", [&from_rel], |r| r.get(0)).optional()?
                        } else {
                            None
                        };
                        files::rename_new(&p, &back)?;
                        // The folder a book was moved into, if that left it empty (a series made for it).
                        // Never one straight in the comics folder, which could be a library's.
                        if let Some((dir, _)) = from_rel.rsplit_once('/').filter(|(d, _)| !ids.is_empty() && d.contains('/')) {
                            files::remove_if_empty(&root.join(dir));
                        }
                        moved_in_db(conn, &MoveItem { book: ids.first().copied(), series, from: from_rel, to: to_rel })?;
                        state.invalidate_paths();
                        out.moved += 1;
                        out.log.push(log(conn, id, "moved", &back, Some(&p), None, &ids)?);
                        Ok(())
                    })(),
                    _ => Ok(()),
                };
                match r {
                    Ok(()) => {
                        conn.execute("UPDATE file_log SET undone=1 WHERE id=?1", [entry])?;
                    }
                    Err(e) => out.failed.push(Note { name: name_of(&path), why: plain(&e), path: Some(path.clone()), item: Some(i) }),
                }
                save(conn, id, i + 1, &out)?;
            }
            // Folders a move left empty, made again by moving back, are fine; nothing else to tidy.
        }
    }
    Ok(Finish::Done)
}

/// The new file at `new_rel` takes over from book `old` (an older version of it, under another
/// name): the old file goes to the Recycle Bin, and the book, with its number and everything kept
/// under it (where you are, read, ratings, Want to read, Comic Vine details), is now the new file.
/// What belonged to the old file's pages (panels, the guided spot, its cover) starts again.
/// Returns the file log entry for the old file, if there was one to bin.
fn take_over(state: &Shared, conn: &Connection, job: i64, root: &Path, old: i64, new_rel: &str) -> Result<Option<i64>> {
    let Some(rel) = conn.query_row("SELECT rel_path FROM comics WHERE id=?1", [old], |r| r.get::<_, String>(0)).optional()? else {
        bail!("it isn't in the library any more");
    };
    let path = root.join(&rel);
    files::rel_ok(&rel)?;
    files::inside(root, &path)?;
    let mut entry = None;
    // Its open file, and the pages unpacked from it (kept under its number, which the new file takes).
    state.archives.release(old);
    if path.exists() {
        anyhow::ensure!(!path.is_dir(), "The old book is a folder of pages.");
        let size = path.metadata().map(|m| m.len()).unwrap_or(0);
        if !files::bin(root).fits(size) {
            bail!("the Recycle Bin has no room for it");
        }
        files::recycle(&path)?;
        entry = Some(log(conn, job, "binned", &path, None, Some(size), &[old])?);
    }
    let file_name = new_rel.rsplit('/').next().unwrap_or(new_rel);
    // The year its name gives is the new file's ("(2026)" for "(2022)"); your own edits and Comic
    // Vine's still go over it.
    let base: Option<String> = conn.query_row("SELECT meta_base FROM comics WHERE id=?1", [old], |r| r.get(0))?;
    let mut base: serde_json::Map<String, serde_json::Value> = base.and_then(|b| serde_json::from_str(&b).ok()).unwrap_or_default();
    match crate::scan::year_for(file_name) {
        Some(y) => base.insert("year".into(), y.into()),
        None => base.remove("year"),
    };
    conn.execute(
        "UPDATE comics SET rel_path=?2, file_name=?3, meta_base=?4 WHERE id=?1",
        params![old, new_rel, file_name, serde_json::Value::Object(base).to_string()],
    )?;
    for table in ["user_panels", "guided_spots"] {
        conn.execute(&format!("DELETE FROM {table} WHERE comic_id=?1"), [old])?;
    }
    new_file(state, conn, old)?;
    crate::db::apply_meta(conn, Some(&[old]))?;
    Ok(entry)
}

/// Book `id` has another file now: what was worked out from the old one (its size and pages, the
/// panels found in it, its cover, and the pages held for it) starts again.
fn new_file(state: &Shared, conn: &Connection, id: i64) -> Result<()> {
    conn.execute(
        "UPDATE comics SET size=NULL, mtime=NULL, fp=NULL, num_pages=NULL, cover_ratio=NULL, cover_color=NULL, tall=NULL WHERE id=?1",
        [id],
    )?;
    for table in ["panels", "comicinfo_seen"] {
        conn.execute(&format!("DELETE FROM {table} WHERE comic_id=?1"), [id])?;
    }
    state.invalidate_book(id);
    let _ = std::fs::remove_file(state.thumbs_dir.join(format!("{id}.jpg")));
    let _ = std::fs::remove_file(state.thumbs_dir.join("prints").join(format!("{id}.jpg")));
    Ok(())
}

/// A job's file log entries that Undo puts back, newest first.
pub fn undoable(conn: &Connection, job: i64) -> Result<Vec<i64>> {
    let mut st = conn.prepare("SELECT id FROM file_log WHERE job=?1 AND action IN ('binned', 'moved') AND undone=0 ORDER BY id DESC")?;
    let rows = st.query_map([job], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Undo a whole job: stopped first if it isn't finished (the book it's on is finished or cleaned
/// up), then everything it did put back. Queued after it, so it runs once that job has stopped.
pub fn queue_undo_job(conn: &Connection, control: &Control, job: i64, title: &str) -> Result<i64> {
    let state: String = conn.query_row("SELECT state FROM jobs WHERE id=?1", [job], |r| r.get(0))?;
    match state.as_str() {
        "running" => control.cancel(job),
        "queued" | "waiting" | "paused" | "stopped" => dismiss(conn, job)?,
        _ => {
            if undoable(conn, job)?.is_empty() {
                bail!("Nothing to undo");
            }
        }
    }
    queue(conn, title, &Spec::Undo { log: Vec::new(), job: Some(job) })
}

/// Replace the file at `dest`: the new one is written and checked under a second name first, then
/// the old one goes to the Recycle Bin, then the new one takes the name. Never the other way round.
/// Returns the book it was, if the library knows it; `swapped` says there was an old one.
#[allow(clippy::too_many_arguments)]
fn replace(
    state: &Shared,
    conn: &Connection,
    job: i64,
    root: &Path,
    dest: &Path,
    from: &Source,
    swapped: &mut bool,
    noted: &mut dyn FnMut(&Path),
    moved: &mut dyn FnMut(u64),
) -> Result<Option<i64>> {
    let name = dest.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let staged = dest.with_file_name(format!("{name}.aion-new"));
    if staged.exists() {
        let _ = std::fs::remove_file(&staged);
    }
    files::write_new(&staged, noted, &mut |part| crate::intake::write_book(from, part, moved))?;
    noted(&staged);
    let old_size = dest.metadata().map(|m| m.len()).unwrap_or(0);
    let mut book: Option<i64> = None;
    if dest.exists() {
        if !files::bin(root).fits(old_size) {
            let _ = std::fs::remove_file(&staged);
            bail!("The Recycle Bin has no room for the one it would replace, so nothing was changed");
        }
        book = crate::rel_of(root, dest)
            .and_then(|rel| conn.query_row("SELECT id FROM comics WHERE rel_path=?1", [rel], |r| r.get(0)).optional().ok().flatten());
        if let Some(b) = book {
            state.archives.release(b);
            state.invalidate_cover(b);
        }
        if let Err(e) = files::recycle(dest) {
            let _ = std::fs::remove_file(&staged);
            return Err(e);
        }
        log(conn, job, "binned", dest, None, Some(old_size), &book.into_iter().collect::<Vec<_>>())?;
        *swapped = true;
    }
    files::rename_new(&staged, dest)?;
    Ok(book)
}

/// The database follows a move, so the book (or series) keeps its number and everything with it.
fn moved_in_db(conn: &Connection, item: &MoveItem) -> Result<()> {
    if let Some(b) = item.book {
        conn.execute("UPDATE comics SET rel_path=?2 WHERE id=?1", params![b, item.to])?;
    }
    if let Some(s) = item.series {
        conn.execute("UPDATE series SET rel_path=?2 WHERE id=?1", params![s, item.to])?;
    }
    if item.book.is_none() {
        if let Some(mut rules) = crate::scan::organization::Rules::read(conn)? {
            let prefix = format!("{}/", item.from);
            let moved: Vec<_> = rules.0.keys().filter(|p| **p == item.from || p.starts_with(&prefix)).cloned().collect();
            if !moved.is_empty() {
                for old in moved {
                    let role = rules.0.remove(&old).unwrap();
                    rules.0.insert(format!("{}{}", item.to, &old[item.from.len()..]), role);
                }
                rules.save(conn)?;
            }
        }
        // A whole folder: everything under it.
        let from = format!("{}/", item.from);
        conn.execute(
            "UPDATE comics SET rel_path=?2 || substr(rel_path, ?3) WHERE substr(rel_path, 1, ?4)=?1",
            params![from, format!("{}/", item.to), from.chars().count() as i64 + 1, from.chars().count() as i64],
        )?;
    }
    Ok(())
}

fn size_of(p: &Path) -> u64 {
    if p.is_file() {
        return p.metadata().map(|m| m.len()).unwrap_or(0);
    }
    walkdir::WalkDir::new(p).into_iter().flatten().filter_map(|e| e.metadata().ok()).filter(|m| m.is_file()).map(|m| m.len()).sum()
}

/// An error as a sentence for the activity panel.
fn plain(e: &anyhow::Error) -> String {
    let s = format!("{e:#}");
    if s.contains("couldn't be read") || s.contains("Unrecognized archive") || s.contains("has no pages") {
        return "The file is damaged or isn't a comic, so nothing was copied for it".into();
    }
    if s.contains("Another program") {
        return "Another program has it open".into();
    }
    crate::plain_os(&s).map(str::to_string).unwrap_or(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A comics folder with a few books, scanned into its own database.
    fn setup(name: &str) -> (PathBuf, PathBuf, Connection) {
        let base = std::env::temp_dir().join(format!("aion-jobs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("Comics");
        for f in ["Marvel/Thor/Thor 001.cbz", "Marvel/Thor/Thor 002.cbz", "Marvel/Thoroughbred/Thoroughbred 001.cbz", "Saga/Saga 001.cbz"] {
            std::fs::create_dir_all(root.join(f).parent().unwrap()).unwrap();
            std::fs::write(root.join(f), b"PK").unwrap();
        }
        let mut conn = crate::db::open(&base.join("t.db")).unwrap();
        crate::scan::scan(&mut conn, &root).unwrap();
        (base, root, conn)
    }
    fn state(c: &Connection, id: i64) -> String {
        c.query_row("SELECT state FROM jobs WHERE id=?1", [id], |r| r.get(0)).unwrap()
    }
    fn set(c: &Connection, id: i64, state: &str) {
        c.execute("UPDATE jobs SET state=?2 WHERE id=?1", params![id, state]).unwrap();
    }
    fn delete_job(c: &Connection) -> i64 {
        queue(c, "Delete", &Spec::Delete { books: vec![], files: vec!["a".into(), "b".into()], folders: vec![], bytes: 10 }).unwrap()
    }
    fn add_items(n: usize) -> Vec<AddItem> {
        (0..n)
            .map(|i| AddItem { from: Source::File(format!("C:/in/{i}.cbz").into()), dest: format!("Saga/Saga 00{i}.cbz"), size: 5, replace: false, origin: String::new(), old: None })
            .collect()
    }

    #[test]
    fn a_crash_cleans_up_only_its_own_unfinished_file() {
        let (base, root, c) = setup("recover");
        let ours = root.join("Saga/Saga 002.cbz.aion-part");
        let staged = root.join("Saga/Saga 001.cbz.aion-new");
        let not_ours = root.join("Saga/Saga 001.cbz");
        let outside = base.join("elsewhere.aion-part");
        for p in [&ours, &staged, &outside] {
            std::fs::write(p, b"half").unwrap();
        }
        let jobs: Vec<i64> = [&ours, &staged, &not_ours, &outside]
            .iter()
            .map(|p| {
                let id = delete_job(&c);
                c.execute("UPDATE jobs SET state='running', part=?2 WHERE id=?1", params![id, p.to_string_lossy()]).unwrap();
                id
            })
            .collect();
        let finished = delete_job(&c);
        set(&c, finished, "done");

        assert_eq!(recover(&c, Some(&root)).unwrap(), jobs);
        assert!(!ours.exists() && !staged.exists(), "the half-written copies are gone");
        assert!(not_ours.exists(), "a book's own file is never taken for a leftover");
        assert!(outside.exists(), "nothing outside the comics folder is touched");
        for id in jobs {
            assert_eq!(state(&c, id), "stopped");
        }
        assert_eq!(state(&c, finished), "done");
        // Without the comics folder (its drive not answering) nothing is deleted, but jobs still stop.
        let id = delete_job(&c);
        std::fs::write(&ours, b"half").unwrap();
        c.execute("UPDATE jobs SET part=?2 WHERE id=?1", params![id, ours.to_string_lossy()]).unwrap();
        assert_eq!(recover(&c, None).unwrap(), vec![id]);
        assert!(ours.exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn try_again_takes_only_the_books_that_failed() {
        let (base, _, c) = setup("retry");
        let id = queue(&c, "Adding 3", &Spec::Add { items: add_items(3), originals: vec!["C:/in".into()] }).unwrap();
        let note = |item| Note { name: "x".into(), why: "y".into(), path: None, item: Some(item) };
        let out = Outcome { added: 1, failed: vec![note(0), note(2)], ..Default::default() };
        c.execute("UPDATE jobs SET state='done', result=?2 WHERE id=?1", params![id, serde_json::to_string(&out).unwrap()]).unwrap();

        let again = retry(&c, id).unwrap();
        let (spec, total, bytes): (String, i64, i64) = c.query_row("SELECT spec, total, total_bytes FROM jobs WHERE id=?1", [again], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
        let Spec::Add { items, originals } = serde_json::from_str(&spec).unwrap() else { panic!("not an add") };
        assert_eq!(items.iter().map(|i| i.dest.as_str()).collect::<Vec<_>>(), ["Saga/Saga 000.cbz", "Saga/Saga 002.cbz"]);
        assert_eq!(originals, ["C:/in"]);
        assert_eq!((total, bytes), (2, 10));
        assert_eq!(state(&c, again), "queued");
        // Nothing failed: nothing to try.
        assert!(retry(&c, again).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn carry_on_and_let_go_only_from_the_right_states() {
        let (base, _, c) = setup("states");
        for (from, resumed, dismissed) in [
            ("stopped", "queued", "cancelled"),
            ("paused", "queued", "cancelled"),
            ("failed", "queued", "failed"),
            ("waiting", "waiting", "cancelled"),
            ("running", "running", "running"),
            ("done", "done", "done"),
        ] {
            let id = delete_job(&c);
            set(&c, id, from);
            resume(&c, id).unwrap();
            assert_eq!(state(&c, id), resumed, "carry on from {from}");
            set(&c, id, from);
            dismiss(&c, id).unwrap();
            assert_eq!(state(&c, id), dismissed, "let go from {from}");
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn undo_puts_back_bins_and_moves_newest_first_and_only_once() {
        let (base, root, c) = setup("undo");
        let job = delete_job(&c);
        let p = root.join("Saga/Saga 001.cbz");
        let first = log(&c, job, "binned", &p, None, Some(2), &[1]).unwrap();
        log(&c, job, "added", &p, None, Some(2), &[]).unwrap();
        let moved = log(&c, job, "moved", &p, Some(&root.join("Saga 001.cbz")), None, &[]).unwrap();
        assert_eq!(undoable(&c, job).unwrap(), vec![moved, first]);

        let out = Outcome { binned: 1, log: vec![first, moved], ..Default::default() };
        c.execute("UPDATE jobs SET state='done', finished=?2, result=?3 WHERE id=?1", params![job, now(), serde_json::to_string(&out).unwrap()]).unwrap();
        let view = |c: &Connection| views(c).unwrap().into_iter().find(|v| v.id == job).unwrap();
        assert!(view(&c).can_undo);
        c.execute("UPDATE file_log SET undone=1 WHERE id=?1", [first]).unwrap();
        assert!(!view(&c).can_undo, "once part of it is put back, Undo is gone");
        assert_eq!(undoable(&c, job).unwrap(), vec![moved]);
        c.execute("UPDATE file_log SET undone=1 WHERE id=?1", [moved]).unwrap();
        assert!(queue_undo_job(&c, &Control::default(), job, "Undo").is_err(), "nothing left to undo");

        // A job that stopped partway is let go, then undone.
        let stopped = delete_job(&c);
        set(&c, stopped, "stopped");
        let undo = queue_undo_job(&c, &Control::default(), stopped, "Undo").unwrap();
        assert_eq!(state(&c, stopped), "cancelled");
        let spec: String = c.query_row("SELECT spec FROM jobs WHERE id=?1", [undo], |r| r.get(0)).unwrap();
        assert!(matches!(serde_json::from_str(&spec).unwrap(), Spec::Undo { job: Some(j), .. } if j == stopped));

        // An add can't be undone from the panel, and jobs finished over a day ago drop off it.
        let add = queue(&c, "Adding", &Spec::Add { items: add_items(1), originals: vec![] }).unwrap();
        c.execute("UPDATE jobs SET state='done', finished=?2, result=?3 WHERE id=?1", params![add, now(), serde_json::to_string(&out).unwrap()]).unwrap();
        c.execute("UPDATE file_log SET undone=0", []).unwrap();
        assert!(!views(&c).unwrap().into_iter().find(|v| v.id == add).unwrap().can_undo);
        c.execute("UPDATE jobs SET finished=?2 WHERE id=?1", params![add, now() - 2 * 86_400]).unwrap();
        assert!(views(&c).unwrap().iter().all(|v| v.id != add));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn the_database_follows_a_move() {
        let (base, _, c) = setup("moved");
        let rel = |sql: &str, key: &str| -> Vec<String> {
            let mut st = c.prepare(sql).unwrap();
            st.query_map([key], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
        };
        let thor: i64 = c.query_row("SELECT id FROM series WHERE rel_path='Marvel/Thor'", [], |r| r.get(0)).unwrap();
        moved_in_db(&c, &MoveItem { book: None, series: Some(thor), from: "Marvel/Thor".into(), to: "DC/Thor".into() }).unwrap();
        assert_eq!(rel("SELECT rel_path FROM series WHERE rel_path LIKE ?1", "DC/%"), ["DC/Thor"]);
        assert_eq!(rel("SELECT rel_path FROM comics WHERE rel_path LIKE ?1 ORDER BY rel_path", "DC/%"), ["DC/Thor/Thor 001.cbz", "DC/Thor/Thor 002.cbz"]);
        assert_eq!(
            rel("SELECT rel_path FROM comics WHERE rel_path LIKE ?1", "Marvel/%"),
            ["Marvel/Thoroughbred/Thoroughbred 001.cbz"],
            "a folder whose name only starts the same stays put"
        );
        let saga: i64 = c.query_row("SELECT id FROM comics WHERE rel_path='Saga/Saga 001.cbz'", [], |r| r.get(0)).unwrap();
        moved_in_db(&c, &MoveItem { book: Some(saga), series: None, from: "Saga/Saga 001.cbz".into(), to: "Saga/Saga 1.cbz".into() }).unwrap();
        assert_eq!(rel("SELECT rel_path FROM comics WHERE id=?1", &saga.to_string()), ["Saga/Saga 1.cbz"]);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn the_summary_counts_books_per_series() {
        let mut out = Outcome::default();
        for f in ["DC/Saga", "Manga/Kingdom", "DC/Saga"] {
            out.went(f.into());
        }
        assert_eq!(out.folders, ["DC/Saga", "Manga/Kingdom"]);
        assert_eq!(out.places, ["DC › Saga", "Manga › Kingdom"]);
        assert_eq!(out.counts, [2, 1]);
    }

    #[test]
    fn errors_read_as_sentences() {
        let say = |s: &str| plain(&anyhow::anyhow!(s.to_string()));
        assert_eq!(say("Unrecognized archive format"), "The file is damaged or isn't a comic, so nothing was copied for it");
        assert_eq!(say("Access failed (os error 32)"), "Another program has it open");
        assert_eq!(say("Write failed (os error 112)"), "The drive is full");
        assert_eq!(say("Couldn't open it: Access is denied. (os error 5)"), "Windows didn't allow it. The file may be read-only, or open in another program");
        assert_eq!(say("os error 2"), "os error 2");
        assert_eq!(say("Something else"), "Something else");
    }
}
