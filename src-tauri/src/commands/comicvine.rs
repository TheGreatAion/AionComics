//! Book details: what's stored, your edits, Comic Vine, and Metron for what it leaves out.

use crate::*;

/// Everything known about one book, and which fields were edited by hand or came from Comic Vine.
#[tauri::command(async)]
pub(crate) fn comic_meta(state: State<Shared>, id: i64) -> CmdResult<db::ComicMeta> {
    db::comic_meta(&state.read(), id).map_err(err)
}

/// Who's in each of these books: teams, then characters.
#[tauri::command(async)]
pub(crate) fn casts(state: State<Shared>, ids: Vec<i64>) -> CmdResult<Vec<(Option<String>, Option<String>)>> {
    db::casts(&state.read(), &ids).map_err(err)
}

/// Hand edits: each field given is saved; `null` drops your edit for that field.
#[tauri::command(async)]
pub(crate) fn edit_comic_meta(state: State<Shared>, id: i64, changes: db::Meta) -> CmdResult<db::ComicMeta> {
    if id < 0 {
        return Err("Details are kept for books in your library.".into());
    }
    let conn = state.conn.lock().unwrap();
    db::edit_meta(&conn, id, &changes, scan::now()).map_err(err)?;
    db::comic_meta(&conn, id).map_err(err)
}

#[tauri::command(async)]
pub(crate) fn cv_status(state: State<Shared>) -> CmdResult<cv::Status> {
    cv::status(&state.comicvine, &state.read()).map_err(err)
}

/// Open Comic Vine's API page, where a free key is had, in the default browser. Only this one
/// address: the page can't ask for anything else to be opened.
#[tauri::command]
pub(crate) fn cv_open_site() -> CmdResult<()> {
    std::process::Command::new("explorer").arg("https://comicvine.gamespot.com/api/").spawn().map_err(err)?;
    Ok(())
}

/// Save a Comic Vine API key after checking Comic Vine accepts it. An empty key removes it.
#[tauri::command]
pub(crate) async fn cv_set_key(state: State<'_, Shared>, key: String) -> CmdResult<()> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<()> {
        let key = key.trim().to_string();
        if !key.is_empty() {
            let probe = cv::Client::new(&std::env::temp_dir(), Some(key.clone()));
            probe.get("search", &[("resources", "volume".into()), ("query", "batman".into()), ("limit", "1".into())], std::time::Duration::ZERO, cv::Ask::Now)?;
        }
        secrets::set_key(&state.data_dir, secrets::COMIC_VINE, &key)?;
        state.comicvine.set_key(Some(key));
        Ok(())
    })
    .await
    .map_err(err)?
    .map_err(err)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CvSearch {
    query: String,
    volumes: Vec<cv::Volume>,
}

/// Comic Vine series that could be this one, best first. Without a query, searches by the series name.
#[tauri::command]
pub(crate) async fn cv_search(state: State<'_, Shared>, series_id: i64, query: Option<String>) -> CmdResult<CvSearch> {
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
pub(crate) async fn cv_volume_issues(state: State<'_, Shared>, volume_id: String) -> CmdResult<Vec<cv::Issue>> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || cv::volume_issues(&state.comicvine, &volume_id)).await.map_err(err)?.map_err(err)
}

/// What Comic Vine has on a character or creator ("character" or "creator"), when there's a key.
/// Without `whole`, what takes a request more is left out, so the rest comes sooner.
#[tauri::command]
pub(crate) async fn cv_about(state: State<'_, Shared>, kind: String, name: String, whole: Option<bool>) -> CmdResult<Option<cvextra::About>> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<Option<cvextra::About>> {
        if !state.comicvine.has_key() {
            return Ok(None);
        }
        let conn = db::open(&state.db_path)?;
        cvextra::about(&state.comicvine, &conn, &kind, &name, whole.unwrap_or(true))
    })
    .await
    .map_err(err)?
    .map_err(err)
}

/// The credits and characters of a book that's been opened, when they're still waiting in the
/// background queue. Returns whether they came.
#[tauri::command]
pub(crate) async fn cv_details_now(state: State<'_, Shared>, id: i64) -> CmdResult<bool> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || cv::details_now(&state.comicvine, &db::open(&state.db_path)?, id, scan::now()))
        .await
        .map_err(err)?
        .map_err(err)
}

/// A book's covers, when there are others than its main one: Comic Vine's, or Metron's when Comic
/// Vine has no others.
#[tauri::command]
pub(crate) async fn cv_book_covers(state: State<'_, Shared>, id: i64) -> CmdResult<Vec<cvextra::Cover>> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<Vec<cvextra::Cover>> {
        if !state.comicvine.has_key() || id < 0 {
            return Ok(Vec::new());
        }
        let conn = db::open(&state.db_path)?;
        let covers = cvextra::book_covers(&state.comicvine, &conn, id)?;
        if covers.len() > 1 {
            return Ok(covers);
        }
        metron::book_covers(&state.metron, &conn, id, covers.into_iter().next())
    })
    .await
    .map_err(err)?
    .map_err(err)
}

/// Fill in the credits Comic Vine doesn't have for a book, from Metron. Returns whether any came.
#[tauri::command]
pub(crate) async fn metron_fill(state: State<'_, Shared>, id: i64) -> CmdResult<bool> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || metron::fill(&state.metron, &db::open(&state.db_path)?, id, scan::now()))
        .await
        .map_err(err)?
        .map_err(err)
}

#[tauri::command]
pub(crate) fn metron_status(state: State<Shared>) -> metron::Status {
    state.metron.status()
}

