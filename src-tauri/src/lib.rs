mod archive;
mod backup;
mod chapters;
mod comicinfo;
mod cv;
mod cvextra;
mod db;
mod editions;
mod files;
mod frames;
mod health;
mod intake;
mod jobs;
mod missing;
mod panels;
mod rarindex;
mod scan;
mod stats;
mod warm;
mod window;
mod pdf;
mod ratings;
mod remote;
mod removal;
mod yacsync;

/// Bump when panel detection changes so cached results are recomputed.
const PANELS_VERSION: i64 = 14;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use tauri::http::{header, Request, Response, StatusCode};
use tauri::{AppHandle, Emitter, Manager, State};

pub struct AppState {
    data_dir: PathBuf,
    db_path: PathBuf,
    conn: Mutex<Connection>,
    thumbs_dir: PathBuf,
    archives: archive::Archives,
    scanning: AtomicBool,
    /// Files and folders opened from outside the library this session. Book id `-(i + 1)` is entry `i`.
    external: Mutex<Vec<PathBuf>>,
    comicvine: cv::Client,
    /// Changes seen in the comics folder, rescanned once they settle.
    changes: Arc<intake::Changes>,
    watcher: Mutex<Option<notify::RecommendedWatcher>>,
    /// A ComicInfo.xml pass is running.
    reading_info: AtomicBool,
    /// When a page was last served (ms since the epoch): background passes over the drive wait
    /// while you're reading, so they never slow a page turn.
    last_page: std::sync::atomic::AtomicI64,
    /// A comic Windows asked us to open at launch, until the window picks it up.
    open_request: Mutex<Option<String>>,
    /// The book and page the reader asked for last: background work goes on around it.
    reading: Mutex<Option<(i64, usize)>>,
    /// The book whose page previews are being made, and the flag that stops it (see warm.rs).
    warming: Mutex<Option<(i64, Arc<AtomicBool>)>>,
    /// The library check (see health.rs).
    health: health::Check,
    /// Panels found in books opened from outside the library, by book and page, for this session
    /// (nothing of such a book is kept longer), so going back to a page doesn't find them again.
    outside_panels: Mutex<std::collections::HashMap<(i64, i64), Vec<panels::Panel>>>,
    /// File jobs: adding, deleting, moving (see jobs.rs).
    jobs: jobs::Control,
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
    fn root(&self) -> Option<PathBuf> {
        let conn = self.conn.lock().unwrap();
        db::get_setting(&conn, "library_root").ok().flatten().map(PathBuf::from)
    }

    /// Where a page's small preview is kept: in the book's cache folder, under PAGES_CAP with the
    /// rest (see archive.rs). Library books only: outside ones get new ids each session.
    fn page_thumb_path(&self, id: i64, path: &Path, n: usize) -> anyhow::Result<PathBuf> {
        anyhow::ensure!(id > 0, "previews are kept for library books only");
        Ok(self.archives.book_dir(id, path)?.join(format!("preview-{n}.jpg")))
    }

