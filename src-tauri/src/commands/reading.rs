//! The reader: opening books, panels for Guided View, your place and bookmarks, and saving pages.

use crate::*;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReaderInfo {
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
    /// Original pixel dimensions of `start_page` (and `start_page + 1`) when cheaply available,
    /// so the reader lays out frame 0 without waiting for image decode.
    start_dims: Option<[u32; 2]>,
    next_dims: Option<[u32; 2]>,
}

/// Open a file or folder picked from disk. Books inside the library open as themselves.
#[tauri::command(async)]
pub(crate) fn open_path(state: State<Shared>, path: String) -> CmdResult<i64> {
    let path = PathBuf::from(path);
    if let Some(rel) = state.library_rel(&path)
        && let Some(id) = db::comic_id_by_path(&state.read(), &rel).map_err(err)? {
        return Ok(id);
    }
    let listing = archive::list(&path).map_err(err)?;
    let mut ext = state.external.lock().unwrap();
    ext.push(path);
    let id = -(ext.len() as i64);
    state.archives.cache_listing(id, listing);
    Ok(id)
}

pub(crate) fn page_ext(mime: &str) -> &'static str {
    match mime {
        "image/png" => "png",
        "image/webp" => "webp",
        "image/gif" => "gif",
        _ => "jpg",
    }
}

/// Save one page to a file the user picked.
#[tauri::command]
pub(crate) async fn save_page(state: State<'_, Shared>, id: i64, page: usize, dest: String) -> CmdResult<()> {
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
pub(crate) async fn extract_pages(state: State<'_, Shared>, id: i64, from: usize, to: usize, dir: String) -> CmdResult<usize> {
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

#[tauri::command(async)]
pub(crate) fn toggle_bookmark(state: State<Shared>, id: i64, page: i64) -> CmdResult<bool> {
    if id < 0 {
        return Err("Bookmarks are kept for books in your library.".into());
    }
    db::toggle_bookmark(&state.conn.lock().unwrap(), id, page, scan::now()).map_err(err)
}

/// Replace a page's panels with hand-edited ones; `None` goes back to automatic detection.
#[tauri::command(async)]
pub(crate) fn set_user_panels(state: State<Shared>, id: i64, page: i64, panels: Option<Vec<panels::Panel>>) -> CmdResult<()> {
    if id < 0 {
        return Err("Panel edits are kept for books in your library.".into());
    }
    let json = panels.map(|p| serde_json::to_string(&p)).transpose().map_err(err)?;
    db::set_user_panels(&state.conn.lock().unwrap(), id, page, json.as_deref()).map_err(err)
}

/// A book opened from disk: named after its file, no series, no progress.
pub(crate) fn external_card(path: &Path, id: i64, pages: usize) -> db::ComicCard {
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
pub(crate) async fn open_comic(state: State<'_, Shared>, id: i64, screen: Option<u32>) -> CmdResult<ReaderInfo> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<ReaderInfo> {
        // Its page list may still be in memory, but there'd be no pages to show.
        anyhow::ensure!(id < 0 || !state.away.is_away(), "The drive isn't connected");
        let (path, _) = state.comic_path(id)?;
        let listing = state.archives.listing(id, &path)?;
        let n = listing.pages.len();
        anyhow::ensure!(n > 0, "No pages found in this book");
        state.archives.open_session(id);
        let chapters = chapters::find(&listing.pages);
        if id < 0 {
            let comic = external_card(&path, id, n);
            let start_dims = state.archives.peek_dims(id, &path, 0).map(|(w, h)| [w, h]);
            let next_dims = (n > 1).then(|| state.archives.peek_dims(id, &path, 1).map(|(w, h)| [w, h])).flatten();
            kick_open_prefetch(&state, id, path.clone(), n, 0, screen);
            warm::start_ram_thumbs(&state, id, n, 0);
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
                start_dims,
                next_dims,
            });
        }
        let conn = state.read();
        let comic = db::card_by_id(&conn, id)?;
        let (prev_id, next_id) = db::neighbors(&conn, id)?;
        let next = next_id.map(|n| db::card_by_id(&conn, n)).transpose()?;
        let start = opens_on(&comic, n);
        let bookmarks = db::bookmarks(&conn, id)?;
        let guided_spot = db::guided_spot(&conn, id)?;
        let facts = db::reading_facts(&conn, id)?;
        drop(conn);
        // Kick off RAM pre-read of `start` (and immediate neighbors) right now so the first page
        // is already loading while tall-page check / IPC return finish.
        state.last_page.store(now_ms(), Ordering::SeqCst);
        kick_open_prefetch(&state, id, path.clone(), n, start, screen);
        let (rtl, webtoon) = reads(&state, id, &path, &facts, comic.is_manga)?;
        let start_dims = state.archives.peek_dims(id, &path, start).map(|(w, h)| [w, h]);
        let next_dims = (start + 1 < n)
            .then(|| state.archives.peek_dims(id, &path, start + 1).map(|(w, h)| [w, h]))
            .flatten();
        warm::start_ram_thumbs(&state, id, n, start);
        Ok(ReaderInfo {
            comic,
            page_count: n,
            start_page: start,
            prev_id,
            next,
            bookmarks,
            external: false,
            rtl,
            webtoon,
            guided_spot,
            chapters,
            start_dims,
            next_dims,
        })
    })
    .await
    .map_err(err)?
    .map_err(err)
}