/// Open Metron's site, where a free key is had, in the default browser.
#[tauri::command]
pub(crate) fn metron_open_site() -> CmdResult<()> {
    std::process::Command::new("explorer").arg("https://metron.cloud/").spawn().map_err(err)?;
    Ok(())
}

/// Open the license Metron shares its data under.
#[tauri::command]
pub(crate) fn metron_open_license() -> CmdResult<()> {
    std::process::Command::new("explorer").arg("https://creativecommons.org/licenses/by-sa/4.0/").spawn().map_err(err)?;
    Ok(())
}

/// Save a Metron key after checking Metron accepts it. An empty key removes it.
#[tauri::command]
pub(crate) async fn metron_set_key(state: State<'_, Shared>, key: String) -> CmdResult<()> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<()> {
        let key = key.trim().to_string();
        if !key.is_empty() {
            let probe = metron::Client::new(&std::env::temp_dir());
            probe.set_key(Some(key.clone()));
            probe.check()?;
        }
        secrets::set_key(&state.data_dir, secrets::METRON, &key)?;
        state.metron.set_key(Some(key));
        Ok(())
    })
    .await
    .map_err(err)?
    .map_err(err)
}

/// The characters in a book with their pictures, and which first appear in it, from Comic Vine.
#[tauri::command]
pub(crate) async fn cv_book_faces(state: State<'_, Shared>, id: i64) -> CmdResult<Vec<cvextra::Face>> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<Vec<cvextra::Face>> {
        if !state.comicvine.has_key() || id < 0 {
            return Ok(Vec::new());
        }
        cvextra::book_faces(&state.comicvine, &db::open(&state.db_path)?, id)
    })
    .await
    .map_err(err)?
    .map_err(err)
}

/// The teams in a book with their pictures, from Comic Vine.
#[tauri::command]
pub(crate) async fn cv_book_teams(state: State<'_, Shared>, id: i64) -> CmdResult<Vec<cvextra::Face>> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<Vec<cvextra::Face>> {
        if !state.comicvine.has_key() || id < 0 {
            return Ok(Vec::new());
        }
        cvextra::book_teams(&state.comicvine, &db::open(&state.db_path)?, id)
    })
    .await
    .map_err(err)?
    .map_err(err)
}

/// A Comic Vine series' issues and the issue proposed for each of this series' books.
#[tauri::command]
pub(crate) async fn cv_plan(state: State<'_, Shared>, series_id: i64, volume_id: String) -> CmdResult<cv::IssuePlan> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let conn = db::open(&state.db_path)?;
        let plan = cv::plan(&state.comicvine, &conn, series_id, &volume_id, true);
        if plan.is_ok() {
            // While you check them: saving needs the series' record too.
            std::thread::spawn(move || cv::series_record(&state.comicvine, &volume_id, cv::HOUR, cv::Ask::Now));
        }
        plan
    })
    .await
    .map_err(err)?
    .map_err(err)
}

/// The issues you're checking the matches of: their details are fetched meanwhile. None stops it.
#[tauri::command]
pub(crate) fn cv_ahead(state: State<Shared>, issue_ids: Vec<String>) {
    let state = state.inner().clone();
    let turn = state.comicvine.look();
    if !issue_ids.is_empty() {
        std::thread::spawn(move || cv::ahead(&state.comicvine, &issue_ids, turn));
    }
}

/// Save the matches. Credits and characters follow in the background.
#[tauri::command]
pub(crate) async fn cv_apply(state: State<'_, Shared>, series_id: i64, volume_id: String, pairs: Vec<cv::Pair>) -> CmdResult<usize> {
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
pub(crate) async fn cv_apply_book(state: State<'_, Shared>, comic_id: i64, volume_id: String, issue_id: Option<String>) -> CmdResult<usize> {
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
pub(crate) fn cv_book_query(state: State<Shared>, comic_id: i64) -> CmdResult<String> {
    cv::book_query(&state.conn.lock().unwrap(), comic_id).map_err(err)
}

/// How many of a series' books its own Comic Vine match leaves out (annuals, specials, trades).
#[tauri::command(async)]
pub(crate) fn cv_other_count(state: State<Shared>, series_id: i64) -> CmdResult<usize> {
    cv::other_count(&state.conn.lock().unwrap(), series_id).map_err(err)
}

/// Look for a series' annuals, specials and trades on Comic Vine: a proposal for each.
#[tauri::command]
pub(crate) async fn cv_find_others(state: State<'_, Shared>, series_id: i64) -> CmdResult<Vec<cv::OtherBook>> {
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
pub(crate) async fn cv_arc(state: State<'_, Shared>, name: String) -> CmdResult<Option<cv::ArcView>> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let conn = db::open(&state.db_path)?;
        if !cv::arcs_on(&conn) {
            return Ok(None);
        }
        cv::arc_view(&state.comicvine, &conn, &name)
    })
    .await
    .map_err(err)?
    .map_err(err)
}

/// The issues of a series matched on Comic Vine that are out but not here.
#[tauri::command]
pub(crate) async fn cv_missing(state: State<'_, Shared>, series_id: i64) -> CmdResult<Option<cv::SeriesMissing>> {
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
pub(crate) async fn cv_apply_others(state: State<'_, Shared>, pairs: Vec<cv::OtherPair>) -> CmdResult<usize> {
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
pub(crate) async fn cv_apply_books(state: State<'_, Shared>, volume_id: String, pairs: Vec<cv::Pair>) -> CmdResult<usize> {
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
