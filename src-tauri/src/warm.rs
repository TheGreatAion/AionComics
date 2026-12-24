//! Background work for the book being read, nearest pages to where you are first, pausing whenever
//! a page is being turned to:
//! - small 320x480 thumbnails in RAM only (zero disk cache) so the page ticks and page strip stay
//!   instant;
//! - in Guided View, every page's panels (stored in SQLite), so stepping on never waits for them.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

use crate::panelmodel::{For, ML_PANELS_VERSION};
use crate::{archive, db, now_ms, panels, Shared, PANELS_VERSION};

/// The pass waits this long after the reader last asked for a page.
const YIELD_MS: i64 = 250;
/// Maximum thumbnails warmed into RAM per book to keep memory bounded.
const MAX_RAM_THUMBS: usize = 240;
/// Made as a book opens, nearest pages first: enough for the page strip to open on. The rest wait
/// until something shows a thumbnail, since each one means reading and shrinking a whole page.
const FIRST_RAM_THUMBS: usize = 40;

/// With nothing asked of it, the panels pass looks this often for books to prepare by itself...
const IDLE_CHECK: Duration = Duration::from_secs(20);
/// ...works only when no page has been shown for this long...
const IDLE_MS: i64 = 8000;
/// ...and prepares this many books: the ones you are in the middle of in Guided View.
const IDLE_BOOKS: i64 = 3;
/// ...this many pages on from where each was left (the rest follows once the book is open).
const IDLE_PAGES: usize = 80;

/// The book whose page thumbnails are being warmed.
pub struct Warming {
    id: i64,
    count: usize,
    from: usize,
    /// Every page (up to the maximum), not only the first few.
    all: bool,
    stop: Arc<AtomicBool>,
}

/// Start warming small page thumbnails into RAM for book `id` around page `from`, stopping any prior
/// book's pass. Zero files are written to disk.
pub fn start_ram_thumbs(state: &Shared, id: i64, count: usize, from: usize) {
    let new = Warming { id, count, from, all: false, stop: Arc::default() };
    let mut now = state.warming.lock().unwrap();
    if let Some(old) = now.replace(new) {
        old.stop.store(true, Ordering::Relaxed);
    }
    spawn_ram_thumbs(state, now.as_ref().unwrap());
}

/// A thumbnail of book `id` was asked for, so the page strip, the ticks or the bookmarks are in use:
/// warm the rest of its pages, once.
pub fn all_ram_thumbs(state: &Shared, id: i64) {
    let mut now = state.warming.lock().unwrap();
    let Some(w) = now.as_mut().filter(|w| w.id == id && !w.all) else { return };
    w.stop.store(true, Ordering::Relaxed);
    (w.all, w.stop) = (true, Arc::default());
    spawn_ram_thumbs(state, w);
}

fn spawn_ram_thumbs(state: &Shared, w: &Warming) {
    let max = if w.all { MAX_RAM_THUMBS } else { FIRST_RAM_THUMBS };
    let (s, id, count, from, halt) = (state.clone(), w.id, w.count, w.from, w.stop.clone());
    std::thread::spawn(move || {
        if let Err(e) = run_ram_thumbs(&s, id, count, from, max, &halt) {
            eprintln!("ram thumb warming for {id}: {e}");
        }
    });
}

/// Stop the RAM thumbnail warmer if it is currently running for book `id`.
pub fn stop_for(state: &Shared, id: i64) {
    let mut guard = state.warming.lock().unwrap();
    if let Some(w) = guard.as_ref()
        && w.id == id
    {
        w.stop.store(true, Ordering::Relaxed);
        *guard = None;
    }
}

/// Pages in order of distance from `from`, ahead before behind.
fn order(count: usize, from: usize) -> impl Iterator<Item = usize> {
    (0..count).flat_map(move |d| [from.checked_add(d), from.checked_sub(d + 1)]).flatten().filter(move |&n| n < count)
}

