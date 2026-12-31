//! Library scanning: walk the comics folder and mirror it into the database. Nothing is taken from
//! other comic readers' libraries.
//!
//! Folder convention: `Collection / Series / [sections…] / file`, read loosely (see `lay_out`) so
//! other ways of keeping comics work too. Nothing on disk is ever rearranged to fit.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Result;
use regex::Regex;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use walkdir::WalkDir;

use crate::archive::EXTENSIONS;
pub mod organization;
use organization::Rules;

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct ScanStats {
    pub comics: i64,
    pub series: i64,
    pub collections: i64,
    pub added: i64,
    pub removed: i64,
    pub seconds: f64,
    pub finished_at: i64,
    /// Books that looked missing but were kept, because too much went missing at once to be real.
    pub kept_missing: i64,
    /// Missing books whose files turned up again, back with everything kept about them.
    pub back: i64,
    pub suggestions: usize,
    #[serde(skip)]
    pub refresh: Vec<i64>,
    #[serde(skip)]
    pub ignored: Vec<i64>,
    /// Books whose file changed, moved, came back or went: what's held open for them is out of date.
    #[serde(skip)]
    pub changed: Vec<i64>,
    /// The comics folder is another one, so everything held is out of date.
    #[serde(skip)]
    pub new_root: bool,
}

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Set when the comics folder has been changed on purpose, until the next scan has done its work.
pub const NEW_ROOT: &str = "new_root";
/// The highest number a book has been given, so none is ever used twice.
const HIGHEST_BOOK: &str = "comics_high";
/// The highest number a series has had: a new one never takes a missing series' number.
const HIGHEST_SERIES: &str = "series_high";

/// Folders that are never comics, wherever they turn up: hidden ones, and Windows' own on a drive.
pub(crate) fn not_comics(name: &str) -> bool {
    name.starts_with('.') || ["$RECYCLE.BIN", "RECYCLER", "System Volume Information"].iter().any(|n| name.eq_ignore_ascii_case(n))
}

struct Found {
    collection: String,
    /// The library for series that sit straight in the comics folder, with no folder of its own.
    at_top: bool,
    series: String,
    series_rel: String,
    section: String,
    rel: String,
    file_name: String,
    size: i64,
    mtime: i64,
}

/// A comic file as it sits on disk: its path inside the comics folder, piece by piece.
struct Raw {
    parts: Vec<String>,
    size: i64,
    mtime: i64,
}

fn walk(root: &Path, include_pages: bool) -> Vec<Raw> {
    // Keep only direct, visible pages of leaf directories. A cover beside
    // archives or a series' subfolders must never turn into another book.
    #[derive(Default)]
    struct Pages { count: usize, bytes: i64, stamp: u64, numbered: bool }
    let mut dirs = HashSet::new();
    let mut folders = HashMap::<std::path::PathBuf, Pages>::new();
    let mut out = Vec::new();
    let walker = WalkDir::new(root)
        .min_depth(1)
        .into_iter()
        .filter_entry(|e| !not_comics(&e.file_name().to_string_lossy()));
    for e in walker.filter_map(|e| e.ok()) {
        if !e.file_type().is_file() {
            if include_pages && e.file_type().is_dir() {
                dirs.insert(e.path().parent().unwrap().to_path_buf());
            }
            continue;
        }
        let ext = e
            .path()
            .extension()
            .map(|x| x.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if !EXTENSIONS.contains(&ext.as_str()) {
            if include_pages && e.depth() > 1 && crate::archive::is_image(&e.file_name().to_string_lossy()) {
                use std::hash::{Hash, Hasher};
                let name = e.file_name().to_string_lossy();
                let group = folders.entry(e.path().parent().unwrap().to_path_buf()).or_default();
                let Ok(meta) = e.metadata() else { continue };
                group.count += 1;
                group.bytes += meta.len() as i64;
                group.numbered |= name.chars().any(|c| c.is_ascii_digit());
                let mut h = std::collections::hash_map::DefaultHasher::new();
                (name, meta.len(), meta.modified().ok()).hash(&mut h);
                group.stamp ^= h.finish();
            }
            continue;
        }
        if include_pages { dirs.insert(e.path().parent().unwrap().to_path_buf()); }
        let Ok(rel) = e.path().strip_prefix(root) else { continue };
        let parts: Vec<String> = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        let meta = e.metadata().ok();
        let mtime = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        out.push(Raw { parts, size: meta.map(|m| m.len() as i64).unwrap_or(0), mtime });
    }
    for (path, pages) in folders {
        if dirs.contains(&path) || pages.count == 0 || (!pages.numbered && pages.count < 3) || crate::intake::is_comic(&path) { continue; }
        let Ok(rel) = path.strip_prefix(root) else { continue };
        let parts = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
        // Negative stamps distinguish a page set from a file's Unix timestamp.
        out.push(Raw { parts, size: pages.bytes, mtime: (pages.stamp as i64) | i64::MIN });
    }
    if include_pages { out.sort_unstable_by(|a,b| a.parts.cmp(&b.parts)); }
    out
}

/// How the folders at the top of the comics folder are read.
#[derive(Clone, Copy, PartialEq, Debug, serde::Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    /// Worked out folder by folder.
    Auto,
    /// Every one is a library.
    Libraries,
    /// Every one is a series.
    Series,
}

impl Layout {
    pub const SETTING: &str = "library_layout";
    pub fn parse(s: Option<&str>) -> Layout {
        match s {
            Some("libraries") => Layout::Libraries,
            Some("series") => Layout::Series,
            _ => Layout::Auto,
        }
    }
}

/// What a folder at the top holds.
#[derive(Default)]
struct Top<'a> {
    loose: Vec<&'a str>,
    subs: Vec<&'a str>,
}

/// The name of the series a top folder is, when it's a series rather than a library. It is when its
/// subfolders only number it ("Saga / Vol 1"), or its books are named after it, only by number, or
/// all alike. Comics in folders with names of their own make it a library.
fn top_series(name: &str, top: &Top, layout: Layout, smart: bool) -> Option<String> {
    use crate::intake::{norm, says_nothing, series_guess};
    match layout {
        Layout::Libraries => return None,
        Layout::Series => return Some(name.trim().to_string()),
        Layout::Auto => {}
    }
    if !top.subs.is_empty() {
        return top.subs.iter().all(|s| says_nothing(s)).then(|| name.trim().to_string());
    }
    let series_guess = if smart { series_guess } else { crate::intake::legacy_guess };
    let guesses: Vec<String> = top.loose.iter().map(|f| series_guess(f)).collect();
    if smart && guesses.iter().filter_map(|g| year_for(g)).collect::<HashSet<_>>().len() > 1 {
        return None;
    }
    let folder = norm(name);
    let fits = |g: &String| says_nothing(g) || norm(g) == folder || norm(g).starts_with(&format!("{folder} "));
    if guesses.iter().all(fits) {
        return Some(name.trim().to_string());
    }
    let key = if smart { crate::intake::series_key } else { norm };
    let alike = guesses.len() >= 2 && guesses.iter().all(|g| key(g) == key(&guesses[0]));
    alike.then(|| guesses[0].clone())
}

/// Which series each loose book in a folder belongs to: (name, the series' place in the comics
/// folder). Books that share a name are one series, and join a series folder beside them of that
/// name; the place is where a folder for it would be. A book on its own is a series of one.
fn group_loose(prefix: &str, files: &[&str], beside: &HashMap<String, (String, String)>, smart: bool) -> HashMap<String, (String, String)> {
    use crate::intake::{norm, safe_folder, says_nothing, series_guess};
    let series_guess = if smart { series_guess } else { crate::intake::legacy_guess };
    let norm = if smart { crate::intake::series_key } else { norm };
    let place = |name: &str| if prefix.is_empty() { name.to_string() } else { format!("{prefix}/{name}") };
    let guesses: Vec<(&str, String)> = files.iter().map(|f| (*f, series_guess(f))).collect();
    let mut first: HashMap<String, (&str, usize)> = HashMap::new();
    for (_, g) in &guesses {
        first.entry(norm(g)).or_insert((g, 0)).1 += 1;
    }
    let mut out = HashMap::new();
    for (file, g) in &guesses {
        let key = norm(g);
        let (name, n) = first[&key];
        let dated = smart.then(|| year_for(file)).flatten().map(|year| format!("{} ({year})", crate::intake::norm(g)));
        let sibling = dated.as_ref().and_then(|k| beside.get(k)).or_else(|| beside.get(&key));
        let series = match sibling {
            Some(home) if !key.is_empty() => home.clone(),
            _ if n >= 2 && !says_nothing(g) && !safe_folder(name).is_empty() => (name.to_string(), place(&safe_folder(name))),
            _ => {
                let stem = Path::new(file).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| file.to_string());
                let name = if smart && year_for(g).is_some() { g.clone() } else { clean_name(&stem) };
                (name, place(file))
            }
        };
        out.insert(file.to_string(), series);
    }
    out
}

