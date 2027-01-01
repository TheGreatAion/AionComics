//! Adding, moving, deleting and hiding books, and the file jobs that do it (see jobs.rs).

use crate::*;

/// Hide books, a series or a library: their files stay, and they're out of the app until you put
/// them back. (Deleting is checked against the Recycle Bin and done as a job: see `queue_delete`.)
#[tauri::command]
pub(crate) async fn remove_books(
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
            st.invalidate_book(*id);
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
pub(crate) fn hidden_list(state: State<Shared>) -> CmdResult<Vec<removal::Hidden>> {
    removal::hidden(&state.conn.lock().unwrap()).map_err(err)
}

/// Stop hiding something; it's back with the next scan, which this starts.
#[tauri::command]
pub(crate) fn put_back(app: AppHandle, state: State<Shared>, label: String, at: i64) -> CmdResult<()> {
    removal::put_back(&state.conn.lock().unwrap(), &label, at).map_err(err)?;
    start_scan(&app, &state);
    Ok(())
}

/// A plan for adding comics, kept between working it out and you saying yes, so what you saw is
/// what's done (and covers for the review can be made from the files themselves).
pub(crate) struct Plan {
    places: Vec<intake::Placement>,
}

pub(crate) static PLANS: std::sync::LazyLock<Mutex<(i64, std::collections::HashMap<i64, Plan>)>> =
    std::sync::LazyLock::new(|| Mutex::new((0, std::collections::HashMap::new())));

/// Checks shown on the review before adding.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AddChecks {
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
pub(crate) struct PlanView {
    id: i64,
    places: Vec<intake::Placement>,
    checks: AddChecks,
}

/// A change of destination for some of a plan's books ("Change" on the review).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Regroup {
    indices: Vec<usize>,
    series: Option<i64>,
    name: Option<String>,
}

/// The drive the library was on last time, by Windows' number for it.
pub(crate) const LIBRARY_DRIVE: &str = "library_drive";