fn run_ram_thumbs(state: &Shared, id: i64, count: usize, from: usize, max: usize, stop: &AtomicBool) -> anyhow::Result<()> {
    let (path, _) = state.comic_path(id)?;
    let stamp = archive::file_stamp(&path).unwrap_or((0, 0));
    let mut done = vec![false; count];
    // Warmed for this book, by this pass or already there.
    let mut ready = 0usize;
    for _ in 0..30 {
        let mut later = vec![false; count];
        loop {
            if stop.load(Ordering::Relaxed) || ready >= max {
                return Ok(());
            }
            let at = match *state.reading.lock().unwrap() {
                Some((book, page)) if book == id => page.min(count.saturating_sub(1)),
                _ => from,
            };
            let Some(n) = order(count, at).find(|&n| !done[n] && !later[n]) else { break };
            if state.archives.cache.get_thumb(id, stamp, n).is_some() {
                done[n] = true;
                ready += 1;
                continue;
            }
            while now_ms() - state.last_page.load(Ordering::SeqCst) < YIELD_MS || state.archives.sched.fg_busy() {
                std::thread::sleep(Duration::from_millis(50));
                if stop.load(Ordering::Relaxed) {
                    return Ok(());
                }
            }
            // Don't force a solid archive unpack just for background thumbs; retry once ready.
            if state.archives.is_solid_book(id, &path) && state.archives.cache.get_raw(id, stamp, n).is_none() {
                later[n] = true;
                continue;
            }
            match state.archives.thumb_page(id, &path, n) {
                Ok(_) => {
                    done[n] = true;
                    ready += 1;
                }
                Err(_) => later[n] = true,
            }
        }
        if !later.contains(&true) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    Ok(())
}

/// What the panels pass should work on: book, reading direction, and the page to start from.
static AHEAD: OnceLock<(Mutex<Option<(i64, bool, usize)>>, Condvar)> = OnceLock::new();

/// Work out the panels of book `id` (as read in direction `rtl`) from page `from` on, in place of
/// whatever the pass was doing. One pass for the whole app, started the first time.
pub fn panels_ahead(state: &Shared, id: i64, rtl: bool, from: usize) {
    let (want, cv) = panels_thread(state);
    *want.lock().unwrap() = Some((id, rtl, from));
    cv.notify_all();
}

/// Called when the app starts: with nothing asked of it, the pass prepares the books you are in
/// the middle of in Guided View while the app sits idle, so opening one never waits for panels.
pub fn panels_when_idle(state: &Shared) {
    panels_thread(state);
}

/// What the pass is asked to work on; the pass is started the first time.
fn panels_thread(state: &Shared) -> &'static (Mutex<Option<(i64, bool, usize)>>, Condvar) {
    let mut first = false;
    let ahead = AHEAD.get_or_init(|| {
        first = true;
        (Mutex::new(None), Condvar::new())
    });
    if first {
        let state = state.clone();
        std::thread::spawn(move || panels_pass(&state));
    }
    ahead
}

fn panels_pass(state: &Shared) {
    let (want, cv) = AHEAD.get().unwrap();
    // Books gone through to the end while idle: not looked at again this session.
    let mut prepared = std::collections::HashSet::new();
    loop {
        let job = {
            let mut w = want.lock().unwrap();
            loop {
                if let Some(job) = *w {
                    break Some(job);
                }
                let (back, wait) = cv.wait_timeout(w, IDLE_CHECK).unwrap();
                w = back;
                if wait.timed_out() && w.is_none() {
                    break None;
                }
            }
        };
        let Some(job) = job else {
            if let Err(e) = panels_idle(state, &mut prepared, &|| want.lock().unwrap().is_some()) {
                eprintln!("panels while idle: {e}");
            }
            continue;
        };
        let changed = || *want.lock().unwrap() != Some(job);
        if let Err(e) = panels_book(state, job, &changed, false) {
            eprintln!("panels for {}: {e}", job.0);
        }
        // Done with this book (or it was replaced): wait for the next request.
        let mut w = want.lock().unwrap();
        if *w == Some(job) {
            *w = None;
        }
    }
}

