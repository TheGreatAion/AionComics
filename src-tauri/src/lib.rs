mod archive;
mod away;
mod backup;
mod chapters;
mod comicinfo;
mod cv;
mod cvextra;
mod db;
#[cfg(windows)]
mod edge;
mod editions;
mod files;
mod frames;
mod health;
mod held;
mod intake;
mod jobs;
mod metron;
mod missing;
mod pagecache;
mod panelmodel;
mod panels;
mod rarindex;
mod scan;
mod secrets;
mod stats;
mod tray;
mod warm;
mod window;
mod pdf;
mod ratings;
mod remote;
mod removal;
mod reports;
mod shellthumb;
mod yacsync;
mod commands;

use commands::{comicvine::*, filework::*, library::*, reading::*, settings::*};

/// Bump when panel detection changes so cached results are recomputed.
const PANELS_VERSION: i64 = 14;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, Once, RwLock};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use tauri::http::{header, Request, Response, StatusCode};
use tauri::{AppHandle, Emitter, Manager, State};

/// Small pool of read-only WAL connections so concurrent UI reads never wait on writes or each other.
/// Opens one connection initially and expands lazily up to `max` on demand.
pub struct ReadPool {
    path: PathBuf,
    max: usize,
    opened: AtomicUsize,
    conns: Mutex<Vec<Connection>>,
    avail: Condvar,
}

pub struct ReadGuard<'a> {
    pool: &'a ReadPool,
    conn: Option<Connection>,
}

impl std::ops::Deref for ReadGuard<'_> {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        self.conn.as_ref().unwrap()
    }
}

impl Drop for ReadGuard<'_> {
    fn drop(&mut self) {
        if let Some(c) = self.conn.take() {
            self.pool.conns.lock().unwrap().push(c);
            self.pool.avail.notify_one();
        }
    }
}

impl ReadPool {
    fn open(path: &Path, initial: usize, max: usize) -> anyhow::Result<Self> {
        let initial = initial.min(max).max(1);
        let mut conns = Vec::with_capacity(max);
        for _ in 0..initial {
            conns.push(db::open_readonly(path)?);
        }
        Ok(Self {
            path: path.to_path_buf(),
            max,
            opened: AtomicUsize::new(initial),
            conns: Mutex::new(conns),
            avail: Condvar::new(),
        })
    }

    fn get(&self) -> ReadGuard<'_> {
        let mut conns = self.conns.lock().unwrap();
        loop {
            if let Some(conn) = conns.pop() {
                return ReadGuard { pool: self, conn: Some(conn) };
            }
            let cur = self.opened.load(Ordering::Acquire);
            if cur < self.max
                && self
                    .opened
                    .compare_exchange(cur, cur + 1, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
            {
                drop(conns);
                match db::open_readonly(&self.path) {
                    Ok(conn) => return ReadGuard { pool: self, conn: Some(conn) },
                    Err(_) => {
                        self.opened.fetch_sub(1, Ordering::AcqRel);
                        conns = self.conns.lock().unwrap();
                        continue;
                    }
                }
            }
            conns = self.avail.wait(conns).unwrap();
        }
    }
}

pub struct AppState {
    data_dir: PathBuf,
    backup_error: Option<String>,
    restored: bool,
    mirror: backup::mirror::Worker,
    db_path: PathBuf,
    conn: Mutex<Connection>,
    readers: ReadPool,
    thumbs_dir: PathBuf,
    archives: archive::Archives,
    scanning: AtomicBool,
    /// Files and folders opened from outside the library this session. Book id `-(i + 1)` is entry `i`.
    external: Mutex<Vec<PathBuf>>,
    comicvine: cv::Client,
    metron: metron::Client,
    /// Changes seen in the comics folder, rescanned once they settle.
    changes: Arc<intake::Changes>,
    watcher: Mutex<Option<notify::RecommendedWatcher>>,
    /// Whether the drive the comics are on is there (see away.rs).
    away: away::Watch,
    /// The folder names the last scan went by (see `intake::names_stamp`).
    names: Mutex<Option<u64>>,
    /// A ComicInfo.xml pass is running.
    reading_info: AtomicBool,
    /// When a page was last served (ms since the epoch): background passes over the drive wait
    /// while you're reading, so they never slow a page turn.
    last_page: std::sync::atomic::AtomicI64,
    /// A comic Windows asked us to open at launch, until the window picks it up.
    open_request: Mutex<Option<String>>,
    /// The book and page the reader asked for last: background work goes on around it.
    reading: Mutex<Option<(i64, usize)>>,
    /// The book whose page previews are being made (see warm.rs).
    warming: Mutex<Option<warm::Warming>>,
    /// Goes up with each book asked to be made ready (see ready_comic): only the newest is.
    readying: std::sync::atomic::AtomicU64,
    /// The library check (see health.rs).
    health: health::Check,
    /// Panels found in books opened from outside the library, by book and page, for this session
    /// (nothing of such a book is kept longer), so going back to a page doesn't find them again.
    /// True for those the panel model found.
    outside_panels: Mutex<std::collections::HashMap<(i64, i64), (bool, Vec<panels::Panel>)>>,
    /// Optional local neural panel detector (Kilo 89) running in an isolated helper process.
    panel_model: Arc<panelmodel::PanelModel>,
    /// File jobs: adding, deleting, moving (see jobs.rs).
    jobs: jobs::Control,
    /// Ensures unfinished-job recovery finishes once before any job listing or worker runs.
    jobs_ready: Once,
    /// Pre-computed initial boot payload prepared in parallel with WebView2 startup:
    /// `None` = still computing, `Some(opt)` = ready (consumed once on first `boot` call).
    boot_cache: (Mutex<Option<Option<commands::library::Boot>>>, Condvar),
    /// Cached `library_root` setting (None = not yet loaded), invalidated on `set_library_root`.
    root_cache: RwLock<Option<Option<PathBuf>>>,
    /// Cached `comics.rel_path` by book id, invalidated on scan/move/hide/replace.
    path_cache: RwLock<HashMap<i64, String>>,
    /// Book ids whose cover / print JPEGs exist on disk (loaded once from the thumbs folder).
    ready_covers: RwLock<Option<HashSet<i64>>>,
    ready_prints: RwLock<Option<HashSet<i64>>>,
}

type Shared = Arc<AppState>;
type CmdResult<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    let s = e.to_string();
    plain_os(&s).map(str::to_string).unwrap_or(s)
}

/// The usual Windows and database errors in words a person can act on, for anything shown on
/// screen. Anything else stays as it came.
pub(crate) fn plain_os(s: &str) -> Option<&'static str> {
    const SAYS: [(&str, &str); 9] = [
        ("os error 2)", "The file isn't there anymore"),
        ("os error 3)", "The folder isn't there anymore"),
        ("os error 5)", "Windows didn't allow it. The file may be read-only, or open in another program"),
        ("os error 21)", "The drive isn't answering. Plug it in or wake it, then try again"),
        ("os error 32)", "Another program has it open"),
        ("os error 33)", "Another program has it open"),
        ("os error 112)", "The drive is full"),
        ("os error 1117)", "The drive couldn't be read"),
        ("database is locked", "AionComics was busy. Try again in a moment"),
    ];
    SAYS.iter().find(|(code, _)| s.contains(code)).map(|(_, say)| *say)
}