/// Comic files as libraries and series. `home` names the library for series at the very top.
fn lay_out(raw: Vec<Raw>, home: &str, layout: Layout) -> Vec<Found> {
    let mut tops: HashMap<&str, Top> = HashMap::new();
    let mut at_root: Vec<&str> = Vec::new();
    for r in &raw {
        match r.parts.as_slice() {
            [file] => at_root.push(file),
            [top, file] => tops.entry(top).or_default().loose.push(file),
            [top, sub, ..] => {
                let t = tops.entry(top).or_default();
                if !t.subs.contains(&sub.as_str()) {
                    t.subs.push(sub);
                }
            }
            [] => {}
        }
    }
    let series_tops: HashMap<&str, String> =
        tops.iter().filter_map(|(name, top)| top_series(name, top, layout, false).map(|s| (*name, s))).collect();
    // A library of the same name is its own folder: the top's library says which it is.
    let clash = tops.keys().any(|t| !series_tops.contains_key(t) && t.eq_ignore_ascii_case(home));
    let home = if clash { format!("{home} (main folder)") } else { home.to_string() };

    let mut root_beside = HashMap::new();
    for (folder, name) in &series_tops {
        root_beside.insert(crate::intake::norm(folder), (name.clone(), folder.to_string()));
        root_beside.insert(crate::intake::norm(name), (name.clone(), folder.to_string()));
    }
    let loose_at_root = group_loose("", &at_root, &root_beside, false);
    let loose_in: HashMap<&str, HashMap<String, (String, String)>> = tops
        .iter()
        .filter(|(name, _)| !series_tops.contains_key(*name))
        .map(|(name, top)| {
            let beside = top.subs.iter().map(|s| (crate::intake::norm(s), (s.trim().to_string(), format!("{name}/{s}")))).collect();
            (*name, group_loose(name, &top.loose, &beside, false))
        })
        .collect();

    raw.iter()
        .map(|r| {
            let parts = &r.parts;
            let file_name = parts[parts.len() - 1].clone();
            let top_name = series_tops.get(parts[0].as_str());
            let (collection, at_top, series, series_rel, section) = if parts.len() == 1 {
                let (s, rel) = loose_at_root[&file_name].clone();
                (home.clone(), true, s, rel, String::new())
            } else if let Some(s) = top_name {
                (home.clone(), true, s.clone(), parts[0].clone(), parts[1..parts.len() - 1].join(" / "))
            } else if parts.len() == 2 {
                let (s, rel) = loose_in[parts[0].as_str()][&file_name].clone();
                (parts[0].clone(), false, s, rel, String::new())
            } else {
                (parts[0].clone(), false, parts[1].trim().to_string(), format!("{}/{}", parts[0], parts[1]), parts[2..parts.len() - 1].join(" / "))
            };
            Found { collection, at_top, series, series_rel, section, rel: parts.join("/"), file_name, size: r.size, mtime: r.mtime }
        })
        .collect()
}

/// Folders at the very top with no comics in them: libraries waiting for their first series.
fn empty_libraries(root: &Path, raw: &[Raw], layout: Layout, hidden: &[String]) -> Vec<String> {
    if layout == Layout::Series {
        return Vec::new();
    }
    let used: HashSet<&str> = raw.iter().filter(|r| r.parts.len() > 1).map(|r| r.parts[0].as_str()).collect();
    let Ok(dir) = std::fs::read_dir(root) else { return Vec::new() };
    dir.flatten()
        .filter(|e| {
            let hidden = e.metadata().map(|m| hidden_or_system(&m)).unwrap_or(true);
            e.file_type().is_ok_and(|t| t.is_dir()) && !hidden && !not_comics(&e.file_name().to_string_lossy())
        })
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !used.contains(n.as_str()) && !hidden.contains(n))
        .collect()
}

/// Windows' own folders on a drive ("System Volume Information", the recycle bin) aren't libraries.
#[cfg(windows)]
fn hidden_or_system(m: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    m.file_attributes() & 0x6 != 0
}

#[cfg(not(windows))]
fn hidden_or_system(_: &std::fs::Metadata) -> bool {
    false
}

// ---------- labels ----------

