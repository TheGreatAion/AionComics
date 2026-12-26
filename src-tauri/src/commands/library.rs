//! Browsing and keeping track: home, libraries, series, search, Want to read, ratings, formats and reading state.

use crate::*;

/// A new, empty library. Returns its id.
#[tauri::command(async)]
pub(crate) fn new_library(state: State<Shared>, name: String) -> CmdResult<i64> {
    let root = state.root().ok_or("No comics folder set")?;
    intake::new_library(&state.conn.lock().unwrap(), &root, &name).map_err(err)
}

/// Book labels ("Vol. 2", "#2") follow how a series reads. A scan already running may be past it, so
/// another follows that one.
fn relabel(app: &AppHandle, state: &Shared) {
    if state.scanning.load(Ordering::SeqCst) {
        state.changes.touch();
    } else {
        start_scan(app, state);
    }
}

/// Say how a series reads ("comic", "manga", "webtoon"), or None to have it worked out.
#[tauri::command(async)]
pub(crate) fn set_series_reading(app: AppHandle, state: State<Shared>, id: i64, reading: Option<String>) -> CmdResult<()> {
    db::set_series_reading(&state.conn.lock().unwrap(), id, reading.as_deref()).map_err(err)?;
    relabel(&app, &state);
    Ok(())
}

/// Give a series' tab a name of its own (`None`: its folder's name again). The folder isn't renamed.
#[tauri::command(async)]
pub(crate) fn rename_tab(state: State<Shared>, series_id: i64, tab: String, name: Option<String>) -> CmdResult<()> {
    db::rename_tab(&state.conn.lock().unwrap(), series_id, &tab, name.as_deref()).map_err(err)
}

/// Put a series' formats in this order, the first being what it opens on. Returns how they were, for Undo.
#[tauri::command(async)]
pub(crate) fn set_format_order(state: State<Shared>, id: i64, order: Option<Vec<String>>) -> CmdResult<Option<Vec<String>>> {
    db::set_format_order(&state.conn.lock().unwrap(), id, order.as_deref()).map_err(err)
}

/// Say how a library's series read, those it has and those added later.
#[tauri::command(async)]
pub(crate) fn set_library_reading(app: AppHandle, state: State<Shared>, id: i64, reading: Option<String>) -> CmdResult<()> {
    db::set_library_reading(&state.conn.lock().unwrap(), id, reading.as_deref()).map_err(err)?;
    relabel(&app, &state);
    Ok(())
}