    fn comic_path(&self, id: i64) -> anyhow::Result<(PathBuf, db::ComicFile)> {
        if id < 0 {
            let ext = self.external.lock().unwrap();
            let path = ext.get((-id - 1) as usize).ok_or_else(|| anyhow::anyhow!("Unknown book"))?;
            return Ok((path.clone(), db::ComicFile { rel_path: String::new() }));
        }
        let root = self.root().ok_or_else(|| anyhow::anyhow!("No library folder set"))?;
        let f = db::comic_file(&self.conn.lock().unwrap(), id)?;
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

/// Choices on the Settings page that the engine acts on, kept in the database's settings.
#[derive(Serialize, Deserialize, Clone, Copy)]
#[serde(rename_all = "camelCase")]
struct Options {
    /// Rescan by itself when the comics folder changes.
    watch_folder: bool,
    /// Read the details stored inside the comic files (ComicInfo.xml).
    read_file_details: bool,
    /// A book not opened for this many days has its cache cleared.
    cache_days: u64,
    /// How many backups are kept.
    backups_keep: usize,
    /// Send your reading to YACReader's library too (see yacsync.rs).
    yacreader_sync: bool,
}

impl Options {
    fn load(conn: &Connection) -> Options {
        let get = |k: &str| db::get_setting(conn, k).ok().flatten();
        Options {
            watch_folder: get("watch_folder").is_none_or(|v| v != "0"),
            read_file_details: get("read_file_details").is_none_or(|v| v != "0"),
            cache_days: get("cache_days").and_then(|v| v.parse().ok()).unwrap_or(30),
            backups_keep: backup::keep(conn),
            yacreader_sync: yacsync::enabled(conn),
        }
    }

    fn save(&self, conn: &Connection) -> anyhow::Result<()> {
        let flag = |b: bool| if b { "1" } else { "0" };
        db::set_setting(conn, "watch_folder", flag(self.watch_folder))?;
        db::set_setting(conn, "read_file_details", flag(self.read_file_details))?;
        db::set_setting(conn, "cache_days", &self.cache_days.max(1).to_string())?;
        db::set_setting(conn, "backups_keep", &self.backups_keep.max(1).to_string())?;
        db::set_setting(conn, yacsync::SETTING, flag(self.yacreader_sync))
    }
}

/// Keep the page cache to what's likely to be read again: a book you've finished, or haven't opened
/// for the days chosen in Settings, is cleared (all of it comes back if it's opened again), and a
/// CBR keeps no unpacked pages it can do without. `keep`: the book being opened, left as it is.
fn tidy_cache(state: &AppState, keep: Option<i64>) {
    let days = Options::load(&state.conn.lock().unwrap()).cache_days;
    let month = std::time::Duration::from_secs(days * 24 * 3600);
    for (id, used) in state.archives.cached_books() {
        if Some(id) == keep {
            continue;
        }
        let finished = db::card_by_id(&state.conn.lock().unwrap(), id).map(|c| c.read).unwrap_or(true);
        if finished || used.elapsed().is_ok_and(|age| age > month) {
            state.archives.forget_book(id);
        } else if let Ok((path, _)) = state.comic_path(id) {
            state.archives.trim_unpacked(id, &path);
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
        .prepare("SELECT id, rel_path FROM comics WHERE fp IS NULL")
        .and_then(|mut st| st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
        .unwrap_or_default();
    for (id, rel) in rows {
        while now_ms() - state.last_page.load(Ordering::SeqCst) < 5000 {
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        if state.scanning.load(Ordering::SeqCst) || state.jobs.busy.load(Ordering::SeqCst) {
            return;
        }
        if let Ok(fp) = files::fingerprint(&root.join(&rel)) {
            let _ = conn.execute("UPDATE comics SET fp=?2 WHERE id=?1", rusqlite::params![id, fp]);
        }
    }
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

/// Make the prints (see `print`) that pages will ask for and don't have one yet, a cover at a time,
/// giving way to reading and to a rescan.
/// Make the covers of these books that haven't been made yet, one at a time: paused while you're
/// reading, stopped by a scan (which starts this again when it's done).
fn make_covers(state: &Shared, ids: Vec<i64>) {
    for id in ids {
        if state.thumbs_dir.join(format!("{id}.jpg")).exists() {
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
        if print_path(state, id).exists() {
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
    loop {
        // Reading comes first: wait until no page has been asked for in a few seconds.
        while now_ms() - state.last_page.load(Ordering::SeqCst) < 5000 {
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        let Ok(Some(changed)) = comicinfo::step(&conn, root, 10) else { break };
        if !changed.is_empty() {
            let _ = app.emit("metadata-changed", serde_json::json!({ "comicId": null, "left": 0 }));
            // A ComicInfo.xml may name the book's Comic Vine issue.
            state.comicvine.wake.notify_all();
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
    let (app, state) = (app.clone(), state.clone());
    let _ = app.emit("scan-started", ());
    std::thread::spawn(move || {
        // Separate connection so browsing stays responsive during a scan.
        let result = db::open(&state.db_path).and_then(|mut c| {
            let stats = scan::scan(&mut c, &root)?;
            db::set_setting(&c, "last_scan", &serde_json::to_string(&stats)?)?;
            Ok((stats, c))
        });
        state.scanning.store(false, Ordering::SeqCst);
        match result {
            Ok((stats, mut c)) => {
                let _ = app.emit("library-changed", stats);
                // New books in series already matched to Comic Vine can be matched straight away.
                state.comicvine.wake.notify_all();
                // Learn the page lists of the books you're likely to open next, so even a big CBR opens at once.
                // Wait a little first: on a spinning drive this shouldn't compete with the first book you open.
                std::thread::sleep(std::time::Duration::from_secs(10));
                let now = scan::now();
                let likely = [
                    db::continue_reading(&c, now, 30),
                    db::up_next(&c, 30),
                    db::pick_up_again(&c, now, 30),
                ];
                for card in likely.into_iter().flatten().flatten() {
                    if let Ok((path, _)) = state.comic_path(card.id) {
                        let _ = state.archives.listing(card.id, &path);
                    }
                }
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
            }
            Err(e) => {
                let _ = app.emit("scan-failed", e.to_string());
            }
        }
    });
}

// ---------- commands ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Settings {
    library_root: Option<String>,
    last_scan: Option<serde_json::Value>,
    scanning: bool,
    options: Options,
    /// Where the library database and backups are kept.
    data_dir: String,
    /// The YACReader library in the comics folder, if there is one.
    yacreader: Option<YacStatus>,
    /// How the top folders are read: "auto", "libraries" or "series".
    layout: String,
    /// Running on a test home (AION_TEST_HOME): the window lets test scripts reach its file jobs.
    test_home: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct YacStatus {
    /// Books whose reading hasn't reached YACReader yet.
    pending: i64,
    /// Held back because YACReader is open.
    waiting: bool,
    last_sent: Option<yacsync::Sent>,
}

#[tauri::command(async)]
fn get_settings(state: State<Shared>) -> CmdResult<Settings> {
    let conn = state.conn.lock().unwrap();
    let library_root = db::get_setting(&conn, "library_root").map_err(err)?;
    let options = Options::load(&conn);
    let yacreader = library_root.as_ref().filter(|r| yacsync::library(Path::new(r)).exists()).map(|_| YacStatus {
        pending: yacsync::pending(&conn),
        waiting: false,
        last_sent: yacsync::last_sent(&conn),
    });
    let settings = Settings {
        library_root,
        last_scan: db::get_setting(&conn, "last_scan")
            .map_err(err)?
            .and_then(|s| serde_json::from_str(&s).ok()),
        scanning: state.scanning.load(Ordering::SeqCst),
        layout: db::get_setting(&conn, scan::Layout::SETTING).map_err(err)?.unwrap_or_else(|| "auto".to_string()),
        test_home: test_home().is_some(),
        options,
        data_dir: state.data_dir.display().to_string(),
        yacreader,
    };
    drop(conn);
    // Asking Windows what's running takes a moment: only when something is waiting to go.
    let mut settings = settings;
    if let Some(y) = settings.yacreader.as_mut().filter(|y| options.yacreader_sync && y.pending > 0) {
        y.waiting = yacsync::yacreader_open();
    }
    Ok(settings)
}

/// Save the Settings page's choices, and act on the ones that change something now.
#[tauri::command]
fn set_options(app: AppHandle, state: State<Shared>, options: Options) -> CmdResult<()> {
    let before = {
        let conn = state.conn.lock().unwrap();
        let before = Options::load(&conn);
        options.save(&conn).map_err(err)?;
        before
    };
    if options.watch_folder != before.watch_folder {
        watch_library(&state);
    }
    if options.read_file_details && !before.read_file_details
        && let Some(root) = state.root() {
        let (app, state) = (app.clone(), state.inner().clone());
        std::thread::spawn(move || {
            if let Ok(c) = db::open(&state.db_path) {
                read_comic_info(&app, &state, c, &root);
            }
        });
    }
    if options.yacreader_sync && !before.yacreader_sync {
        // YACReader catches up on what you've read here before, then hears of it as you go.
        yacsync::queue_all(&state.conn.lock().unwrap()).map_err(err)?;
        let state = state.inner().clone();
        std::thread::spawn(move || send_to_yacreader(&state));
    }
    if options.cache_days < before.cache_days {
        let state = state.inner().clone();
        std::thread::spawn(move || tidy_cache(&state, None));
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Storage {
    /// Pages kept so books open at once: unpacked CBR pages, screen copies, page previews.
    pages: u64,
    /// The covers printed behind collections' names.
    prints: u64,
    /// Books' page lists and Comic Vine answers.
    lists: u64,
}

fn dir_size(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => dir_size(&e.path()),
            _ => e.metadata().map(|m| m.len()).unwrap_or(0),
        })
        .sum()
}

/// How much room AionComics' cache takes, by kind.
#[tauri::command]
async fn storage(state: State<'_, Shared>) -> CmdResult<Storage> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let cache = state.thumbs_dir.parent().unwrap_or(&state.thumbs_dir).to_path_buf();
        Storage {
            pages: dir_size(&cache.join("pages")),
            // Covers mostly come from YACReader's cache in the comics folder: next to nothing here.
            prints: dir_size(&state.thumbs_dir),
            lists: dir_size(&cache.join("listings")) + dir_size(&cache.join("comicvine")),
        }
    })
    .await
    .map_err(err)
}

/// Clear every book's kept pages, except the book being read. They come back as books are opened.
#[tauri::command]
async fn clear_pages(state: State<'_, Shared>) -> CmdResult<()> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let reading = state.reading.lock().unwrap().map(|(book, _)| book);
        for (id, _) in state.archives.cached_books() {
            if Some(id) != reading {
                state.archives.forget_book(id);
            }
        }
    })
    .await
    .map_err(err)
}

/// Show the folder with the library database and backups in Explorer.
#[tauri::command]
fn open_data_folder(state: State<Shared>) -> CmdResult<()> {
    #[cfg(windows)]
    std::process::Command::new("explorer").arg(&state.data_dir).spawn().map_err(err)?;
    #[cfg(not(windows))]
    let _ = &state;
    Ok(())
}

#[tauri::command]
fn set_library_root(app: AppHandle, state: State<Shared>, path: String) -> CmdResult<()> {
    if !Path::new(&path).is_dir() {
        return Err(format!("{path} isn't a folder"));
    }
    {
        let conn = state.conn.lock().unwrap();
        let tidy = |p: &str| p.replace('\\', "/").trim_end_matches('/').to_lowercase();
        let old = db::get_setting(&conn, "library_root").map_err(err)?;
        if old.is_some_and(|old| tidy(&old) != tidy(&path)) {
            // What's kept about the old folder's books goes with them, so keep a copy first.
            if let Err(e) = backup::make(&conn, &backup::dir(&state.data_dir), scan::now()) {
                eprintln!("backup failed: {e}");
            }
            db::note_new_root(&conn).map_err(err)?;
            // Another drive, perhaps: learned again on the next look.
            conn.execute("DELETE FROM settings WHERE key=?1", [LIBRARY_DRIVE]).map_err(err)?;
        }
        db::set_setting(&conn, "library_root", &path).map_err(err)?;
    }
    watch_library(&state);
    start_scan(&app, &state);
    Ok(())
}

/// Starting fresh: a Comics folder in Documents becomes the comics folder. Returns where it is.
#[tauri::command]
fn start_fresh(app: AppHandle, state: State<Shared>) -> CmdResult<String> {
    let documents = match test_home() {
        Some(home) => home.join("Documents"),
        None => app.path().document_dir().map_err(err)?,
    };
    let dir = documents.join("Comics");
    std::fs::create_dir_all(&dir).map_err(err)?;
    let path = dir.to_string_lossy().into_owned();
    set_library_root(app, state, path.clone())?;
    Ok(path)
}

/// How the top folders are read (see `scan::Layout`); takes effect with a rescan.
#[tauri::command]
fn set_layout(app: AppHandle, state: State<Shared>, layout: String) -> CmdResult<()> {
    db::set_setting(&state.conn.lock().unwrap(), scan::Layout::SETTING, &layout).map_err(err)?;
    start_scan(&app, &state);
    Ok(())
}

/// A new, empty library. Returns its id.
#[tauri::command]
fn new_library(state: State<Shared>, name: String) -> CmdResult<i64> {
    let root = state.root().ok_or("No comics folder set")?;
    intake::new_library(&state.conn.lock().unwrap(), &root, &name).map_err(err)
}

/// Say how a series reads ("comic", "manga", "webtoon"), or None to have it worked out.
#[tauri::command]
fn set_series_reading(app: AppHandle, state: State<Shared>, id: i64, reading: Option<String>) -> CmdResult<()> {
    db::set_series_reading(&state.conn.lock().unwrap(), id, reading.as_deref()).map_err(err)?;
    // Book labels ("Vol. 2", "#2") follow it.
    start_scan(&app, &state);
    Ok(())
}

/// Give a series' tab a name of its own (`None`: its folder's name again). The folder isn't renamed.
#[tauri::command(async)]
fn rename_tab(state: State<Shared>, series_id: i64, tab: String, name: Option<String>) -> CmdResult<()> {
    db::rename_tab(&state.conn.lock().unwrap(), series_id, &tab, name.as_deref()).map_err(err)
}

/// Put a series' formats in this order, the first being what it opens on. Returns how they were, for Undo.
#[tauri::command]
fn set_format_order(state: State<Shared>, id: i64, order: Option<Vec<String>>) -> CmdResult<Option<Vec<String>>> {
    db::set_format_order(&state.conn.lock().unwrap(), id, order.as_deref()).map_err(err)
}

/// Say how a library's series read, those it has and those added later.
#[tauri::command]
fn set_library_reading(app: AppHandle, state: State<Shared>, id: i64, reading: Option<String>) -> CmdResult<()> {
    db::set_library_reading(&state.conn.lock().unwrap(), id, reading.as_deref()).map_err(err)?;
    start_scan(&app, &state);
    Ok(())
}

/// Hide books, a series or a library: their files stay, and they're out of the app until you put
/// them back. (Deleting is checked against the Recycle Bin and done as a job: see `queue_delete`.)
#[tauri::command]
async fn remove_books(
    app: AppHandle,
    state: State<'_, Shared>,
    books: Option<Vec<i64>>,
    series: Option<i64>,
    library: Option<i64>,
    label: String,
) -> CmdResult<()> {
    let target = match (books, series, library) {
        (Some(b), None, None) => removal::Target::Books(b),
        (None, Some(s), None) => removal::Target::Series(s),
        (None, None, Some(l)) => removal::Target::Library(l),
        _ => return Err("Nothing to hide".into()),
    };
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<()> {
        let root = st.root().ok_or_else(|| anyhow::anyhow!("No comics folder set"))?;
        let found = removal::find(&st.conn.lock().unwrap(), &root, &target)?;
        removal::hide(&st.conn.lock().unwrap(), &found, &label, scan::now())?;
        for id in &found.books {
            st.archives.release(*id);
            let _ = std::fs::remove_file(st.thumbs_dir.join(format!("{id}.jpg")));
            let _ = std::fs::remove_file(st.thumbs_dir.join("prints").join(format!("{id}.jpg")));
        }
        Ok(())
    })
    .await
    .map_err(err)?
    .map_err(err)?;
    start_scan(&app, state.inner());
    Ok(())
}

/// What's been hidden, for Settings.
#[tauri::command(async)]
fn hidden_list(state: State<Shared>) -> CmdResult<Vec<removal::Hidden>> {
    removal::hidden(&state.conn.lock().unwrap()).map_err(err)
}

/// Stop hiding something; it's back with the next scan, which this starts.
#[tauri::command]
fn put_back(app: AppHandle, state: State<Shared>, label: String, at: i64) -> CmdResult<()> {
    removal::put_back(&state.conn.lock().unwrap(), &label, at).map_err(err)?;
    start_scan(&app, &state);
    Ok(())
}

/// A plan for adding comics, kept between working it out and you saying yes, so what you saw is
/// what's done (and covers for the review can be made from the files themselves).
struct Plan {
    places: Vec<intake::Placement>,
}

static PLANS: std::sync::LazyLock<Mutex<(i64, std::collections::HashMap<i64, Plan>)>> =
    std::sync::LazyLock::new(|| Mutex::new((0, std::collections::HashMap::new())));

/// Checks shown on the review before adding.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AddChecks {
    /// Bytes the books to add take.
    needed: u64,
    /// The drive the comics folder is on, and its free space.
    drive: Option<files::Drive>,
    spare: u64,
    /// The drive answered.
    answers: bool,
    /// The drive is the one the library was on last time.
    same_drive: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PlanView {
    id: i64,
    places: Vec<intake::Placement>,
    checks: AddChecks,
}

/// A change of destination for some of a plan's books ("Change" on the review).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Regroup {
    indices: Vec<usize>,
    series: Option<i64>,
    name: Option<String>,
}

/// The drive the library was on last time, by Windows' number for it.
const LIBRARY_DRIVE: &str = "library_drive";

fn same_drive(state: &AppState, drive: Option<&files::Drive>) -> bool {
    let Some(d) = drive else { return false };
    let conn = state.conn.lock().unwrap();
    match db::get_setting(&conn, LIBRARY_DRIVE).ok().flatten().and_then(|v| v.parse::<u32>().ok()) {
        Some(serial) => serial == d.serial,
        None => {
            let _ = db::set_setting(&conn, LIBRARY_DRIVE, &d.serial.to_string());
            true
        }
    }
}

fn add_checks(state: &AppState, root: &Path, places: &[intake::Placement]) -> AddChecks {
    let answers = files::answers(root);
    let drive = if answers { files::drive(root) } else { None };
    let needed = places.iter().filter(|p| matches!(p.status, "add" | "new-series" | "name-taken")).map(|p| p.size).sum();
    AddChecks { needed, same_drive: same_drive(state, drive.as_ref()), drive, spare: files::SPARE, answers }
}

/// Where comic files dropped on the window or picked would go (see `intake::plan`), with what was
/// checked. `regroup` sends some of them elsewhere; `plan` works on an earlier plan instead of
/// looking through the files again.
#[tauri::command]
async fn plan_add(
    state: State<'_, Shared>,
    paths: Vec<String>,
    series_id: Option<i64>,
    collection_id: Option<i64>,
    name: Option<String>,
    plan: Option<i64>,
    regroup: Option<Regroup>,
) -> CmdResult<PlanView> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let root = st.root().ok_or_else(|| anyhow::anyhow!("No comics folder set"))?;
        let earlier = plan.and_then(|id| PLANS.lock().unwrap().1.get(&id).map(|p| p.places.clone()));
        let mut places = match earlier {
            Some(p) => p,
            None => {
                let found = intake::gather_all(&paths, &root);
                intake::plan(&st.conn.lock().unwrap(), &root, found, series_id, collection_id, name.as_deref())?
            }
        };
        if let Some(r) = regroup {
            intake::retarget(&st.conn.lock().unwrap(), &root, &mut places, &r.indices, r.series, r.name.as_deref(), collection_id)?;
        }
        let checks = add_checks(&st, &root, &places);
        let mut plans = PLANS.lock().unwrap();
        plans.0 += 1;
        let id = plans.0;
        plans.1.insert(id, Plan { places: places.clone() });
        // Only the last few are kept.
        plans.1.retain(|k, _| *k > id - 8);
        Ok(PlanView { id, places, checks })
    })
    .await
    .map_err(err)?
    .map_err(|e: anyhow::Error| err(e))
}

/// What you chose on the review.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct AddChoices {
    /// For a book whose name is taken by a different file: "skip", "both" or "replace".
    #[serde(default)]
    clashes: std::collections::HashMap<usize, String>,
    /// Books to add under the name Windows will take.
    #[serde(default)]
    fixes: Vec<usize>,
    /// Put what was dropped in the Recycle Bin once every book from it is in.
    #[serde(default)]
    move_originals: bool,
    /// Books that take the place of the older version the series has (see `intake::OldVersion`).
    #[serde(default)]
    replace_old: Vec<usize>,
}

/// "Saga 054 (2).cbz": the first name free in `dir` and not already planned.
fn free_name(dir: &Path, name: &str, taken: &std::collections::HashSet<PathBuf>) -> String {
    let p = Path::new(name);
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..1000)
        .map(|n| format!("{stem} ({n}){ext}"))
        .find(|n| !dir.join(n).exists() && !taken.contains(&dir.join(n)))
        .unwrap_or_else(|| format!("{stem} (copy){ext}"))
}

/// What was dropped that can go to the Recycle Bin once its books are in: each original once, only
/// when every book in it is either being added or already in the library (one skipped, left out
/// for its name, or with no place to go keeps its original), and never anything in the comics folder.
fn originals_to_bin(root: &Path, places: &[intake::Placement], added: &std::collections::HashSet<usize>) -> Vec<String> {
    let left_out: std::collections::HashSet<&str> = places
        .iter()
        .filter(|p| p.from.is_some() && p.status != "exists" && !added.contains(&p.index))
        .map(|p| p.origin.as_str())
        .collect();
    let mut seen = std::collections::HashSet::new();
    places
        .iter()
        .filter(|p| added.contains(&p.index))
        .map(|p| p.origin.clone())
        .filter(|o| !left_out.contains(o.as_str()) && seen.insert(o.clone()))
        .filter(|o| files::inside(root, Path::new(o)).is_err())
        .collect()
}

/// Add the books of a plan as you chose: queued as a job, done one at a time. Returns the job.
#[tauri::command]
fn queue_add(app: AppHandle, state: State<Shared>, plan: i64, choices: Option<AddChoices>, title: String) -> CmdResult<i64> {
    let choices = choices.unwrap_or_default();
    let root = state.root().ok_or("No comics folder set")?;
    let places = PLANS.lock().unwrap().1.get(&plan).map(|p| p.places.clone()).ok_or("That's out of date. Drop the comics again.")?;
    let mut items = Vec::new();
    let mut taken = std::collections::HashSet::new();
    let mut added = std::collections::HashSet::new();
    for p in &places {
        let (Some(folder), Some(from)) = (&p.folder, &p.from) else { continue };
        let choice = choices.clashes.get(&p.index).map(String::as_str).unwrap_or("skip");
        let (replace, mut name) = match (p.status, choice) {
            ("add" | "new-series", _) => (false, p.file_name.clone()),
            ("name-taken", "both") => (false, free_name(&root.join(folder), &p.file_name, &taken)),
            ("name-taken", "replace") => (true, p.file_name.clone()),
            _ => continue,
        };
        if p.problem.is_some() {
            if !choices.fixes.contains(&p.index) {
                continue;
            }
            name = p.fixed_name.clone().unwrap_or(name);
        }
        let dest = format!("{folder}/{name}");
        taken.insert(root.join(&dest));
        added.insert(p.index);
        let old = p.replaces.as_ref().filter(|_| choices.replace_old.contains(&p.index)).map(|o| o.id);
        items.push(jobs::AddItem { from: from.clone(), dest, size: p.size, replace, origin: p.origin.clone(), old });
    }
    if items.is_empty() {
        return Err("Nothing to add".into());
    }
    let originals: Vec<String> = if choices.move_originals { originals_to_bin(&root, &places, &added) } else { Vec::new() };
    let conn = state.conn.lock().unwrap();
    // Adding to somewhere you've hidden means you want it back.
    for i in &items {
        if let Some((folder, _)) = i.dest.rsplit_once('/') {
            removal::unhide_folder(&conn, folder).map_err(err)?;
        }
    }
    let id = jobs::queue(&conn, &title, &jobs::Spec::Add { items, originals }).map_err(err)?;
    jobs::emit(&app, &conn);
    drop(conn);
    state.jobs.poke();
    Ok(id)
}

/// A cover for a book on the review, made from the file you dropped.
fn plan_cover(state: &AppState, plan: i64, index: usize) -> anyhow::Result<Vec<u8>> {
    let from = PLANS
        .lock()
        .unwrap()
        .1
        .get(&plan)
        .and_then(|p| p.places.iter().find(|x| x.index == index).and_then(|x| x.from.clone()))
        .ok_or_else(|| anyhow::anyhow!("Unknown book"))?;
    let page = match from {
        intake::Source::File(p) => {
            // Its own number, out of the way of library and outside books, let go of straight after.
            let tmp = -1_000_000_000 - plan * 10_000 - index as i64;
            let page = state.archives.cover_page(tmp, &p);
            state.archives.release(tmp);
            page?
        }
        intake::Source::Pages(dir) => {
            let mut pics: Vec<PathBuf> = std::fs::read_dir(&dir)?
                .flatten()
                .map(|e| e.path())
                .filter(|p| archive::is_image(&p.file_name().unwrap_or_default().to_string_lossy()))
                .collect();
            pics.sort_by(|a, b| natord::compare_ignore_case(&a.to_string_lossy(), &b.to_string_lossy()));
            std::fs::read(pics.first().ok_or_else(|| anyhow::anyhow!("No pages"))?)?
        }
        intake::Source::Packed { arc, dir } => intake::packed_first_page(&arc, &dir)?,
        // A book inside a bundle: unpacked to the scratch folder to read its cover, unless it's
        // too big to be worth it for a picture on the review.
        from => {
            let size = PLANS.lock().unwrap().1.get(&plan).and_then(|p| p.places.iter().find(|x| x.index == index).map(|x| x.size)).unwrap_or(0);
            if size > 300 << 20 {
                anyhow::bail!("Too big to unpack just for its cover");
            }
            let _slot = CoverSlot::take(false);
            let dir = intake::SCRATCH.get().ok_or_else(|| anyhow::anyhow!("Nowhere to unpack"))?;
            std::fs::create_dir_all(dir)?;
            let tmp = dir.join(format!("cover-{plan}-{index}"));
            intake::write_book(&from, &tmp, &mut |_| {})?;
            let id = -1_000_000_000 - plan * 10_000 - index as i64;
            let page = state.archives.cover_page(id, &tmp);
            state.archives.release(id);
            let _ = std::fs::remove_file(&tmp);
            page?
        }
    };
    Ok(archive::make_thumbnail(&page)?.0)
}

/// What deleting would take, checked before you say yes.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DeleteCheck {
    books: usize,
    bytes: u64,
    /// Books you've started or read.
    read: usize,
    /// Other files in the folders that stay (a few names, and how many).
    others: Vec<String>,
    others_count: usize,
    bin: files::Bin,
    fits: bool,
    /// Big enough to type the name to say yes.
    typed: bool,
    /// The whole library.
    library: bool,
    answers: bool,
    #[serde(skip)]
    ids: Vec<i64>,
    #[serde(skip)]
    files: Vec<String>,
    #[serde(skip)]
    folders: Vec<String>,
}

fn delete_check_for(state: &AppState, root: &Path, books: Option<Vec<i64>>, series: Option<i64>, library: Option<i64>) -> anyhow::Result<DeleteCheck> {
    let conn = state.conn.lock().unwrap();
    let rows: Vec<(i64, String, i64, bool)> = {
        let (sql, arg) = match (&books, series, library) {
            (Some(_), None, None) => ("SELECT id, rel_path, COALESCE(size,0), read<>0 OR current_page>0 FROM comics WHERE id IN (SELECT value FROM json_each(?1))", serde_json::to_string(&books)?),
            (None, Some(s), None) => ("SELECT id, rel_path, COALESCE(size,0), read<>0 OR current_page>0 FROM comics WHERE series_id=?1", s.to_string()),
            (None, None, Some(l)) => (
                "SELECT c.id, c.rel_path, COALESCE(c.size,0), c.read<>0 OR c.current_page>0 FROM comics c JOIN series s ON s.id=c.series_id WHERE s.collection_id=?1",
                l.to_string(),
            ),
            _ => anyhow::bail!("Nothing to delete"),
        };
        let mut st = conn.prepare(sql)?;
        let rows = st.query_map([arg], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    // Folders that go if nothing else is left in them: each book's series folder, and the
    // library's own folder for a whole library.
    let mut folders: Vec<String> = Vec::new();
    for (_, rel, _, _) in &rows {
        if let Some((dir, _)) = rel.rsplit_once('/')
            && !folders.contains(&dir.to_string()) {
            folders.push(dir.to_string());
        }
    }
    // A whole series or library: the folders between its books and its own folder too ("DC/Saga"
    // once "DC/Saga/Issues" is empty), never above it.
    let top: Option<String> = match (series, library) {
        (Some(s), _) => Some(conn.query_row("SELECT rel_path FROM series WHERE id=?1", [s], |r| r.get(0))?),
        (_, Some(l)) => {
            let (name, at_top): (String, bool) = conn.query_row("SELECT name, at_top FROM collections WHERE id=?1", [l], |r| Ok((r.get(0)?, r.get(1)?)))?;
            (!at_top).then_some(name)
        }
        _ => None,
    };
    if let Some(top) = top {
        for dir in folders.clone() {
            let mut d = dir.as_str();
            while let Some((up, _)) = d.rsplit_once('/') {
                if !(up == top || up.starts_with(&format!("{top}/"))) {
                    break;
                }
                if !folders.iter().any(|f| f == up) {
                    folders.push(up.to_string());
                }
                d = up;
            }
        }
        if !folders.contains(&top) {
            folders.push(top);
        }
    }
    drop(conn);
    let answers = files::answers(root);
    // The other files in those folders, which stay: a few names to show. Not the books that aren't
    // being deleted (some of a series picked), which plainly stay.
    let ours: std::collections::HashSet<String> = rows.iter().map(|r| r.1.to_lowercase()).collect();
    let mut others = Vec::new();
    let mut others_count = 0;
    if answers {
        for f in &folders {
            let Ok(items) = std::fs::read_dir(root.join(f)) else { continue };
            for e in items.flatten() {
                let rel = format!("{f}/{}", e.file_name().to_string_lossy());
                if e.path().is_file() && !ours.contains(&rel.to_lowercase()) && !intake::is_comic(&e.path()) {
                    others_count += 1;
                    if others.len() < 4 {
                        others.push(e.file_name().to_string_lossy().into_owned());
                    }
                }
            }
        }
    }
    let bytes: u64 = rows.iter().map(|r| r.2.max(0) as u64).sum();
    let bin = files::bin(root);
    Ok(DeleteCheck {
        books: rows.len(),
        bytes,
        read: rows.iter().filter(|r| r.3).count(),
        others,
        others_count,
        fits: bin.fits(bytes),
        bin,
        typed: series.is_some() || library.is_some() || rows.len() > 20,
        library: library.is_some(),
        answers,
        ids: rows.iter().map(|r| r.0).collect(),
        files: rows.iter().map(|r| r.1.clone()).collect(),
        folders,
    })
}

/// What deleting books, a series or a library would take, and whether the Recycle Bin has room.
#[tauri::command]
async fn delete_check(state: State<'_, Shared>, books: Option<Vec<i64>>, series: Option<i64>, library: Option<i64>) -> CmdResult<DeleteCheck> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let root = st.root().ok_or_else(|| anyhow::anyhow!("No comics folder set"))?;
        delete_check_for(&st, &root, books, series, library)
    })
    .await
    .map_err(err)?
    .map_err(err)
}

/// Delete books, a series or a library: only their book files, into the Recycle Bin, and only
/// when it has room for all of them. Queued as a job. Returns the job.
#[tauri::command]
async fn queue_delete(app: AppHandle, state: State<'_, Shared>, books: Option<Vec<i64>>, series: Option<i64>, library: Option<i64>, title: String) -> CmdResult<i64> {
    let st = state.inner().clone();
    let id = tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<i64> {
        let root = st.root().ok_or_else(|| anyhow::anyhow!("No comics folder set"))?;
        let check = delete_check_for(&st, &root, books, series, library)?;
        if !check.answers {
            anyhow::bail!("The drive with your comics isn't answering");
        }
        if !check.fits {
            anyhow::bail!("too-big");
        }
        let conn = st.conn.lock().unwrap();
        let id = jobs::queue(&conn, &title, &jobs::Spec::Delete { books: check.ids, files: check.files, folders: check.folders, bytes: check.bytes })?;
        jobs::emit(&app, &conn);
        Ok(id)
    })
    .await
    .map_err(err)?
    .map_err(err)?;
    state.jobs.poke();
    Ok(id)
}