impl AppState {
    pub(crate) fn read(&self) -> ReadGuard<'_> {
        self.readers.get()
    }

    fn root(&self) -> Option<PathBuf> {
        if let Some(cached) = self.root_cache.read().unwrap().as_ref() {
            return cached.clone();
        }
        let val = {
            let conn = self.read();
            db::get_setting(&conn, "library_root").ok().flatten().map(PathBuf::from)
        };
        *self.root_cache.write().unwrap() = Some(val.clone());
        val
    }

    pub(crate) fn invalidate_root(&self) {
        *self.root_cache.write().unwrap() = None;
        *self.boot_cache.0.lock().unwrap() = Some(None);
        self.boot_cache.1.notify_all();
        self.path_cache.write().unwrap().clear();
        self.archives.release_all();
    }

    pub(crate) fn ensure_jobs_recovered(&self) {
        self.jobs_ready.call_once(|| {
            let root = self.root();
            let conn = self.conn.lock().unwrap();
            // Only when no other AionComics window is working on files: its job isn't unfinished.
            let lock = std::fs::File::options()
                .create(true)
                .truncate(false)
                .write(true)
                .open(self.data_dir.join("files.lock"));
            if lock.as_ref().is_ok_and(|l| l.try_lock().is_ok())
                && let Err(e) = jobs::recover(&conn, root.as_deref())
            {
                eprintln!("couldn't look over unfinished file jobs: {e}");
            }
            drop(lock);
        });
    }

    pub(crate) fn invalidate_paths(&self) {
        self.path_cache.write().unwrap().clear();
        self.archives.release_all();
    }

    /// After a scan: paths are looked up again, and only books whose files changed lose the pages
    /// held for them, so a book being read stays ready.
    pub(crate) fn invalidate_scanned(&self, stats: &scan::ScanStats) {
        if stats.new_root {
            return self.invalidate_paths();
        }
        self.path_cache.write().unwrap().clear();
        self.archives.release_changed(&stats.changed);
    }

    pub(crate) fn invalidate_book(&self, id: i64) {
        self.path_cache.write().unwrap().remove(&id);
        self.archives.release(id);
        clear_resume_thumbs(&self.thumbs_dir, id, None);
        clear_pages(&held::dir(&self.thumbs_dir), id, None);
        if let Some(set) = self.ready_covers.write().unwrap().as_mut() {
            set.remove(&id);
        }
        if let Some(set) = self.ready_prints.write().unwrap().as_mut() {
            set.remove(&id);
        }
    }

    pub(crate) fn invalidate_cover(&self, id: i64) {
        if let Some(set) = self.ready_covers.write().unwrap().as_mut() {
            set.remove(&id);
        }
    }

    fn note_cover_ready(&self, id: i64) {
        if let Some(set) = self.ready_covers.write().unwrap().as_mut() {
            set.insert(id);
        }
    }

    fn note_print_ready(&self, id: i64) {
        if let Some(set) = self.ready_prints.write().unwrap().as_mut() {
            set.insert(id);
        }
    }

    pub(crate) fn ensure_ready_sets(&self) {
        if self.ready_covers.read().unwrap().is_none() {
            let mut set = HashSet::new();
            for e in std::fs::read_dir(&self.thumbs_dir).into_iter().flatten().flatten() {
                if let Some(id) = e.file_name().to_str().and_then(|s| s.strip_suffix(".jpg")).and_then(|n| n.parse::<i64>().ok()) {
                    set.insert(id);
                }
            }
            *self.ready_covers.write().unwrap() = Some(set);
        }
        if self.ready_prints.read().unwrap().is_none() {
            let mut set = HashSet::new();
            for e in std::fs::read_dir(self.thumbs_dir.join("prints")).into_iter().flatten().flatten() {
                if let Some(id) = e.file_name().to_str().and_then(|s| s.strip_suffix(".jpg")).and_then(|n| n.parse::<i64>().ok()) {
                    set.insert(id);
                }
            }
            *self.ready_prints.write().unwrap() = Some(set);
        }
    }

    pub(crate) fn has_cover(&self, id: i64) -> bool {
        self.ensure_ready_sets();
        self.ready_covers.read().unwrap().as_ref().is_some_and(|s| s.contains(&id))
    }

    pub(crate) fn has_print(&self, id: i64) -> bool {
        self.ensure_ready_sets();
        self.ready_prints.read().unwrap().as_ref().is_some_and(|s| s.contains(&id))
    }

    fn comic_path(&self, id: i64) -> anyhow::Result<(PathBuf, db::ComicFile)> {
        if id < 0 {
            let ext = self.external.lock().unwrap();
            let path = ext.get((-id - 1) as usize).ok_or_else(|| anyhow::anyhow!("Unknown book"))?;
            return Ok((path.clone(), db::ComicFile { rel_path: String::new() }));
        }
        let root = self.root().ok_or_else(|| anyhow::anyhow!("No library folder set"))?;
        if let Some(rel_path) = self.path_cache.read().unwrap().get(&id).cloned() {
            return Ok((root.join(&rel_path), db::ComicFile { rel_path }));
        }
        let f = db::comic_file(&self.read(), id)?;
        let mut cache = self.path_cache.write().unwrap();
        if cache.len() >= 16_384 {
            cache.clear();
        }
        cache.insert(id, f.rel_path.clone());
        Ok((root.join(&f.rel_path), f))
    }

    /// Where `path` sits inside the library folder, as stored in `comics.rel_path` (forward slashes).
    fn library_rel(&self, path: &Path) -> Option<String> {
        let root = self.root()?;
        let norm = |p: &Path| p.to_string_lossy().replace('\\', "/").trim_end_matches('/').to_lowercase();
        let (root_s, path_s) = (norm(&root), norm(path));
        let rest = path_s.strip_prefix(&root_s)?.strip_prefix('/')?;
        // Keep the original casing of the remainder.
        let full = path.to_string_lossy().replace('\\', "/");
        Some(full[full.len() - rest.len()..].to_string())
    }

    /// AionComics never writes into the library folder, even when asked to save there.
    fn guard_outside_library(&self, dest: &Path) -> anyhow::Result<()> {
        let probe = if dest.exists() { dest.to_path_buf() } else { dest.parent().unwrap_or(dest).to_path_buf() };
        let real = std::fs::canonicalize(&probe).unwrap_or(probe);
        if let Some(root) = self.root() {
            let root = std::fs::canonicalize(&root).unwrap_or(root);
            let low = |p: &Path| p.to_string_lossy().to_lowercase();
            if low(&real).starts_with(&low(&root)) {
                anyhow::bail!("AionComics doesn't write into your comics folder. Pick somewhere else, like Downloads.");
            }
        }
        Ok(())
    }
}

// ---------- scanning ----------

/// How long after launch the library scan, cache tidying and backup wait, so the first screen
/// has the database to itself.
const STARTUP_QUIET: std::time::Duration = std::time::Duration::from_secs(3);

/// Set once the page lists older versions saved for other kinds of file have been cleared out.
const LISTINGS_PRUNED: &str = "listings_pruned";

/// What WebView2 starts with: Tauri's own choices, which naming any replaces, and at most 50 MB of
/// pictures from the web (Comic Vine's) kept on disk.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --disk-cache-size=52428800";

/// Choices on the Settings page that the engine acts on, kept in the database's settings.
#[derive(Serialize, Deserialize, Clone, Copy)]
#[serde(rename_all = "camelCase")]
struct Options {
    /// Rescan by itself when the comics folder changes.
    watch_folder: bool,
    /// Read the details stored inside the comic files (ComicInfo.xml).
    read_file_details: bool,
    /// How many backups are kept.
    backups_keep: usize,
    /// Send your reading to YACReader's library too (see yacsync.rs).
    yacreader_sync: bool,
    /// Story arcs on screen, and their parts fetched from Comic Vine (a beta, off at first).
    #[serde(default)]
    story_arcs: bool,
    /// Keep the PC from sleeping while another device can read (see tray.rs).
    #[serde(default)]
    remote_awake: bool,
}

impl Options {
    fn load(conn: &Connection) -> Options {
        let get = |k: &str| db::get_setting(conn, k).ok().flatten();
        Options {
            watch_folder: get("watch_folder").is_none_or(|v| v != "0"),
            read_file_details: get("read_file_details").is_none_or(|v| v != "0"),
            backups_keep: backup::keep(conn),
            yacreader_sync: yacsync::enabled(conn),
            story_arcs: cv::arcs_on(conn),
            remote_awake: get("remote_awake").is_some_and(|v| v == "1"),
        }
    }

    fn save(&self, conn: &Connection) -> anyhow::Result<()> {
        let flag = |b: bool| if b { "1" } else { "0" };
        db::set_setting(conn, "watch_folder", flag(self.watch_folder))?;
        db::set_setting(conn, "read_file_details", flag(self.read_file_details))?;
        db::set_setting(conn, "backups_keep", &self.backups_keep.to_string())?;
        db::set_setting(conn, yacsync::SETTING, flag(self.yacreader_sync))?;
        db::set_setting(conn, cv::ARCS_SETTING, flag(self.story_arcs))?;
        db::set_setting(conn, "remote_awake", flag(self.remote_awake))
    }
}

/// Remove cached Home resume thumbnails for book `id`, optionally keeping `keep_page`.
pub(crate) fn clear_resume_thumbs(thumbs_dir: &Path, id: i64, keep_page: Option<usize>) {
    clear_pages(&thumbs_dir.join("resume"), id, keep_page);
}