/// The page a book opens on.
fn opens_on(comic: &db::ComicCard, count: usize) -> usize {
    if comic.read { 0 } else { (comic.current_page.max(0) as usize).min(count - 1) }
}

/// How a book reads: (right to left, a webtoon). Long pages only matter, and are only looked at once,
/// when nothing else has said how it reads.
fn reads(state: &Shared, id: i64, path: &Path, facts: &db::ReadingFacts, is_manga: bool) -> anyhow::Result<(bool, bool)> {
    let tall = match facts.tall {
        Some(tall) => tall,
        None if facts.said.is_none() => {
            let tall = facts.cover_ratio.is_some_and(|r| r >= 2.0) || state.archives.pages_look_tall(id, path);
            db::set_tall(&state.conn.lock().unwrap(), id, tall)?;
            tall
        }
        None => false,
    };
    Ok(db::reads_as(facts.said.as_deref(), tall, is_manga))
}

/// A book made ready to open: what the window needs to have its first page drawn beforehand.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Ready {
    /// The file's size and date: another means the file is.
    file: String,
    start_page: usize,
    page_count: usize,
    rtl: bool,
    webtoon: bool,
    /// It was left on a panel, so it opens in Guided View.
    guided: bool,
}

/// Get a book that may be opened next ready: its page list, and the page it opens on with the ones
/// beside it, in memory. Only the book asked for last is worked on. None when that's another one by
/// now, or this one can't be read ahead.
#[tauri::command]
pub(crate) async fn ready_comic(state: State<'_, Shared>, id: i64, screen: Option<u32>) -> CmdResult<Option<Ready>> {
    let state = state.inner().clone();
    let turn = state.readying.fetch_add(1, Ordering::SeqCst) + 1;
    tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<Option<Ready>> {
        let passed = || state.readying.load(Ordering::SeqCst) != turn;
        if id < 0 || state.away.is_away() || passed() {
            return Ok(None);
        }
        // The drive is wanted for this now: background work gives way, as it does to reading.
        state.last_page.store(now_ms(), Ordering::SeqCst);
        let (path, _) = state.comic_path(id)?;
        let listing = state.archives.listing(id, &path)?;
        let n = listing.pages.len();
        // One that has to be unpacked from its start isn't, until it's opened.
        if n == 0 || listing.solid || passed() {
            return Ok(None);
        }
        let (comic, facts, spot) = {
            let conn = state.read();
            (db::card_by_id(&conn, id)?, db::reading_facts(&conn, id)?, db::guided_spot(&conn, id)?)
        };
        let start = opens_on(&comic, n);
        state.archives.keep_ready(id);
        match screen.filter(|&h| h > 0) {
            Some(h) => state.archives.screen_page(id, &path, start, h, pagecache::Priority::Foreground).map(|_| ()),
            None => state.archives.raw_page(id, &path, start, pagecache::Priority::Foreground).map(|_| ()),
        }?;
        let (rtl, webtoon) = reads(&state, id, &path, &facts, comic.is_manga)?;
        let (size, date) = archive::file_stamp(&path).unwrap_or((0, 0));
        // The pages beside it follow, without the window waiting on them.
        let s = state.clone();
        std::thread::spawn(move || {
            for page in [Some(start + 1), start.checked_sub(1)].into_iter().flatten().filter(|&p| p < n) {
                if s.readying.load(Ordering::SeqCst) != turn || !s.archives.cache.only_ready(id) {
                    break;
                }
                let _ = match screen.filter(|&h| h > 0) {
                    Some(h) => s.archives.screen_page(id, &path, page, h, pagecache::Priority::Prefetch).map(|_| ()),
                    None => s.archives.raw_page(id, &path, page, pagecache::Priority::Prefetch).map(|_| ()),
                };
            }
            s.archives.close_file(id);
        });
        Ok(Some(Ready { file: format!("{size}-{date}"), start_page: start, page_count: n, rtl, webtoon, guided: spot.is_some() }))
    })
    .await
    .map_err(err)?
    .map_err(err)
}