/// Move books into another series (or a new one by `name` in `library`), or a whole series into
/// another library. Queued as a job. Returns the job.
#[tauri::command]
fn queue_move(
    app: AppHandle,
    state: State<Shared>,
    books: Option<Vec<i64>>,
    series: Option<i64>,
    to_series: Option<i64>,
    name: Option<String>,
    library: Option<i64>,
    title: String,
) -> CmdResult<i64> {
    let root = state.root().ok_or("No comics folder set")?;
    let conn = state.conn.lock().unwrap();
    let library_folder = |l: i64| -> CmdResult<Option<String>> {
        let (n, at_top): (String, bool) = conn.query_row("SELECT name, at_top FROM collections WHERE id=?1", [l], |r| Ok((r.get(0)?, r.get(1)?))).map_err(err)?;
        Ok((!at_top).then_some(n))
    };
    let mut items = Vec::new();
    let mut folders = Vec::new();
    if let Some(s) = series {
        // A whole series into another library: its folder moves, under its own name.
        let l = library.ok_or("Pick a library")?;
        let rel: String = conn.query_row("SELECT rel_path FROM series WHERE id=?1", [s], |r| r.get(0)).map_err(err)?;
        if !root.join(&rel).is_dir() {
            return Err("This series isn't in a folder of its own, so move its books instead".into());
        }
        let last = rel.rsplit('/').next().unwrap_or(&rel).to_string();
        let to = match library_folder(l)? {
            Some(f) => format!("{f}/{last}"),
            None => last,
        };
        if to == rel {
            return Err("It's already there".into());
        }
        if root.join(&to).exists() {
            return Err(format!("There's already a folder called {} there", to.replace('/', " › ")));
        }
        items.push(jobs::MoveItem { book: None, series: Some(s), from: rel, to });
    } else {
        let books = books.ok_or("Nothing to move")?;
        let folder = match (to_series, name.as_deref().map(str::trim).filter(|n| !n.is_empty())) {
            (Some(t), _) => {
                let rel: String = conn.query_row("SELECT rel_path FROM series WHERE id=?1", [t], |r| r.get(0)).map_err(err)?;
                intake::series_folder(&rel, &root)
            }
            (None, Some(n)) => {
                let safe = intake::safe_folder(n);
                if safe.is_empty() {
                    return Err("That name can't be a folder".into());
                }
                match library.map(library_folder).transpose()?.flatten() {
                    Some(f) => format!("{f}/{safe}"),
                    None => safe,
                }
            }
            _ => return Err("Pick a series".into()),
        };
        for b in books {
            let rel: String = conn.query_row("SELECT rel_path FROM comics WHERE id=?1", [b], |r| r.get(0)).map_err(err)?;
            let name = rel.rsplit('/').next().unwrap_or(&rel).to_string();
            let to = format!("{folder}/{name}");
            if to == rel {
                continue;
            }
            if root.join(&to).exists() || items.iter().any(|i: &jobs::MoveItem| i.to == to) {
                return Err(format!("{name} is already there, or something with its name is"));
            }
            if let Some((dir, _)) = rel.rsplit_once('/')
                && !folders.contains(&dir.to_string()) {
                folders.push(dir.to_string());
            }
            items.push(jobs::MoveItem { book: Some(b), series: None, from: rel, to });
        }
    }
    if items.is_empty() {
        return Err("They're already there".into());
    }
    let id = jobs::queue(&conn, &title, &jobs::Spec::Move { items, folders }).map_err(err)?;
    jobs::emit(&app, &conn);
    drop(conn);
    state.jobs.poke();
    Ok(id)
}