static GROUPS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*[\(\[][^\)\]]*[\)\]]").unwrap());
static VOLUME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:^|[\s_\-.])v(?:ol(?:ume)?)?\.?\s?(\d{1,4}(?:\.\d+)?)\b").unwrap());
static TRAILING_NUM: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|[\s_#])#?(\d{1,4}(?:\.\d+)?)\s*$").unwrap());
static ISSUE_NUM: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|[\s_#])#?(\d{1,4}(?:\.\d+)?)(?:\s|$|-)").unwrap());
static YEAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\((\d{4})\)").unwrap());

/// Strip scene tags like "(2015) (Digital) (Group)" from a file stem.
pub(crate) fn clean_name(stem: &str) -> String {
    let s = GROUPS.replace_all(stem, "");
    s.trim().trim_end_matches(['-', '–', '_']).trim().to_string()
}

fn trim_num(n: &str) -> String {
    let t = n.trim_start_matches('0');
    if t.is_empty() || t.starts_with('.') {
        format!("0{t}")
    } else {
        t.to_string()
    }
}

pub(crate) fn stem(file: &str) -> &str {
    if crate::intake::is_comic(Path::new(file)) {
        file.rsplit_once('.').map_or(file, |(s, _)| s)
    } else { file }
}

fn label_for(file_name: &str, series: &str, is_manga: bool) -> String {
    let clean = clean_name(stem(file_name));
    if let Some(n) = crate::editions::chapter_number(&clean) {
        return crate::editions::label("chapter", Some(n), "");
    }
    static OF: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\s+of\s+\d+\s*$").unwrap());
    let clean = OF.replace(&clean,"").into_owned();
    if let Some(v) = VOLUME.captures(&clean).map(|c| trim_num(&c[1])) {
        return format!("Vol. {v}");
    }
    // A number right after the series name ("Saga 054 - …") or at the end, but not one that's
    // part of the series' own name ("Marvel 1985", "Ben 10 001").
    let rest = crate::editions::without_series(&clean, series).trim_start();
    if rest.is_empty() {
        return clean;
    }
    if let Some(c) = TRAILING_NUM.captures(rest).or_else(|| ISSUE_NUM.captures(rest)) {
        let n = trim_num(&c[1]);
        return if is_manga { format!("Vol. {n}") } else { format!("#{n}") };
    }
    clean
}

pub(crate) fn year_for(file_name: &str) -> Option<String> {
    YEAR.captures(file_name).map(|c| c[1].to_string())
}

// ---------- scan ----------

pub fn scan(conn: &mut Connection, root: &Path) -> Result<ScanStats> {
    let layout = Layout::parse(crate::db::get_setting(conn, Layout::SETTING)?.as_deref());
    let rules = Rules::read(conn)?;
    scan_with(conn, root, layout, rules, None)
}

pub fn scan_with(conn: &mut Connection, root: &Path, layout: Layout, rules: Option<Rules>, token: Option<&str>) -> Result<ScanStats> {
    let started = std::time::Instant::now();
    let new_root = crate::db::get_setting(conn, NEW_ROOT)?.is_some();
    let plan = organization::build(conn, root, layout, rules.as_ref(), new_root)?;
    if let Some(token) = token {
        let preview = plan.preview(conn, root, layout, rules.clone().unwrap_or_default())?;
        anyhow::ensure!(token == preview.token, "The library changed. Preview the folders again before applying.");
    }
    let suggestions = plan.suggestions();
    let organization::Plan { found, empties, .. } = plan;

    // Load current library state once in memory so an unchanged rescan performs zero writes
    // and changed rescans touch only rows that actually differed.
    let existing_cols: HashMap<String, (i64, bool, bool, Option<String>)> = {
        let mut st = conn.prepare("SELECT name, id, is_manga, at_top, reading FROM collections")?;
        st.query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))))?
            .collect::<rusqlite::Result<_>>()?
    };
    let mut existing_series: HashMap<String, (i64, i64, String, Option<String>)> = {
        let mut st = conn.prepare("SELECT rel_path, id, collection_id, name, reading FROM series")?;
        st.query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))))?
            .collect::<rusqlite::Result<_>>()?
    };
    struct ExistingComic {
        id: i64,
        series_id: i64,
        section: String,
        file_name: String,
        size: Option<i64>,
        mtime: Option<i64>,
        sort_key: i64,
    }
    let existing_comics: HashMap<String, ExistingComic> = {
        let mut st = conn.prepare("SELECT rel_path, id, series_id, section, file_name, size, mtime, sort_key FROM comics")?;
        st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                ExistingComic {
                    id: r.get(1)?,
                    series_id: r.get(2)?,
                    section: r.get(3)?,
                    file_name: r.get(4)?,
                    size: r.get(5)?,
                    mtime: r.get(6)?,
                    sort_key: r.get(7)?,
                },
            ))
        })?
        .collect::<rusqlite::Result<_>>()?
    };

    let known = existing_comics.len() as i64;
    let ignored: HashSet<i64> = existing_comics.iter()
        .filter(|(path, _)| !new_root && rules.as_ref().is_some_and(|r| r.ignored(path)))
        .map(|(_, book)| book.id).collect();
    if found.is_empty() && known > ignored.len() as i64 && !new_root {
        anyhow::bail!("No comics were found in {}. Nothing was changed.", root.display());
    }
    let mut stats = ScanStats { suggestions, new_root, ..ScanStats::default() };
    let highest: i64 = crate::db::get_setting(conn, HIGHEST_BOOK)?.and_then(|v| v.parse().ok()).unwrap_or(0);
    let max_book_id = existing_comics.values().map(|c| c.id).max().unwrap_or(0);
    let mut next_book = highest.max(max_book_id) + 1;
    let highest_series: i64 = crate::db::get_setting(conn, HIGHEST_SERIES)?.and_then(|v| v.parse().ok()).unwrap_or(0);
    let max_series_id = existing_series
        .values()
        .map(|s| s.0)
        .max()
        .unwrap_or(0)
        .max(conn.query_row("SELECT COALESCE(MAX(id), 0) FROM missing_series", [], |r| r.get(0))?);
    let mut next_series = highest_series.max(max_series_id) + 1;

    // Fast path: nothing on disk changed since the last scan, so skip the write transaction entirely.
    if !new_root && token.is_none() && ignored.is_empty()
        && found.len() == existing_comics.len()
        && highest >= max_book_id
        && highest_series >= max_series_id
        && (existing_comics.len() <= 1 || existing_comics.values().any(|c| c.sort_key > 0))
    {
        let mut used_cols: HashSet<i64> = HashSet::with_capacity(existing_cols.len());
        let mut used_series: HashSet<i64> = HashSet::with_capacity(existing_series.len());
        let mut all_match = true;
        for f in &found {
            let manga = f.collection.rsplit('/').next().is_some_and(|n| n.eq_ignore_ascii_case("manga"));
            let Some(&(col_id, c_manga, c_top, _)) = existing_cols.get(&f.collection) else {
                all_match = false;
                break;
            };
            if c_manga != manga || c_top != f.at_top {
                all_match = false;
                break;
            }
            let Some(&(series_id, s_col, ref s_name, _)) = existing_series.get(&f.series_rel) else {
                all_match = false;
                break;
            };
            if s_col != col_id || s_name != &f.series {
                all_match = false;
                break;
            }
            let Some(ec) = existing_comics.get(&f.rel) else {
                all_match = false;
                break;
            };
            if ec.series_id != series_id
                || ec.section != f.section
                || ec.file_name != f.file_name
                || ec.size != Some(f.size)
                || ec.mtime != Some(f.mtime)
            {
                all_match = false;
                break;
            }
            used_cols.insert(col_id);
            used_series.insert(series_id);
        }
        if all_match && used_series.len() == existing_series.len() {
            for name in &empties {
                match existing_cols.get(name) {
                    Some(&(col_id, c_manga, c_top, _)) if c_manga == name.eq_ignore_ascii_case("manga") && !c_top => {
                        used_cols.insert(col_id);
                    }
                    _ => {
                        all_match = false;
                        break;
                    }
                }
            }
            if all_match && used_cols.len() == existing_cols.len() {
                stats.comics = existing_comics.len() as i64;
                stats.series = existing_series.len() as i64;
                stats.collections = existing_cols.len() as i64;
                stats.seconds = started.elapsed().as_secs_f64();
                stats.finished_at = now();
                return Ok(stats);
            }
        }
    }

    let tx = conn.transaction()?;
    if new_root {
        tx.execute_batch("DELETE FROM hidden; DELETE FROM hidden_reading;")?;
    }
    if token.is_some() {
        rules.as_ref().unwrap().save(&tx)?;
        crate::db::set_setting(&tx, Layout::SETTING, serde_json::to_value(layout)?.as_str().unwrap())?;
    }
    if !ignored.is_empty() {
        crate::missing::set_aside(&tx, &ignored.iter().copied().collect::<Vec<_>>(), "ignored", now())?;
        stats.ignored.extend(&ignored);
        let active: HashSet<_> = existing_comics.values().filter(|book| !ignored.contains(&book.id)).map(|book| book.series_id).collect();
        existing_series.retain(|_, (id, ..)| active.contains(id));
    }
    // A book that's disappeared, and one that's appeared with its name and size, or for a big
    // file its size and date, is the same book moved or renamed: it keeps its place, details and
    // number. Only when exactly one could be it.
    const BIG_ENOUGH: i64 = 1 << 20;
    let here: HashSet<&str> = found.iter().map(|f| f.rel.as_str()).collect();
    let mut by_name: HashMap<(String, i64), Option<i64>> = HashMap::new();
    let mut by_date: HashMap<(i64, i64), Option<i64>> = HashMap::new();
    for (rel, ec) in &existing_comics {
        if here.contains(rel.as_str()) || ignored.contains(&ec.id) {
            continue;
        }
        let (size, mtime) = (ec.size.unwrap_or(0), ec.mtime.unwrap_or(0));
        by_name.entry((ec.file_name.clone(), size)).and_modify(|v| *v = None).or_insert(Some(ec.id));
        if size >= BIG_ENOUGH {
            by_date.entry((size, mtime)).and_modify(|v| *v = None).or_insert(Some(ec.id));
        }
    }
    let moved = |f: &Found| {
        by_name
            .get(&(f.file_name.clone(), f.size))
            .copied()
            .flatten()
            .or_else(|| by_date.get(&(f.size, f.mtime)).copied().flatten())
    };
    // A renamed folder, or a change of layout, may give the same series a different folder. Keep
    // its ID only for a one-to-one mapping, never guess across splits/merges.
    if !new_root {
        let series_of: HashMap<i64, i64> = existing_comics.values().map(|c| (c.id, c.series_id)).collect();
        let mut destinations = HashMap::<i64, HashSet<&str>>::new();
        let mut origins = HashMap::<&str, HashSet<i64>>::new();
        for f in &found {
            let old = existing_comics.get(&f.rel).map(|c| c.series_id).or_else(|| moved(f).map(|id| series_of[&id]));
            if let Some(old) = old {
                destinations.entry(old).or_default().insert(&f.series_rel);
                origins.entry(&f.series_rel).or_default().insert(old);
            }
        }
        let keys: HashMap<_,_> = existing_series.iter().map(|(path,(id,..))| (*id,path.clone())).collect();
        for (id, paths) in destinations {
            let Some(old) = keys.get(&id) else { continue };
            if paths.len() != 1 || origins.contains_key(old.as_str()) { continue; }
            let path = *paths.iter().next().unwrap();
            if origins[path].len() != 1 || existing_series.contains_key(path) { continue; }
            let entry = existing_series.remove(old).unwrap();
            tx.execute("UPDATE series SET rel_path=?1 WHERE id=?2", params![path,id])?;
            existing_series.insert(path.to_owned(), entry);
        }
    }
    let mut seen_ids: HashSet<i64> = HashSet::with_capacity(found.len());
    let mut touched_meta: Vec<i64> = Vec::new();
    let mut sort_dirty = false;
    let mut structure_dirty = new_root || !ignored.is_empty();
    let seen_cols_len = {
        let mut ins_col = tx.prepare(
            "INSERT INTO collections(name, is_manga, at_top) VALUES(?1, ?2, ?3)
             ON CONFLICT(name) DO UPDATE SET is_manga=excluded.is_manga, at_top=excluded.at_top RETURNING id, reading",
        )?;
        let mut ins_series = tx.prepare(
            "INSERT INTO series(id, collection_id, name, rel_path) VALUES(?1, ?2, ?3, ?4)
             ON CONFLICT(rel_path) DO UPDATE SET name=excluded.name, collection_id=excluded.collection_id RETURNING id, reading",
        )?;
        let mut insert = tx.prepare(
            "INSERT INTO comics(id, series_id, section, rel_path, file_name, size, mtime, added_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )?;
        let mut update_file = tx.prepare(
            // A file that's changed (replaced) gets a new fingerprint.
            "UPDATE comics SET series_id=?2, section=?3, file_name=?4, fp=CASE WHEN size IS ?5 AND mtime IS ?6 THEN fp END,
             size=?5, mtime=?6, seen=1 WHERE id=?1",
        )?;
        // A book new to the library starts with what its file name says; details in the file
        // itself, from Comic Vine and your own edits are laid over that (see `db::apply_meta`).
        let mut first_meta = tx.prepare("UPDATE comics SET label=?2, year=?3, meta_base=?4 WHERE id=?1")?;
        let mut update_progress = tx.prepare(
            "UPDATE comics SET current_page=?2, read=?3, last_read_at=?4 WHERE id=?1",
        )?;
        let mut move_book = tx.prepare("UPDATE comics SET rel_path=?2 WHERE id=?1")?;
        let mut claimed: HashSet<i64> = HashSet::new();
        // Missing books, by size, for a file that turns up to be known again (see missing.rs).
        let missing = crate::missing::candidates(&tx)?;
        let restored: HashMap<String,i64> = tx.prepare("SELECT rel_path,id FROM missing WHERE reason='ignored'")?
            .query_map([], |r| Ok((r.get(0)?,r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        let mut back: HashSet<i64> = HashSet::new();
        let mut was_hidden = tx.prepare("DELETE FROM hidden_reading WHERE rel_path=?1 RETURNING current_page, read, last_read_at")?;

        let mut col_ids: HashMap<String, (i64, bool)> = HashMap::new();
        let mut series_ids: HashMap<String, (i64, Option<String>)> = HashMap::new();

        for f in &found {
            let (col_id, is_manga) = match col_ids.get(&f.collection) {
                Some(v) => *v,
                None => {
                    let manga = f.collection.rsplit('/').next().is_some_and(|n| n.eq_ignore_ascii_case("manga"));
                    let (id, reading) = match existing_cols.get(&f.collection) {
                        Some((id, c_manga, c_top, reading)) if *c_manga == manga && *c_top == f.at_top => (*id, reading.clone()),
                        _ => {
                            structure_dirty = true;
                            ins_col.query_row(params![f.collection, manga, f.at_top], |r| Ok((r.get(0)?, r.get(1)?)))?
                        }
                    };
                    // Your say for the library comes before its name.
                    let manga = reading.map_or(manga, |r| r == "manga");
                    col_ids.insert(f.collection.clone(), (id, manga));
                    (id, manga)
                }
            };
            let (series_id, reading) = match series_ids.get(&f.series_rel) {
                Some(s) => s.clone(),
                None => {
                    let s = match existing_series.get(&f.series_rel) {
                        Some((id, s_col, s_name, reading)) if *s_col == col_id && s_name == &f.series => (*id, reading.clone()),
                        _ => {
                            structure_dirty = true;
                            // A missing series coming back takes its old row and number.
                            crate::missing::series_back(&tx, &f.series_rel, col_id)?;
                            let s: (i64, Option<String>) =
                                ins_series.query_row(params![next_series, col_id, f.series, f.series_rel], |r| Ok((r.get(0)?, r.get(1)?)))?;
                            if s.0 >= next_series {
                                next_series = s.0 + 1;
                            }
                            s
                        }
                    };
                    series_ids.insert(f.series_rel.clone(), s.clone());
                    s
                }
            };
            // Your say for the series comes before its library's name.
            let is_manga = reading.map_or(is_manga, |r| r == "manga");
            match existing_comics.get(&f.rel) {
                // Known already: it keeps its details as they are.
                Some(ec) => {
                    seen_ids.insert(ec.id);
                    if ec.series_id != series_id
                        || ec.section != f.section
                        || ec.file_name != f.file_name
                        || ec.size != Some(f.size)
                        || ec.mtime != Some(f.mtime)
                    {
                        if ec.series_id != series_id || ec.section != f.section || ec.file_name != f.file_name {
                            sort_dirty = true;
                            structure_dirty = true;
                        }
                        if ec.size != Some(f.size) || ec.mtime != Some(f.mtime) {
                            stats.changed.push(ec.id);
                        }
                        if f.mtime < 0 && ec.mtime != Some(f.mtime) {
                            tx.execute("UPDATE comics SET num_pages=NULL, cover_color=NULL, cover_ratio=NULL, tall=NULL WHERE id=?1", [ec.id])?;
                            stats.refresh.push(ec.id);
                        }
                        update_file.execute(params![ec.id, series_id, f.section, f.file_name, f.size, f.mtime])?;
                        touched_meta.push(ec.id);
                    }
                }
                // Moved or renamed: the same, at its new place.
                None if let Some(&id) = restored.get(&f.rel).filter(|_| !new_root) => {
                    crate::missing::book_back(&tx, id, &f.rel, series_id)?;
                    update_file.execute(params![id, series_id, f.section, f.file_name, f.size, f.mtime])?;
                    seen_ids.insert(id);
                    touched_meta.push(id);
                    stats.changed.push(id);
                    stats.back += 1;
                    sort_dirty = true;
                    structure_dirty = true;
                }
                None if let Some(id) = moved(f).filter(|id| claimed.insert(*id)) =>
                {
                    seen_ids.insert(id);
                    sort_dirty = true;
                    structure_dirty = true;
                    move_book.execute(params![id, f.rel])?;
                    update_file.execute(params![id, series_id, f.section, f.file_name, f.size, f.mtime])?;
                    touched_meta.push(id);
                    stats.changed.push(id);
                }
                // A missing book back: its old row, number and everything kept about it.
                None if let Some(id) = missing
                    .get(&f.size)
                    .and_then(|c| crate::missing::which(c, &f.file_name, f.mtime, &mut || crate::files::fingerprint(&root.join(&f.rel)).ok()))
                    .filter(|id| back.insert(*id)) =>
                {
                    seen_ids.insert(id);
                    sort_dirty = true;
                    structure_dirty = true;
                    crate::missing::book_back(&tx, id, &f.rel, series_id)?;
                    update_file.execute(params![id, series_id, f.section, f.file_name, f.size, f.mtime])?;
                    touched_meta.push(id);
                    stats.changed.push(id);
                    stats.back += 1;
                }
                None => {
                    // Never a number a book has had: covers and details are kept by it.
                    let id = next_book;
                    next_book += 1;
                    seen_ids.insert(id);
                    sort_dirty = true;
                    structure_dirty = true;
                    insert.execute(params![id, series_id, f.section, f.rel, f.file_name, f.size, f.mtime, if f.mtime < 0 { now() } else { f.mtime.max(1) }])?;
                    stats.added += 1;
                    let label = label_for(&f.file_name, &f.series, is_manga);
                    let year = year_for(&f.file_name);
                    let mut base = serde_json::Map::new();
                    base.insert("label".into(), serde_json::Value::String(label.clone()));
                    if let Some(y) = &year {
                        base.insert("year".into(), serde_json::Value::String(y.clone()));
                    }
                    first_meta.execute(params![id, label, year, serde_json::to_string(&base)?])?;
                    // Back from being hidden: where you'd read to.
                    let back: Option<(i64, bool, Option<i64>)> = was_hidden
                        .query_row([&f.rel], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                        .optional()?;
                    if let Some((page, read, last)) = back {
                        update_progress.execute(params![id, page, read, last])?;
                    }
                }
            }
        }
        for name in &empties {
            let manga = name.eq_ignore_ascii_case("manga");
            if !matches!(existing_cols.get(name), Some((_, c_manga, false, _)) if *c_manga == manga) {
                structure_dirty = true;
                ins_col.query_row(params![name, manga, false], |r| r.get::<_, i64>(0))?;
            }
        }
        col_ids.len()
    };
    if next_book - 1 != highest {
        crate::db::set_setting(&tx, HIGHEST_BOOK, &(next_book - 1).to_string())?;
    }
    if next_series - 1 != highest_series {
        crate::db::set_setting(&tx, HIGHEST_SERIES, &(next_series - 1).to_string())?;
    }
    if new_root {
        tx.execute("DELETE FROM settings WHERE key=?1", [NEW_ROOT])?;
    }
    // Losing more than a third of the library in one scan means a folder or drive dropped out, not
    // that you deleted that much. Keep those books until they're really gone.
    let unseen: Vec<i64> = existing_comics.values().map(|c| c.id).filter(|id| !seen_ids.contains(id) && !ignored.contains(id)).collect();
    stats.changed.extend(&unseen);
    let missing = unseen.len() as i64;
    if missing > 0 && known > 30 && missing * 3 > known && !new_root {
        stats.kept_missing = missing;
    } else if new_root {
        // Another comics folder altogether: the old one's books aren't missing, they're elsewhere.
        tx.execute_batch("DELETE FROM missing; DELETE FROM missing_series;")?;
        let mut del = tx.prepare("DELETE FROM comics WHERE id=?1")?;
        for &id in &unseen {
            del.execute([id])?;
        }
        stats.removed = missing;
        if missing > 0 {
            sort_dirty = true;
            structure_dirty = true;
        }
    } else if !unseen.is_empty() {
        // Set aside rather than forgotten: a file that turns up again brings its book back as it was.
        crate::missing::set_aside(&tx, &unseen, "gone", now())?;
        stats.removed = missing;
        sort_dirty = true;
        structure_dirty = true;
    }
    if !unseen.is_empty() || new_root {
        crate::removal::clear_leftovers(&tx)?;
    }
    if structure_dirty || existing_cols.len() > seen_cols_len + empties.len() {
        tx.execute("DELETE FROM series WHERE id NOT IN (SELECT DISTINCT series_id FROM comics)", [])?;
        let unused: Vec<(i64, String)> = tx
            .prepare("SELECT id, name FROM collections WHERE id NOT IN (SELECT DISTINCT collection_id FROM series)")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (id, name) in unused {
            if !empties.contains(&name) {
                tx.execute("DELETE FROM collections WHERE id=?1", [id])?;
            }
        }
    }
    // Put Comic Vine data and hand edits back on top of any books that changed and have a layer.
    if !touched_meta.is_empty() {
        let mut has_layer = tx.prepare("SELECT 1 FROM meta_layer WHERE comic_id=?1 LIMIT 1")?;
        let layered: Vec<i64> = touched_meta
            .into_iter()
            .filter(|id| has_layer.exists([id]).unwrap_or(false))
            .collect();
        if !layered.is_empty() {
            crate::db::apply_meta(&tx, Some(&layered))?;
        }
    }
    if sort_dirty || (existing_comics.len() > 1 && existing_comics.values().all(|c| c.sort_key == 0)) {
        assign_sort_keys(&tx)?;
    }
    tx.commit()?;

    stats.comics = conn.query_row("SELECT COUNT(*) FROM comics", [], |r| r.get(0))?;
    stats.series = conn.query_row("SELECT COUNT(*) FROM series", [], |r| r.get(0))?;
    stats.collections = conn.query_row("SELECT COUNT(*) FROM collections", [], |r| r.get(0))?;
    stats.seconds = started.elapsed().as_secs_f64();
    stats.finished_at = now();
    Ok(stats)
}

/// Work out the color of every cover AionComics has made but not yet looked at. (A cover's shape is
/// recorded as it's made.)
pub fn cover_colors(conn: &mut Connection, thumbs: &Path) -> Result<usize> {
    let todo: Vec<i64> = conn
        .prepare("SELECT id FROM comics WHERE cover_color IS NULL")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut done = 0;
    for chunk in todo.chunks(250) {
        let found: Vec<(i64, String)> = chunk
            .iter()
            .filter_map(|id| {
                let bytes = std::fs::read(thumbs.join(format!("{id}.jpg"))).ok()?;
                Some((*id, crate::archive::cover_color(&bytes).ok()?))
            })
            .collect();
        let tx = conn.transaction()?;
        for (id, color) in &found {
            crate::db::set_cover_color(&tx, *id, color)?;
        }
        tx.commit()?;
        done += found.len();
    }
    Ok(done)
}

/// Natural order within each series: root files first, then each section.
fn assign_sort_keys(conn: &Connection) -> Result<()> {
    let mut st = conn.prepare("SELECT id, series_id, section, file_name, sort_key FROM comics")?;
    let mut rows: Vec<(i64, i64, String, String, i64)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
        .collect::<rusqlite::Result<_>>()?;
    rows.sort_by(|a, b| {
        a.1.cmp(&b.1)
            .then_with(|| a.2.is_empty().cmp(&b.2.is_empty()).reverse())
            .then_with(|| natord::compare_ignore_case(&a.2, &b.2))
            .then_with(|| natord::compare_ignore_case(&a.3, &b.3))
    });
    let mut up = conn.prepare("UPDATE comics SET sort_key=?2 WHERE id=?1")?;
    for (i, r) in rows.iter().enumerate() {
        let key = i as i64;
        if r.4 != key {
            up.execute(params![r.0, key])?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issue_and_chapter_names() {
        use crate::intake::series_guess;
        for (file, title, label) in [
            ("Batman_001_(2016)_[Digital].cbz","Batman","#1"),
            ("Batman #12.5.cbz","Batman","#12.5"),
            ("Batman 001 of 052.cbz","Batman","#1"),
            ("Berserk v03 c021.cbz","Berserk","Ch. 21"),
            ("One Piece - Ch. 1050.cbz","One Piece","Ch. 1050"),
            ("Batman (2016) 001.cbz","Batman (2016)","#1"),
            ("Spider-Man 2099 001.cbz","Spider-Man 2099","#1"),
            ("001 - The Beginning.cbz","001","#1"),
        ] {
            assert_eq!(series_guess(file), title, "{file}");
            let series = if title=="001" { "Saga" } else { title };
            assert_eq!(label_for(file, series, false),label,"{file}");
        }
        assert_eq!(crate::editions::kind(true,"Vol 01","Chapter 001.cbz",0),"chapter");
        assert_eq!(crate::editions::number("chapter","Berserk v03 c021.cbz","Berserk"),Some(21.0));
    }

    #[test]
    fn labels() {
        assert_eq!(
            label_for("A Certain Scientific Accelerator v01 (F2) (2015) (Digital) (DigitalMangaFan).cbz", "A Certain Scientific Accelerator", true),
            "Vol. 1"
        );
        assert_eq!(
            label_for("All Star Batman & Robin, The Boy Wonder 001 (2005) (digital) (Minutemen-PhD).cbr", "All Star Batman & Robin, The Boy Wonder", false),
            "#1"
        );
        assert_eq!(label_for("Doctor Strange - The Oath.cbr", "Doctor Strange - The Oath", false), "Doctor Strange - The Oath");
        assert_eq!(label_for("Saga 054 (2018).cbz", "Saga", false), "#54");
        assert_eq!(label_for("Ben 10 004 (2026) (digital) (Pyrate-DCP).cbz", "Ben 10", false), "#4");
        assert_eq!(label_for("Marvel 1985 (2009) (Digital) (Asgard-Empire).cbz", "Marvel 1985", false), "Marvel 1985");
        assert_eq!(
            label_for("Hellboy and the B.P.R.D.- 1952 - 1954 (2021) (digital).cbz", "Hellboy and the B.P.R.D. - 1952 – 1954", false),
            "Hellboy and the B.P.R.D.- 1952 - 1954"
        );
    }
}

#[cfg(test)]
mod layouts {
    use super::*;

    fn sorted(paths: &[&str], layout: Layout) -> Vec<(String, String, String, String)> {
        let raw = paths
            .iter()
            .map(|p| Raw { parts: p.split('/').map(str::to_string).collect(), size: 1, mtime: 1 })
            .collect();
        lay_out(raw, "Comics", layout).into_iter().map(|f| (f.collection, f.series, f.series_rel, f.section)).collect()
    }
    fn row(c: &str, s: &str, r: &str, x: &str) -> (String, String, String, String) {
        (c.into(), s.into(), r.into(), x.into())
    }

    #[test]
    fn legacy_layout_keeps_nested_paths_and_runs_distinct() {
        let paths = [
            "DC/Batman/Batman (2011)/Issues/001.cbz",
            "DC/Batman/Batman (2016)/001.cbz",
            "Manga/Completed/Berserk/Vol 01/Chapter 001.cbz",
            "Saga/Issues/001.cbz",
            "Saga/Annuals/001.cbz",
            "Indie/Saga (2012)/001.cbz",
            "Indie/Saga (2022)/001.cbz",
        ];
        let got = sorted(&paths, Layout::Auto);
        assert_eq!(got[0], row("DC", "Batman", "DC/Batman", "Batman (2011) / Issues"));
        assert_eq!(got[1], row("DC", "Batman", "DC/Batman", "Batman (2016)"));
        assert_eq!(got[2], row("Manga", "Completed", "Manga/Completed", "Berserk / Vol 01"));
        assert_eq!(got[3], row("Saga", "Issues", "Saga/Issues", ""));
        assert_eq!(got[4], row("Saga", "Annuals", "Saga/Annuals", ""));
        assert_ne!(got[5].2, got[6].2);
        assert_eq!(sorted(&paths, Layout::Series)[4], row("Comics", "Saga", "Saga", "Annuals"));
    }

    #[test]
    fn libraries_as_always() {
        let got = sorted(&["DC/Absolute Batman/Absolute Batman 001.cbz", "DC/Saga/Vol 1/Saga 001.cbz"], Layout::Auto);
        assert_eq!(got[0], row("DC", "Absolute Batman", "DC/Absolute Batman", ""));
        assert_eq!(got[1], row("DC", "Saga", "DC/Saga", "Vol 1"));
    }

    #[test]
    fn a_folder_per_series() {
        let books = ["Saga/Saga 001.cbz", "Saga/Saga 002.cbz", "Vinland Saga/v01.cbz", "Batman/Batman - Year One.cbz", "Hulk (2008)/Hulk 001.cbz", "Bone/Vol 1/01.cbz", "Bone/Vol 2/01.cbz"];
        let got = sorted(&books, Layout::Auto);
        assert_eq!(got[0], row("Comics", "Saga", "Saga", ""));
        assert_eq!(got[1], row("Comics", "Saga", "Saga", ""));
        assert_eq!(got[2], row("Comics", "Vinland Saga", "Vinland Saga", ""));
        assert_eq!(got[3], row("Comics", "Batman", "Batman", ""));
        assert_eq!(got[4], row("Comics", "Hulk (2008)", "Hulk (2008)", ""));
        assert_eq!(got[5], row("Comics", "Bone", "Bone", "Vol 1"));
    }

    #[test]
    fn loose_in_the_comics_folder() {
        let got = sorted(&["Saga 001.cbz", "Saga 002.cbz", "Maus.cbz", "Bone/Bone 001.cbz", "Bone 002.cbz"], Layout::Auto);
        assert_eq!(got[0], row("Comics", "Saga", "Saga", ""));
        assert_eq!(got[1], row("Comics", "Saga", "Saga", ""));
        assert_eq!(got[2], row("Comics", "Maus", "Maus.cbz", ""));
        assert_eq!(got[3], row("Comics", "Bone", "Bone", ""));
        assert_eq!(got[4], row("Comics", "Bone", "Bone", ""), "joins the series folder beside it");
    }

    #[test]
    fn loose_in_a_library() {
        let got = sorted(&["Marvel/Saga 001.cbz", "Marvel/Saga 002.cbz", "Marvel/Hulk 001.cbz", "Marvel/Thor/Thor 001.cbz", "Marvel/Thor 002.cbz"], Layout::Auto);
        assert_eq!(got[0], row("Marvel", "Saga", "Marvel/Saga", ""));
        assert_eq!(got[1], row("Marvel", "Saga", "Marvel/Saga", ""));
        assert_eq!(got[2], row("Marvel", "Hulk 001", "Marvel/Hulk 001.cbz", ""));
        assert_eq!(got[4], row("Marvel", "Thor", "Marvel/Thor", ""));
    }

    #[test]
    fn your_call_beats_the_guess() {
        let books = ["Saga/Saga 001.cbz", "Marvel/Thor/Thor 001.cbz"];
        assert_eq!(sorted(&books, Layout::Libraries)[0], row("Saga", "Saga 001", "Saga/Saga 001.cbz", ""));
        assert_eq!(sorted(&books, Layout::Series)[1], row("Comics", "Marvel", "Marvel", "Thor"));
    }

    #[test]
    fn mixed_and_named_like_the_folder() {
        let got = sorted(&["Saga/Saga 001.cbz", "Marvel/Thor/Thor 001.cbz", "Comics/Thor/Thor 001.cbz"], Layout::Auto);
        assert_eq!(got[0], row("Comics (main folder)", "Saga", "Saga", ""));
        assert_eq!(got[1], row("Marvel", "Thor", "Marvel/Thor", ""));
        assert_eq!(got[2], row("Comics", "Thor", "Comics/Thor", ""));
    }

    #[test]
    fn a_library_remembers_how_it_reads() {
        let base = std::env::temp_dir().join(format!("aion-remembers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("Comics");
        std::fs::create_dir_all(root.join("Shonen/Bleach")).unwrap();
        std::fs::write(root.join("Shonen/Bleach/Bleach 001.cbz"), b"PK").unwrap();
        let mut conn = crate::db::open(&base.join("t.db")).unwrap();
        scan(&mut conn, &root).unwrap();
        let reads = |c: &Connection, file: &str| {
            let (id, manga): (i64, bool) = c
                .query_row(
                    "SELECT c.id, COALESCE(COALESCE(s.reading, col.reading)='manga', col.is_manga) FROM comics c
                     JOIN series s ON s.id=c.series_id JOIN collections col ON col.id=s.collection_id WHERE c.file_name=?1",
                    [file],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap();
            let f = crate::db::reading_facts(c, id).unwrap();
            crate::db::reads_as(f.said.as_deref(), false, manga)
        };
        let label = |c: &Connection, file: &str| -> String {
            c.query_row("SELECT label FROM comics WHERE file_name=?1", [file], |r| r.get(0)).unwrap()
        };
        assert_eq!(reads(&conn, "Bleach 001.cbz"), (false, false));
        assert_eq!(label(&conn, "Bleach 001.cbz"), "#1");

        let shonen: i64 = conn.query_row("SELECT id FROM collections WHERE name='Shonen'", [], |r| r.get(0)).unwrap();
        crate::db::set_library_reading(&conn, shonen, Some("manga")).unwrap();
        scan(&mut conn, &root).unwrap();
        assert_eq!(reads(&conn, "Bleach 001.cbz"), (true, false));

        // A series added afterward follows it, labels too, and it survives more scans.
        std::fs::create_dir_all(root.join("Shonen/Naruto")).unwrap();
        std::fs::write(root.join("Shonen/Naruto/Naruto v01.cbz"), b"PK").unwrap();
        scan(&mut conn, &root).unwrap();
        scan(&mut conn, &root).unwrap();
        assert_eq!(reads(&conn, "Naruto v01.cbz"), (true, false), "added later");
        assert!(label(&conn, "Naruto v01.cbz").starts_with("Vol"), "{}", label(&conn, "Naruto v01.cbz"));

        // One series can still differ, until the library is told again.
        let naruto: i64 = conn.query_row("SELECT id FROM series WHERE rel_path='Shonen/Naruto'", [], |r| r.get(0)).unwrap();
        crate::db::set_series_reading(&conn, naruto, Some("webtoon")).unwrap();
        assert_eq!(reads(&conn, "Naruto v01.cbz"), (false, true));
        assert_eq!(reads(&conn, "Bleach 001.cbz"), (true, false));
        crate::db::set_library_reading(&conn, shonen, None).unwrap();
        assert_eq!(reads(&conn, "Naruto v01.cbz"), (false, false));
        assert_eq!(reads(&conn, "Bleach 001.cbz"), (false, false));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn noop_rescan_performs_zero_db_writes() {
        let base = std::env::temp_dir().join(format!("aion-noop-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("Comics");
        std::fs::create_dir_all(root.join("DC/Batman")).unwrap();
        std::fs::write(root.join("DC/Batman/Batman 001.cbz"), b"PK1").unwrap();
        std::fs::write(root.join("DC/Batman/Batman 002.cbz"), b"PK2").unwrap();
        let mut conn = crate::db::open(&base.join("t.db")).unwrap();
        scan(&mut conn, &root).unwrap();
        let before = conn.total_changes();
        let stats = scan(&mut conn, &root).unwrap();
        assert_eq!(conn.total_changes() - before, 0, "unchanged rescan should do 0 DB writes");
        assert_eq!((stats.comics, stats.series, stats.collections, stats.added, stats.removed), (2, 1, 1, 0, 0));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn empty_folders_are_libraries_waiting() {
        let base = std::env::temp_dir().join(format!("aion-empties-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("Comics");
        std::fs::create_dir_all(root.join("Favorites")).unwrap();
        std::fs::create_dir_all(root.join(".hidden")).unwrap();
        std::fs::create_dir_all(root.join("Marvel/Thor")).unwrap();
        std::fs::write(root.join("Marvel/Thor/Thor 001.cbz"), b"PK").unwrap();
        let mut conn = crate::db::open(&base.join("t.db")).unwrap();
        let names = |c: &Connection| -> Vec<String> {
            c.prepare("SELECT name FROM collections ORDER BY name").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
        };
        scan(&mut conn, &root).unwrap();
        assert_eq!(names(&conn), ["Favorites", "Marvel"]);
        std::fs::remove_dir_all(root.join("Favorites")).unwrap();
        scan(&mut conn, &root).unwrap();
        assert_eq!(names(&conn), ["Marvel"], "and go when the folder does");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Your real library, scanned into a copy of your database by these rules: every library, series,
    /// book and reading position must come out as it went in. Nothing real is written.
    /// `cargo test --lib real_layout -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_layout_changes_nothing() {
        let real = Path::new(&std::env::var("APPDATA").unwrap()).join("com.aion.comics").join("library.db");
        let copy = std::env::temp_dir().join("aion-real-layout.db");
        let _ = std::fs::remove_file(&copy);
        Connection::open_with_flags(&real, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap()
            .execute("VACUUM INTO ?1", [copy.to_string_lossy()])
            .unwrap();
        let mut conn = crate::db::open(&copy).unwrap();
        let rows = |c: &Connection, sql: &str| -> Vec<String> {
            let mut st = c.prepare(sql).unwrap();
            let n = st.column_count();
            let mut got: Vec<String> = st
                .query_map([], |r| {
                    let cell = |i| match r.get_ref(i).unwrap() {
                        rusqlite::types::ValueRef::Text(t) => String::from_utf8_lossy(t).into_owned(),
                        other => format!("{other:?}"),
                    };
                    Ok((0..n).map(cell).collect::<Vec<_>>().join(" | "))
                })
                .unwrap()
                .map(Result::unwrap)
                .collect();
            got.sort();
            got
        };
        // PDFs and EPUBs read now: those may be new. Everything that was here must still be.
        let newly_read = |r: &&String| r.contains(".pdf") || r.contains(".epub") || r.contains("Zelda Encyclopedia") || r.contains("Field Guide");
        const SQL: [&str; 3] = [
            "SELECT id, name, is_manga FROM collections",
            "SELECT id, collection_id, trim(name), rel_path FROM series",
            "SELECT id, series_id, section, rel_path, file_name, label, read, current_page, last_read_at FROM comics",
        ];
        let before: Vec<_> = SQL.iter().map(|q| rows(&conn, q)).collect();
        let stats = scan(&mut conn, Path::new(r"H:\Comics")).unwrap();
        println!("{} libraries, {} series, {} books", stats.collections, stats.series, stats.comics);
        for (q, was) in SQL.iter().zip(&before) {
            let now = rows(&conn, q);
            let gone: Vec<_> = was.iter().filter(|r| !now.contains(r)).take(20).collect();
            let new: Vec<_> = now.iter().filter(|r| !was.contains(r) && !newly_read(r)).take(20).collect();
            println!("{q}\n  {} rows; {} gone, {} new", now.len(), gone.len(), new.len());
            assert!(gone.is_empty() && new.is_empty(), "gone: {gone:#?}\nnew: {new:#?}");
        }
        let at_top: i64 = conn.query_row("SELECT COUNT(*) FROM collections WHERE at_top<>0", [], |r| r.get(0)).unwrap();
        assert_eq!(at_top, 0);
    }
}

#[cfg(test)]
mod found_by_hunting {
    use super::*;

    fn fresh(name: &str) -> (std::path::PathBuf, std::path::PathBuf, Connection) {
        let base = std::env::temp_dir().join(format!("aion-hunt-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("Comics");
        std::fs::create_dir_all(&root).unwrap();
        let conn = crate::db::open(&base.join("t.db")).unwrap();
        (base, root, conn)
    }
    fn put(root: &Path, rel: &str, bytes: usize) {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, vec![b'P'; bytes]).unwrap();
    }
    fn count(c: &Connection, sql: &str) -> i64 {
        c.query_row(sql, [], |r| r.get(0)).unwrap()
    }

    fn apply(conn: &mut Connection, root: &Path, rules: Rules) -> ScanStats {
        let check = organization::preview(conn, root, Layout::Auto, Some(rules.clone())).unwrap();
        scan_with(conn, root, Layout::Auto, Some(rules), Some(&check.token)).unwrap()
    }

    #[test]
    fn review_is_read_only_and_changes_are_repeatable() {
        let (base, root, mut conn) = fresh("review");
        for f in ["DC/Batman/Batman (2011)/Issues/001.cbz", "DC/Batman/Batman (2016)/001.cbz",
            "Manga/Completed/Berserk/Vol 01/Chapter 001.cbz", "Manga/Ongoing/One Piece/Ch. 1050.cbz",
            "Saga/Issues/001.cbz", "Saga/Annuals/001.cbz"] { put(&root,f,8); }
        scan(&mut conn,&root).unwrap();
        conn.execute("UPDATE comics SET current_page=5", []).unwrap();
        let id = count(&conn,"SELECT id FROM comics WHERE rel_path LIKE '%Berserk%'");
        let series = count(&conn,"SELECT series_id FROM comics WHERE rel_path LIKE '%Berserk%'");
        crate::db::toggle_bookmark(&conn,id,3,1).unwrap();
        let before = conn.total_changes();
        let preview = organization::preview(&conn,&root,Layout::Auto,None).unwrap();
        assert_eq!(conn.total_changes(),before);
        assert!(Rules::read(&conn).unwrap().is_none());
        put(&root,"Maus.cbz",5);
        assert!(scan_with(&mut conn,&root,Layout::Auto,Some(Rules::default()),Some(&preview.token)).is_err());
        assert!(Rules::read(&conn).unwrap().is_none());
        let stats = apply(&mut conn,&root,Rules::default());
        assert_eq!((stats.collections,stats.series,stats.comics),(3,6,7));
        assert_eq!(count(&conn,"SELECT COUNT(*) FROM series WHERE name LIKE 'Batman (%'"),2);
        assert_eq!(count(&conn,"SELECT COUNT(*) FROM comics WHERE section IN ('Issues','Annuals')"),3);
        assert_eq!(count(&conn,"SELECT id FROM series WHERE name='Berserk'"),series);
        assert_eq!(count(&conn,"SELECT COUNT(*) FROM comics WHERE current_page=5"),6);
        assert_eq!(crate::db::bookmarks(&conn,id).unwrap().len(),1);
        let manga = count(&conn,"SELECT id FROM collections WHERE name='Manga'");
        assert!(crate::db::collection_view(&conn,manga).unwrap().series.iter().any(|s| s.name=="Berserk" && s.group=="Completed"));
        let before = conn.total_changes();
        scan(&mut conn,&root).unwrap();
        assert_eq!(conn.total_changes(),before);
        let mut rules = Rules::default();
        rules.0.insert("DC/Batman".into(),organization::Role::Series);
        rules.0.insert("Manga".into(),organization::Role::Ignore);
        assert_eq!(apply(&mut conn,&root,rules).comics,5);
        assert_eq!(count(&conn,"SELECT COUNT(*) FROM series WHERE name='Batman'"),1);
        assert_eq!(count(&conn,"SELECT COUNT(*) FROM missing WHERE reason='ignored'"),2);
        assert_eq!(apply(&mut conn,&root,Rules::default()).back,2);
        assert_eq!(count(&conn,"SELECT id FROM comics WHERE rel_path LIKE '%Berserk%' AND current_page=5"),id);
        assert_eq!(crate::db::bookmarks(&conn,id).unwrap().len(),1);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn nested_groups_and_imports_respect_the_run() {
        let (base, root, mut conn) = fresh("nested-import");
        for file in ["Comics/Marvel/X-Men/Uncanny X-Men/Issues/001.cbz",
            "DC/Batman/Batman (2011)/001.cbz", "DC/Batman/Batman (2016)/001.cbz",
            "DC/Batman/Batman (2016)/Annuals/001.cbz", "DC/Batman/Batman (2016)/Issues/002.cbz"] {
            put(&root,file,8);
        }
        apply(&mut conn,&root,Rules::default());
        assert_eq!(count(&conn,"SELECT COUNT(*) FROM series WHERE name='Uncanny X-Men'"),1);
        let dropped = base.join("Drop");
        put(&dropped, "Batman 003.cbz", 12);
        put(&dropped, "Batman (2016) Annual 003.cbz", 12);
        put(&dropped, "Batman/Issues/004.cbz", 12);
        let drop = |name: &str| {
            let source = dropped.join(name).to_string_lossy().to_string();
            let found = crate::intake::gather_all(&[source],&root);
            crate::intake::plan(&conn,&root,found,None,None,None).unwrap().remove(0)
        };
        assert_eq!(drop("Batman 003.cbz").status,"no-place");
        assert_eq!(drop("Batman (2016) Annual 003.cbz").folder.as_deref(),Some("DC/Batman/Batman (2016)/Annuals"));
        assert_eq!(drop("Batman").guess,"Batman");
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn nested_overrides_keep_unrelated_books_out_of_folder_actions() {
        let (base, root, mut conn) = fresh("shared-series");
        put(&root,"DC/Saga/Saga 001.cbz",8);
        put(&root,"DC/Saga/Extras/Other 001.cbz",8);
        let mut rules = Rules::default();
        rules.0.insert("DC/Saga".into(), organization::Role::Series);
        rules.0.insert("DC/Saga/Extras".into(), organization::Role::Series);
        apply(&mut conn,&root,rules);
        let id = count(&conn,"SELECT id FROM series WHERE name='Saga'");
        assert!(!crate::removal::exclusive(&conn,"DC/Saga",id).unwrap());
        let selected = crate::removal::find(&conn,&root,&crate::removal::Target::Series(id)).unwrap();
        assert_eq!(selected.places,["DC/Saga/Saga 001.cbz"]);
        assert_eq!(selected.books.len(),1);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn a_folder_of_pages_is_a_book_without_packing_it() {
        let (base, root, mut conn) = fresh("page-set");
        let rel = "Manga/One Piece/Chapter 001";
        put(&root,&format!("{rel}/10.png"),10);
        put(&root,&format!("{rel}/2.jpg"),2);
        put(&root,"Manga/One Piece/cover.jpg",100);
        put(&root,"Manga/One Piece/folder.jpg",100);
        put(&root,"Art/cover.jpg",10);
        let stats = apply(&mut conn,&root,Rules::default());
        assert_eq!(stats.comics,1);
        assert_eq!(count(&conn,"SELECT COUNT(*) FROM series WHERE name='One Piece'"),1);
        let id = count(&conn,"SELECT id FROM comics WHERE file_name='Chapter 001' AND size=12");
        let archives = crate::archive::Archives::new(&base.join("cache"));
        let path = root.join(rel);
        assert_eq!(archives.listing(id,&path).unwrap().pages,["2.jpg","10.png"]);
        assert_eq!(archives.page(id,&path,0).unwrap().0.len(),2);
        assert_eq!(archives.page(id,&path,1).unwrap().0.len(),10);
        put(&root,&format!("{rel}/03.webp"),3);
        let stats = scan(&mut conn,&root).unwrap();
        assert_eq!(stats.refresh,[id]);
        assert_eq!(count(&conn,"SELECT size FROM comics"),15);
        assert_eq!(crate::files::check_page_folder(&path).unwrap(),15);
        put(&root,&format!("{rel}/notes.txt"),3);
        assert!(crate::files::check_page_folder(&path).is_err());
        let before = conn.total_changes();
        scan(&mut conn,&root).unwrap();
        assert_eq!(conn.total_changes(),before);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn a_new_book_never_takes_a_gone_books_number() {
        let (base, root, mut conn) = fresh("number");
        put(&root, "DC/Saga/Saga 001.cbz", 10);
        put(&root, "DC/Saga/Saga 002.cbz", 20);
        scan(&mut conn, &root).unwrap();
        let old: i64 = conn.query_row("SELECT id FROM comics WHERE file_name='Saga 002.cbz'", [], |r| r.get(0)).unwrap();
        crate::db::toggle_bookmark(&conn, old, 3, 1).unwrap();
        // The newest book goes, then a different one arrives.
        std::fs::remove_file(root.join("DC/Saga/Saga 002.cbz")).unwrap();
        scan(&mut conn, &root).unwrap();
        put(&root, "DC/Maus/Maus.cbz", 30);
        scan(&mut conn, &root).unwrap();
        let new: i64 = conn.query_row("SELECT id FROM comics WHERE file_name='Maus.cbz'", [], |r| r.get(0)).unwrap();
        assert_ne!(new, old, "the new book would get the old one's cover and details");
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM bookmarks"), 1, "kept while it's missing, in case it comes back");
        crate::missing::expire(&conn, now() + crate::missing::KEEP_SECS + 1).unwrap();
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM bookmarks"), 0, "nothing kept once it's forgotten");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_scan_names_the_books_whose_files_changed() {
        let (base, root, mut conn) = fresh("changed");
        for (n, size) in [(1, 10), (2, 20), (3, 30), (4, 40)] {
            put(&root, &format!("DC/Saga/Saga 00{n}.cbz"), size);
        }
        scan(&mut conn, &root).unwrap();
        let id = |c: &Connection, n: i64| count(c, &format!("SELECT id FROM comics WHERE file_name='Saga 00{n}.cbz'"));
        let (replaced, moved, gone) = (id(&conn, 2), id(&conn, 3), id(&conn, 4));
        assert!(scan(&mut conn, &root).unwrap().changed.is_empty());
        // A book added leaves the others alone.
        put(&root, "DC/Saga/Saga 005.cbz", 50);
        let stats = scan(&mut conn, &root).unwrap();
        assert_eq!((stats.added, stats.changed.len()), (1, 0));
        put(&root, "DC/Saga/Saga 002.cbz", 25);
        std::fs::create_dir_all(root.join("DC/Saga/Extras")).unwrap();
        std::fs::rename(root.join("DC/Saga/Saga 003.cbz"), root.join("DC/Saga/Extras/Saga 003.cbz")).unwrap();
        std::fs::remove_file(root.join("DC/Saga/Saga 004.cbz")).unwrap();
        let mut changed = scan(&mut conn, &root).unwrap().changed;
        changed.sort_unstable();
        assert_eq!(changed, [replaced, moved, gone]);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn moving_or_renaming_keeps_your_place() {
        let (base, root, mut conn) = fresh("moved");
        put(&root, "DC/Saga/Saga 001.cbz", 2000);
        put(&root, "DC/Other/Book.cbz", 3 << 20);
        put(&root, "DC/Same/Twin.cbz", 5000);
        put(&root, "DC/Same2/Twin.cbz", 5000);
        scan(&mut conn, &root).unwrap();
        for (file, page) in [("Saga 001.cbz", 7), ("Book.cbz", 9)] {
            conn.execute("UPDATE comics SET current_page=?2, last_read_at=100 WHERE file_name=?1", params![file, page]).unwrap();
        }
        let saga: i64 = conn.query_row("SELECT id FROM comics WHERE file_name='Saga 001.cbz'", [], |r| r.get(0)).unwrap();
        crate::db::toggle_bookmark(&conn, saga, 3, 1).unwrap();

        // A folder renamed in Explorer.
        std::fs::rename(root.join("DC/Saga"), root.join("DC/Saga (2012)")).unwrap();
        // A big file renamed, keeping its size and date.
        std::fs::rename(root.join("DC/Other/Book.cbz"), root.join("DC/Other/Better Name.cbz")).unwrap();
        // Two look-alikes, one moved: can't tell which, so nothing is assumed.
        std::fs::rename(root.join("DC/Same2/Twin.cbz"), root.join("DC/Same/Twin 2.cbz")).unwrap();
        scan(&mut conn, &root).unwrap();

        assert_eq!(count(&conn, "SELECT current_page FROM comics WHERE rel_path='DC/Saga (2012)/Saga 001.cbz'"), 7);
        assert_eq!(count(&conn, "SELECT id FROM comics WHERE rel_path='DC/Saga (2012)/Saga 001.cbz'"), saga, "the same book");
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM bookmarks"), 1);
        assert_eq!(count(&conn, "SELECT current_page FROM comics WHERE file_name='Better Name.cbz'"), 9);
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM series WHERE rel_path='DC/Saga'"), 0);
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM comics"), 4);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_renamed_folder_is_the_same_series_under_its_new_name() {
        let (base, root, mut conn) = fresh("renamed-series");
        for i in 1..4 {
            put(&root, &format!("Marvel/Masterworks - Thor/Thor v0{i}.cbz"), 100 + i);
            put(&root, &format!("Marvel/Hulk/Hulk v0{i}.cbz"), 200 + i);
        }
        scan(&mut conn, &root).unwrap();
        let id = |c: &Connection, name: &str| -> i64 { c.query_row("SELECT id FROM series WHERE name=?1", [name], |r| r.get(0)).unwrap() };
        let (thor, hulk) = (id(&conn, "Masterworks - Thor"), id(&conn, "Hulk"));
        conn.execute("INSERT INTO want_series(series_id, at) VALUES(?1, 5)", [thor]).unwrap();
        conn.execute("UPDATE series SET reading='manga' WHERE id=?1", [thor]).unwrap();

        std::fs::rename(root.join("Marvel/Masterworks - Thor"), root.join("Marvel/Thor - Masterworks")).unwrap();
        scan(&mut conn, &root).unwrap();
        assert_eq!(id(&conn, "Thor - Masterworks"), thor);
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM series"), 2);
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM series WHERE reading='manga'"), 1);
        assert_eq!(count(&conn, "SELECT series_id FROM want_series"), thor);
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM missing_series"), 0);

        // Split over two folders: neither is taken for the old one.
        std::fs::create_dir_all(root.join("Marvel/Hulk B")).unwrap();
        std::fs::rename(root.join("Marvel/Hulk"), root.join("Marvel/Hulk A")).unwrap();
        std::fs::rename(root.join("Marvel/Hulk A/Hulk v03.cbz"), root.join("Marvel/Hulk B/Hulk v03.cbz")).unwrap();
        scan(&mut conn, &root).unwrap();
        assert!(id(&conn, "Hulk A") != hulk && id(&conn, "Hulk B") != hulk);
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM comics"), 6);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_small_look_alike_is_not_a_rename() {
        let (base, root, mut conn) = fresh("alike");
        put(&root, "DC/A/One.cbz", 500);
        scan(&mut conn, &root).unwrap();
        conn.execute("UPDATE comics SET current_page=4 WHERE file_name='One.cbz'", []).unwrap();
        std::fs::remove_file(root.join("DC/A/One.cbz")).unwrap();
        put(&root, "DC/A/Two.cbz", 500);
        scan(&mut conn, &root).unwrap();
        assert_eq!(count(&conn, "SELECT current_page FROM comics WHERE file_name='Two.cbz'"), 0);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn the_recycle_bin_is_not_comics() {
        let (base, root, mut conn) = fresh("bin");
        put(&root, "DC/Saga/Saga 001.cbz", 10);
        put(&root, "$RECYCLE.BIN/S-1-5-21/$R12345.cbz", 10);
        put(&root, "System Volume Information/x.cbz", 10);
        scan(&mut conn, &root).unwrap();
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM comics"), 1);
        let names: Vec<String> = conn.prepare("SELECT name FROM collections").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert_eq!(names, ["DC"]);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn changing_the_comics_folder_really_changes_it() {
        let (base, root, mut conn) = fresh("change");
        for i in 0..40 {
            put(&root, &format!("DC/Saga/Saga {i:03}.cbz"), 100 + i);
        }
        scan(&mut conn, &root).unwrap();
        // Another folder with other books: the old ones aren't "missing", and don't linger.
        let other = base.join("Other");
        put(&other, "Indie/Maus/Maus.cbz", 7);
        crate::db::note_new_root(&conn).unwrap();
        let stats = scan(&mut conn, &other).unwrap();
        assert_eq!(stats.kept_missing, 0);
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM comics"), 1);
        // And an empty one is empty, once you've chosen it.
        let empty = base.join("Empty");
        std::fs::create_dir_all(&empty).unwrap();
        crate::db::note_new_root(&conn).unwrap();
        scan(&mut conn, &empty).unwrap();
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM comics"), 0);
        // The guard is still there for a folder that wasn't changed.
        put(&empty, "DC/A/A.cbz", 9);
        scan(&mut conn, &empty).unwrap();
        std::fs::remove_file(empty.join("DC/A/A.cbz")).unwrap();
        assert!(scan(&mut conn, &empty).is_err(), "a folder gone empty by itself is still refused");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn hiding_every_book_in_a_folder_makes_no_library() {
        let (base, root, mut conn) = fresh("hideall");
        put(&root, "Saga/Saga 001.cbz", 10);
        put(&root, "Marvel/Thor/Thor 001.cbz", 10);
        scan(&mut conn, &root).unwrap();
        let book: i64 = conn.query_row("SELECT id FROM comics WHERE file_name='Saga 001.cbz'", [], |r| r.get(0)).unwrap();
        let found = crate::removal::find(&conn, &root, &crate::removal::Target::Books(vec![book])).unwrap();
        crate::removal::hide(&conn, &found, "Saga #1", 100).unwrap();
        scan(&mut conn, &root).unwrap();
        let names: Vec<String> = conn.prepare("SELECT name FROM collections").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert_eq!(names, ["Marvel"], "the folder isn't an empty library");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn deleting_a_series_last_book_makes_no_library() {
        let (base, root, mut conn) = fresh("lastbook");
        put(&root, "Saga/Saga 001.cbz", 10);
        put(&root, "Marvel/Thor/Thor 001.cbz", 10);
        scan(&mut conn, &root).unwrap();
        let book: i64 = conn.query_row("SELECT id FROM comics WHERE file_name='Saga 001.cbz'", [], |r| r.get(0)).unwrap();
        std::fs::remove_file(root.join("Saga/Saga 001.cbz")).unwrap();
        crate::files::remove_if_empty(&root.join("Saga"));
        crate::missing::set_aside(&conn, &[book], "deleted", now()).unwrap();
        scan(&mut conn, &root).unwrap();
        let names: Vec<String> = conn.prepare("SELECT name FROM collections").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert_eq!(names, ["Marvel"], "its empty folder isn't a new library");
        assert!(!root.join("Saga").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn names_lose_stray_spaces_but_not_their_folders() {
        let (base, root, mut conn) = fresh("spaces");
        // A folder name ending in a space can only be made with a slash after it, on Windows.
        std::fs::create_dir_all(format!("{}/DC/Arrow /", root.display())).unwrap();
        std::fs::write(format!("{}/DC/Arrow /Arrow 001.cbz", root.display()), b"PK").unwrap();
        scan(&mut conn, &root).unwrap();
        let (name, rel): (String, String) = conn.query_row("SELECT name, rel_path FROM series", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((name.as_str(), rel.as_str()), ("Arrow", "DC/Arrow "));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_big_removal_is_quick() {
        let (base, root, mut conn) = fresh("big");
        for i in 0..1500 {
            put(&root, &format!("DC/Saga/Saga {i:04}.cbz"), 10);
        }
        scan(&mut conn, &root).unwrap();
        let dc: i64 = conn.query_row("SELECT id FROM collections WHERE name='DC'", [], |r| r.get(0)).unwrap();
        let found = crate::removal::find(&conn, &root, &crate::removal::Target::Library(dc)).unwrap();
        let started = std::time::Instant::now();
        crate::removal::hide(&conn, &found, "DC", 1).unwrap();
        println!("hid 1500 books in {:?}", started.elapsed());
        assert!(started.elapsed().as_secs_f64() < 3.0, "took {:?}, with the whole app waiting", started.elapsed());
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM comics"), 0);
        let _ = std::fs::remove_dir_all(&base);
    }
}

#[cfg(test)]
mod missing_drive {
    use super::*;

    fn library(dir: &Path, n: usize) {
        let series = dir.join("Manga").join("Test Series");
        std::fs::create_dir_all(&series).unwrap();
        for i in 1..=n {
            std::fs::write(series.join(format!("Test Series v{i:02}.cbz")), b"PK").unwrap();
        }
    }

    #[test]
    fn never_empties_the_library() {
        let base = std::env::temp_dir().join(format!("aion-scan-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("Comics");
        library(&root, 40);
        let mut conn = crate::db::open(&base.join("t.db")).unwrap();
        assert_eq!(scan(&mut conn, &root).unwrap().comics, 40);

        // The drive is gone: the scan refuses and nothing changes.
        std::fs::rename(&root, base.join("Unplugged")).unwrap();
        assert!(scan(&mut conn, &root).is_err());
        let count = |c: &Connection| c.query_row("SELECT COUNT(*) FROM comics", [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!(count(&conn), 40);

        // The folder is there but empty (drive not mounted yet): also refused.
        std::fs::create_dir_all(&root).unwrap();
        assert!(scan(&mut conn, &root).is_err());
        assert_eq!(count(&conn), 40);

        // Half the books vanish at once: kept, and reported.
        std::fs::remove_dir_all(&root).unwrap();
        library(&root, 20);
        let stats = scan(&mut conn, &root).unwrap();
        assert_eq!((stats.removed, stats.kept_missing, count(&conn)), (0, 20, 40));

        // A few really deleted: removed as usual.
        std::fs::remove_dir_all(&root).unwrap();
        library(&root, 38);
        let stats = scan(&mut conn, &root).unwrap();
        assert_eq!((stats.removed, count(&conn)), (2, 38));
        let _ = std::fs::remove_dir_all(&base);
    }
}