/// Immediately warm `start` (foreground priority) and its immediate neighbors (prefetch priority)
/// into the unified RAM cache so the first page paints with minimal waterfall delay.
fn kick_open_prefetch(state: &Shared, id: i64, path: PathBuf, count: usize, start: usize, screen: Option<u32>) {
    let s = state.clone();
    std::thread::spawn(move || {
        let warm_one = |page: usize, pri: pagecache::Priority| {
            if let Some(h) = screen.filter(|&h| h > 0) {
                let _ = s.archives.screen_page(id, &path, page, h, pri);
            } else {
                let _ = s.archives.raw_page(id, &path, page, pri);
            }
        };
        warm_one(start, pagecache::Priority::Foreground);
        for d in [1isize, 2, -1] {
            let p = start as isize + d;
            if p >= 0 && (p as usize) < count {
                warm_one(p as usize, pagecache::Priority::Prefetch);
            }
        }
    });
}

/// Notify the backend when a reader closes or switches away from a book so session-only temp
/// unpacks and idle handles can be released (ref-counted across desktop + remote clients).
#[tauri::command]
pub(crate) fn close_comic(state: State<'_, Shared>, id: i64) {
    held::keep(state.inner(), id);
    warm::stop_for(state.inner(), id);
    state.archives.close_session(id);
}

/// A book that wouldn't open: what's known about it without opening it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BookTrouble {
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
pub(crate) fn book_trouble(state: State<Shared>, id: i64) -> CmdResult<BookTrouble> {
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
    let conn = state.read();
    let c = db::card_by_id(&conn, id).map_err(err)?;
    let (_, next) = db::neighbors(&conn, id).map_err(err)?;
    let next = next.map(|n| db::card_by_id(&conn, n)).transpose().map_err(err)?;
    let title = [c.series_name.trim(), c.label.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" ");
    Ok(BookTrouble { title, file_name, kind, can_show: there, next })
}

/// In Guided View: work out the book's panels in the background, from page `from` on.
#[tauri::command]
pub(crate) fn panels_ahead(state: State<'_, Shared>, id: i64, from: usize, rtl: bool) {
    warm::panels_ahead(state.inner(), id, rtl, from);
}