/// Jobs for the activity panel.
#[tauri::command(async)]
fn jobs_list(state: State<Shared>) -> CmdResult<Vec<jobs::View>> {
    jobs::views(&state.conn.lock().unwrap()).map_err(err)
}

/// Steer a job: "pause" (the one running), "resume", "cancel", or "dismiss" (a stopped one).
#[tauri::command]
fn job_action(app: AppHandle, state: State<Shared>, id: i64, action: String) -> CmdResult<()> {
    let conn = state.conn.lock().unwrap();
    let job_state: String = conn.query_row("SELECT state FROM jobs WHERE id=?1", [id], |r| r.get(0)).map_err(err)?;
    match action.as_str() {
        "pause" => state.jobs.paused.store(true, Ordering::SeqCst),
        "resume" => {
            state.jobs.paused.store(false, Ordering::SeqCst);
            jobs::resume(&conn, id).map_err(err)?;
        }
        "cancel" if job_state == "running" => state.jobs.cancel(id),
        "cancel" | "dismiss" => jobs::dismiss(&conn, id).map_err(err)?,
        _ => return Err("Unknown action".into()),
    }
    jobs::emit(&app, &conn);
    drop(conn);
    state.jobs.poke();
    Ok(())
}

/// Undo a delete or a move: a whole job, or one entry of the file log. Queued as a job.
#[tauri::command]
fn queue_undo(app: AppHandle, state: State<Shared>, job: Option<i64>, entry: Option<i64>, title: String) -> CmdResult<i64> {
    let conn = state.conn.lock().unwrap();
    let id = match (job, entry) {
        (Some(j), _) => jobs::queue_undo_job(&conn, &state.jobs, j, &title).map_err(err)?,
        (None, Some(e)) => jobs::queue(&conn, &title, &jobs::Spec::Undo { log: vec![e], job: None }).map_err(err)?,
        _ => return Err("Nothing to undo".into()),
    };
    jobs::emit(&app, &conn);
    drop(conn);
    state.jobs.poke();
    Ok(id)
}

/// Try again the books that failed in a job. Returns the new job.
#[tauri::command]
fn job_retry(app: AppHandle, state: State<Shared>, id: i64) -> CmdResult<i64> {
    let conn = state.conn.lock().unwrap();
    let n = jobs::retry(&conn, id).map_err(err)?;
    jobs::emit(&app, &conn);
    drop(conn);
    state.jobs.poke();
    Ok(n)
}

/// Show a file in Explorer (or its folder, if it's gone).
#[tauri::command]
fn reveal_path(path: String) -> CmdResult<()> {
    let p = files::plain_path(Path::new(&path));
    // Quoted as Explorer wants it: passed the usual way, a path with spaces makes it open your
    // Documents (or the C: drive) instead.
    let arg = if p.exists() {
        format!("/select,\"{}\"", p.display())
    } else if let Some(dir) = p.parent().filter(|d| d.is_dir()) {
        format!("\"{}\"", dir.display())
    } else {
        return Err("It's not there any more".into());
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("explorer").raw_arg(arg).spawn().map_err(err)?;
    }
    #[cfg(not(windows))]
    let _ = arg;
    Ok(())
}

/// The series kept in a folder of the comics folder ("DC/Saga", or its "DC/Saga/Issues").
fn series_in(conn: &Connection, folder: &str) -> rusqlite::Result<Option<i64>> {
    use rusqlite::OptionalExtension;
    let own: Option<i64> = conn.query_row("SELECT id FROM series WHERE rel_path=?1", [folder], |r| r.get(0)).optional()?;
    if own.is_some() {
        return Ok(own);
    }
    // Books that joined a series whose place isn't that folder (a single book at the top, say).
    conn.query_row(
        "SELECT series_id FROM comics WHERE substr(rel_path, 1, length(?1) + 1) = ?1 || '/' LIMIT 1",
        [folder],
        |r| r.get(0),
    )
    .optional()
}

/// The series kept in a folder of the comics folder ("DC/Saga"), to open it after adding or moving.
#[tauri::command(async)]
fn series_at(state: State<Shared>, folder: String) -> CmdResult<Option<i64>> {
    series_in(&state.conn.lock().unwrap(), &folder).map_err(err)
}

/// A series books were just added to, and whether it's matched on Comic Vine.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AddedSeries {
    /// The folder the books went into (the series', or its "Issues").
    folder: String,
    series_id: i64,
    name: String,
    is_manga: bool,
    matched: bool,
}

/// Comic Vine for what a job added: whether a key is set, and each series' state.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CvAfterAdding {
    has_key: bool,
    series: Vec<AddedSeries>,
}

/// After adding: which of the series the books went into are matched on Comic Vine (new books in
/// them get their details by themselves) and which aren't yet (they can be looked up).
#[tauri::command(async)]
fn cv_after_adding(state: State<Shared>, folders: Vec<String>) -> CmdResult<CvAfterAdding> {
    let conn = state.conn.lock().unwrap();
    let mut series: Vec<AddedSeries> = Vec::new();
    for f in &folders {
        let Some(id) = series_in(&conn, f).map_err(err)? else { continue };
        let name: String = conn.query_row("SELECT name FROM series WHERE id=?1", [id], |r| r.get(0)).map_err(err)?;
        let matched = conn.query_row("SELECT COUNT(*) FROM cv_series WHERE series_id=?1", [id], |r| r.get::<_, i64>(0)).map_err(err)? > 0;
        series.push(AddedSeries { folder: f.clone(), series_id: id, name, is_manga: db::series_is_manga(&conn, id).map_err(err)?, matched });
    }
    Ok(CvAfterAdding { has_key: state.comicvine.has_key(), series })
}

/// The file log, newest first.
#[tauri::command(async)]
fn file_log(state: State<Shared>) -> CmdResult<Vec<jobs::LogEntry>> {
    jobs::log_list(&state.conn.lock().unwrap(), 300).map_err(err)
}

/// Books whose files have gone, kept for now.
#[tauri::command(async)]
fn missing_list(state: State<Shared>) -> CmdResult<Vec<missing::Missing>> {
    missing::list(&state.conn.lock().unwrap()).map_err(err)
}

/// Forget missing books for good.
#[tauri::command]
fn missing_forget(app: AppHandle, state: State<Shared>, ids: Vec<i64>) -> CmdResult<()> {
    missing::forget(&state.conn.lock().unwrap(), &ids).map_err(err)?;
    let _ = app.emit("library-changed", ());
    Ok(())
}

/// Put deleted books back from the Recycle Bin. Queued as a job.
#[tauri::command]
fn missing_restore(app: AppHandle, state: State<Shared>, ids: Vec<i64>) -> CmdResult<i64> {
    let root = state.root().ok_or("No comics folder set")?;
    let conn = state.conn.lock().unwrap();
    let mut log = Vec::new();
    for id in ids {
        let rel: Option<String> = conn.query_row("SELECT rel_path FROM missing WHERE id=?1", [id], |r| r.get(0)).ok();
        let Some(rel) = rel else { continue };
        let path = files::plain_path(&root.join(&rel)).to_string_lossy().into_owned();
        let entry: Option<i64> = conn
            .query_row(
                "SELECT id FROM file_log WHERE action='binned' AND undone=0 AND lower(path)=lower(?1) ORDER BY id DESC LIMIT 1",
                [path],
                |r| r.get(0),
            )
            .ok();
        log.extend(entry);
    }
    if log.is_empty() {
        return Err("They weren't deleted here, so there's nothing to put back. Look in the Recycle Bin.".into());
    }
    let id = jobs::queue(&conn, "Putting books back", &jobs::Spec::Undo { log, job: None }).map_err(err)?;
    jobs::emit(&app, &conn);
    drop(conn);
    state.jobs.poke();
    Ok(id)
}

/// Name the story arc picked books are in, by hand: part 1 to n in the order given. `None` takes the
/// hand-named arc back off them, so what Comic Vine or the file says shows again.
#[tauri::command]
fn name_arc(state: State<Shared>, ids: Vec<i64>, arc: Option<String>) -> CmdResult<()> {
    let conn = state.conn.lock().unwrap();
    let now = scan::now();
    let arc = arc.map(|a| a.trim().to_string()).filter(|a| !a.is_empty());
    let n = ids.len();
    conn.execute_batch("BEGIN").map_err(err)?;
    let done = (|| -> anyhow::Result<()> {
        for (i, &id) in ids.iter().enumerate() {
            let mut m = db::Meta::new();
            let put = |m: &mut db::Meta, k: &str, v: Option<String>| {
                m.insert(k.into(), v.map(serde_json::Value::String).unwrap_or(serde_json::Value::Null));
            };
            put(&mut m, "story_arc", arc.clone());
            put(&mut m, "arc_number", arc.as_ref().map(|_| (i + 1).to_string()));
            put(&mut m, "arc_count", arc.as_ref().map(|_| n.to_string()));
            db::edit_meta(&conn, id, &m, now)?;
        }
        Ok(())
    })();
    match done {
        Ok(()) => conn.execute_batch("COMMIT").map_err(err),
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(err(e))
        }
    }
}

/// Each book's story arc in a series (the books that have one), for showing the series by arc.
#[tauri::command(async)]
fn series_arcs(state: State<Shared>, series_id: i64) -> CmdResult<Vec<(i64, String)>> {
    let conn = state.conn.lock().unwrap();
    let mut st = conn
        .prepare("SELECT id, trim(story_arc) FROM comics WHERE series_id=?1 AND story_arc IS NOT NULL AND trim(story_arc)<>''")
        .map_err(err)?;
    let rows = st.query_map([series_id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(err)?;
    rows.collect::<rusqlite::Result<Vec<_>>>().map_err(err)
}

/// The Recycle Bin on the comics folder's drive: how much it holds and has in it, for the Files page.
#[tauri::command(async)]
fn recycle_bin(state: State<Shared>) -> CmdResult<files::Bin> {
    let root = state.root().ok_or("No comics folder set")?;
    Ok(files::bin(&root))
}

/// Whether the comics folder's drive answers, which drive it is, and its Recycle Bin.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DriveStatus {
    answers: bool,
    drive: Option<files::Drive>,
    same_drive: bool,
    /// The library's drive, plugged in under another letter.
    elsewhere: Option<files::Drive>,
    /// The drive answers but the comics folder isn't on it (renamed, moved or deleted).
    folder_gone: bool,
}

#[tauri::command]
async fn drive_status(state: State<'_, Shared>) -> CmdResult<DriveStatus> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let Some(root) = st.root() else {
            return DriveStatus { answers: false, drive: None, same_drive: false, elsewhere: None, folder_gone: false };
        };
        let answers = files::answers(&root);
        let drive = if answers { files::drive(&root) } else { None };
        let same = same_drive(&st, drive.as_ref());
        let known = db::get_setting(&st.conn.lock().unwrap(), LIBRARY_DRIVE).ok().flatten().and_then(|v| v.parse::<u32>().ok());
        // Not answering: is it the drive, or just the folder?
        let on = if answers { None } else { files::drive(&root) };
        let folder_gone = on.is_some() && known.is_none_or(|k| on.as_ref().is_some_and(|d| d.serial == k));
        let elsewhere = if !answers && !folder_gone {
            known.and_then(files::find_drive).filter(|d| on.as_ref().is_none_or(|o| o.letter != d.letter))
        } else {
            None
        };
        DriveStatus { answers, drive: drive.or(on), same_drive: same, elsewhere, folder_gone }
    })
    .await
    .map_err(err)
}