/// Name the story arc picked books are in, by hand: part 1 to n in the order given. `None` takes the
/// hand-named arc back off them, so what Comic Vine or the file says shows again.
#[tauri::command(async)]
pub(crate) fn name_arc(state: State<Shared>, ids: Vec<i64>, arc: Option<String>) -> CmdResult<()> {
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
pub(crate) fn series_arcs(state: State<Shared>, series_id: i64) -> CmdResult<Vec<(i64, String)>> {
    let conn = state.read();
    if !cv::arcs_on(&conn) {
        return Ok(Vec::new());
    }
    let mut st = conn
        .prepare("SELECT id, trim(story_arc) FROM comics WHERE series_id=?1 AND story_arc IS NOT NULL AND trim(story_arc)<>''")
        .map_err(err)?;
    let rows = st.query_map([series_id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(err)?;
    rows.collect::<rusqlite::Result<Vec<_>>>().map_err(err)
}

/// Start AionComics again a moment after this copy has gone (with only one copy allowed at a
/// time, a new one started straight away would hand over to this one and quit).
pub(crate) fn relaunch() -> anyhow::Result<()> {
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
pub(crate) struct Home {
    continue_reading: Vec<db::ComicCard>,
    pick_up_again: Vec<db::ComicCard>,
}

#[tauri::command(async)]
pub(crate) fn home(state: State<Shared>) -> CmdResult<Home> {
    let conn = state.read();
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
pub(crate) struct Nav {
    pub(crate) collections: Vec<db::CollectionSummary>,
    /// How many things are on Want to read.
    pub(crate) wanted: i64,
    /// The most recently added series across all libraries, for the side panel.
    pub(crate) recently_added: Vec<db::SeriesSummary>,
}

/// Everything the sidebar needs.
#[tauri::command(async)]
pub(crate) fn nav(state: State<Shared>) -> CmdResult<Nav> {
    let conn = state.read();
    (|| -> anyhow::Result<Nav> {
        Ok(Nav {
            collections: db::collections(&conn)?,
            wanted: db::want_count(&conn)?,
            recently_added: db::recently_added_series(&conn, 8)?,
        })
    })()
    .map_err(err)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Boot {
    pub(crate) home: Home,
    pub(crate) nav: Nav,
    pub(crate) has_root: bool,
    pub(crate) scanning: bool,
    pub(crate) story_arcs: bool,
    pub(crate) test_home: bool,
    pub(crate) open_request: Option<String>,
}

pub(crate) fn compute_boot(conn: &Connection, has_root: bool, scanning: bool, open_request: Option<String>) -> anyhow::Result<Boot> {
    let now = scan::now();
    Ok(Boot {
        home: Home {
            continue_reading: db::continue_reading(conn, now, 24)?,
            pick_up_again: db::pick_up_again(conn, now, 24)?,
        },
        nav: Nav {
            collections: db::collections(conn)?,
            wanted: db::want_count(conn)?,
            recently_added: db::recently_added_series(conn, 8)?,
        },
        has_root,
        scanning,
        story_arcs: cv::arcs_on(conn),
        test_home: test_home().is_some(),
        open_request,
    })
}

/// Combined first-paint payload, served straight from the pre-warmed startup cache when available.
#[tauri::command(async)]
pub(crate) fn boot(state: State<Shared>) -> CmdResult<Boot> {
    let pre = {
        let mut slot = state.boot_cache.0.lock().unwrap();
        while slot.is_none() {
            slot = state.boot_cache.1.wait(slot).unwrap();
        }
        slot.as_mut().and_then(Option::take)
    };
    if let Some(mut pre) = pre {
        pre.scanning = state.scanning.load(Ordering::SeqCst);
        pre.open_request = state.open_request.lock().unwrap().take();
        return Ok(pre);
    }
    let has_root = state.root().is_some();
    let scanning = state.scanning.load(Ordering::SeqCst);
    let open_request = state.open_request.lock().unwrap().take();
    let conn = state.read();
    compute_boot(&conn, has_root, scanning, open_request).map_err(err)
}

#[tauri::command(async)]
pub(crate) fn search(state: State<Shared>, q: String) -> CmdResult<db::SearchHits> {
    let conn = state.read();
    let mut hits = db::search_all(&conn, &q).map_err(err)?;
    if !cv::arcs_on(&conn) {
        hits.arcs.clear();
    }
    Ok(hits)
}

#[tauri::command(async)]
pub(crate) fn mark_read_before(state: State<Shared>, id: i64) -> CmdResult<Vec<db::ReadState>> {
    db::mark_read_before(&state.conn.lock().unwrap(), id, scan::now()).map_err(err)
}

#[tauri::command(async)]
pub(crate) fn dismiss_backfill(state: State<Shared>, series_id: i64) -> CmdResult<()> {
    db::set_setting(&state.conn.lock().unwrap(), &format!("backfill_dismissed:{series_id}"), "1").map_err(err)
}

/// Show a comic's file selected in Explorer.
#[tauri::command]
pub(crate) fn reveal(state: State<Shared>, id: i64) -> CmdResult<()> {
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

#[tauri::command(async)]
pub(crate) fn set_series_read(state: State<Shared>, series_id: i64, read: bool) -> CmdResult<Vec<db::ReadState>> {
    db::set_series_read(&state.conn.lock().unwrap(), series_id, read, scan::now()).map_err(err)
}

#[tauri::command(async)]
pub(crate) fn collection(state: State<Shared>, id: i64) -> CmdResult<db::CollectionView> {
    let mut view = db::collection_view(&state.read(), id).map_err(err)?;
    state.ensure_ready_sets();
    let covers = state.ready_covers.read().unwrap();
    let prints = state.ready_prints.read().unwrap();
    for s in &mut view.series {
        s.printed = s.cover_id.is_some_and(|c| prints.as_ref().is_some_and(|set| set.contains(&c)));
        s.cover_ready = s.cover_id.is_some_and(|c| covers.as_ref().is_some_and(|set| set.contains(&c)));
    }
    Ok(view)
}

#[tauri::command(async)]
pub(crate) fn series(state: State<Shared>, id: i64) -> CmdResult<db::SeriesView> {
    let mut view = db::series_view(&state.read(), id).map_err(err)?;
    state.ensure_ready_sets();
    let prints = state.ready_prints.read().unwrap();
    view.printed = view
        .sections
        .iter()
        .flat_map(|s| &s.comics)
        .map(|c| c.id)
        .filter(|c| prints.as_ref().is_some_and(|set| set.contains(c)))
        .collect();
    Ok(view)
}

/// Up to `most` covers of a series' books, spread evenly from its first to its last. Only ones
/// already made: a look through them never waits for a comic to be opened.
#[tauri::command(async)]
pub(crate) fn series_covers(state: State<Shared>, id: i64, most: usize) -> CmdResult<Vec<db::CoverCard>> {
    let mut all = db::series_covers(&state.read(), id).map_err(err)?;
    state.ensure_ready_sets();
    let covers = state.ready_covers.read().unwrap();
    all.retain(|c| covers.as_ref().is_some_and(|set| set.contains(&c.id)));
    let (n, most) = (all.len(), most.clamp(2, 40));
    if n > most {
        let keep: std::collections::HashSet<usize> = (0..most).map(|i| i * (n - 1) / (most - 1)).collect();
        let mut i = 0;
        all.retain(|_| (keep.contains(&i), i += 1).0);
    }
    Ok(all)
}

/// The series a book just finished belongs to, if that was the end of it (see `db::series_end`).
#[tauri::command(async)]
pub(crate) fn series_end(state: State<Shared>, id: i64) -> CmdResult<Option<db::SeriesEnd>> {
    db::series_end(&state.read(), id, scan::now()).map_err(err)
}

/// Your Want to read list.
#[tauri::command(async)]
pub(crate) fn want_list(state: State<Shared>) -> CmdResult<db::WantList> {
    let mut list = db::want_list(&state.read()).map_err(err)?;
    state.ensure_ready_sets();
    let prints = state.ready_prints.read().unwrap();
    for s in &mut list.series {
        s.printed = s.cover_id.is_some_and(|c| prints.as_ref().is_some_and(|set| set.contains(&c)));
    }
    Ok(list)
}

/// Put a series or one book on Want to read, or take it off.
#[tauri::command(async)]
pub(crate) fn set_wanted(state: State<Shared>, series: Option<i64>, book: Option<i64>, on: bool) -> CmdResult<()> {
    db::set_wanted(&state.conn.lock().unwrap(), series, book, on, scan::now()).map_err(err)
}

/// Rate a book 1 to 5 stars, or with None take its rating away.
#[tauri::command(async)]
pub(crate) fn rate_book(state: State<Shared>, id: i64, stars: Option<i64>) -> CmdResult<()> {
    ratings::set_book(&state.conn.lock().unwrap(), id, stars, scan::now()).map_err(err)
}

/// Rate a series as a whole, or with None go back to the average of its books.
#[tauri::command(async)]
pub(crate) fn rate_series(state: State<Shared>, id: i64, stars: Option<i64>) -> CmdResult<ratings::SeriesStars> {
    let conn = state.conn.lock().unwrap();
    ratings::set_series(&conn, id, stars, scan::now()).map_err(err)?;
    ratings::series_stars(&conn, id).map_err(err)
}

/// Series you haven't started, by the people behind books you rated highly (see ratings.rs).
#[tauri::command(async)]
pub(crate) fn suggestions(state: State<Shared>, tz_minutes: i64) -> CmdResult<Vec<ratings::Suggestion>> {
    let day = (scan::now() + tz_minutes * 60).div_euclid(86_400);
    ratings::suggestions(&state.read(), day, 4).map_err(err)
}

/// "Not interested" in a suggested series.
#[tauri::command(async)]
pub(crate) fn skip_suggestion(state: State<Shared>, id: i64) -> CmdResult<()> {
    ratings::skip(&state.conn.lock().unwrap(), id, scan::now()).map_err(err)
}

/// Start checking every book in the library (see health.rs).
#[tauri::command]
pub(crate) fn health_start(state: State<Shared>) -> CmdResult<()> {
    health::start(state.inner()).map_err(err)
}

#[tauri::command]
pub(crate) fn health_stop(state: State<Shared>) {
    health::stop(state.inner());
}

#[tauri::command(async)]
pub(crate) fn health_status(state: State<Shared>) -> CmdResult<health::Status> {
    health::status(state.inner()).map_err(err)
}

#[tauri::command(async)]
pub(crate) fn health_recheck(state: State<Shared>, id: i64) -> CmdResult<Option<health::Kind>> {
    health::recheck(state.inner(), id).map_err(err)
}

/// Books that look like copies of one another.
#[tauri::command(async)]
pub(crate) fn duplicates(state: State<Shared>) -> CmdResult<Vec<db::DupGroup>> {
    db::duplicates(&state.read()).map_err(err)
}

/// Stop showing a group: you've checked and they're different books.
#[tauri::command(async)]
pub(crate) fn ignore_duplicate(state: State<Shared>, key: String) -> CmdResult<()> {
    db::ignore_duplicate(&state.conn.lock().unwrap(), &key).map_err(err)
}

/// Every book by a creator, or with a character or team in it.
#[tauri::command(async)]
pub(crate) fn people(state: State<Shared>, kind: String, name: String) -> CmdResult<db::PeopleView> {
    db::people_view(&state.read(), &kind, &name).map_err(err)
}

/// One book's reading so far, for the end card.
#[tauri::command(async)]
pub(crate) fn book_stats(state: State<Shared>, id: i64) -> CmdResult<stats::BookStats> {
    stats::book(&state.read(), id).map_err(err)
}

/// Everything for the stats page. `tz_minutes` is the reader's offset from UTC.
#[tauri::command(async)]
pub(crate) fn reading_stats(state: State<Shared>, tz_minutes: i64) -> CmdResult<stats::Stats> {
    stats::stats(&state.read(), scan::now(), tz_minutes * 60).map_err(err)
}

#[tauri::command(async)]
pub(crate) fn set_read(state: State<Shared>, id: i64, read: bool) -> CmdResult<Vec<db::ReadState>> {
    db::set_read(&state.conn.lock().unwrap(), id, read, scan::now()).map_err(err)
}

#[tauri::command(async)]
pub(crate) fn set_read_many(state: State<Shared>, ids: Vec<i64>, read: bool) -> CmdResult<Vec<db::ReadState>> {
    db::set_read_many(&state.conn.lock().unwrap(), &ids, read, scan::now()).map_err(err)
}

#[tauri::command(async)]
pub(crate) fn hide_from_reading(state: State<Shared>, id: i64) -> CmdResult<Vec<db::ReadState>> {
    db::hide_from_reading(&state.conn.lock().unwrap(), id, scan::now()).map_err(err)
}

#[tauri::command(async)]
pub(crate) fn hide_many_from_reading(state: State<Shared>, ids: Vec<i64>) -> CmdResult<Vec<db::ReadState>> {
    db::hide_many_from_reading(&state.conn.lock().unwrap(), &ids, scan::now()).map_err(err)
}

#[tauri::command(async)]
pub(crate) fn unhide_from_reading(state: State<Shared>, id: i64) -> CmdResult<()> {
    db::unhide_from_reading(&state.conn.lock().unwrap(), id).map_err(err)
}

#[tauri::command(async)]
pub(crate) fn taken_off_reading(state: State<Shared>) -> CmdResult<Vec<db::ComicCard>> {
    db::taken_off_reading(&state.read()).map_err(err)
}

/// Undo a change to what's read: the states it returned, put back.
#[tauri::command(async)]
pub(crate) fn restore_reading(state: State<Shared>, states: Vec<db::ReadState>) -> CmdResult<()> {
    db::restore_reading(&state.conn.lock().unwrap(), &states).map_err(err)
}

/// Give a book a format by hand, or (None) let it be worked out from its name again.
#[tauri::command(async)]
pub(crate) fn set_edition(state: State<Shared>, id: i64, kind: Option<String>) -> CmdResult<()> {
    db::set_edition(&state.conn.lock().unwrap(), id, kind.as_deref()).map_err(err)
}

/// The format of several books at once; returns how they were, for Undo.
#[tauri::command(async)]
pub(crate) fn set_editions(state: State<Shared>, ids: Vec<i64>, kind: Option<String>) -> CmdResult<Vec<db::EditionState>> {
    db::set_editions(&state.conn.lock().unwrap(), &ids, kind.as_deref()).map_err(err)
}

#[tauri::command(async)]
pub(crate) fn restore_editions(state: State<Shared>, states: Vec<db::EditionState>) -> CmdResult<()> {
    db::restore_editions(&state.conn.lock().unwrap(), &states).map_err(err)
}