#[tauri::command]
pub(crate) async fn page_panels(state: State<'_, Shared>, id: i64, page: i64, rtl: bool) -> CmdResult<Vec<panels::Panel>> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<Vec<panels::Panel>> {
        // Covers are splash pages; guided view just shows them whole.
        if id > 0
            && let Some(json) = db::user_panels(&state.read(), id, page)? {
            return Ok(serde_json::from_str(&json)?);
        }
        if page == 0 {
            return Ok(vec![]);
        }
        // The panels of a page are the same whichever way it is read; only their order differs.
        // So they are found and kept once, as read left to right, and put in order for the other.
        let turned = |found: Vec<panels::Panel>| if rtl { panels::reorder(found, true) } else { found };
        let model = &state.panel_model;
        let use_model = model.active();
        let raw = || -> anyhow::Result<_> {
            let (path, _) = state.comic_path(id)?;
            state.archives.raw_page(id, &path, page as usize, pagecache::Priority::Background)
        };
        if id < 0 {
            let kept = state.outside_panels.lock().unwrap().get(&(id, page)).cloned();
            if let Some((by_model, found)) = &kept
                && (*by_model || !use_model)
            {
                return Ok(turned(found.clone()));
            }
            let raw = raw()?;
            let (by_model, found) = match (use_model.then(|| model.detect(&raw.bytes, panelmodel::For::Reader)).flatten(), kept) {
                (Some(found), _) => (true, found.panels),
                (None, Some((_, found))) => return Ok(turned(found)),
                (None, None) => (false, panels::detect(&raw.bytes, false)?),
            };
            let mut kept = state.outside_panels.lock().unwrap();
            if kept.len() >= 4000 {
                kept.clear();
            }
            kept.insert((id, page), (by_model, found.clone()));
            return Ok(turned(found));
        }
        // Not kept (the database busy with a long scan, say) only means they are found again next
        // time: no reason to show the page without its panels now.
        let not_kept = |e: anyhow::Error| eprintln!("panels of book {id} page {page} not kept: {e}");
        if use_model {
            if let Some(json) = db::model_panels(&state.read(), id, page, panelmodel::ML_PANELS_VERSION)? {
                return Ok(turned(serde_json::from_str(&json)?));
            }
            if let Some(found) = model.detect(&raw()?.bytes, panelmodel::For::Reader) {
                if found.finished {
                    let json = serde_json::to_string(&found.panels)?;
                    let stored = db::store_model_panels(&state.conn.lock().unwrap(), id, page, panelmodel::ML_PANELS_VERSION, &json);
                    stored.unwrap_or_else(not_kept);
                } else {
                    model.stood_in(id, page);
                }
                return Ok(turned(found.panels));
            }
            // Not soon enough: the built-in detection stands in until the background pass gets here.
            model.stood_in(id, page);
        }
        if let Some(json) = db::cached_panels(&state.read(), id, page, false, PANELS_VERSION)? {
            return Ok(turned(serde_json::from_str(&json)?));
        }
        let found = panels::detect(&raw()?.bytes, false)?;
        let json = serde_json::to_string(&found)?;
        db::store_panels(&state.conn.lock().unwrap(), id, page, false, PANELS_VERSION, &json).unwrap_or_else(not_kept);
        Ok(turned(found))
    })
    .await
    .map_err(err)?
    .map_err(err)
}

#[tauri::command(async)]
pub(crate) fn save_progress(state: State<Shared>, id: i64, page: i64, page_count: i64) -> CmdResult<()> {
    if id < 0 {
        return Ok(());
    }
    let conn = state.conn.lock().unwrap();
    let tx = conn.unchecked_transaction().map_err(err)?;
    let now = scan::now();
    db::set_progress(&tx, id, page, page_count, now).map_err(err)?;
    stats::record(&tx, id, page, page_count, now).map_err(err)?;
    tx.commit().map_err(err)?;
    drop(conn);
    // Keep only the current page's Home resume thumbnail (if any), pruning older ones for this book.
    clear_resume_thumbs(&state.thumbs_dir, id, Some(page.max(0) as usize));
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn save_guided_spot(state: State<Shared>, id: i64, spot: Option<db::GuidedSpot>) -> CmdResult<()> {
    if id < 0 {
        return Ok(());
    }
    db::set_guided_spot(&state.conn.lock().unwrap(), id, spot.as_ref()).map_err(err)
}