/// The comic Windows asked AionComics to open when it started, if any (asked once by the window).
#[tauri::command(async)]
fn take_open_request(state: State<Shared>) -> Option<String> {
    state.open_request.lock().unwrap().take()
}

/// A comic file among command-line arguments (how Windows passes "Open with").
fn comic_arg(args: impl IntoIterator<Item = String>) -> Option<String> {
    args.into_iter().skip(1).find(|a| {
        let p = Path::new(a);
        p.is_file() && p.extension().is_some_and(|e| archive::EXTENSIONS.contains(&e.to_string_lossy().to_ascii_lowercase().as_str()))
    })
}

#[tauri::command]
fn rescan(app: AppHandle, state: State<Shared>) {
    start_scan(&app, &state);
}

/// The database backups there are, newest first.
#[tauri::command(async)]
fn backups(state: State<Shared>) -> CmdResult<Vec<backup::Backup>> {
    backup::list(&backup::dir(&state.data_dir)).map_err(err)
}

#[tauri::command]
fn backup_now(state: State<Shared>) -> CmdResult<backup::Backup> {
    backup::make(&state.conn.lock().unwrap(), &backup::dir(&state.data_dir), scan::now()).map_err(err)
}

/// Put a backup back: today's state is backed up first (so this can be undone), then AionComics
/// restarts and the copy goes in before the database opens.
#[tauri::command]
fn restore_backup(app: AppHandle, state: State<Shared>, name: String) -> CmdResult<()> {
    let dir = backup::dir(&state.data_dir);
    backup::make(&state.conn.lock().unwrap(), &dir, scan::now()).map_err(err)?;
    backup::schedule(&state.data_dir, &name).map_err(err)?;
    relaunch().map_err(err)?;
    app.exit(0);
    Ok(())
}

/// Start AionComics again a moment after this copy has gone (with only one copy allowed at a
/// time, a new one started straight away would hand over to this one and quit).
fn relaunch() -> anyhow::Result<()> {
    let exe = std::env::current_exe()?;
    let mut cmd = std::process::Command::new("cmd");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // cmd reads its own quoting, so the line goes through as written. No console window,
        // and not tied to this process.
        cmd.raw_arg(format!("/C ping -n 3 127.0.0.1 >nul & start \"\" \"{}\"", exe.display()));
        cmd.creation_flags(0x0800_0000 | 0x0000_0008);
    }
    cmd.spawn()?;
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Home {
    continue_reading: Vec<db::ComicCard>,
    pick_up_again: Vec<db::ComicCard>,
}

#[tauri::command(async)]
fn home(state: State<Shared>) -> CmdResult<Home> {
    let conn = state.conn.lock().unwrap();
    let now = scan::now();
    (|| -> anyhow::Result<Home> {
        Ok(Home {
            continue_reading: db::continue_reading(&conn, now, 24)?,
            pick_up_again: db::pick_up_again(&conn, now, 24)?,
        })
    })()
    .map_err(err)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Nav {
    collections: Vec<db::CollectionSummary>,
    /// How many things are on Want to read.
    wanted: i64,
}

/// Everything the sidebar needs.
#[tauri::command(async)]
fn nav(state: State<Shared>) -> CmdResult<Nav> {
    let conn = state.conn.lock().unwrap();
    (|| -> anyhow::Result<Nav> {
        Ok(Nav {
            collections: db::collections(&conn)?,
            wanted: db::want_count(&conn)?,
        })
    })()
    .map_err(err)
}

#[tauri::command(async)]
fn search(state: State<Shared>, q: String) -> CmdResult<db::SearchHits> {
    db::search_all(&state.conn.lock().unwrap(), &q).map_err(err)
}

#[tauri::command]
fn mark_read_before(state: State<Shared>, id: i64) -> CmdResult<Vec<db::ReadState>> {
    db::mark_read_before(&state.conn.lock().unwrap(), id, scan::now()).map_err(err)
}

#[tauri::command]
fn dismiss_backfill(state: State<Shared>, series_id: i64) -> CmdResult<()> {
    db::set_setting(&state.conn.lock().unwrap(), &format!("backfill_dismissed:{series_id}"), "1").map_err(err)
}

/// Show a comic's file selected in Explorer.
#[tauri::command]
fn reveal(state: State<Shared>, id: i64) -> CmdResult<()> {
    let (path, _) = state.comic_path(id).map_err(err)?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("explorer")
            .raw_arg(format!("/select,\"{}\"", path.display()))
            .spawn()
            .map_err(err)?;
    }
    #[cfg(not(windows))]
    let _ = path;
    Ok(())
}

#[tauri::command]
fn set_series_read(state: State<Shared>, series_id: i64, read: bool) -> CmdResult<Vec<db::ReadState>> {
    db::set_series_read(&state.conn.lock().unwrap(), series_id, read, scan::now()).map_err(err)
}

#[tauri::command(async)]
fn collection(state: State<Shared>, id: i64) -> CmdResult<db::CollectionView> {
    let mut view = db::collection_view(&state.conn.lock().unwrap(), id).map_err(err)?;
    for s in &mut view.series {
        s.printed = s.cover_id.is_some_and(|c| print_path(&state, c).exists());
        s.cover_ready = s.cover_id.is_some_and(|c| state.thumbs_dir.join(format!("{c}.jpg")).exists());
    }
    Ok(view)
}

#[tauri::command(async)]
fn series(state: State<Shared>, id: i64) -> CmdResult<db::SeriesView> {
    let mut view = db::series_view(&state.conn.lock().unwrap(), id).map_err(err)?;
    view.printed = view.sections.iter().flat_map(|s| &s.comics).map(|c| c.id).filter(|c| print_path(&state, *c).exists()).collect();
    Ok(view)
}

/// Your Want to read list.
#[tauri::command(async)]
fn want_list(state: State<Shared>) -> CmdResult<db::WantList> {
    let mut list = db::want_list(&state.conn.lock().unwrap()).map_err(err)?;
    for s in &mut list.series {
        s.printed = s.cover_id.is_some_and(|c| print_path(&state, c).exists());
    }
    Ok(list)
}

/// Put a series or one book on Want to read, or take it off.
#[tauri::command]
fn set_wanted(state: State<Shared>, series: Option<i64>, book: Option<i64>, on: bool) -> CmdResult<()> {
    db::set_wanted(&state.conn.lock().unwrap(), series, book, on, scan::now()).map_err(err)
}

/// Rate a book 1 to 5 stars, or with None take its rating away.
#[tauri::command]
fn rate_book(state: State<Shared>, id: i64, stars: Option<i64>) -> CmdResult<()> {
    ratings::set_book(&state.conn.lock().unwrap(), id, stars, scan::now()).map_err(err)
}

/// Rate a series as a whole, or with None go back to the average of its books.
#[tauri::command]
fn rate_series(state: State<Shared>, id: i64, stars: Option<i64>) -> CmdResult<ratings::SeriesStars> {
    let conn = state.conn.lock().unwrap();
    ratings::set_series(&conn, id, stars, scan::now()).map_err(err)?;
    ratings::series_stars(&conn, id).map_err(err)
}

/// Series you haven't started, by the people behind books you rated highly (see ratings.rs).
#[tauri::command(async)]
fn suggestions(state: State<Shared>, tz_minutes: i64) -> CmdResult<Vec<ratings::Suggestion>> {
    let day = (scan::now() + tz_minutes * 60).div_euclid(86_400);
    ratings::suggestions(&state.conn.lock().unwrap(), day, 4).map_err(err)
}

/// "Not interested" in a suggested series.
#[tauri::command]
fn skip_suggestion(state: State<Shared>, id: i64) -> CmdResult<()> {
    ratings::skip(&state.conn.lock().unwrap(), id, scan::now()).map_err(err)
}

/// Start checking every book in the library (see health.rs).
#[tauri::command]
fn health_start(state: State<Shared>) -> CmdResult<()> {
    health::start(state.inner()).map_err(err)
}

#[tauri::command]
fn health_stop(state: State<Shared>) {
    health::stop(state.inner());
}

#[tauri::command(async)]
fn health_status(state: State<Shared>) -> CmdResult<health::Status> {
    health::status(state.inner()).map_err(err)
}

#[tauri::command(async)]
fn health_recheck(state: State<Shared>, id: i64) -> CmdResult<Option<health::Kind>> {
    health::recheck(state.inner(), id).map_err(err)
}

/// Books that look like copies of one another.
#[tauri::command(async)]
fn duplicates(state: State<Shared>) -> CmdResult<Vec<db::DupGroup>> {
    db::duplicates(&state.conn.lock().unwrap()).map_err(err)
}

/// Stop showing a group: you've checked and they're different books.
#[tauri::command]
fn ignore_duplicate(state: State<Shared>, key: String) -> CmdResult<()> {
    db::ignore_duplicate(&state.conn.lock().unwrap(), &key).map_err(err)
}

/// Every book by a creator, or with a character or team in it.
#[tauri::command(async)]
fn people(state: State<Shared>, kind: String, name: String) -> CmdResult<db::PeopleView> {
    db::people_view(&state.conn.lock().unwrap(), &kind, &name).map_err(err)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ReaderInfo {
    comic: db::ComicCard,
    page_count: usize,
    start_page: usize,
    prev_id: Option<i64>,
    next: Option<db::ComicCard>,
    bookmarks: Vec<i64>,
    /// Opened from outside the library: progress, bookmarks and panel edits aren't kept.
    external: bool,
    /// Reads right to left: manga, unless YACReader says it's left-to-right manga or a webtoon.
    rtl: bool,
    /// A webtoon, as YACReader says: one long strip, read scrolling.
    webtoon: bool,
    /// The panel the book was left on in Guided View.
    guided_spot: Option<db::GuidedSpot>,
    /// Where its chapters start, when its pages say.
    chapters: Vec<chapters::Chapter>,
}

/// Open a file or folder picked from disk. Books inside the library open as themselves.
#[tauri::command]
fn open_path(state: State<Shared>, path: String) -> CmdResult<i64> {
    let path = PathBuf::from(path);
    if let Some(rel) = state.library_rel(&path)
        && let Some(id) = db::comic_id_by_path(&state.conn.lock().unwrap(), &rel).map_err(err)? {
        return Ok(id);
    }
    archive::list(&path).map_err(err)?;
    let mut ext = state.external.lock().unwrap();
    ext.push(path);
    Ok(-(ext.len() as i64))
}

fn page_ext(mime: &str) -> &'static str {
    match mime {
        "image/png" => "png",
        "image/webp" => "webp",
        "image/gif" => "gif",
        _ => "jpg",
    }
}

/// Save one page to a file the user picked.
#[tauri::command]
async fn save_page(state: State<'_, Shared>, id: i64, page: usize, dest: String) -> CmdResult<()> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<()> {
        let dest = PathBuf::from(dest);
        state.guard_outside_library(&dest)?;
        let (path, _) = state.comic_path(id)?;
        let (bytes, _) = state.archives.page(id, &path, page)?;
        std::fs::write(&dest, bytes)?;
        Ok(())
    })
    .await
    .map_err(err)?
    .map_err(err)
}

/// Save pages `from..=to` (0-based) into a folder. Returns how many were written.
#[tauri::command]
async fn extract_pages(state: State<'_, Shared>, id: i64, from: usize, to: usize, dir: String) -> CmdResult<usize> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<usize> {
        let dir = PathBuf::from(dir);
        state.guard_outside_library(&dir.join("page"))?;
        let (path, _) = state.comic_path(id)?;
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "page".into());
        let mut n = 0;
        for i in from..=to {
            let (bytes, mime) = state.archives.page(id, &path, i)?;
            std::fs::write(dir.join(format!("{stem} - {:03}.{}", i + 1, page_ext(mime))), bytes)?;
            n += 1;
        }
        Ok(n)
    })
    .await
    .map_err(err)?
    .map_err(err)
}

// ---------- metadata ----------