/// The books you are in the middle of in Guided View, from the page each was left on to its end.
/// Only while the app sits idle: it stops the moment a page is shown or a book asks for its own.
fn panels_idle(state: &Shared, prepared: &mut std::collections::HashSet<i64>, asked: &dyn Fn() -> bool) -> anyhow::Result<()> {
    let resting = || now_ms() - state.last_page.load(Ordering::SeqCst) >= IDLE_MS && !state.scanning.load(Ordering::SeqCst);
    if !resting() {
        return Ok(());
    }
    let books = db::guided_unfinished(&state.read(), IDLE_BOOKS)?;
    for (id, page) in books {
        if prepared.contains(&id) {
            continue;
        }
        if asked() || !resting() {
            return Ok(());
        }
        match panels_book(state, (id, false, page.max(0) as usize), asked, true) {
            Ok(false) => return Ok(()),
            Ok(true) => {}
            // A book that can't be read (its file moved, say) isn't tried again and again.
            Err(e) => eprintln!("panels for {id} while idle: {e}"),
        }
        prepared.insert(id);
    }
    Ok(())
}

/// Find and keep the panels of the book's pages, nearest to `from` first. `idle` is the pass
/// working unasked: only from `from` on, only while no page has been shown for a good while, and
/// skipping solid archives so sitting idle on Home never unpacks a huge solid CBR/CB7.
fn panels_book(state: &Shared, (id, _, from): (i64, bool, usize), changed: &dyn Fn() -> bool, idle: bool) -> anyhow::Result<bool> {
    if id < 0 {
        return Ok(true);
    }
    let (path, _) = state.comic_path(id)?;
    let listing = state.archives.listing(id, &path)?;
    if idle && listing.solid {
        return Ok(true);
    }
    let count = listing.pages.len();
    let quiet = if idle { IDLE_MS } else { YIELD_MS };
    // Covers are shown whole: no panels to find.
    for n in order(count, from).filter(|&n| n > 0 && (!idle || (n >= from && n < from + IDLE_PAGES))) {
        if changed() {
            return Ok(false);
        }
        let page = n as i64;
        let model = &state.panel_model;
        let use_model = if idle { model.active_when_idle() } else { model.active() };
        let (by_hand, by_model, built_in) = {
            let conn = state.read();
            (
                db::user_panels(&conn, id, page)?.is_some(),
                db::model_panels(&conn, id, page, ML_PANELS_VERSION)?.is_some(),
                db::cached_panels(&conn, id, page, false, PANELS_VERSION)?.is_some(),
            )
        };
        if by_hand || (if use_model { by_model } else { built_in || (idle && by_model) }) {
            continue;
        }
        while now_ms() - state.last_page.load(Ordering::SeqCst) < quiet || state.archives.sched.fg_busy() {
            std::thread::sleep(Duration::from_millis(50));
            if changed() {
                return Ok(false);
            }
        }
        let Some(bytes) = state.archives.page_if_ready(id, &path, n)? else { continue };
        if use_model && let Some(found) = model.detect(&bytes, if idle { For::Idle } else { For::Ahead }) {
            db::store_model_panels(&state.conn.lock().unwrap(), id, page, ML_PANELS_VERSION, &serde_json::to_string(&found.panels)?)?;
            model.page_done(id, page);
        } else if !built_in {
            let found = panels::detect(&bytes, false)?;
            db::store_panels(&state.conn.lock().unwrap(), id, page, false, PANELS_VERSION, &serde_json::to_string(&found)?)?;
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    #[test]
    fn nearest_first() {
        assert_eq!(super::order(6, 2).collect::<Vec<_>>(), [2, 1, 3, 0, 4, 5]);
        assert_eq!(super::order(3, 0).collect::<Vec<_>>(), [0, 1, 2]);
    }
}