/// The same in any folder of pages named by book and page.
fn clear_pages(dir: &Path, id: i64, keep_page: Option<usize>) {
    let prefix = format!("{id}-");
    let keep = keep_page.map(|p| format!("{id}-{p}.jpg"));
    for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with(&prefix) && keep.as_deref() != Some(name.as_str()) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Send your reading to YACReader if that's on, anything is waiting and YACReader is closed.
fn send_to_yacreader(state: &AppState) {
    let waiting = {
        let conn = state.conn.lock().unwrap();
        yacsync::enabled(&conn) && yacsync::pending(&conn) > 0
    };
    let Some(root) = state.root().filter(|_| waiting) else { return };
    match yacsync::flush(&state.db_path, &state.data_dir, &root) {
        Ok(0) => {}
        Ok(n) => eprintln!("sent reading of {n} books to YACReader"),
        Err(e) => eprintln!("couldn't send reading to YACReader: {e}"),
    }
}

/// Where `p` sits inside the comics folder `root`, with forward slashes.
pub(crate) fn rel_of(root: &Path, p: &Path) -> Option<String> {
    let norm = |p: &Path| p.to_string_lossy().replace('\\', "/").trim_end_matches('/').to_string();
    let (r, s) = (norm(root), norm(p));
    if s.len() <= r.len() || !s[..r.len()].eq_ignore_ascii_case(&r) || s.as_bytes()[r.len()] != b'/' {
        return None;
    }
    Some(s[r.len() + 1..].to_string())
}

/// Fingerprints for books that have none yet (see `files::fingerprint`), so a book moved or
/// renamed outside the app, or put back after going missing, is known again. Paused while you're
/// reading, and stopped by a scan or file job.
fn fill_fingerprints(state: &Shared, conn: &Connection) {
    let Some(root) = state.root() else { return };
    let rows: Vec<(i64, String)> = conn
        .prepare("SELECT id, rel_path FROM comics WHERE fp IS NULL AND (mtime IS NULL OR mtime>=0)")
        .and_then(|mut st| st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
        .unwrap_or_default();
    let mut batch: Vec<(i64, String)> = Vec::with_capacity(50);
    let flush = |batch: &mut Vec<(i64, String)>| {
        if batch.is_empty() {
            return;
        }
        if let Ok(tx) = conn.unchecked_transaction() {
            if let Ok(mut st) = tx.prepare_cached("UPDATE comics SET fp=?2 WHERE id=?1") {
                for (id, fp) in batch.iter() {
                    let _ = st.execute(rusqlite::params![id, fp]);
                }
            }
            let _ = tx.commit();
        }
        batch.clear();
    };
    for (id, rel) in rows {
        while now_ms() - state.last_page.load(Ordering::SeqCst) < 5000 {
            flush(&mut batch);
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        if state.scanning.load(Ordering::SeqCst) || state.jobs.busy.load(Ordering::SeqCst) {
            flush(&mut batch);
            return;
        }
        if let Ok(fp) = files::fingerprint(&root.join(&rel)) {
            batch.push((id, fp));
            if batch.len() >= 50 {
                flush(&mut batch);
            }
        }
    }
    flush(&mut batch);
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// Watch the comics folder, so books added or removed outside AionComics show up by themselves.
fn watch_library(state: &Shared) {
    let on = Options::load(&state.conn.lock().unwrap()).watch_folder;
    let watcher = state.root().filter(|_| on).and_then(|root| intake::watch(&root, state.changes.clone()).ok());
    *state.watcher.lock().unwrap() = watcher;
}

/// Windows can drop a folder's notices, or stop sending them, without a word. So coming back to the
/// window looks at the folder names too: when they aren't what the last scan went by, the library is
/// scanned and the folder watched afresh.
fn check_names(state: &Shared) {
    let quiet = |s: &Shared| !s.changes.pending() && !s.scanning.load(Ordering::SeqCst) && !s.jobs.busy.load(Ordering::SeqCst);
    if !quiet(state) {
        return;
    }
    let state = state.clone();
    std::thread::spawn(move || {
        // One look at a time, on a drive that may be waking up.
        let Ok(names) = state.names.try_lock() else { return };
        let Some(before) = *names else { return };
        if !Options::load(&state.read()).watch_folder {
            return;
        }
        let Some(now) = state.root().and_then(|root| intake::names_stamp(&root)) else { return };
        drop(names);
        if now != before && quiet(&state) {
            watch_library(&state);
            state.changes.touch();
        }
    });
}

/// Make the prints (see `print`) that pages will ask for and don't have one yet, a cover at a time,
/// giving way to reading and to a rescan.
/// Make the covers of these books that haven't been made yet, one at a time: paused while you're
/// reading, stopped by a scan (which starts this again when it's done).
fn make_covers(state: &Shared, ids: Vec<i64>) {
    for id in ids {
        if state.has_cover(id) {
            continue;
        }
        while now_ms() - state.last_page.load(Ordering::SeqCst) < 5000 {
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        if state.scanning.load(Ordering::SeqCst) {
            return;
        }
        let _ = make_cover(state, id, true);
    }
}

fn make_prints(state: &Shared, conn: &Connection) {
    let Ok(covers) = db::prints_wanted(conn) else { return };
    for id in covers {
        if state.has_print(id) {
            continue;
        }
        while now_ms() - state.last_page.load(Ordering::SeqCst) < 5000 {
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        if state.scanning.load(Ordering::SeqCst) {
            return;
        }
        let _ = print(state, id);
    }
}

/// Read the ComicInfo.xml of books not checked yet, a few at a time, on a connection of its own.
fn read_comic_info(app: &AppHandle, state: &Shared, conn: Connection, root: &Path) {
    if state.reading_info.swap(true, Ordering::SeqCst) {
        return;
    }
    let conn = Mutex::new(conn);
    let mut todo = Vec::new();
    loop {
        // Reading comes first: wait until no page has been asked for in a few seconds.
        while now_ms() - state.last_page.load(Ordering::SeqCst) < 5000 {
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        // Listed again at the end, for books that came or moved meanwhile.
        if todo.is_empty() {
            let Ok(all) = comicinfo::pending(&conn.lock().unwrap()) else { break };
            todo = all;
        }
        let some: Vec<_> = todo.drain(..todo.len().min(10)).collect();
        if some.is_empty() {
            break;
        }
        let Ok(changed) = comicinfo::step(&conn, root, &some) else { break };
        if !changed.is_empty() {
            let _ = app.emit("metadata-changed", serde_json::json!({ "comicId": null, "left": 0 }));
            // A ComicInfo.xml may name the book's Comic Vine issue.
            state.comicvine.nudge();
        }
        // A rescan picks up where this leaves off; don't compete with it for the drive.
        if state.scanning.load(Ordering::SeqCst) {
            break;
        }
    }
    state.reading_info.store(false, Ordering::SeqCst);
}

fn start_scan(app: &AppHandle, state: &Shared) {
    if state.scanning.swap(true, Ordering::SeqCst) {
        return;
    }
    let Some(root) = state.root() else {
        state.scanning.store(false, Ordering::SeqCst);
        return;
    };
    // What the folder watcher has seen up to here is found by this scan, so it needn't start one more:
    // adding or deleting a book is both a file job, which ends in a scan, and a change in the folder.
    let seen = state.changes.take();
    let (app, state) = (app.clone(), state.clone());
    let _ = app.emit("scan-started", ());
    std::thread::spawn(move || {
        // Separate connection so browsing stays responsive during a scan.
        let result = db::open(&state.db_path).and_then(|mut c| {
            // Read before the scan, so a rename during it still counts as one.
            let names = intake::names_stamp(&root);
            let stats = scan::scan(&mut c, &root)?;
            *state.names.lock().unwrap() = names;
            db::set_setting(&c, "last_scan", &serde_json::to_string(&stats)?)?;
            Ok((stats, c))
        });
        state.scanning.store(false, Ordering::SeqCst);
        match result {
            Ok((stats, c)) => {
                finish_scan(&app, &state, stats);
                after_scan(app, state, c, root);
            }
            Err(e) => {
                // Those changes weren't found after all.
                if seen {
                    state.changes.touch();
                }
                let _ = app.emit("scan-failed", e.to_string());
            }
        }
    });
}

fn finish_scan(app: &AppHandle, state: &Shared, stats: scan::ScanStats) {
    state.invalidate_scanned(&stats);
    for &id in &stats.ignored {
        state.invalidate_book(id);
    }
    for &id in &stats.refresh {
        state.invalidate_book(id);
        let _ = std::fs::remove_file(state.thumbs_dir.join(format!("{id}.jpg")));
        let _ = std::fs::remove_file(state.thumbs_dir.join("prints").join(format!("{id}.jpg")));
    }
    let _ = app.emit("library-changed", stats);
}

fn after_scan(app: AppHandle, state: Shared, mut c: Connection, root: PathBuf) {
    // New books in series already matched to Comic Vine can be matched straight away.
    state.comicvine.nudge();
    // Learn the page lists of the books you're likely to open next, so even a big CBR opens at once.
    // Wait a little first: on a spinning drive this shouldn't compete with the first book you open.
    std::thread::sleep(std::time::Duration::from_secs(10));
    let now = scan::now();
    let likely = [
        db::continue_reading(&c, now, 30),
        db::up_next(&c, 30),
        db::pick_up_again(&c, now, 30),
    ];
    let [going, _, earlier] = &likely;
    let begun: Vec<i64> = going.iter().chain(earlier).flatten().map(|c| c.id).collect();
    for card in likely.into_iter().flatten().flatten() {
        if let Ok((path, _)) = state.comic_path(card.id) {
            let _ = state.archives.listing(card.id, &path);
        }
    }
    held::fill(&state, begun);
    // The covers pages show first, made now so those pages don't wait on them.
    if let Ok(ids) = db::covers_wanted(&c, true) {
        make_covers(&state, ids);
    }
    // Fingerprints, so a book that goes missing can be known again when it turns up.
    fill_fingerprints(&state, &c);
    // Covers' colors, from the covers already made (new covers get theirs as they're made).
    if let Ok(n) = scan::cover_colors(&mut c, &state.thumbs_dir)
        && n > 0 {
        let _ = app.emit("library-changed", ());
    }
    // A cover printed for behind each series' name and its collection's, and for each
    // book on Home, so those pages never wait on one.
    make_prints(&state, &c);
    // Then every other book's cover, for series pages.
    if let Ok(ids) = db::covers_wanted(&c, false) {
        make_covers(&state, ids);
    }
    // Then the details stored inside the files themselves.
    if Options::load(&c).read_file_details {
        read_comic_info(&app, &state, c, &root);
    }
    look_through_books(&state, &root);
}

/// Look through the books never opened yet, newest first, so the first time doesn't wait on it (see
/// `Archives::look_through`). Paused while you're reading, and stopped by a scan or file job, which
/// ends in a scan that starts this again.
fn look_through_books(state: &Shared, root: &Path) {
    let Ok(conn) = db::open(&state.db_path) else { return };
    let rows: Vec<(i64, String)> = conn
        .prepare("SELECT id, rel_path FROM comics WHERE tall IS NULL AND (mtime IS NULL OR mtime>=0) ORDER BY id DESC")
        .and_then(|mut st| st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
        .unwrap_or_default();
    for (id, rel) in rows {
        while now_ms() - state.last_page.load(Ordering::SeqCst) < 5000 {
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        if state.scanning.load(Ordering::SeqCst) || state.jobs.busy.load(Ordering::SeqCst) || state.away.is_away() {
            return;
        }
        if let Some(tall) = state.archives.look_through(id, &root.join(&rel)) {
            // A long cover says so too, as when opening one.
            let _ = conn.execute("UPDATE comics SET tall=(?2 OR COALESCE(cover_ratio, 0)>=2.0) WHERE id=?1 AND tall IS NULL", rusqlite::params![id, tall]);
        }
        // Gently: the drive is shared with whatever you do next.
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
}

// ---------- image protocol: aion://localhost/cover/{id}, /print/{id}, /page/{id}/{n} ----------

fn respond(status: StatusCode, mime: &str, body: Vec<u8>, cache: bool) -> Response<Vec<u8>> {
    let mut b = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, mime)
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*");
    if cache {
        b = b.header(header::CACHE_CONTROL, "max-age=31536000, immutable");
    } else {
        b = b.header(header::CACHE_CONTROL, "no-store");
    }
    b.body(body).unwrap()
}

/// How many covers are made from their books at once.
const COVERS_AT_ONCE: usize = 3;

/// Covers being made, and covers a page is waiting on.
struct Slots {
    busy: usize,
    asked: usize,
}
static COVER_SLOTS: (Mutex<Slots>, Condvar) = (Mutex::new(Slots { busy: 0, asked: 0 }), Condvar::new());

/// A turn at making a cover, given back when dropped. A cover a page is waiting on goes first: one
/// made ahead in the background (`ahead`) only gets a turn when nothing else is being made or asked for.
struct CoverSlot;

impl CoverSlot {
    fn take(ahead: bool) -> CoverSlot {
        let (slots, freed) = &COVER_SLOTS;
        let mut s = slots.lock().unwrap();
        if ahead {
            while s.busy > 0 || s.asked > 0 {
                s = freed.wait(s).unwrap();
            }
        } else {
            s.asked += 1;
            while s.busy >= COVERS_AT_ONCE {
                s = freed.wait(s).unwrap();
            }
            s.asked -= 1;
        }
        s.busy += 1;
        CoverSlot
    }
}

impl Drop for CoverSlot {
    fn drop(&mut self) {
        let (slots, freed) = &COVER_SLOTS;
        slots.lock().unwrap().busy -= 1;
        freed.notify_all();
    }
}

fn cover(state: &AppState, id: i64) -> anyhow::Result<Vec<u8>> {
    make_cover(state, id, false)
}

fn make_cover(state: &AppState, id: i64, ahead: bool) -> anyhow::Result<Vec<u8>> {
    if id < 0 {
        // Outside books get fresh ids each session, so their covers aren't cached.
        let (path, _) = state.comic_path(id)?;
        return Ok(archive::make_thumbnail(&state.archives.first_page(id, &path)?)?.0);
    }
    let cached = state.thumbs_dir.join(format!("{id}.jpg"));
    if let Ok(b) = std::fs::read(&cached) {
        return Ok(b);
    }
    // Always made here, from the book itself: a few at a time, the rest waiting their turn, since
    // a page asking for dozens at once had them all fighting over the drive and every one arrived late.
    let _slot = CoverSlot::take(ahead);
    // Made by another request while this one waited.
    if let Ok(b) = std::fs::read(&cached) {
        return Ok(b);
    }
    let (path, _) = state.comic_path(id)?;
    // The quick way to its first page first (see `cover_page`); the full one if that won't do.
    let (thumb, ratio, color) = match state.archives.cover_page(id, &path).and_then(|p| archive::make_thumbnail_with_color(&p)) {
        Ok(t) => t,
        Err(_) => archive::make_thumbnail_with_color(&state.archives.first_page(id, &path)?)?,
    };
    if std::fs::write(&cached, &thumb).is_ok() {
        state.note_cover_ready(id);
    }
    let conn = state.conn.lock().unwrap();
    let _ = db::set_cover_ratio(&conn, id, ratio);
    if let Some(c) = color {
        let _ = db::set_cover_color(&conn, id, &c);
    }
    Ok(thumb)
}

/// Where a cover's print is kept (see `archive::make_print`).
fn print_path(state: &AppState, id: i64) -> PathBuf {
    state.thumbs_dir.join("prints").join(format!("{id}.jpg"))
}

/// A cover's print for behind a collection's name, made once and kept. Made from the first page
/// alone, so a CBR isn't unpacked for it.
fn print(state: &AppState, id: i64) -> anyhow::Result<Vec<u8>> {
    anyhow::ensure!(id > 0, "prints are kept for library books only");
    let cached = print_path(state, id);
    if let Ok(b) = std::fs::read(&cached) {
        return Ok(b);
    }
    let (path, _) = state.comic_path(id)?;
    let print = archive::make_print(&state.archives.first_page(id, &path)?)?;
    let _ = std::fs::create_dir_all(cached.parent().unwrap());
    if std::fs::write(&cached, &print).is_ok() {
        state.note_print_ready(id);
    }
    Ok(print)
}

/// Small cached resume-page thumbnail for Home's Continue Reading pile (~20-40 KB each).
/// Never updates `reading`/`last_page`, never triggers read-ahead, and falls back to the book's
/// cover for solid archives that aren't already in RAM so visiting Home never unpacks a solid book.
fn resume_thumb(state: &AppState, id: i64, n: usize) -> anyhow::Result<Vec<u8>> {
    anyhow::ensure!(id > 0, "resume thumbs are for library books only");
    let dir = state.thumbs_dir.join("resume");
    let cached = dir.join(format!("{id}-{n}.jpg"));
    if let Ok(b) = std::fs::read(&cached) {
        return Ok(b);
    }
    let (path, _) = state.comic_path(id)?;
    let Some(bytes) = state.archives.page_if_ready(id, &path, n)? else {
        return cover(state, id);
    };
    let thumb = archive::make_page_thumb(&bytes)?;
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(&cached, &thumb);
    Ok(thumb)
}

/// Proactively warm immediate neighbor pages into the unified RAM cache (`SingleFlight` coalesces
/// with any concurrent frontend prefetch so pages are never read twice).
fn warm_neighbors(state: &Shared, id: i64, path: PathBuf, n: usize, screen_h: Option<u32>, remote_client: bool) {
    let s = state.clone();
    std::thread::spawn(move || {
        let Ok(listing) = s.archives.listing(id, &path) else { return };
        let count = listing.pages.len();
        let deltas: &[isize] = if remote_client { &[1] } else { &[1, 2, -1] };
        for &d in deltas {
            let p = n as isize + d;
            if p < 0 || (p as usize) >= count {
                continue;
            }
            let p = p as usize;
            if let Some(h) = screen_h {
                let _ = s.archives.screen_page(id, &path, p, h, pagecache::Priority::Prefetch);
            } else {
                let _ = s.archives.raw_page(id, &path, p, pagecache::Priority::Prefetch);
            }
        }
    });
}

/// Page `n` of book `id` is being read: what's done in the background gives way, and follows it.
/// (Not for a page only got ready, see `ready_comic`.)
fn page_asked(state: &Shared, id: i64, n: usize) {
    state.last_page.store(now_ms(), Ordering::SeqCst);
    *state.reading.lock().unwrap() = Some((id, n));
}

/// A cover, print, resume leaf, thumb, or page, by its address ("cover/12", "screen/12/3/1440"):
/// for the window and for another device reading through the web server (see remote.rs).
/// Returns `(bytes, mime, allow_http_disk_cache)`.
fn image(state: &Shared, path: &str, remote_client: bool) -> anyhow::Result<(Vec<u8>, &'static str, bool)> {
    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
    if remote_client {
        remote::validate_image(&parts)?;
    }
    match parts.as_slice() {
        ["cover", id] => id
            .parse()
            .map_err(anyhow::Error::from)
            .and_then(|id| cover(state, id))
            .map(|b| (b, "image/jpeg", true)),
        ["plancover", plan, index] => (|| Ok((plan_cover(state, plan.parse()?, index.parse()?)?, "image/jpeg", true)))(),
        ["print", id] => id
            .parse()
            .map_err(anyhow::Error::from)
            .and_then(|id| print(state, id))
            .map(|b| (b, "image/jpeg", true)),
        ["resume", id, n] => (|| {
            let id: i64 = id.parse()?;
            let n: usize = n.parse()?;
            Ok((resume_thumb(state, id, n)?, "image/jpeg", true))
        })(),
        ["held", id, n] => (|| Ok((held::picture(state, id.parse()?, n.parse()?)?, "image/jpeg", false)))(),
        ["thumb", id, n] => (|| {
            let id: i64 = id.parse()?;
            let n: usize = n.parse()?;
            let (path, _) = state.comic_path(id)?;
            let thumb = state.archives.thumb_page(id, &path, n)?;
            warm::all_ram_thumbs(state, id);
            Ok((thumb, "image/jpeg", false))
        })(),
        // A page shown whole on a screen `h` pixels tall: rendered/resized on the fly with SIMD
        // into the unified RAM cache (or passed through raw if it already fits).
        ["screen", id, n, h] => (|| {
            let (id, n, h): (i64, usize, u32) = (id.parse()?, n.parse()?, h.parse()?);
            let ahead = state.archives.cache.only_ready(id);
            if !ahead {
                page_asked(state, id, n);
            }
            let (path, _) = state.comic_path(id)?;
            let (bytes, mime, _) = state.archives.screen_page(id, &path, n, h, pagecache::Priority::Foreground)?;
            if !ahead {
                warm_neighbors(state, id, path, n, Some(h), remote_client);
            }
            Ok((bytes, mime, false))
        })(),
        ["page", id, n] => (|| {
            let id: i64 = id.parse()?;
            let n: usize = n.parse()?;
            let ahead = state.archives.cache.only_ready(id);
            if !ahead {
                page_asked(state, id, n);
            }
            let (path, _) = state.comic_path(id)?;
            let (bytes, mime) = state.archives.page_first(id, &path, n)?;
            if !ahead {
                warm_neighbors(state, id, path, n, None, remote_client);
            }
            Ok((bytes, mime, false))
        })(),
        _ => Err(anyhow::anyhow!("not found")),
    }
}

fn handle_image(state: &Shared, req: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    match image(state, req.uri().path(), false) {
        Ok((body, mime, cache)) => respond(StatusCode::OK, mime, body, cache),
        Err(e) => respond(StatusCode::NOT_FOUND, "text/plain", e.to_string().into_bytes(), false),
    }
}

fn arg<T: serde::de::DeserializeOwned>(args: &serde_json::Value, key: &str) -> Result<T, String> {
    serde_json::from_value(args.get(key).cloned().unwrap_or(serde_json::Value::Null)).map_err(|e| format!("{key}: {e}"))
}

fn out<T: Serialize>(r: CmdResult<T>) -> Result<serde_json::Value, String> {
    r.and_then(|v| serde_json::to_value(v).map_err(err))
}

/// What another device may ask for, by the same names and arguments the window uses: browsing,
/// reading, and keeping your place, bookmarks and Want to read. Nothing that removes, adds, edits
/// or changes settings.
fn remote_call(app: &AppHandle, cmd: &str, a: &serde_json::Value) -> Result<serde_json::Value, String> {
    use tauri::async_runtime::block_on;
    remote::validate_args(cmd, a)?;
    let st = || app.state::<Shared>();
    match cmd {
        "get_settings" => reader_settings(st()),
        "boot" => {
            let s = st();
            let has_root = s.root().is_some();
            let scanning = s.scanning.load(Ordering::SeqCst);
            let conn = s.read();
            let mut b = compute_boot(&conn, has_root, scanning, None).map_err(err)?;
            b.test_home = false;
            b.open_request = None;
            out(Ok(b))
        }
        "home" => out(home(st())),
        "nav" => out(nav(st())),
        "search" => out(search(st(), arg(a, "q")?)),
        "collection" => out(collection(st(), arg(a, "id")?)),
        "series" => out(series(st(), arg(a, "id")?)),
        "series_end" => out(series_end(st(), arg(a, "id")?)),
        "people" => out(people(st(), arg(a, "kind")?, arg(a, "name")?)),
        "want_list" => out(want_list(st())),
        "set_wanted" => out(set_wanted(st(), arg(a, "series")?, arg(a, "book")?, arg(a, "on")?)),
        "book_stats" => out(book_stats(st(), arg(a, "id")?)),
        "rate_book" => out(rate_book(st(), arg(a, "id")?, arg(a, "stars")?)),
        "rate_series" => out(rate_series(st(), arg(a, "id")?, arg(a, "stars")?)),
        "suggestions" => out(suggestions(st(), arg(a, "tzMinutes")?)),
        "skip_suggestion" => out(skip_suggestion(st(), arg(a, "id")?)),
        "reading_stats" => out(reading_stats(st(), arg(a, "tzMinutes")?)),
        "open_comic" => out(block_on(open_comic(st(), arg(a, "id")?, arg(a, "screen")?))),
        "close_comic" => out({
            close_comic(st(), arg(a, "id")?);
            Ok(())
        }),
        "book_trouble" => out(book_trouble(st(), arg(a, "id")?)),
        "page_panels" => out(block_on(page_panels(st(), arg(a, "id")?, arg(a, "page")?, arg(a, "rtl")?))),
        "panels_ahead" => out({
            panels_ahead(st(), arg(a, "id")?, arg(a, "from")?, arg(a, "rtl")?);
            Ok(())
        }),
        "save_progress" => out(save_progress(st(), arg(a, "id")?, arg(a, "page")?, arg(a, "pageCount")?)),
        "save_guided_spot" => out(save_guided_spot(st(), arg(a, "id")?, arg(a, "spot")?)),
        "toggle_bookmark" => out(toggle_bookmark(st(), arg(a, "id")?, arg(a, "page")?)),
        "comic_meta" => out(comic_meta(st(), arg(a, "id")?)),
        "casts" => out(casts(st(), arg(a, "ids")?)),
        "cv_status" => { let mut status = cv_status(st())?; status.last_error = None; out(Ok(status)) },
        "cv_about" => out(block_on(cv_about(st(), arg(a, "kind")?, arg(a, "name")?, arg(a, "whole")?))),
        "cv_book_covers" => out(block_on(cv_book_covers(st(), arg(a, "id")?))),
        "cv_book_faces" => out(block_on(cv_book_faces(st(), arg(a, "id")?))),
        "cv_book_teams" => out(block_on(cv_book_teams(st(), arg(a, "id")?))),
        "take_open_request" => Ok(serde_json::Value::Null),
        // The phone app keeping a copy of a book: its file's name and size, and its series.
        "book_file" => {
            let id: i64 = arg(a, "id")?;
            let s = st();
            let (path, _) = s.comic_path(id).map_err(err)?;
            let size = std::fs::metadata(&path).map_err(err)?.len();
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("book.cbz").to_string();
            let series: String = s
                .read()
                .query_row("SELECT s.name FROM comics c JOIN series s ON s.id=c.series_id WHERE c.id=?1", [id], |r| r.get(0))
                .map_err(err)?;
            Ok(serde_json::json!({ "name": name, "size": size, "series": series }))
        }
        // Where you are in the books the phone app keeps copies of, to bring both up to date.
        "progress_of" => {
            let ids: Vec<i64> = arg(a, "ids")?;
            let state = st();
            let conn = state.read();
            let mut q = conn
                .prepare_cached("SELECT current_page, num_pages, read, last_read_at FROM comics WHERE id=?1")
                .map_err(err)?;
            let found: Vec<serde_json::Value> = ids
                .iter()
                .filter_map(|&id| {
                    q.query_row([id], |r| {
                        Ok(serde_json::json!({
                            "id": id,
                            "page": r.get::<_, i64>(0)?,
                            "pages": r.get::<_, Option<i64>>(1)?,
                            "read": r.get::<_, bool>(2)?,
                            "lastReadAt": r.get::<_, Option<i64>>(3)?,
                        }))
                    })
                    .ok()
                })
                .collect();
            Ok(serde_json::Value::Array(found))
        }
        _ => Err("That can only be done on the PC.".into()),
    }
}

/// For testing a fresh start: a folder to keep all of the app's own data in, instead of the real ones.
fn test_home() -> Option<PathBuf> {
    std::env::var_os("AION_TEST_HOME").map(PathBuf::from)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
/// Anything that goes wrong badly enough to close AionComics (it closes at once: see `panic` in
/// Cargo.toml) is written to crash.log beside the library database first, so it can be looked into
/// afterward. Kept small: past 64 KB it starts over.
fn crash_log(data_dir: &Path) {
    let path = data_dir.join("crash.log");
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        use std::io::Write;
        let what = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "(no message)".into());
        let place = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let thread = std::thread::current().name().unwrap_or("unnamed").to_string();
        if std::fs::metadata(&path).is_ok_and(|m| m.len() > 64 * 1024) {
            let _ = std::fs::remove_file(&path);
        }
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
            let _ = writeln!(f, "{} {} on {thread} at {place}: {what}", scan::now(), env!("CARGO_PKG_VERSION"));
        }
        before(info);
    }));
}

/// Predict the standard Tauri app data & cache directories so DB initialization can run in
/// parallel with WebView2 startup. Verified against `app.path()` in `setup()`.
fn predicted_dirs() -> Option<(PathBuf, PathBuf)> {
    if let Some(home) = test_home() {
        return Some((home.join("data"), home.join("cache")));
    }
    #[cfg(windows)]
    {
        let data = PathBuf::from(std::env::var_os("APPDATA")?).join("com.aion.comics");
        let cache = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("com.aion.comics");
        Some((data, cache))
    }
    #[cfg(not(windows))]
    None
}

fn clear_restored_thumbnails(thumbs: &Path) {
    for dir in [thumbs.to_owned(), thumbs.join("prints"), thumbs.join("resume"), held::dir(thumbs)] {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = entry.file_name();
            if let Some(stem) = name.to_str().and_then(|s| s.strip_suffix(".jpg"))
                && stem.split('-').all(|part| part.parse::<u64>().is_ok()) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

/// Build `AppState` quickly so window creation and WebView2 startup begin immediately, then
/// warm `boot_cache` and migrate secrets on a background thread while WebView2 boots.
fn init_state(data_dir: PathBuf, cache_dir: PathBuf) -> anyhow::Result<Shared> {
    let thumbs_dir = cache_dir.join("thumbs");
    // Archives inside dropped archives are looked into here.
    let _ = intake::SCRATCH.set(cache_dir.join("bundles"));
    std::fs::create_dir_all(&data_dir)?;
    std::fs::create_dir_all(&thumbs_dir)?;
    crash_log(&data_dir);
    let db_path = data_dir.join("library.db");
    // A backup you chose to restore goes in before anything opens the database.
    let (restored, mut backup_error) = match backup::install(&data_dir, &db_path, &thumbs_dir) {
        Ok(restored) => (restored, None),
        Err(e) => (false, Some(format!("Couldn't restore the backup. The current library was kept.\n\n{}", err(e)))),
    };
    if db_path.try_exists()? {
        anyhow::ensure!(db_path.metadata()?.len() > 0, "The library database is empty.");
    } else if !backup::list(&backup::dir(&data_dir))?.is_empty() {
        anyhow::bail!("The library database is missing.");
    }
    let conn = db::open(&db_path)?;
    conn.prepare("SELECT comics.rel_path,series.name,settings.key,bookmarks.page FROM comics,series,settings,bookmarks LIMIT 0")?;
    if restored {
        if let Err(e) = backup::prune(&backup::dir(&data_dir), backup::keep(&conn)) {
            backup_error = Some(format!("Library restored. Couldn't remove older backups.\n\n{}", err(e)));
        }
    }
    let enhanced_panels = db::get_setting(&conn, panelmodel::SETTING)
        .ok()
        .flatten()
        .is_some_and(|v| v == "1");
    let panel_model = panelmodel::PanelModel::new(panelmodel::folder(), enhanced_panels);
    let readers = ReadPool::open(&db_path, 1, 3)?;
    let state: Shared = Arc::new(AppState {
        data_dir: data_dir.clone(),
        backup_error,
        restored,
        mirror: Default::default(),
        db_path,
        conn: Mutex::new(conn),
        readers,
        thumbs_dir,
        archives: archive::Archives::new(&cache_dir),
        scanning: AtomicBool::new(false),
        external: Mutex::new(Vec::new()),
        comicvine: cv::Client::new(&cache_dir, None),
        metron: metron::Client::new(&cache_dir),
        changes: intake::Changes::new(),
        watcher: Mutex::new(None),
        away: Default::default(),
        names: Mutex::new(None),
        reading_info: AtomicBool::new(false),
        last_page: std::sync::atomic::AtomicI64::new(0),
        open_request: Mutex::new(comic_arg(std::env::args())),
        warming: Mutex::new(None),
        readying: std::sync::atomic::AtomicU64::new(0),
        reading: Mutex::new(None),
        health: Default::default(),
        outside_panels: Mutex::new(std::collections::HashMap::new()),
        panel_model,
        jobs: Default::default(),
        jobs_ready: Once::new(),
        boot_cache: (Mutex::new(None), Condvar::new()),
        root_cache: RwLock::new(None),
        path_cache: RwLock::new(HashMap::new()),
        ready_covers: RwLock::new(None),
        ready_prints: RwLock::new(None),
    });
    // Pre-compute the initial Home/Nav boot payload and load Comic Vine DPAPI key in parallel
    // with native window + WebView2 creation so neither blocks showing the window.
    let warm = state.clone();
    std::thread::spawn(move || {
        let root = warm.root();
        let boot = {
            let r = warm.read();
            compute_boot(&r, root.is_some(), false, None).ok()
        };
        {
            let mut slot = warm.boot_cache.0.lock().unwrap();
            if slot.is_none() {
                *slot = Some(boot);
            }
            warm.boot_cache.1.notify_all();
        }
        let key = {
            let conn = warm.conn.lock().unwrap();
            secrets::migrate(&conn, &warm.data_dir, restored).ok().flatten()
        };
        if key.is_some() {
            warm.comicvine.set_key(key);
        }
        if let Some(key) = secrets::key(&warm.data_dir, secrets::METRON) {
            warm.metron.set_key(Some(key));
        }
    });
    Ok(state)
}

fn backup_warning(app: &AppHandle, message: String) {
    use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
    eprintln!("{message}");
    app.dialog().message(message).title("AionComics backups").kind(MessageDialogKind::Warning).show(|_| {});
}

pub fn run() {
    // Start opening SQLite and pre-computing the Home/Nav boot payload on a background thread
    // while WebView2 initializes on the main thread.
    // A second launch must pass the single-instance check before consuming a restore.
    let pre_init = predicted_dirs().filter(|(d, _)| !backup::pending(d)).map(|(d, c)| {
        let (dc, cc) = (d.clone(), c.clone());
        let handle = std::thread::spawn(move || init_state(dc, cc));
        (d, c, handle)
    });
    let pre_init = Mutex::new(pre_init);

    let mut builder = tauri::Builder::default();
    // One AionComics at a time: opening a comic from Explorer while it runs opens it in that window.
    // (AION_MULTI_INSTANCE lets a test copy run beside it.)
    if std::env::var_os("AION_MULTI_INSTANCE").is_none() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            tray::open(app);
            if let Some(path) = comic_arg(argv) {
                let _ = app.emit("open-file", path);
            }
        }));
    }
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .on_window_event(|w, event| match event {
            tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_) => {
                window::note(w);
                window::rest(w);
            }
            // Closing, and whenever you leave it, in case the PC goes off with the window still open.
            tauri::WindowEvent::CloseRequested { api, .. } => {
                if let Some(state) = w.try_state::<Shared>() {
                    window::save(&state.data_dir);
                    if tray::closing(w) {
                        api.prevent_close();
                    } else {
                        state.panel_model.stop();
                    }
                }
            }
            tauri::WindowEvent::Focused(false) => {
                if let Some(state) = w.try_state::<Shared>() {
                    window::save(&state.data_dir);
                }
            }
            tauri::WindowEvent::Focused(true) => {
                if let Some(state) = w.try_state::<Shared>() {
                    check_names(&state);
                }
            }
            _ => {}
        })
        .register_asynchronous_uri_scheme_protocol("aion", |ctx, request, responder| {
            let Some(shared) = ctx.app_handle().try_state::<Shared>() else {
                responder.respond(Response::builder().status(503).body(Vec::<u8>::new()).unwrap());
                return;
            };
            let state = shared.inner().clone();
            tauri::async_runtime::spawn_blocking(move || {
                responder.respond(handle_image(&state, &request));
            });
        })
        .setup(move |app| {
            let (data_dir, cache_dir) = match test_home() {
                Some(home) => (home.join("data"), home.join("cache")),
                None => (app.path().app_data_dir()?, app.path().app_cache_dir()?),
            };
            let loaded = match pre_init.lock().unwrap().take() {
                Some((pd, pc, handle)) if pd == data_dir && pc == cache_dir => {
                    handle.join().unwrap_or_else(|_| init_state(data_dir.clone(), cache_dir.clone()))
                }
                _ => init_state(data_dir.clone(), cache_dir.clone()),
            };
            app.manage(backup::recovery::Recovery::new(data_dir.clone(), loaded.as_ref().err().map(err)));
            let state = match loaded {
                Ok(state) => state,
                Err(_) => {
                    tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::App("recovery".into()))
                        .title("AionComics recovery").inner_size(860., 700.).build()?;
                    return Ok(());
                }
            };
            app.manage(state.clone());
            // A phone app paired with this PC reads from it: sharing comes back on as it was.
            {
                let (app, state) = (app.handle().clone(), state.clone());
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(2));
                    remote::resume(&app, &state.conn.lock().unwrap());
                    let icon = app.clone();
                    let _ = app.run_on_main_thread(move || tray::sync(&icon));
                });
            }
            {
                let app = app.handle().clone();
                state.panel_model.on_better(move |id, page| {
                    let _ = app.emit("panels-better", (id, page));
                });
            }
            // Create the main window visibly at its saved placement with its dark native background
            // so the OS frame paints immediately (~40ms) while WebView2 initializes inside it.
            let initial = window::initial_placement(app.handle(), &data_dir);
            let mut wb = tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::App("index.html".into()))
                .title("AionComics")
                .min_inner_size(960.0, 600.0)
                .decorations(false)
                .shadow(true)
                .background_color(tauri::window::Color(0x1a, 0x1b, 0x1d, 0xff))
                .additional_browser_args(BROWSER_ARGS)
                .visible(true);
            if state.restored {
                // Apply the restored preferences before Svelte reads them, once per restart.
                let prefs = db::get_setting(&state.read(), backup::selective::PREFS)?
                    .and_then(|v| serde_json::from_str::<HashMap<String, String>>(&v).ok());
                if let Some(prefs) = prefs {
                    let keys = serde_json::to_string(&backup::PREFERENCE_KEYS)?;
                    let json = serde_json::to_string(&prefs)?;
                    wb = wb.initialization_script(format!(r#"
                        if (window === window.top) {{
                            try {{
                                if (!sessionStorage.getItem('aion.restored')) {{
                                    const prefs = {json};
                                    for (const k of {keys}) {{
                                        if (typeof prefs[k] === 'string') localStorage.setItem(k, prefs[k]);
                                        else localStorage.removeItem(k);
                                    }}
                                    sessionStorage.setItem('aion.restored', '1');
                                }}
                            }} catch {{}}
                        }}"#));
                }
            }
            if let Some(ref p) = initial {
                wb = wb.position(p.x, p.y).inner_size(p.width, p.height).maximized(p.maximized);
            } else {
                wb = wb.inner_size(1400.0, 900.0).center();
            }
            let main_win = wb.build()?;
            if let Some(e) = &state.backup_error {
                backup_warning(app.handle(), e.clone());
            }
            if let Some(ref p) = initial {
                window::settle_physical(&main_win, p);
            }
            #[cfg(windows)]
            if let Ok(h) = main_win.hwnd() {
                edge::attach(h);
            }
            // Start all non-UI background work off the main thread so the event loop and initial
            // IPC/paint start immediately.
            let (app_bg, state_bg, legacy_pages, legacy_thumb_pages) = (
                app.handle().clone(),
                state.clone(),
                cache_dir.join("pages"),
                state.thumbs_dir.join("pages"),
            );
            std::thread::spawn(move || {
                // File jobs: recover unfinished jobs and start the worker immediately off the UI thread.
                state_bg.ensure_jobs_recovered();
                jobs::start(app_bg.clone(), state_bg.clone());

                // Watch the comics folder off the main thread so a sleeping external drive never
                // delays window startup.
                watch_library(&state_bg);
                away::start(app_bg.clone(), state_bg.clone());
                {
                    let (state, app) = (state_bg.clone(), app_bg.clone());
                    std::thread::spawn(move || loop {
                        std::thread::sleep(std::time::Duration::from_secs(1));
                        if state.changes.settled(4000) {
                            // Not in the middle of a scan or a file job, or with the drive away: after that.
                            if state.scanning.load(Ordering::SeqCst) || state.jobs.busy.load(Ordering::SeqCst) || state.away.is_away() {
                                state.changes.touch();
                            } else {
                                start_scan(&app, &state);
                            }
                        }
                    });
                }

                // Wait for the first screen to settle before starting scans, cleanup, backups, or
                // Comic Vine background passes.
                std::thread::sleep(STARTUP_QUIET);

                intake::tidy_scratch();
                archive::cleanup_stale_temp();
                if legacy_thumb_pages.exists() {
                    let _ = std::fs::remove_dir_all(&legacy_thumb_pages);
                }
                warm::panels_when_idle(&state_bg);

                // Comic Vine details (credits, characters, story arcs) trickle in on their own thread.
                {
                    let (state, app) = (state_bg.clone(), app_bg.clone());
                    std::thread::spawn(move || {
                        cv::run_queue(&state.comicvine, &state.db_path, |comic_id, left| {
                            let _ = app.emit("metadata-changed", serde_json::json!({ "comicId": comic_id, "left": left }));
                        });
                    });
                }
                // A copy of the database a day, on a connection of its own.
                backup::mirror::start(app_bg.clone(), state_bg.clone());
                {
                    let (state, app) = (state_bg.clone(), app_bg.clone());
                    let mut warned = false;
                    std::thread::spawn(move || loop {
                        let dir = backup::dir(&state.data_dir);
                        let result = backup::due(&dir, scan::now()).and_then(|due| {
                            if due {
                                backup::create(&db::open(&state.db_path)?, &dir, scan::now(), "Automatic")?;
                                state.mirror.wake();
                            }
                            Ok(())
                        });
                        if let Err(e) = result {
                            if !warned {
                                backup_warning(&app, format!("Automatic backup failed. Check Settings > Backups. AionComics will try again in an hour.\n\n{}", err(e)));
                            }
                            warned = true;
                        } else {
                            warned = false;
                        }
                        std::thread::sleep(std::time::Duration::from_secs(3600));
                    });
                }
                // Your reading, sent to YACReader while it's closed, when that's on in Settings.
                {
                    let state = state_bg.clone();
                    std::thread::spawn(move || loop {
                        std::thread::sleep(std::time::Duration::from_secs(20));
                        send_to_yacreader(&state);
                    });
                }

                shellthumb::ensure_registered();
                // Before the scan, which sets aside what it can't find (see missing.rs).
                if let Err(e) = missing::expire(&state_bg.conn.lock().unwrap(), scan::now()) {
                    eprintln!("couldn't let go of long-missing books: {e}");
                }
                start_scan(&app_bg, &state_bg);
                if legacy_pages.exists() {
                    let _ = std::fs::remove_dir_all(&legacy_pages);
                }
                // Once is enough: only CBR lists are saved, and going over them all reads every one.
                let pruned = db::get_setting(&state_bg.read(), LISTINGS_PRUNED).ok().flatten().is_some();
                if !pruned {
                    state_bg.archives.prune_non_rar_listings();
                    let _ = db::set_setting(&state_bg.conn.lock().unwrap(), LISTINGS_PRUNED, "1");
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::settings::get_settings,
            commands::settings::set_edge,
            commands::settings::window_shape,
            commands::settings::set_library_root,
            commands::settings::rescan,
            commands::settings::backups,
            commands::settings::backup_now,
            commands::settings::edit_backup,
            commands::settings::export_backup,
            commands::settings::backup_destination,
            commands::settings::set_backup_destination,
            commands::settings::export_portable,
            commands::settings::save_backup_preferences,
            backup::recovery::preview_backup,
            backup::recovery::cancel_preview,
            backup::recovery::restore_backup,
            backup::recovery::recovery_info,
            backup::recovery::latest_verified,
            commands::library::boot,
            commands::library::home,
            commands::library::nav,
            commands::library::search,
            commands::library::mark_read_before,
            commands::library::dismiss_backfill,
            commands::library::set_series_read,
            commands::library::reveal,
            commands::library::collection,
            commands::library::series,
            commands::library::series_covers,
            commands::library::series_end,
            commands::library::people,
            commands::library::duplicates,
            commands::library::health_start,
            commands::library::health_stop,
            commands::library::health_status,
            commands::library::health_recheck,
            commands::library::ignore_duplicate,
            commands::library::book_stats,
            commands::library::reading_stats,
            commands::reading::open_comic,
            commands::reading::ready_comic,
            commands::reading::close_comic,
            commands::reading::book_trouble,
            commands::reading::page_panels,
            commands::reading::panels_ahead,
            commands::reading::save_progress,
            commands::reading::save_guided_spot,
            commands::library::set_read,
            commands::library::set_read_many,
            commands::library::hide_from_reading,
            commands::library::hide_many_from_reading,
            commands::library::want_list,
            commands::library::set_wanted,
            commands::library::unhide_from_reading,
            commands::library::taken_off_reading,
            commands::library::restore_reading,
            commands::reading::open_path,
            commands::reading::save_page,
            commands::reading::extract_pages,
            commands::reading::toggle_bookmark,
            commands::reading::set_user_panels,
            commands::comicvine::comic_meta,
            commands::comicvine::casts,
            commands::settings::set_options,
            commands::settings::open_data_folder,
            commands::settings::panel_model_status,
            commands::settings::set_panel_model_enabled,
            commands::comicvine::edit_comic_meta,
            commands::comicvine::cv_status,
            commands::comicvine::cv_open_site,
            commands::library::set_edition,
            commands::library::set_editions,
            commands::library::restore_editions,
            commands::comicvine::cv_set_key,
            commands::settings::install_kind,
            commands::settings::open_release,
            commands::settings::open_project_page,
            commands::settings::open_support_page,
            commands::library::rate_book,
            commands::library::rate_series,
            commands::library::suggestions,
            commands::library::skip_suggestion,
            commands::comicvine::cv_search,
            commands::comicvine::cv_volume_issues,
            commands::comicvine::cv_about,
            commands::comicvine::cv_details_now,
            commands::comicvine::cv_book_covers,
            commands::comicvine::cv_book_faces,
            commands::comicvine::cv_book_teams,
            commands::comicvine::metron_fill,
            commands::comicvine::metron_status,
            commands::comicvine::metron_open_site,
            commands::comicvine::metron_open_license,
            commands::comicvine::metron_set_key,
            commands::comicvine::cv_plan,
            commands::comicvine::cv_ahead,
            commands::comicvine::cv_apply,
            commands::comicvine::cv_apply_book,
            commands::comicvine::cv_apply_books,
            commands::comicvine::cv_book_query,
            commands::comicvine::cv_other_count,
            commands::comicvine::cv_find_others,
            commands::comicvine::cv_arc,
            commands::library::series_arcs,
            commands::library::rename_tab,
            commands::library::name_arc,
            commands::comicvine::cv_missing,
            commands::comicvine::cv_apply_others,
            commands::filework::plan_add,
            commands::filework::queue_add,
            commands::filework::delete_check,
            commands::filework::queue_delete,
            commands::filework::queue_move,
            commands::filework::jobs_list,
            commands::filework::job_action,
            commands::filework::job_retry,
            commands::filework::reveal_path,
            commands::filework::series_at,
            commands::filework::cv_after_adding,
            commands::filework::queue_undo,
            commands::filework::file_log,
            commands::filework::missing_list,
            commands::filework::missing_forget,
            commands::filework::missing_restore,
            commands::filework::drive_status,
            away::drive_away,
            held::held_page,
            commands::filework::recycle_bin,
            commands::settings::start_fresh,
            commands::library::set_series_reading,
            commands::library::set_format_order,
            commands::library::set_library_reading,
            commands::filework::remove_books,
            commands::filework::hidden_list,
            commands::filework::put_back,
            commands::settings::preview_folders,
            commands::settings::apply_folders,
            commands::library::new_library,
            commands::settings::take_open_request,
            commands::settings::remote_status,
            commands::settings::set_remote,
            commands::settings::new_remote_code,
            commands::settings::keep_sharing,
            commands::settings::quit,
            reports::report_list,
            reports::report_save,
            reports::report_delete,
            reports::report_delete_all,
            reports::report_add_file,
            reports::report_copy_file,
            reports::report_file,
            reports::report_remove_file,
            reports::report_export,
            reports::report_diagnostics,
            reports::report_crash_pending,
            reports::report_crash_seen,
            reports::report_screenshot,
            reports::report_preview,
            reports::report_send,
            reports::report_send_waiting,
            reports::report_refresh,
            reports::report_reply
        ])
        .build(tauri::generate_context!())
        .expect("error while running AionComics")
        .run(|app, event| {
            // The last of your reading goes to YACReader on the way out.
            if let tauri::RunEvent::Exit = event {
                let Some(state) = app.try_state::<Shared>() else { return };
                state.archives.cleanup_temp();
                send_to_yacreader(state.inner());
                let _ = state.conn.lock().unwrap().execute_batch("PRAGMA optimize;");
            }
        });
}

#[cfg(test)]
mod adding {
    use super::*;

    fn place(index: usize, origin: &str, status: &'static str) -> intake::Placement {
        intake::Placement {
            index,
            source: format!("{origin}/{index}.cbz"),
            origin: origin.into(),
            file_name: format!("{index}.cbz"),
            folder: Some("DC/Saga".into()),
            status,
            problem: None,
            fixed_name: None,
            there_size: None,
            how: "copy",
            size: 1,
            from: Some(intake::Source::File(PathBuf::from(format!("{origin}/{index}.cbz")))),
            guess: String::new(),
            section: None,
            replaces: None,
            there: None,
        }
    }

    #[test]
    fn an_original_goes_only_when_all_its_books_are_in() {
        let root = std::env::temp_dir().join(format!("aion-orig-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let out = std::env::temp_dir();
        let o = |n: &str| out.join(n).to_string_lossy().into_owned();
        let places = vec![
            // All added, or already there: goes.
            place(0, &o("a"), "add"),
            place(1, &o("a"), "exists"),
            place(2, &o("a"), "add"),
            // One with its name taken, skipped: stays.
            place(3, &o("b"), "add"),
            place(4, &o("b"), "name-taken"),
            // One with no place: stays.
            place(5, &o("c"), "add"),
            place(6, &o("c"), "no-place"),
        ];
        let added: std::collections::HashSet<usize> = [0, 2, 3, 5].into();
        assert_eq!(originals_to_bin(&root, &places, &added), vec![o("a")]);
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod real_library {
    //! Run against a real library: `AION_TEST_ROOT=H:\Comics cargo test --lib real -- --ignored --nocapture`
    use super::*;

    /// Scans a copy of a real library's database (`AION_TEST_DB`) again: no book may be lost, and a
    /// renamed folder's series keeps its number.
    #[test]
    #[ignore]
    fn real_rescan_follows_renames() {
        let root = PathBuf::from(std::env::var("AION_TEST_ROOT").expect("AION_TEST_ROOT"));
        let mut conn = db::open(Path::new(&std::env::var("AION_TEST_DB").expect("AION_TEST_DB: a copy"))).unwrap();
        let names = |c: &Connection| -> HashMap<i64, String> {
            c.prepare("SELECT id, name FROM series").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect()
        };
        let before = names(&conn);
        let stats = scan::scan(&mut conn, &root).unwrap();
        println!("{} books, {} added, {} removed, {:.1}s", stats.comics, stats.added, stats.removed, stats.seconds);
        for (id, name) in names(&conn) {
            match before.get(&id) {
                Some(old) if *old != name => println!("  {id}: {old} -> {name}"),
                None => println!("  {id}: new, {name}"),
                _ => {}
            }
        }
        assert_eq!(stats.removed, 0);
    }

    #[test]
    #[ignore]
    fn real_scan_and_read() {
        let root = PathBuf::from(std::env::var("AION_TEST_ROOT").expect("AION_TEST_ROOT"));
        let tmp = std::env::temp_dir().join("aion-test");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let mut conn = db::open(&tmp.join("t.db")).unwrap();
        let stats = scan::scan(&mut conn, &root).unwrap();
        println!("{}", serde_json::to_string_pretty(&stats).unwrap());
        let again = scan::scan(&mut conn, &root).unwrap();
        println!("rescan: {:.1}s, added {}", again.seconds, again.added);

        let cont = db::continue_reading(&conn, scan::now(), 5).unwrap();
        for c in &cont {
            println!("continue: {} {} p{}/{:?}", c.series_name, c.label, c.current_page, c.num_pages);
        }
        for col in db::collections(&conn).unwrap() {
            println!("collection {}: {} series, {} comics", col.name, col.series_count, col.comic_count);
        }
        let mut st = conn
            .prepare("SELECT s.name, c.label, c.section FROM comics c JOIN series s ON s.id=c.series_id ORDER BY random() LIMIT 25")
            .unwrap();
        for r in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))).unwrap() {
            let (s, l, sec) = r.unwrap();
            println!("  {s} | {l} | {sec}");
        }

        let archives = archive::Archives::new(&tmp);
        for ext in ["cbr", "cbz"] {
            let (id, rel): (i64, String) = conn
                .query_row(&format!("SELECT id, rel_path FROM comics WHERE rel_path LIKE '%.{ext}' ORDER BY random() LIMIT 1"), [], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap();
            let path = root.join(&rel);
            let t = std::time::Instant::now();
            let listing = archives.listing(id, &path).unwrap();
            let (p0, mime) = archives.page(id, &path, 0).unwrap();
            let t0 = t.elapsed();
            let last = listing.pages.len() - 1;
            let (pl, _) = archives.page(id, &path, last).unwrap();
            println!("{ext} {rel}: {:?} {} pages, first {} bytes {mime} in {:?}, last {} bytes in {:?}",
                listing.kind, listing.pages.len(), p0.len(), t0, pl.len(), t.elapsed());
            let (thumb, ratio) = archive::make_thumbnail(&p0).unwrap();
            println!("  thumbnail {} bytes, ratio {ratio:.2}", thumb.len());
        }
    }
}

#[cfg(test)]
mod crashes {
    #[test]
    fn crash_is_written_down() {
        let dir = std::env::temp_dir().join(format!("aion-crash-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        super::crash_log(&dir);
        let _ = std::thread::Builder::new().name("tester".into()).spawn(|| panic!("on purpose")).unwrap().join();
        let log = std::fs::read_to_string(dir.join("crash.log")).unwrap();
        let _ = std::panic::take_hook();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(log.contains("on tester at src") && log.contains("lib.rs") && log.ends_with("on purpose\n"), "{log}");
    }
}