/// Everything known about one book, and which fields were edited by hand or came from Comic Vine.
#[tauri::command(async)]
fn comic_meta(state: State<Shared>, id: i64) -> CmdResult<db::ComicMeta> {
    db::comic_meta(&state.conn.lock().unwrap(), id).map_err(err)
}

/// Who's in each of these books: teams, then characters.
#[tauri::command(async)]
fn casts(state: State<Shared>, ids: Vec<i64>) -> CmdResult<Vec<(Option<String>, Option<String>)>> {
    db::casts(&state.conn.lock().unwrap(), &ids).map_err(err)
}

/// Hand edits: each field given is saved; `null` drops your edit for that field.
#[tauri::command]
fn edit_comic_meta(state: State<Shared>, id: i64, changes: db::Meta) -> CmdResult<db::ComicMeta> {
    if id < 0 {
        return Err("Details are kept for books in your library.".into());
    }
    let conn = state.conn.lock().unwrap();
    db::edit_meta(&conn, id, &changes, scan::now()).map_err(err)?;
    db::comic_meta(&conn, id).map_err(err)
}

#[tauri::command(async)]
fn cv_status(state: State<Shared>) -> CmdResult<cv::Status> {
    cv::status(&state.comicvine, &state.conn.lock().unwrap()).map_err(err)
}

/// Open Comic Vine's API page, where a free key is had, in the default browser. Only this one
/// address: the page can't ask for anything else to be opened.
#[tauri::command]
fn cv_open_site() -> CmdResult<()> {
    std::process::Command::new("explorer").arg("https://comicvine.gamespot.com/api/").spawn().map_err(err)?;
    Ok(())
}

/// How this copy gets new versions. "here": put in by the installer, it updates itself. "elsewhere":
/// an exe run from wherever it was saved, with AionComics also installed on this PC; the installer
/// updates that copy (it goes where the last install went) and opens it. "none": nothing installed,
/// so it can only point you to the download.
#[tauri::command(async)]
fn install_kind() -> &'static str {
    let here = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("uninstall.exe").exists()));
    if here == Some(true) {
        "here"
    } else if installed_elsewhere() {
        "elsewhere"
    } else {
        "none"
    }
}

/// Whether Windows lists AionComics as installed, and its uninstaller is still where it says.
#[cfg(windows)]
fn installed_elsewhere() -> bool {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().any(|root| {
        winreg::RegKey::predef(root)
            .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\AionComics")
            .and_then(|k| k.get_value::<String, _>("InstallLocation"))
            .is_ok_and(|dir| std::path::Path::new(dir.trim_matches('"')).join("uninstall.exe").exists())
    })
}

#[cfg(not(windows))]
fn installed_elsewhere() -> bool {
    false
}

/// A release's page on GitHub, in your browser: for the portable copy, to download a new version.
#[tauri::command]
fn open_release(version: String) -> CmdResult<()> {
    let tag: String = version.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '.').collect();
    let url = format!("https://github.com/TheGreatAion/AionComics/releases/tag/v{tag}");
    std::process::Command::new("explorer").arg(url).spawn().map_err(err)?;
    Ok(())
}

/// Save a Comic Vine API key after checking Comic Vine accepts it. An empty key removes it.
#[tauri::command]
async fn cv_set_key(state: State<'_, Shared>, key: String) -> CmdResult<()> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<()> {
        let key = key.trim().to_string();
        if !key.is_empty() {
            let probe = cv::Client::new(&std::env::temp_dir(), Some(key.clone()));
            probe.get("search", &[("resources", "volume".into()), ("query", "batman".into()), ("limit", "1".into())], 0, false)?;
        }
        db::set_setting(&state.conn.lock().unwrap(), "cv_api_key", &key)?;
        state.comicvine.set_key(Some(key));
        Ok(())
    })
    .await
    .map_err(err)?
    .map_err(err)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CvSearch {
    query: String,
    volumes: Vec<cv::Volume>,
}

/// Comic Vine series that could be this one, best first. Without a query, searches by the series name.
#[tauri::command]
async fn cv_search(state: State<'_, Shared>, series_id: i64, query: Option<String>) -> CmdResult<CvSearch> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<CvSearch> {
        // Its own connection: the library stays usable while Comic Vine answers.
        let conn = db::open(&state.db_path)?;
        let query = match query.filter(|q| !q.trim().is_empty()) {
            Some(q) => q.trim().to_string(),
            None => cv::default_query(&conn, series_id)?,
        };
        let volumes = cv::search(&state.comicvine, &conn, series_id, &query)?;
        Ok(CvSearch { query, volumes })
    })
    .await
    .map_err(err)?
    .map_err(err)
}

/// A Comic Vine series' issues, to show it while you choose (kept, so matching it after is free).
#[tauri::command]
async fn cv_volume_issues(state: State<'_, Shared>, volume_id: String) -> CmdResult<Vec<cv::Issue>> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || cv::volume_issues(&state.comicvine, &volume_id)).await.map_err(err)?.map_err(err)
}

/// What Comic Vine has on a character or creator ("character" or "creator"), when there's a key.
#[tauri::command]
async fn cv_about(state: State<'_, Shared>, kind: String, name: String) -> CmdResult<Option<cvextra::About>> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<Option<cvextra::About>> {
        if !state.comicvine.has_key() {
            return Ok(None);
        }
        let conn = db::open(&state.db_path)?;
        cvextra::about(&state.comicvine, &conn, &kind, &name)
    })
    .await
    .map_err(err)?
    .map_err(err)
}

/// A book's other covers and the characters who first appear in it, from Comic Vine.
#[tauri::command]
async fn cv_book_extras(state: State<'_, Shared>, id: i64) -> CmdResult<cvextra::BookExtras> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<cvextra::BookExtras> {
        if !state.comicvine.has_key() || id < 0 {
            return Ok(Default::default());
        }
        let conn = db::open(&state.db_path)?;
        cvextra::book_extras(&state.comicvine, &conn, id)
    })
    .await
    .map_err(err)?
    .map_err(err)
}

/// A Comic Vine series' issues and the issue proposed for each of this series' books.
#[tauri::command]
async fn cv_plan(state: State<'_, Shared>, series_id: i64, volume_id: String) -> CmdResult<cv::IssuePlan> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let conn = db::open(&state.db_path)?;
        cv::plan(&state.comicvine, &conn, series_id, &volume_id, true)
    })
    .await
    .map_err(err)?
    .map_err(err)
}

/// Save the matches. Credits and characters follow in the background.
#[tauri::command]
async fn cv_apply(state: State<'_, Shared>, series_id: i64, volume_id: String, pairs: Vec<cv::Pair>) -> CmdResult<usize> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let conn = db::open(&state.db_path)?;
        let now = scan::now();
        cv::remember_choices(&conn, &pairs, now)?;
        cv::apply(&state.comicvine, &conn, series_id, &volume_id, &pairs, true, true, now)
    })
    .await
    .map_err(err)?
    .map_err(err)
}

/// Match one book to a Comic Vine issue (None: leave it unmatched), without changing what the
/// rest of its series is matched to.
#[tauri::command]
async fn cv_apply_book(state: State<'_, Shared>, comic_id: i64, volume_id: String, issue_id: Option<String>) -> CmdResult<usize> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let conn = db::open(&state.db_path)?;
        let now = scan::now();
        let series_id: i64 = conn.query_row("SELECT series_id FROM comics WHERE id=?1", [comic_id], |r| r.get(0))?;
        let pairs = [cv::Pair { comic_id, issue_id }];
        cv::remember_choices(&conn, &pairs, now)?;
        cv::apply(&state.comicvine, &conn, series_id, &volume_id, &pairs, false, true, now)
    })
    .await
    .map_err(err)?
    .map_err(err)
}

/// What to search Comic Vine for to find one book (its annual's or special's own name, say).
#[tauri::command(async)]
fn cv_book_query(state: State<Shared>, comic_id: i64) -> CmdResult<String> {
    cv::book_query(&state.conn.lock().unwrap(), comic_id).map_err(err)
}

/// How many of a series' books its own Comic Vine match leaves out (annuals, specials, trades).
#[tauri::command(async)]
fn cv_other_count(state: State<Shared>, series_id: i64) -> CmdResult<usize> {
    cv::other_count(&state.conn.lock().unwrap(), series_id).map_err(err)
}

/// Look for a series' annuals, specials and trades on Comic Vine: a proposal for each.
#[tauri::command]
async fn cv_find_others(state: State<'_, Shared>, series_id: i64) -> CmdResult<Vec<cv::OtherBook>> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let conn = db::open(&state.db_path)?;
        cv::find_others(&state.comicvine, &conn, series_id)
    })
    .await
    .map_err(err)?
    .map_err(err)
}

/// A story arc's reading order on Comic Vine, across every series it runs through, with the books
/// here among its parts.
#[tauri::command]
async fn cv_arc(state: State<'_, Shared>, name: String) -> CmdResult<Option<cv::ArcView>> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let conn = db::open(&state.db_path)?;
        cv::arc_view(&state.comicvine, &conn, &name)
    })
    .await
    .map_err(err)?
    .map_err(err)
}

/// The issues of a series matched on Comic Vine that are out but not here.
#[tauri::command]
async fn cv_missing(state: State<'_, Shared>, series_id: i64) -> CmdResult<Option<cv::SeriesMissing>> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let conn = db::open(&state.db_path)?;
        cv::series_missing(&state.comicvine, &conn, series_id, scan::now())
    })
    .await
    .map_err(err)?
    .map_err(err)
}

/// Save what was chosen for the other books, each to its own Comic Vine series.
#[tauri::command]
async fn cv_apply_others(state: State<'_, Shared>, pairs: Vec<cv::OtherPair>) -> CmdResult<usize> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let conn = db::open(&state.db_path)?;
        cv::apply_others(&state.comicvine, &conn, &pairs, scan::now())
    })
    .await
    .map_err(err)?
    .map_err(err)
}

/// Match some books of a series (picked on its page) to Comic Vine issues, without changing what
/// the rest of the series, or the series itself, is matched to.
#[tauri::command]
async fn cv_apply_books(state: State<'_, Shared>, volume_id: String, pairs: Vec<cv::Pair>) -> CmdResult<usize> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let conn = db::open(&state.db_path)?;
        let now = scan::now();
        let Some(first) = pairs.first() else { anyhow::bail!("No books to match") };
        let series_id: i64 = conn.query_row("SELECT series_id FROM comics WHERE id=?1", [first.comic_id], |r| r.get(0))?;
        for p in &pairs {
            let s: i64 = conn.query_row("SELECT series_id FROM comics WHERE id=?1", [p.comic_id], |r| r.get(0))?;
            if s != series_id {
                anyhow::bail!("Those books aren't all in one series");
            }
        }
        cv::remember_choices(&conn, &pairs, now)?;
        cv::apply(&state.comicvine, &conn, series_id, &volume_id, &pairs, false, true, now)
    })
    .await
    .map_err(err)?
    .map_err(err)
}

#[tauri::command]
fn toggle_bookmark(state: State<Shared>, id: i64, page: i64) -> CmdResult<bool> {
    if id < 0 {
        return Err("Bookmarks are kept for books in your library.".into());
    }
    db::toggle_bookmark(&state.conn.lock().unwrap(), id, page, scan::now()).map_err(err)
}

/// Replace a page's panels with hand-edited ones; `None` goes back to automatic detection.
#[tauri::command]
fn set_user_panels(state: State<Shared>, id: i64, page: i64, panels: Option<Vec<panels::Panel>>) -> CmdResult<()> {
    if id < 0 {
        return Err("Panel edits are kept for books in your library.".into());
    }
    let json = panels.map(|p| serde_json::to_string(&p)).transpose().map_err(err)?;
    db::set_user_panels(&state.conn.lock().unwrap(), id, page, json.as_deref()).map_err(err)
}

/// A book opened from disk: named after its file, no series, no progress.
fn external_card(path: &Path, id: i64, pages: usize) -> db::ComicCard {
    db::ComicCard {
        id,
        label: String::new(),
        title: None,
        year: None,
        series_id: 0,
        series_name: path
            .file_stem()
            .or(path.file_name())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default(),
        current_page: 0,
        num_pages: Some(pages as i64),
        read: false,
        is_manga: false,
        cover_ratio: None,
        last_read_at: None,
        cover_color: None,
        edition: None,
        format: None,
        collects: None,
        after: None,
        rating: None,
    }
}