pub(crate) fn same_drive(state: &AppState, drive: Option<&files::Drive>) -> bool {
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

pub(crate) fn add_checks(state: &AppState, root: &Path, places: &[intake::Placement]) -> AddChecks {
    let answers = files::answers(root);
    let drive = if answers { files::drive(root) } else { None };
    let needed = places.iter().filter(|p| matches!(p.status, "add" | "new-series" | "name-taken")).map(|p| p.size).sum();
    AddChecks { needed, same_drive: same_drive(state, drive.as_ref()), drive, spare: files::SPARE, answers }
}

/// Where comic files dropped on the window or picked would go (see `intake::plan`), with what was
/// checked. `regroup` sends some of them elsewhere; `plan` works on an earlier plan instead of
/// looking through the files again.
#[tauri::command]
pub(crate) async fn plan_add(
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
        intake::mark_there(&st.conn.lock().unwrap(), &root, &mut places)?;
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
pub(crate) struct AddChoices {
    /// For a book whose name is taken by a different file: "skip", "both" or "replace". For one
    /// that's already there: "replace", to put the new file in place of the library's.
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
pub(crate) fn free_name(dir: &Path, name: &str, taken: &std::collections::HashSet<PathBuf>) -> String {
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
pub(crate) fn originals_to_bin(root: &Path, places: &[intake::Placement], added: &std::collections::HashSet<usize>) -> Vec<String> {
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
pub(crate) fn queue_add(app: AppHandle, state: State<Shared>, plan: i64, choices: Option<AddChoices>, title: String) -> CmdResult<i64> {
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
            ("exists", "replace") => match &p.there {
                Some(t) if t.can_replace => {
                    taken.insert(root.join(&t.rel));
                    added.insert(p.index);
                    items.push(jobs::AddItem { from: from.clone(), dest: t.rel.clone(), size: p.size, replace: true, origin: p.origin.clone(), old: None });
                    continue;
                }
                _ => continue,
            },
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
    let rules = scan::organization::Rules::read(&conn).map_err(err)?.unwrap_or_default();
    if items.iter().any(|item| rules.ignored(&item.dest)) {
        return Err("This folder is ignored. Choose another folder or change its setting first.".into());
    }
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
pub(crate) fn plan_cover(state: &AppState, plan: i64, index: usize) -> anyhow::Result<Vec<u8>> {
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
pub(crate) struct DeleteCheck {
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

pub(crate) fn delete_check_for(state: &AppState, root: &Path, books: Option<Vec<i64>>, series: Option<i64>, library: Option<i64>) -> anyhow::Result<DeleteCheck> {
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
    for (_, rel, _, _) in &rows {
        if !intake::is_comic(Path::new(rel)) {
            files::check_page_folder(&root.join(rel))?;
        }
    }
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
pub(crate) async fn delete_check(state: State<'_, Shared>, books: Option<Vec<i64>>, series: Option<i64>, library: Option<i64>) -> CmdResult<DeleteCheck> {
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
pub(crate) async fn queue_delete(app: AppHandle, state: State<'_, Shared>, books: Option<Vec<i64>>, series: Option<i64>, library: Option<i64>, title: String) -> CmdResult<i64> {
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
pub(crate) fn queue_move(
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
        if !root.join(&rel).is_dir() || !removal::exclusive(&conn, &rel, s).map_err(err)? {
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
    let rules = scan::organization::Rules::read(&conn).map_err(err)?.unwrap_or_default();
    let pages = intake::page_folders(&conn).map_err(err)?;
    if items.iter().any(|item| item.to.rsplit_once('/').is_some_and(|(parent,_)| pages.contains(parent))) {
        return Err("Choose another series. This folder holds loose pages.".into());
    }
    if items.iter().any(|item| rules.ignored(&item.to)) {
        return Err("This folder is ignored. Choose another folder or change its setting first.".into());
    }
    let id = jobs::queue(&conn, &title, &jobs::Spec::Move { items, folders }).map_err(err)?;
    jobs::emit(&app, &conn);
    drop(conn);
    state.jobs.poke();
    Ok(id)
}

/// Jobs for the activity panel.
#[tauri::command(async)]
pub(crate) fn jobs_list(state: State<Shared>) -> CmdResult<Vec<jobs::View>> {
    state.ensure_jobs_recovered();
    jobs::views(&state.conn.lock().unwrap()).map_err(err)
}

/// Steer a job: "pause" (the one running), "resume", "cancel", or "dismiss" (a stopped one).
#[tauri::command]
pub(crate) fn job_action(app: AppHandle, state: State<Shared>, id: i64, action: String) -> CmdResult<()> {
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
pub(crate) fn queue_undo(app: AppHandle, state: State<Shared>, job: Option<i64>, entry: Option<i64>, title: String) -> CmdResult<i64> {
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
pub(crate) fn job_retry(app: AppHandle, state: State<Shared>, id: i64) -> CmdResult<i64> {
    let conn = state.conn.lock().unwrap();
    let n = jobs::retry(&conn, id).map_err(err)?;
    jobs::emit(&app, &conn);
    drop(conn);
    state.jobs.poke();
    Ok(n)
}

/// Show a file in Explorer (or its folder, if it's gone).
#[tauri::command]
pub(crate) fn reveal_path(path: String) -> CmdResult<()> {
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
pub(crate) fn series_in(conn: &Connection, folder: &str) -> rusqlite::Result<Option<i64>> {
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
pub(crate) fn series_at(state: State<Shared>, folder: String) -> CmdResult<Option<i64>> {
    series_in(&state.conn.lock().unwrap(), &folder).map_err(err)
}

/// A series books were just added to, and whether it's matched on Comic Vine.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AddedSeries {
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
pub(crate) struct CvAfterAdding {
    has_key: bool,
    series: Vec<AddedSeries>,
}

/// After adding: which of the series the books went into are matched on Comic Vine (new books in
/// them get their details by themselves) and which aren't yet (they can be looked up).
#[tauri::command(async)]
pub(crate) fn cv_after_adding(state: State<Shared>, folders: Vec<String>) -> CmdResult<CvAfterAdding> {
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
pub(crate) fn file_log(state: State<Shared>) -> CmdResult<Vec<jobs::LogEntry>> {
    jobs::log_list(&state.conn.lock().unwrap(), 300).map_err(err)
}

/// Books whose files have gone, kept for now.
#[tauri::command(async)]
pub(crate) fn missing_list(state: State<Shared>) -> CmdResult<Vec<missing::Missing>> {
    missing::list(&state.conn.lock().unwrap()).map_err(err)
}

/// Forget missing books for good.
#[tauri::command]
pub(crate) fn missing_forget(app: AppHandle, state: State<Shared>, ids: Vec<i64>) -> CmdResult<()> {
    missing::forget(&state.conn.lock().unwrap(), &ids).map_err(err)?;
    let _ = app.emit("library-changed", ());
    Ok(())
}

/// Put deleted books back from the Recycle Bin. Queued as a job.
#[tauri::command]
pub(crate) fn missing_restore(app: AppHandle, state: State<Shared>, ids: Vec<i64>) -> CmdResult<i64> {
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

/// The Recycle Bin on the comics folder's drive: how much it holds and has in it, for the Files page.
#[tauri::command(async)]
pub(crate) fn recycle_bin(state: State<Shared>) -> CmdResult<files::Bin> {
    let root = state.root().ok_or("No comics folder set")?;
    Ok(files::bin(&root))
}

/// Whether the comics folder's drive answers, which drive it is, and its Recycle Bin.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DriveStatus {
    answers: bool,
    drive: Option<files::Drive>,
    same_drive: bool,
    /// The library's drive, plugged in under another letter.
    elsewhere: Option<files::Drive>,
    /// The drive answers but the comics folder isn't on it (renamed, moved or deleted).
    folder_gone: bool,
}

#[tauri::command]
pub(crate) async fn drive_status(state: State<'_, Shared>) -> CmdResult<DriveStatus> {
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