#[tauri::command]
async fn open_comic(state: State<'_, Shared>, id: i64, screen: Option<u32>) -> CmdResult<ReaderInfo> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<ReaderInfo> {
        let (path, _) = state.comic_path(id)?;
        let listing = state.archives.listing(id, &path)?;
        let n = listing.pages.len();
        anyhow::ensure!(n > 0, "No pages found in this book");
        let chapters = chapters::find(&listing.pages);
        if id < 0 {
            let comic = external_card(&path, id, n);
            return Ok(ReaderInfo {
                comic,
                page_count: n,
                start_page: 0,
                prev_id: None,
                next: None,
                bookmarks: vec![],
                external: true,
                rtl: false,
                webtoon: false,
                guided_spot: None,
                chapters,
            });
        }
        let conn = state.conn.lock().unwrap();
        let comic = db::card_by_id(&conn, id)?;
        let (prev_id, next_id) = db::neighbors(&conn, id)?;
        let next = next_id.map(|n| db::card_by_id(&conn, n)).transpose()?;
        let start = if comic.read { 0 } else { (comic.current_page.max(0) as usize).min(n - 1) };
        let bookmarks = db::bookmarks(&conn, id)?;
        let guided_spot = db::guided_spot(&conn, id)?;
        let facts = db::reading_facts(&conn, id)?;
        drop(conn);
        // Long pages only matter, and are only looked at once, when nothing else has said how it reads.
        let unsaid = facts.said.is_none();
        let tall = match facts.tall {
            Some(tall) => tall,
            None if unsaid => {
                let tall = facts.cover_ratio.is_some_and(|r| r >= 2.0) || state.archives.pages_look_tall(id, &path);
                db::set_tall(&state.conn.lock().unwrap(), id, tall)?;
                tall
            }
            None => false,
        };
        let (rtl, webtoon) = db::reads_as(facts.said.as_deref(), tall, comic.is_manga);
        // The page you open on is asked for next: the background work waits for it (see
        // warm::YIELD_MS) rather than race it to the drive.
        state.last_page.store(now_ms(), Ordering::SeqCst);
        warm::start(&state, id, n, start, screen);
        let s = state.clone();
        std::thread::spawn(move || tidy_cache(&s, Some(id)));
        Ok(ReaderInfo { comic, page_count: n, start_page: start, prev_id, next, bookmarks, external: false, rtl, webtoon, guided_spot, chapters })
    })
    .await
    .map_err(err)?
    .map_err(err)
}

/// A book that wouldn't open: what's known about it without opening it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BookTrouble {
    title: String,
    file_name: String,
    /// "drive": the comics folder itself is gone. "missing": the file is. "damaged": it's there, but
    /// can't be read as a comic.
    kind: &'static str,
    /// Whether Explorer has something to show.
    can_show: bool,
    next: Option<db::ComicCard>,
}

#[tauri::command(async)]
fn book_trouble(state: State<Shared>, id: i64) -> CmdResult<BookTrouble> {
    let (path, _) = state.comic_path(id).map_err(err)?;
    let file_name = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let there = path.exists();
    let kind = match (there, id > 0 && state.root().is_none_or(|r| !r.exists())) {
        (true, _) => "damaged",
        (false, true) => "drive",
        (false, false) => "missing",
    };
    if id < 0 {
        return Ok(BookTrouble { title: file_name.clone(), file_name, kind, can_show: there, next: None });
    }
    let conn = state.conn.lock().unwrap();
    let c = db::card_by_id(&conn, id).map_err(err)?;
    let (_, next) = db::neighbors(&conn, id).map_err(err)?;
    let next = next.map(|n| db::card_by_id(&conn, n)).transpose().map_err(err)?;
    let title = [c.series_name.trim(), c.label.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" ");
    Ok(BookTrouble { title, file_name, kind, can_show: there, next })
}

/// In Guided View: work out the book's panels in the background, from page `from` on.
#[tauri::command]
fn panels_ahead(state: State<'_, Shared>, id: i64, from: usize, rtl: bool) {
    warm::panels_ahead(state.inner(), id, rtl, from);
}

#[tauri::command]
async fn page_panels(state: State<'_, Shared>, id: i64, page: i64, rtl: bool) -> CmdResult<Vec<panels::Panel>> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<Vec<panels::Panel>> {
        // Covers are splash pages; guided view just shows them whole.
        if id > 0
            && let Some(json) = db::user_panels(&state.conn.lock().unwrap(), id, page)? {
            return Ok(serde_json::from_str(&json)?);
        }
        if page == 0 {
            return Ok(vec![]);
        }
        // The panels of a page are the same whichever way it is read; only their order differs.
        // So they are found and kept once, as read left to right, and put in order for the other.
        let turned = |found: Vec<panels::Panel>| if rtl { panels::reorder(found, true) } else { found };
        if id < 0 {
            if let Some(found) = state.outside_panels.lock().unwrap().get(&(id, page)) {
                return Ok(turned(found.clone()));
            }
            let (path, _) = state.comic_path(id)?;
            let (bytes, _) = state.archives.page(id, &path, page as usize)?;
            let found = panels::detect(&bytes, false)?;
            let mut kept = state.outside_panels.lock().unwrap();
            if kept.len() >= 4000 {
                kept.clear();
            }
            kept.insert((id, page), found.clone());
            return Ok(turned(found));
        }
        let cached = db::cached_panels(&state.conn.lock().unwrap(), id, page, false, PANELS_VERSION)?;
        if let Some(json) = cached {
            return Ok(turned(serde_json::from_str(&json)?));
        }
        let (path, _) = state.comic_path(id)?;
        let (bytes, _) = state.archives.page(id, &path, page as usize)?;
        let found = panels::detect(&bytes, false)?;
        let json = serde_json::to_string(&found)?;
        // Not kept (the database busy with a long scan, say) only means they are found again next
        // time: no reason to show the page without its panels now.
        if let Err(e) = db::store_panels(&state.conn.lock().unwrap(), id, page, false, PANELS_VERSION, &json) {
            eprintln!("panels of book {id} page {page} not kept: {e}");
        }
        Ok(turned(found))
    })
    .await
    .map_err(err)?
    .map_err(err)
}

#[tauri::command]
fn save_progress(state: State<Shared>, id: i64, page: i64, page_count: i64) -> CmdResult<()> {
    if id < 0 {
        return Ok(());
    }
    let conn = state.conn.lock().unwrap();
    let now = scan::now();
    db::set_progress(&conn, id, page, page_count, now).map_err(err)?;
    stats::record(&conn, id, page, page_count, now).map_err(err)
}

#[tauri::command]
fn save_guided_spot(state: State<Shared>, id: i64, spot: Option<db::GuidedSpot>) -> CmdResult<()> {
    if id < 0 {
        return Ok(());
    }
    db::set_guided_spot(&state.conn.lock().unwrap(), id, spot.as_ref()).map_err(err)
}

/// One book's reading so far, for the end card.
#[tauri::command(async)]
fn book_stats(state: State<Shared>, id: i64) -> CmdResult<stats::BookStats> {
    stats::book(&state.conn.lock().unwrap(), id).map_err(err)
}

/// Everything for the stats page. `tz_minutes` is the reader's offset from UTC.
#[tauri::command(async)]
fn reading_stats(state: State<Shared>, tz_minutes: i64) -> CmdResult<stats::Stats> {
    stats::stats(&state.conn.lock().unwrap(), scan::now(), tz_minutes * 60).map_err(err)
}

#[tauri::command]
fn set_read(state: State<Shared>, id: i64, read: bool) -> CmdResult<Vec<db::ReadState>> {
    db::set_read(&state.conn.lock().unwrap(), id, read, scan::now()).map_err(err)
}

#[tauri::command]
fn hide_from_reading(state: State<Shared>, id: i64) -> CmdResult<Vec<db::ReadState>> {
    db::hide_from_reading(&state.conn.lock().unwrap(), id, scan::now()).map_err(err)
}

#[tauri::command]
fn unhide_from_reading(state: State<Shared>, id: i64) -> CmdResult<()> {
    db::unhide_from_reading(&state.conn.lock().unwrap(), id).map_err(err)
}

#[tauri::command(async)]
fn taken_off_reading(state: State<Shared>) -> CmdResult<Vec<db::ComicCard>> {
    db::taken_off_reading(&state.conn.lock().unwrap()).map_err(err)
}

/// Undo a change to what's read: the states it returned, put back.
#[tauri::command]
fn restore_reading(state: State<Shared>, states: Vec<db::ReadState>) -> CmdResult<()> {
    db::restore_reading(&state.conn.lock().unwrap(), &states).map_err(err)
}

/// Give a book a format by hand, or (None) let it be worked out from its name again.
#[tauri::command]
fn set_edition(state: State<Shared>, id: i64, kind: Option<String>) -> CmdResult<()> {
    db::set_edition(&state.conn.lock().unwrap(), id, kind.as_deref()).map_err(err)
}

/// The format of several books at once; returns how they were, for Undo.
#[tauri::command]
fn set_editions(state: State<Shared>, ids: Vec<i64>, kind: Option<String>) -> CmdResult<Vec<db::EditionState>> {
    db::set_editions(&state.conn.lock().unwrap(), &ids, kind.as_deref()).map_err(err)
}

#[tauri::command]
fn restore_editions(state: State<Shared>, states: Vec<db::EditionState>) -> CmdResult<()> {
    db::restore_editions(&state.conn.lock().unwrap(), &states).map_err(err)
}

// ---------- image protocol: aion://localhost/cover/{id}, /print/{id}, /page/{id}/{n} ----------

fn respond(status: StatusCode, mime: &str, body: Vec<u8>, cache: bool) -> Response<Vec<u8>> {
    let mut b = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, mime)
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*");
    if cache {
        b = b.header(header::CACHE_CONTROL, "max-age=31536000, immutable");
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
    let (thumb, ratio) = match state.archives.cover_page(id, &path).and_then(|p| archive::make_thumbnail(&p)) {
        Ok(t) => t,
        Err(_) => archive::make_thumbnail(&state.archives.first_page(id, &path)?)?,
    };
    let _ = std::fs::write(&cached, &thumb);
    let color = archive::cover_color(&thumb).ok();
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
    let _ = std::fs::write(&cached, &print);
    Ok(print)
}

/// A cover, print, preview or page, by its address ("cover/12", "screen/12/3/1440"): for the window,
/// and for another device reading through the web server (see remote.rs).
fn image(state: &AppState, path: &str) -> anyhow::Result<(Vec<u8>, &'static str)> {
    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
    match parts.as_slice() {
        ["cover", id] => id
            .parse()
            .map_err(anyhow::Error::from)
            .and_then(|id| cover(state, id))
            .map(|b| (b, "image/jpeg")),
        ["plancover", plan, index] => (|| Ok((plan_cover(state, plan.parse()?, index.parse()?)?, "image/jpeg")))(),
        ["print", id] => id
            .parse()
            .map_err(anyhow::Error::from)
            .and_then(|id| print(state, id))
            .map(|b| (b, "image/jpeg")),
        ["thumb", id, n] => (|| {
            let id: i64 = id.parse()?;
            let n: usize = n.parse()?;
            let (path, _) = state.comic_path(id)?;
            let cached = state.page_thumb_path(id, &path, n).ok();
            if let Some(b) = cached.as_ref().and_then(|c| std::fs::read(c).ok()) {
                return Ok((b, "image/jpeg"));
            }
            let thumb = archive::make_page_thumb(&state.archives.page(id, &path, n)?.0)?;
            if let Some(c) = cached {
                let _ = std::fs::write(c, &thumb);
            }
            Ok((thumb, "image/jpeg"))
        })(),
        // A preview only if it's been made already: it stands in while the page loads, so it
        // mustn't cost a page read itself.
        ["preview", id, n] => (|| {
            let (id, n): (i64, usize) = (id.parse()?, n.parse()?);
            let (path, _) = state.comic_path(id)?;
            Ok((std::fs::read(state.page_thumb_path(id, &path, n)?)?, "image/jpeg"))
        })(),
        // A page shown whole on a screen `h` pixels tall: its copy at that height if one's been
        // made (an empty one means the page itself will do), else the page.
        ["screen", id, n, h] => (|| {
            state.last_page.store(now_ms(), Ordering::SeqCst);
            let (id, n, h): (i64, usize, u32) = (id.parse()?, n.parse()?, h.parse()?);
            *state.reading.lock().unwrap() = Some((id, n));
            let (path, _) = state.comic_path(id)?;
            if id > 0
                && let Ok(copy) = std::fs::read(state.archives.screen_copy_path(id, &path, n, h)?)
                    && !copy.is_empty() {
                        return Ok((copy, "image/jpeg"));
                    }
            state.archives.page_first(id, &path, n)
        })(),
        ["page", id, n] => (|| {
            state.last_page.store(now_ms(), Ordering::SeqCst);
            let id: i64 = id.parse()?;
            let n: usize = n.parse()?;
            *state.reading.lock().unwrap() = Some((id, n));
            let (path, _) = state.comic_path(id)?;
            state.archives.page_first(id, &path, n)
        })(),
        _ => Err(anyhow::anyhow!("not found")),
    }
}

fn handle_image(state: &AppState, req: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    match image(state, req.uri().path()) {
        Ok((body, mime)) => respond(StatusCode::OK, mime, body, true),
        Err(e) => respond(StatusCode::NOT_FOUND, "text/plain", e.to_string().into_bytes(), false),
    }
}

// ---------- reading from another device (see remote.rs) ----------

/// Whether another device can read, where it goes, its code and the square codes for a phone's camera.
#[tauri::command(async)]
fn remote_status(state: State<Shared>) -> CmdResult<remote::Status> {
    remote::status(&state.conn.lock().unwrap(), None).map_err(err)
}

/// Switch reading from another device on or off; it stays that way across restarts.
#[tauri::command(async)]
fn set_remote(app: AppHandle, state: State<Shared>, on: bool) -> CmdResult<remote::Status> {
    let conn = state.conn.lock().unwrap();
    db::set_setting(&conn, remote::SETTING, if on { "1" } else { "0" }).map_err(err)?;
    let problem = if on { remote::start(&app, &conn).err().map(|e| e.to_string()) } else { remote::stop(); None };
    remote::status(&conn, problem).map_err(err)
}

/// A new code: every device has to type it to get back in.
#[tauri::command(async)]
fn new_remote_code(state: State<Shared>) -> CmdResult<remote::Status> {
    let conn = state.conn.lock().unwrap();
    remote::new_code(&conn).map_err(err)?;
    remote::status(&conn, None).map_err(err)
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
    let st = || app.state::<Shared>();
    match cmd {
        "get_settings" => out(get_settings(st())),
        "home" => out(home(st())),
        "nav" => out(nav(st())),
        "search" => out(search(st(), arg(a, "q")?)),
        "collection" => out(collection(st(), arg(a, "id")?)),
        "series" => out(series(st(), arg(a, "id")?)),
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
        "cv_status" => out(cv_status(st())),
        "cv_about" => out(block_on(cv_about(st(), arg(a, "kind")?, arg(a, "name")?))),
        "cv_book_extras" => out(block_on(cv_book_extras(st(), arg(a, "id")?))),
        "take_open_request" => Ok(serde_json::Value::Null),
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

pub fn run() {
    let mut builder = tauri::Builder::default();
    // One AionComics at a time: opening a comic from Explorer while it runs opens it in that window.
    // (AION_MULTI_INSTANCE lets a test copy run beside it.)
    if std::env::var_os("AION_MULTI_INSTANCE").is_none() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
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
            tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_) => window::note(w),
            // Closing, and whenever you leave it, in case the PC goes off with the window still open.
            tauri::WindowEvent::CloseRequested { .. } | tauri::WindowEvent::Focused(false) => {
                if let Some(state) = w.try_state::<Shared>() {
                    window::save(&state.data_dir);
                }
            }
            _ => {}
        })
        .register_asynchronous_uri_scheme_protocol("aion", |ctx, request, responder| {
            let state = ctx.app_handle().state::<Shared>().inner().clone();
            tauri::async_runtime::spawn_blocking(move || {
                responder.respond(handle_image(&state, &request));
            });
        })
        .setup(|app| {
            let (data_dir, cache_dir) = match test_home() {
                Some(home) => (home.join("data"), home.join("cache")),
                None => (app.path().app_data_dir()?, app.path().app_cache_dir()?),
            };
            let thumbs_dir = cache_dir.join("thumbs");
            // Archives inside dropped archives are looked into here.
            let _ = intake::SCRATCH.set(cache_dir.join("bundles"));
            intake::tidy_scratch();
            std::fs::create_dir_all(&data_dir)?;
            std::fs::create_dir_all(&thumbs_dir)?;
            crash_log(&data_dir);
            // Page previews used to be kept here with no limit; they're in the page cache now.
            let _ = std::fs::remove_dir_all(thumbs_dir.join("pages"));
            let db_path = data_dir.join("library.db");
            // A backup you chose to restore goes in before anything opens the database.
            match backup::apply_pending(&data_dir, &db_path) {
                Ok(Some(name)) => eprintln!("restored backup {name}"),
                Ok(None) => {}
                Err(e) => eprintln!("couldn't restore a backup: {e}"),
            }
            let conn = db::open(&db_path)?;
            let cv_key = db::get_setting(&conn, "cv_api_key")?;
            let state: Shared = Arc::new(AppState {
                data_dir: data_dir.clone(),
                db_path,
                conn: Mutex::new(conn),
                thumbs_dir,
                archives: archive::Archives::new(&cache_dir),
                scanning: AtomicBool::new(false),
                external: Mutex::new(Vec::new()),
                comicvine: cv::Client::new(&cache_dir, cv_key),
                changes: intake::Changes::new(),
                watcher: Mutex::new(None),
                reading_info: AtomicBool::new(false),
                last_page: std::sync::atomic::AtomicI64::new(0),
                open_request: Mutex::new(comic_arg(std::env::args())),
                warming: Mutex::new(None),
                reading: Mutex::new(None),
                health: Default::default(),
                outside_panels: Mutex::new(std::collections::HashMap::new()),
                jobs: Default::default(),
            });
            app.manage(state.clone());
            if let Err(e) = db::drop_unused_panels(&state.conn.lock().unwrap()) {
                eprintln!("couldn't drop unused panels: {e}");
            }
            warm::panels_when_idle(&state);
            // File jobs: what the window closed in the middle of waits for you, then the worker starts.
            {
                // Asked first: it takes the database lock itself.
                let root = state.root();
                let conn = state.conn.lock().unwrap();
                // Only when no other AionComics window is working on files: its job isn't unfinished.
                let lock = std::fs::File::options().create(true).truncate(false).write(true).open(state.data_dir.join("files.lock"));
                if lock.as_ref().is_ok_and(|l| l.try_lock().is_ok())
                    && let Err(e) = jobs::recover(&conn, root.as_deref()) {
                    eprintln!("couldn't look over unfinished file jobs: {e}");
                }
                drop(lock);
            }
            jobs::start(app.handle().clone(), state.clone());
            if let Some(w) = app.get_webview_window("main") {
                window::restore(&w, &data_dir);
            }
            // Rescan a few seconds after the comics folder stops changing (a copy in progress keeps
            // changing it). Changes during a scan wait for the next one.
            watch_library(&state);
            {
                let (state, app) = (state.clone(), app.handle().clone());
                std::thread::spawn(move || loop {
                    std::thread::sleep(std::time::Duration::from_secs(1));
                    if state.changes.settled(4000) {
                        // Not in the middle of a scan or a file job: once it's done.
                        if state.scanning.load(Ordering::SeqCst) || state.jobs.busy.load(Ordering::SeqCst) {
                            state.changes.touch();
                        } else {
                            start_scan(&app, &state);
                        }
                    }
                });
            }
            // Comic Vine details (credits, characters, story arcs) trickle in on their own thread.
            {
                let (state, app) = (state.clone(), app.handle().clone());
                std::thread::spawn(move || {
                    cv::run_queue(&state.comicvine, &state.db_path, |comic_id, left| {
                        let _ = app.emit("metadata-changed", serde_json::json!({ "comicId": comic_id, "left": left }));
                    });
                });
            }
            // A copy of the database a day, on a connection of its own.
            {
                let state = state.clone();
                std::thread::spawn(move || loop {
                    std::thread::sleep(STARTUP_QUIET);
                    let dir = backup::dir(&state.data_dir);
                    if backup::due(&dir, scan::now()) {
                        match db::open(&state.db_path).and_then(|c| backup::make(&c, &dir, scan::now())) {
                            Ok(b) => eprintln!("backed up to {}", b.name),
                            Err(e) => eprintln!("backup failed: {e}"),
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_secs(3600) - STARTUP_QUIET);
                });
            }
            // Your reading, sent to YACReader while it's closed, when that's on in Settings.
            {
                let state = state.clone();
                std::thread::spawn(move || loop {
                    std::thread::sleep(std::time::Duration::from_secs(20));
                    send_to_yacreader(&state);
                });
            }
            // Reading from another device, if it was left on.
            {
                let conn = state.conn.lock().unwrap();
                if remote::enabled(&conn)
                    && let Err(e) = remote::start(app.handle(), &conn) {
                    eprintln!("couldn't start remote reading: {e}");
                }
            }
            // Pick up anything added or moved since last launch, and tidy the cache, once the first
            // screen is up: both work the database and the drive, and would hold it up.
            {
                let (app, state) = (app.handle().clone(), state.clone());
                std::thread::spawn(move || {
                    std::thread::sleep(STARTUP_QUIET);
                    // Before the scan, which sets aside what it can't find (see missing.rs).
                    if let Err(e) = missing::expire(&state.conn.lock().unwrap(), scan::now()) {
                        eprintln!("couldn't let go of long-missing books: {e}");
                    }
                    start_scan(&app, &state);
                    tidy_cache(&state, None);
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            set_library_root,
            rescan,
            backups,
            backup_now,
            restore_backup,
            home,
            nav,
            search,
            mark_read_before,
            dismiss_backfill,
            set_series_read,
            reveal,
            collection,
            series,
            people,
            duplicates,
            health_start,
            health_stop,
            health_status,
            health_recheck,
            ignore_duplicate,
            book_stats,
            reading_stats,
            open_comic,
            book_trouble,
            page_panels,
            panels_ahead,
            save_progress,
            save_guided_spot,
            set_read,
            hide_from_reading,
            want_list,
            set_wanted,
            unhide_from_reading,
            taken_off_reading,
            restore_reading,
            open_path,
            save_page,
            extract_pages,
            toggle_bookmark,
            set_user_panels,
            comic_meta,
            casts,
            set_options,
            storage,
            clear_pages,
            open_data_folder,
            edit_comic_meta,
            cv_status,
            cv_open_site,
            set_edition,
            set_editions,
            restore_editions,
            cv_set_key,
            install_kind,
            open_release,
            rate_book,
            rate_series,
            suggestions,
            skip_suggestion,
            cv_search,
            cv_volume_issues,
            cv_about,
            cv_book_extras,
            cv_plan,
            cv_apply,
            cv_apply_book,
            cv_apply_books,
            cv_book_query,
            cv_other_count,
            cv_find_others,
            cv_arc,
            series_arcs,
            rename_tab,
            name_arc,
            cv_missing,
            cv_apply_others,
            plan_add,
            queue_add,
            delete_check,
            queue_delete,
            queue_move,
            jobs_list,
            job_action,
            job_retry,
            reveal_path,
            series_at,
            cv_after_adding,
            queue_undo,
            file_log,
            missing_list,
            missing_forget,
            missing_restore,
            drive_status,
            recycle_bin,
            start_fresh,
            set_series_reading,
            set_format_order,
            set_library_reading,
            remove_books,
            hidden_list,
            put_back,
            set_layout,
            new_library,
            take_open_request,
            remote_status,
            set_remote,
            new_remote_code
        ])
        .build(tauri::generate_context!())
        .expect("error while running AionComics")
        .run(|app, event| {
            // The last of your reading goes to YACReader on the way out.
            if let tauri::RunEvent::Exit = event {
                send_to_yacreader(app.state::<Shared>().inner());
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
mod real_queries {
    //! `AION_TEST_DB=<copy of library.db> AION_TEST_ROOT=H:\Comics cargo test --lib real_queries -- --ignored --nocapture`
    use super::*;

    #[test]
    #[ignore]
    fn home_rows() {
        let conn = db::open(Path::new(&std::env::var("AION_TEST_DB").unwrap())).unwrap();
        let now = scan::now();
        let show = |name: &str, v: &[db::ComicCard]| {
            println!("{name} ({}): {}", v.len(), v.iter().take(6).map(|c| format!("{} {}", c.series_name, c.label)).collect::<Vec<_>>().join(" | "));
        };
        show("continue", &db::continue_reading(&conn, now, 50).unwrap());
        show("up next", &db::up_next(&conn, 50).unwrap());
        show("pick up", &db::pick_up_again(&conn, now, 50).unwrap());
        let vin: i64 = conn.query_row("SELECT id FROM series WHERE name='Vinland Saga'", [], |r| r.get(0)).unwrap();
        let v = db::series_view(&conn, vin).unwrap();
        println!("vinland backfill: {:?}", v.backfill.map(|b| (b.before_label, b.count)));
        println!("search yukimura: {:?}", db::search_all(&conn, "yukimura").unwrap().creators.iter().map(|s| s.name.clone()).collect::<Vec<_>>());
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
