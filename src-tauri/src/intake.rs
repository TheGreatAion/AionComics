//! How comics get into the library: watching the comics folder for files added outside the app,
//! and copying comic files dropped onto the window into the right folder.
//!
//! Dropping is the one time AionComics writes to the comics folder, and only ever adds: files are
//! copied under their own names (the originals stay where they were), and nothing there is
//! overwritten, renamed, moved or deleted. How a book is called in the app comes from its
//! metadata, never from changing the file.

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, LazyLock};

use anyhow::{bail, Result};
use regex::Regex;
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::archive::EXTENSIONS;

pub(crate) fn is_comic(p: &Path) -> bool {
    p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).is_some_and(|e| EXTENSIONS.contains(&e.as_str()))
}

// ---------- watching ----------

/// When something in the comics folder last changed (ms since the epoch), 0 when nothing has.
pub struct Changes(AtomicI64);

impl Changes {
    pub fn new() -> Arc<Self> {
        Arc::new(Changes(AtomicI64::new(0)))
    }
    pub fn touch(&self) {
        self.0.store(now_ms(), Ordering::SeqCst);
    }
    /// True once, when changes have been quiet for `quiet_ms` (a copy in progress keeps changing).
    pub fn settled(&self, quiet_ms: i64) -> bool {
        let t = self.0.load(Ordering::SeqCst);
        t > 0 && now_ms() - t >= quiet_ms && self.0.compare_exchange(t, 0, Ordering::SeqCst, Ordering::SeqCst).is_ok()
    }
    /// Changes seen and not yet looked into.
    pub fn pending(&self) -> bool {
        self.0.load(Ordering::SeqCst) > 0
    }
    /// Forget the changes so far, for a scan that's about to find them. True when there were any.
    pub fn take(&self) -> bool {
        self.0.swap(0, Ordering::SeqCst) > 0
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// Watch `root` for comics (and folders) appearing, disappearing or being renamed. Hidden folders
/// such as YACReader's `.yacreaderlibrary` are ignored. Dropping the returned watcher stops it.
pub fn watch(root: &Path, changes: Arc<Changes>) -> Result<notify::RecommendedWatcher> {
    use notify::{EventKind, RecursiveMode, Watcher};
    let base = root.to_path_buf();
    let mut w = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        let Ok(ev) = res else { return };
        if matches!(ev.kind, EventKind::Access(_)) {
            return;
        }
        let relevant = ev.paths.iter().any(|p| {
            let hidden = p.strip_prefix(&base).ok().is_some_and(|r| r.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.')));
            // A folder has no extension; comic files have theirs.
            !hidden && (is_comic(p) || p.extension().is_none() || p.file_name().is_some_and(|n| crate::archive::is_image(&n.to_string_lossy())))
        });
        if relevant {
            changes.touch();
        }
    })?;
    w.watch(root, RecursiveMode::Recursive)?;
    Ok(w)
}

/// The names in the comics folder and in the folders at its top, as one number: a series folder
/// added, renamed or deleted changes it. Only names are read, so it's quick on a big library. `None`
/// when they can't all be read (the drive's away).
pub fn names_stamp(root: &Path) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    fn add(dir: &Path, deeper: bool, stamp: &mut u64) -> std::io::Result<()> {
        for e in std::fs::read_dir(dir)? {
            let e = e?;
            if crate::scan::not_comics(&e.file_name().to_string_lossy()) {
                continue;
            }
            let mut h = std::collections::hash_map::DefaultHasher::new();
            e.path().hash(&mut h);
            // The order names are listed in doesn't matter.
            *stamp = stamp.wrapping_add(h.finish());
            if deeper && e.file_type()?.is_dir() {
                add(&e.path(), false, stamp)?;
            }
        }
        Ok(())
    }
    let mut stamp = 0;
    add(root, true, &mut stamp).ok().map(|_| stamp)
}

// ---------- dropping files in ----------

/// Where one book's bytes come from.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Source {
    /// A comic file, copied as it is.
    File(PathBuf),
    /// A comic file inside a .zip of several, unpacked.
    Zipped { zip: PathBuf, entry: String },
    /// A comic file inside a .rar of several, unpacked.
    Rarred { rar: PathBuf, entry: String },
    /// A comic file inside a .7z of several, unpacked.
    SevenZipped { arc: PathBuf, entry: String },
    /// A folder of loose pages, packed into a .cbz.
    Pages(PathBuf),
    /// A folder of loose pages inside a .zip, .rar or .7z, packed into a .cbz.
    Packed { arc: PathBuf, dir: String },
}

impl Source {
    /// The file or folder on disk it's read from.
    fn path(&self) -> &Path {
        match self {
            Source::File(p)
            | Source::Pages(p)
            | Source::Zipped { zip: p, .. }
            | Source::Rarred { rar: p, .. }
            | Source::SevenZipped { arc: p, .. }
            | Source::Packed { arc: p, .. } => p,
        }
    }
}

/// Where a dropped file will go, worked out before anything is copied.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Placement {
    /// Its place in the plan, for choices made about it.
    pub index: usize,
    pub source: String,
    /// The file or folder that was dropped or picked, that it came from.
    pub origin: String,
    pub file_name: String,
    /// Folder inside the comics folder ("DC/Absolute Batman"), when one could be chosen.
    pub folder: Option<String>,
    /// "add", "exists" (already there), "name-taken" (a different file has that name there; left
    /// alone unless you choose otherwise), "new-series" (a folder will be made), "no-place" (open
    /// a collection first), "not-comic", or "refused" (the comics folder itself, or a whole drive).
    pub status: &'static str,
    /// What's wrong with it ("refused"), or with its name for Windows.
    pub problem: Option<String>,
    /// A name the copy could have instead, when Windows won't take its own.
    pub fixed_name: Option<String>,
    /// The size of the file already there, for a name that's taken.
    pub there_size: Option<u64>,
    /// "copy", "unpack" (out of a .zip or .rar of several books) or "pack" (a folder of pages).
    pub how: &'static str,
    /// How many bytes it takes, when known.
    pub size: u64,
    #[serde(skip)]
    pub from: Option<Source>,
    /// The series its name (or the folder it came in) suggests.
    #[serde(skip)]
    pub guess: String,
    /// The subfolder of its series it goes in ("Issues"), when the series keeps its kind of book in one.
    pub section: Option<String>,
    /// A book the series has already under another name with the same number ("Kingdom v05
    /// (KojoZero Scans).cbz" for "Kingdom v05 (2026) (Digital).cbz"), that this one can replace.
    pub replaces: Option<OldVersion>,
    /// For a book that's already there: the one the library has (see `mark_there`).
    pub there: Option<There>,
}

/// The library's own copy of a book that's already there.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct There {
    /// None until a scan has found it.
    pub id: Option<i64>,
    pub label: Option<String>,
    /// Its place inside the comics folder, spelled as it is there.
    #[serde(skip)]
    pub rel: String,
    /// The new file can take its place. Not one that is itself in the comics folder, the second of
    /// two in a drop that go to the same place, or one Windows won't take the name of.
    pub can_replace: bool,
}

/// A book already in the library that a new one is another version of.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OldVersion {
    pub id: i64,
    pub file_name: String,
    pub size: u64,
}

static NUMBER_TAIL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)[\s_.-]+(?:v(?:ol(?:ume)?)?\.?\s*\d+(?:\.\d+)?|#?\d{1,4}(?:\.\d+)?)(?:[\s_.-]+.*)?$").unwrap()
});

/// A volume marker ("v14", "Vol. 3"): the name ends before it, even when it has a number of its own
/// ("Kaiju No. 8 v14", "Spider-Man 2099 v02").
static VOLUME_TAIL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)[\s_.-]+v(?:ol(?:ume)?)?\.?\s*\d+(?:\.\d+)?(?:[\s_.-]+.*)?$").unwrap());

/// A format word at the end of a series name ("Saga Annual", "The Walking Dead Compendium"): without
/// it, the series the book belongs to, when you have that one.
static FORMAT_TAIL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)[\s_.-]+(?:annuals?|specials?|one[- ]?shots?|compendiums?|omnibus(?:es)?|deluxe(?: edition)?|hardcover|hc|tpb)$").unwrap()
});

/// The series a guessed name belongs to without its format word ("Saga Annual" is Saga's), if it has one.
fn without_format(guess: &str) -> Option<String> {
    let base = FORMAT_TAIL.replace(guess, "").trim().to_string();
    (!base.is_empty() && base != guess).then_some(base)
}

/// Two numbers in a row: the last is the issue, the first part of the name ("Spider-Man 2099 001").
static TWO_NUMBERS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(.*\s\d{1,4})[\s_.-]+#?\d{1,4}(?:[\s_.-]+.*)?$").unwrap());

/// A folder's path in a form Windows won't trim: without a slash on the end, it quietly drops spaces
/// from the end of the last name, and so means, or makes, a different folder.
pub(crate) fn as_folder(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(std::path::MAIN_SEPARATOR_STR);
    s.into()
}

/// The series a file name belongs to: "Absolute Batman 018 (2026) (Digital).cbz" → "Absolute Batman".
pub fn series_guess(file_name: &str) -> String {
    // A run year before the issue is part of the title. A year after the
    // issue usually dates that issue and should not split a run by year.
    static RUN: LazyLock<Regex> = LazyLock::new(|| Regex::new(
        r"(?i)^(.+?)\s*(\((?:19|20)\d\d\))[\s._-]+(?:v(?:ol)?\.?|ch(?:apter)?\.?|#)?\s*\d").unwrap());
    static CHAPTER: LazyLock<Regex> = LazyLock::new(|| Regex::new(
        r"(?i)[\s._-]+(?:ch(?:ap(?:ter)?)?|c|issue|episode|ep)\.?[\s._-]*\d+(?:\.\d+)?\b.*$").unwrap());
    static LEADING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^#?(\d{1,4}(?:\.\d+)?)\s+-\s+").unwrap());
    let stem = crate::scan::stem(file_name).replace('_', " ");
    if let Some(c) = RUN.captures(&stem) {
        return format!("{} {}", c[1].trim(), &c[2]);
    }
    let clean = crate::scan::clean_name(&stem);
    if let Some(c) = LEADING.captures(&clean) { return c[1].to_owned(); }
    let base = CHAPTER.replace(&clean, "");
    if base != clean {
        let title = VOLUME_TAIL.replace(&base, "");
        return title.trim_end_matches([' ', '-', '.']).to_string();
    }
    legacy_guess(file_name)
}

pub(crate) fn legacy_guess(file_name: &str) -> String {
    let stem = Path::new(file_name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let clean = crate::scan::clean_name(&stem.replace('_', " "));
    if let Some(c) = TWO_NUMBERS.captures(&clean) {
        return c[1].trim().to_string();
    }
    let by_volume = VOLUME_TAIL.replace(&clean, "").trim().to_string();
    if !by_volume.is_empty() && by_volume != clean {
        return by_volume;
    }
    let cut = NUMBER_TAIL.replace(&clean, "").trim().to_string();
    if cut.is_empty() { clean } else { cut }
}

static NUMBER_WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:v|vol|volume|ch|chap|chapter|issue|part|book|ep|episode|no|tome|digital)\.?$").unwrap());

/// A guess that names no series: "v01", "Chapter 3", "01".
pub(crate) fn says_nothing(guess: &str) -> bool {
    !guess
        .split(|c: char| !c.is_alphabetic() && c != '.')
        .any(|w| w.chars().filter(|c| c.is_alphabetic()).count() >= 2 && !NUMBER_WORD.is_match(w))
}

pub(crate) fn norm(s: &str) -> String {
    let l = crate::scan::clean_name(s).to_lowercase().replace('&', " and ");
    let w: String = l.chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    let words: Vec<&str> = w.split_whitespace().collect();
    let words = if words.first() == Some(&"the") { &words[1..] } else { &words[..] };
    words.join(" ")
}

pub(crate) fn series_key(s: &str) -> String {
    match crate::scan::year_for(s) {
        Some(year) => format!("{} ({year})", norm(s)),
        None => norm(s),
    }
}

/// A folder name Windows accepts.
pub(crate) fn safe_folder(name: &str) -> String {
    let s: String = name.chars().map(|c| if "<>:\"/\\|?*".contains(c) || c.is_control() { ' ' } else { c }).collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    // A leading dot would hide the folder, and a name of only dots isn't a name.
    let s = s.trim_matches(['.', ' ']).to_string();
    // "CON", "AUX" and the like can't be folders on Windows at all.
    if crate::files::reserved(&s) { format!("{s} (series)") } else { s }
}

/// Folder of a series: its own, or the collection's for a single book sitting there. A single book
/// straight in the comics folder gets a folder for its series when more arrive; it joins them there
/// by name (see `scan::lay_out`).
pub(crate) fn series_folder(rel: &str, root: &Path) -> String {
    if is_comic(Path::new(rel)) || root.join(rel).is_file() {
        rel.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_else(|| safe_folder(&series_guess(rel)))
    } else {
        rel.to_string()
    }
}

/// One book found in what was dropped, and the folder it sat in (the series it likely belongs
/// to when its own name doesn't say).
pub struct Found {
    from: Source,
    source: String,
    file_name: String,
    size: u64,
    hint: Option<String>,
}

fn last_part(path: &str) -> &str {
    path.rsplit(['/', '\\']).find(|p| !p.is_empty()).unwrap_or(path)
}

fn skipped_entry(name: &str) -> bool {
    name.split('/').any(|p| p == "__MACOSX" || p.starts_with('.'))
}

/// Where an archive inside a dropped archive is unpacked to look inside it, and a book inside an
/// archive to make its cover for the review (the app's cache; set when it starts). Unset, archives
/// inside archives are taken as books.
pub static SCRATCH: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// A plain archive (.zip, .rar, .7z), as opposed to a comic (.cbz, .cbr, .cb7): inside a bundle,
/// one may be another bundle.
fn plain_archive(name: &str) -> bool {
    let ext = Path::new(name).extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    matches!(ext.as_str(), "zip" | "rar" | "7z")
}

/// The scratch file of `source`, if it's one made from inside an archive (to be tidied away).
pub fn scratch_file(source: &Source) -> Option<&Path> {
    let p = match source {
        Source::File(p) | Source::Pages(p) => p,
        Source::Zipped { zip: p, .. } | Source::Rarred { rar: p, .. } | Source::SevenZipped { arc: p, .. } | Source::Packed { arc: p, .. } => p,
    };
    SCRATCH.get().filter(|s| p.starts_with(s)).map(|_| p.as_path())
}

/// Let go of scratch files older than a few days: whatever needed them has long been done.
pub fn tidy_scratch() {
    let Some(dir) = SCRATCH.get() else { return };
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3 * 86_400);
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t < old) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// The comic files inside a .zip, .rar or .7z, when it's a bundle of books rather than a book itself:
/// its comic files, a book for each folder of pages, and the books in a bundle inside it (one level
/// down). A book can have a stray PDF or the like among its pages, so one with many more pictures
/// than comic files, and not in folders of their own, is a book.
fn bundled(p: &Path) -> Vec<Found> {
    let shown = p.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    bundled_in(p, &shown, 0)
}

fn bundled_in(p: &Path, shown: &str, depth: usize) -> Vec<Found> {
    let stem = p.file_stem().map(|f| f.to_string_lossy().into_owned());
    let found = |entry: &str, size: u64, from: Source| {
        let (dir, file) = entry.rsplit_once('/').unwrap_or(("", entry));
        Found {
            source: format!("{shown} › {file}"),
            file_name: file.to_string(),
            size,
            hint: if dir.is_empty() { stem.clone() } else { Some(last_part(dir).to_string()) },
            from,
        }
    };
    // Every entry: its name, size, and whether it's a folder.
    let mut entries: Vec<(String, u64)> = Vec::new();
    let kind = crate::archive::detect(p).ok();
    match kind {
        Some(crate::archive::Kind::Zip) => {
            let Ok(z) = crate::archive::open_zip(p) else { return Vec::new() };
            for i in 0..z.len() {
                let Ok(f) = z.by_index_data(i) else { continue };
                if let Ok(name) = f.name().map(|n| n.replace('\\', "/"))
                    && !f.is_dir() {
                    entries.push((name, f.size()));
                }
            }
        }
        Some(crate::archive::Kind::Rar) => {
            let Ok(arc) = unrar::Archive::new(p).open_for_listing() else { return Vec::new() };
            for e in arc.flatten() {
                if e.is_file() {
                    entries.push((e.filename.to_string_lossy().replace('\\', "/"), e.unpacked_size));
                }
            }
        }
        Some(crate::archive::Kind::SevenZ) => {
            let Ok(arc) = sevenz_rust2::Archive::open(p) else { return Vec::new() };
            for e in arc.files.iter().filter(|e| !e.is_directory()) {
                entries.push((e.name().replace('\\', "/"), e.size()));
            }
        }
        _ => return Vec::new(),
    }
    let from = |name: &str| match kind {
        Some(crate::archive::Kind::Rar) => Source::Rarred { rar: p.to_path_buf(), entry: name.to_string() },
        Some(crate::archive::Kind::SevenZ) => Source::SevenZipped { arc: p.to_path_buf(), entry: name.to_string() },
        _ => Source::Zipped { zip: p.to_path_buf(), entry: name.to_string() },
    };
    let mut out = Vec::new();
    // Pictures by the folder they're in.
    let mut folders: std::collections::BTreeMap<String, (usize, u64)> = std::collections::BTreeMap::new();
    for (name, size) in &entries {
        if skipped_entry(name) {
            continue;
        }
        if crate::archive::is_image(name) {
            let dir = name.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default();
            let f = folders.entry(dir).or_default();
            f.0 += 1;
            f.1 += size;
        } else if is_comic(Path::new(name)) {
            // A bundle inside this bundle: its books, if it has any; otherwise it's a book itself.
            if depth == 0 && plain_archive(name)
                && let Some(inner) = look_inside(p, name, *size, from(name), shown) {
                out.extend(inner);
                continue;
            }
            out.push(found(name, *size, from(name)));
        }
    }
    let pictures: usize = folders.values().map(|f| f.0).sum();
    let loose = folders.get("").map_or(0, |f| f.0);
    let page_folders: Vec<(&String, &(usize, u64))> = folders.iter().filter(|(d, f)| !d.is_empty() && f.0 >= 2).collect();
    if loose < 2 && page_folders.len() >= 2 {
        // Folders of pages: a book each, packed into a .cbz.
        let mut names: Vec<(&String, &(usize, u64))> = page_folders;
        names.sort_by(|a, b| natord::compare_ignore_case(a.0, b.0));
        for (dir, (_, size)) in names {
            let name = safe_folder(last_part(dir));
            let parent = dir.rsplit_once('/').map(|(d, _)| last_part(d).to_string());
            out.push(Found {
                source: format!("{shown} › {dir}"),
                file_name: format!("{}.cbz", if name.is_empty() { "Book".into() } else { name }),
                size: *size,
                hint: parent.or_else(|| stem.clone()),
                from: Source::Packed { arc: p.to_path_buf(), dir: dir.clone() },
            });
        }
    } else if pictures > out.len() + 5 {
        // Its own pages: a book, not a bundle.
        return Vec::new();
    }
    out
}

/// The books in an archive inside a bundle, unpacked to the scratch folder to look. None when it
/// isn't a bundle (it's a book), or there's nowhere to unpack it.
fn look_inside(outer: &Path, name: &str, size: u64, from: Source, shown: &str) -> Option<Vec<Found>> {
    let dir = SCRATCH.get()?;
    std::fs::create_dir_all(dir).ok()?;
    let mut h = crc32fast::Hasher::new();
    h.update(outer.to_string_lossy().as_bytes());
    h.update(name.as_bytes());
    h.update(&size.to_le_bytes());
    let tmp = dir.join(format!("{:08x}-{}", h.finalize(), safe_folder(last_part(name))));
    if tmp.metadata().map(|m| m.len()).ok() != Some(size) {
        let part = tmp.with_extension("aion-part");
        write_book(&from, &part, &mut |_| {}).ok()?;
        std::fs::rename(&part, &tmp).ok()?;
    }
    let inner = bundled_in(&tmp, &format!("{shown} › {}", last_part(name)), 1);
    if inner.is_empty() {
        let _ = std::fs::remove_file(&tmp);
        return None;
    }
    Some(inner)
}

/// The first page of a folder of pages inside an archive (for its cover on the review).
pub fn packed_first_page(arc: &Path, dir: &str) -> Result<Vec<u8>> {
    let prefix = if dir.is_empty() { String::new() } else { format!("{dir}/") };
    let wanted = |name: &str| name.strip_prefix(&prefix).is_some_and(|rest| !rest.contains('/') && crate::archive::is_image(rest)) && !skipped_entry(name);
    match crate::archive::detect(arc)? {
        crate::archive::Kind::Zip => {
            let mut z = crate::archive::open_zip(arc)?;
            let first = z
                .file_names()
                .filter_map(|n| n.ok())
                .map(|n| n.replace('\\', "/"))
                .filter(|n| wanted(n))
                .min_by(|a, b| natord::compare_ignore_case(a, b))
                .ok_or_else(|| anyhow::anyhow!("No pages"))?;
            let mut f = crate::archive::zip_entry(&mut z, &first)?;
            let mut buf = Vec::new();
            f.read_to_end(&mut buf)?;
            Ok(buf)
        }
        crate::archive::Kind::Rar => {
            let names: Vec<String> = unrar::Archive::new(arc)
                .open_for_listing()?
                .flatten()
                .map(|e| e.filename.to_string_lossy().replace('\\', "/"))
                .filter(|n| wanted(n))
                .collect();
            let first = names.iter().min_by(|a, b| natord::compare_ignore_case(a, b)).ok_or_else(|| anyhow::anyhow!("No pages"))?;
            let mut a = unrar::Archive::new(arc).open_for_processing()?;
            while let Some(h) = a.read_header()? {
                if h.entry().filename.to_string_lossy().replace('\\', "/") == *first {
                    return Ok(h.read()?.0);
                }
                a = h.skip()?;
            }
            bail!("No pages")
        }
        crate::archive::Kind::SevenZ => {
            let arch = sevenz_rust2::Archive::open(arc)?;
            let first = arch
                .files
                .iter()
                .map(|e| e.name().replace('\\', "/"))
                .filter(|n| wanted(n))
                .min_by(|a, b| natord::compare_ignore_case(a, b))
                .ok_or_else(|| anyhow::anyhow!("No pages"))?;
            Ok(sevenz_rust2::ArchiveReader::open(arc, sevenz_rust2::Password::empty())?.read_file(&first)?)
        }
        _ => bail!("Not an archive"),
    }
}

/// Every book in what was dropped: comic files as they are, the books inside a .zip or .rar of
/// several, and folders (at any depth) holding their comic files or a book's loose pages.
pub fn gather(src: &str) -> Vec<Found> {
    let p = PathBuf::from(src);
    let file = |p: &Path, hint: Option<String>| {
        let inner = bundled(p);
        if !inner.is_empty() {
            return inner;
        }
        vec![Found {
            from: Source::File(p.to_path_buf()),
            source: p.to_string_lossy().into_owned(),
            file_name: p.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default(),
            size: p.metadata().map(|m| m.len()).unwrap_or(0),
            hint,
        }]
    };
    if p.is_file() {
        let folder = p.parent().map(|d| last_part(&d.to_string_lossy()).to_string());
        return if is_comic(&p) { file(&p, folder) } else { Vec::new() };
    }
    if !p.is_dir() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let walk = walkdir::WalkDir::new(&p).sort_by(|a, b| natord::compare_ignore_case(&a.file_name().to_string_lossy(), &b.file_name().to_string_lossy()));
    for e in walk.into_iter().filter_entry(|e| e.depth() == 0 || !e.file_name().to_string_lossy().starts_with('.')).flatten() {
        let here = e.path();
        // The folder it sits in, as long as that's part of what was dropped.
        let parent = || here.ancestors().skip(1).take(e.depth())
            .filter_map(|d| d.file_name()?.to_str())
            .find(|n| !crate::scan::organization::section(n))
            .map(str::to_owned);
        if e.file_type().is_file() {
            if is_comic(here) {
                out.extend(file(here, parent()));
            }
            continue;
        }
        // A folder of pages and nothing else is one book.
        let Ok(items) = std::fs::read_dir(here) else { continue };
        let (mut pages, mut size, mut comics, mut folders) = (0, 0, false, false);
        for i in items.flatten() {
            let n = i.file_name().to_string_lossy().into_owned();
            if i.path().is_file() && crate::archive::is_image(&n) {
                pages += 1;
                size += i.metadata().map(|m| m.len()).unwrap_or(0);
            } else if is_comic(&i.path()) {
                comics = true;
            } else if i.path().is_dir() && !n.starts_with('.') {
                folders = true;
            }
        }
        // A few pictures beside folders ("cover.jpg" and "folder.jpg" in a series folder whose books
        // are in "Issues") are art for the folder, not a book.
        if pages >= 2 && !comics && !(folders && pages < 6) {
            let name = safe_folder(&e.file_name().to_string_lossy());
            out.push(Found {
                from: Source::Pages(here.to_path_buf()),
                source: here.to_string_lossy().into_owned(),
                file_name: format!("{name}.cbz"),
                size,
                hint: parent(),
            });
        }
    }
    out
}

/// Every dropped path with the books in it, looked for before the database is touched: a big folder
/// takes a while, and the app stays usable meanwhile.
pub fn gather_all(paths: &[String], root: &Path) -> Vec<(String, Vec<Found>)> {
    paths.iter().map(|p| (p.clone(), if refused(p, root).is_some() { Vec::new() } else { gather(p) })).collect()
}

/// Why something dropped can't be taken at all: the comics folder itself or a folder that holds it
/// (everything would be "added" to itself), or a whole drive.
pub fn refused(src: &str, root: &Path) -> Option<&'static str> {
    let p = Path::new(src);
    if p.parent().is_none() || p.components().count() <= 1 || (src.len() <= 3 && src.contains(':')) {
        return Some("That's a whole drive. Drop the folders with comics in them instead.");
    }
    let real = std::fs::canonicalize(p).ok()?;
    let root = std::fs::canonicalize(root).ok()?;
    if root.starts_with(&real) {
        return Some("That's your comics folder (or holds it). What's in it is already in your library.");
    }
    None
}

struct Destination {
    collection: String,
    title: String,
    year: Option<String>,
    folder: String,
}

impl Destination {
    fn new(collection: String, name: String, rel: String, root: &Path) -> Self {
        Self { collection, title: norm(&name), year: crate::scan::year_for(&name), folder: series_folder(&rel, root) }
    }
}

/// Prefer a run named in the file or its parent. A bare title can only
/// identify a run when there is a single match across the chosen library.
fn match_folder(known: &[Destination], library: Option<&str>, title: &str, hint: Option<&str>, file: &str) -> Result<Option<String>> {
    let key = norm(title);
    let matches: Vec<_> = known.iter()
        .filter(|s| library.is_none_or(|c| c == s.collection) && s.title == key)
        .collect();
    if matches.is_empty() { return Ok(None); }
    let year = crate::scan::year_for(title)
        .or_else(|| hint.filter(|h| norm(h) == key).and_then(crate::scan::year_for))
        .or_else(|| crate::scan::year_for(file));
    if let Some(year) = &year {
        let mut exact = matches.iter().filter(|s| s.year.as_ref() == Some(year));
        if let Some(hit) = exact.next() && exact.next().is_none() { return Ok(Some(hit.folder.clone())); }
    }
    if matches.len() > 1 { bail!("Several series match {title}. Choose a series for {file}."); }
    let hit = matches[0];
    if crate::scan::year_for(title).is_some() && hit.year != year {
        return Ok(None);
    }
    Ok(Some(hit.folder.clone()))
}

fn match_book(known: &[Destination], library: Option<&str>, title: &str, hint: Option<&str>, file: &str) -> Result<Option<String>> {
    let find = |n| match_folder(known,library,n,hint,file);
    if let Some(found) = find(title)? { return Ok(Some(found)); }
    if let Some(name) = hint && let Some(found) = find(name)? { return Ok(Some(found)); }
    match without_format(title) { Some(name) => find(&name), None => Ok(None) }
}


/// Where each dropped path goes. `series` is the series page you dropped on, `collection` the
/// collection page; with neither, a file goes to the series of the same name anywhere. `name` puts
/// everything for a collection into the one series of that name, whatever the files are called.
pub fn plan(
    conn: &Connection,
    root: &Path,
    found: Vec<(String, Vec<Found>)>,
    series: Option<i64>,
    collection: Option<i64>,
    name: Option<&str>,
) -> Result<Vec<Placement>> {
    let name = name.map(str::trim).filter(|n| !n.is_empty());
    let target_series: Option<String> = match series {
        Some(id) => conn.query_row("SELECT rel_path FROM series WHERE id=?1", [id], |r| r.get(0)).optional()?,
        None => None,
    };
    let chosen: Option<(String, bool)> = match collection {
        Some(id) => conn.query_row("SELECT name, at_top FROM collections WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?,
        None => None,
    };
    let collection_name = chosen.as_ref().map(|c| c.0.clone());
    // A new series' folder: in its library's folder, or straight in the comics folder for the library
    // that has none of its own, or when there are no libraries yet.
    let in_library = |safe: String| match &chosen {
        Some((col, false)) => format!("{col}/{safe}"),
        _ => safe,
    };
    let no_libraries = conn.query_row("SELECT COUNT(*) FROM collections", [], |r| r.get::<_, i64>(0))? == 0;
    let rules = crate::scan::organization::Rules::read(conn)?.unwrap_or_default();
    let pages = page_folders(conn)?;
    // Existing series: (collection, name including run year, folder).
    let mut st = conn.prepare("SELECT col.name, s.name, s.rel_path FROM series s JOIN collections col ON col.id=s.collection_id")?;
    let known: Vec<Destination> = st
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .map(|(c, n, rel)| Destination::new(c,n,rel,root))
        .collect();
    let root_real = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let mut planned = std::collections::HashMap::<PathBuf, u64>::new();
    let mut new_series = std::collections::HashMap::<String, String>::new();
    // Per-series snapshot cached across dropped books so dropping 100 issues queries each series once.
    let mut series_cache = std::collections::HashMap::<String, Option<SeriesSnapshot>>::new();
    // Books already paired with a new version in this drop.
    let mut paired = std::collections::HashSet::<i64>::new();
    let mut out = Vec::new();
    for (src, books) in found {
        if books.is_empty() {
            let file_name = last_part(&src).to_string();
            let why = refused(&src, root);
            out.push(Placement {
                index: out.len(),
                source: src.clone(),
                origin: src.clone(),
                file_name,
                folder: None,
                status: if why.is_some() { "refused" } else { "not-comic" },
                how: "copy",
                size: 0,
                problem: why.map(str::to_string),
                fixed_name: None,
                there_size: None,
                from: None,
                guess: String::new(),
                section: None,
                replaces: None,
                there: None,
            });
            continue;
        }
        for b in books {
            let how = match b.from {
                Source::File(_) => "copy",
                Source::Zipped { .. } | Source::Rarred { .. } | Source::SevenZipped { .. } => "unpack",
                Source::Pages(_) | Source::Packed { .. } => "pack",
            };
            let index = out.len();
            // A name like "v01.cbz" says nothing: the folder it came in names the series.
            let own = series_guess(&b.file_name);
            let guess = match &b.hint {
                Some(h) if says_nothing(&own) && crate::scan::year_for(h).is_some() => h.clone(),
                Some(h) if says_nothing(&own) => crate::scan::clean_name(h),
                _ => own,
            };
            let place = |folder: Option<String>, status| Placement {
                index,
                source: b.source.clone(),
                origin: src.clone(),
                file_name: b.file_name.clone(),
                folder,
                status,
                how,
                size: b.size,
                problem: None,
                fixed_name: None,
                there_size: None,
                from: Some(b.from.clone()),
                guess: guess.clone(),
                section: None,
                replaces: None,
                there: None,
            };
            let same = |c: Option<&str>| match_book(&known, c, &guess, b.hint.as_deref(), &b.file_name);
            let (folder, new) = if let Some(rel) = &target_series {
                (Some(series_folder(rel, root)), false)
            } else if let Some(name) = name.filter(|_| chosen.is_some() || no_libraries) {
                match match_folder(&known, collection_name.as_deref(), name, None, &b.file_name) {
                    Ok(Some(f)) => (Some(f), false),
                    Err(_) => (None, false),
                    Ok(None) => match safe_folder(name) {
                        safe if safe.is_empty() => (None, false),
                        safe => (Some(in_library(safe)), true),
                    },
                }
            } else if chosen.is_some() {
                match same(collection_name.as_deref()) {
                    Err(_) => (None, false),
                    Ok(Some(f)) => (Some(f), false),
                    // A new series this drop already made a folder for, under a name spelled a little
                    // differently ("Vanya - The Lost Warrior" and "Vanya the Lost Warrior"): the same.
                    Ok(None) => {
                        let folder = new_series.entry(series_key(&guess)).or_insert_with(|| in_library(safe_folder(&guess)));
                        (Some(folder.clone()), true)
                    }
                }
            } else {
                match same(None) {
                    Ok(Some(f)) => (Some(f), false),
                    Ok(None) if no_libraries => (Some(new_series.entry(series_key(&guess)).or_insert_with(|| safe_folder(&guess)).clone()), true),
                    _ => (None, false),
                }
            };
            let Some(folder) = folder.filter(|f| !f.is_empty()) else {
                out.push(place(None, "no-place"));
                continue;
            };
            // Into the subfolder its kind of book is kept in ("Issues"), in a series that has one.
            let snap = if new {
                None
            } else {
                series_cache.entry(folder.clone()).or_insert_with(|| load_series_snapshot(conn, &folder)).as_ref()
            };
            let section = snap.and_then(|s| section_for_snap(s, &folder, &b.file_name));
            let old = snap.and_then(|s| old_version_snap(s, &b.file_name, &paired));
            let folder = match &section {
                Some(s) => format!("{folder}/{s}"),
                None => folder,
            };
            if rules.ignored(&folder) || pages.contains(&folder) {
                out.push(place(None, "no-place"));
                continue;
            }
            // Already in the comics folder (dragged from it): nothing to copy.
            let inside = std::fs::canonicalize(b.from.path()).is_ok_and(|p| p.starts_with(&root_real));
            let dest = root.join(&folder).join(&b.file_name);
            // Two books in this drop that would land on the same name: the same file, or the second
            // left out rather than renamed.
            let twin = planned.get(&dest).copied();
            planned.entry(dest.clone()).or_insert(b.size);
            let status = if inside || twin == Some(b.size) {
                "exists"
            } else if twin.is_some() {
                "name-taken"
            } else if dest.exists() {
                let same_size = matches!(b.from, Source::Pages(_) | Source::Packed { .. }) || dest.metadata().map(|m| m.len()).ok() == Some(b.size);
                if same_size { "exists" } else { "name-taken" }
            } else if new && !root.join(&folder).exists() {
                "new-series"
            } else {
                "add"
            };
            let mut p = place(Some(folder), status);
            p.section = section;
            if status == "add" {
                p.replaces = old;
                if let Some(o) = &p.replaces {
                    paired.insert(o.id);
                }
            }
            check_place(&mut p, root);
            out.push(p);
        }
    }
    Ok(out)
}

struct SeriesSnapshot {
    name: String,
    manga: bool,
    rows: Vec<(i64, String, String, String, i64, Option<String>, i64)>,
}

fn load_series_snapshot(conn: &Connection, folder: &str) -> Option<SeriesSnapshot> {
    let (id, name): (i64, String) = conn
        .query_row("SELECT id, name FROM series WHERE rel_path=?1", [folder], |r| Ok((r.get(0)?, r.get(1)?)))
        .ok()?;
    let manga = crate::db::series_is_manga(conn, id).ok()?;
    let mut st = conn
        .prepare_cached(
            "SELECT c.id, c.rel_path, c.section, c.file_name, COALESCE(c.num_pages, 0), o.kind, COALESCE(c.size, 0)
             FROM comics c LEFT JOIN edition_override o ON o.comic_id=c.id WHERE c.series_id=?1",
        )
        .ok()?;
    let rows = st
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)))
        .ok()?
        .filter_map(|r| r.ok())
        .collect();
    Some(SeriesSnapshot { name, manga, rows })
}

/// The subfolder of the series at `folder` a new book `file_name` belongs in: the one named for its
/// kind of book ("Issues" for an issue, "Volumes" or "TPB" for a volume), when the series has just
/// one such folder and none of that kind loose in its own folder. A folder with any other name
/// ("Variant Covers", "Spider-Man Noir v1 (001-004)") is never picked. None: the series' own
/// folder, as for any series without subfolders, or when it isn't clear.
fn section_for(conn: &Connection, folder: &str, file_name: &str) -> Option<String> {
    let snap = load_series_snapshot(conn, folder)?;
    section_for_snap(&snap, folder, file_name)
}

fn section_for_snap(snap: &SeriesSnapshot, folder: &str, file_name: &str) -> Option<String> {
    // Only when its name says what it is: a guess from its size (it isn't opened yet) could put a
    // 400-page book in Specials, and the folder would then call it that for good.
    let want = crate::editions::named_file(snap.manga, file_name, &snap.name)?;
    // Each subfolder ("" for the series' own folder): how many of its books are that kind, of how many.
    let mut places: std::collections::HashMap<String, (usize, usize)> = std::collections::HashMap::new();
    let top = format!("{folder}/");
    for (_, rel, section, file, pages, own, _) in &snap.rows {
        let Some(inside) = rel.strip_prefix(&top) else { continue };
        let sub = inside.rsplit_once('/').map_or("", |(d, _)| d).to_string();
        // By the format it was given, or the one its name says: books of that kind kept loose, even
        // if you've called them something else, keep the new one loose too.
        let named = crate::editions::kind(snap.manga, section, file, *pages);
        let kind = own.as_deref().unwrap_or(named);
        let e = places.entry(sub).or_default();
        e.0 += usize::from(kind == want || named == want);
        e.1 += 1;
    }
    if places.get("").is_some_and(|e| e.0 > 0) {
        return None;
    }
    let named = |sub: &str| crate::editions::named_folder(sub.rsplit('/').next().unwrap_or(sub)) == Some(want);
    let mut fits = places.into_keys().filter(|sub| !sub.is_empty() && named(sub));
    match (fits.next(), fits.next()) {
        (Some(sub), None) => Some(sub),
        _ => None,
    }
}

/// The book in the series at `folder` that a new `file_name` is another version of: the same format
/// and number ("v05" and "v05"), only when its name says both for certain and exactly one book has
/// them. `taken`: books already paired with another new one in this drop.
fn old_version(conn: &Connection, folder: &str, file_name: &str, taken: &std::collections::HashSet<i64>) -> Option<OldVersion> {
    let snap = load_series_snapshot(conn, folder)?;
    old_version_snap(&snap, file_name, taken)
}

fn old_version_snap(snap: &SeriesSnapshot, file_name: &str, taken: &std::collections::HashSet<i64>) -> Option<OldVersion> {
    let want = crate::editions::named_file(snap.manga, file_name, &snap.name)?;
    let n = crate::editions::number(want, file_name, &snap.name)?;
    let mut same = snap.rows.iter().filter(|(_, _, section, file, pages, own, _)| {
        let k = own.as_deref().unwrap_or_else(|| crate::editions::kind(snap.manga, section, file, *pages));
        is_comic(Path::new(file)) && k == want && !file.eq_ignore_ascii_case(file_name) && crate::editions::number(k, file, &snap.name) == Some(n)
    });
    match (same.next(), same.next()) {
        (Some((id, _, _, file_name, _, _, size)), None) if !taken.contains(id) => {
            Some(OldVersion { id: *id, file_name: file_name.clone(), size: (*size).max(0) as u64 })
        }
        _ => None,
    }
}

/// Adding a file to a book made of loose pages would turn it into a
/// mixed directory on the next scan. Keep the page set intact.
pub(crate) fn page_folders(conn: &Connection) -> Result<std::collections::HashSet<String>> {
    let mut st = conn.prepare("SELECT rel_path FROM comics WHERE mtime<0")?;
    Ok(st.query_map([], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?)
}

/// A placement's name checked against what Windows takes, and what's there already noted.
fn check_place(p: &mut Placement, root: &Path) {
    let Some(folder) = &p.folder else { return };
    let dir = root.join(folder);
    let room = files_room(&dir);
    if let Some((why, fixed)) = crate::files::bad_name(&p.file_name, room) {
        p.problem = Some(why.to_string());
        p.fixed_name = Some(fixed);
    }
    if p.status == "name-taken" {
        p.there_size = dir.join(&p.file_name).metadata().map(|m| m.len()).ok();
    }
}

/// Finds the library's own copy of each book of a plan that's already there, so it can be shown and
/// replaced (by a good copy of a damaged file, say).
pub fn mark_there(conn: &Connection, root: &Path, places: &mut [Placement]) -> Result<()> {
    let root_real = std::fs::canonicalize(root).ok();
    let mut seen = std::collections::HashSet::new();
    for p in places.iter_mut() {
        p.there = None;
        let (Some(folder), Some(from)) = (&p.folder, &p.from) else { continue };
        let rel = format!("{folder}/{}", p.file_name);
        let first = seen.insert(rel.to_lowercase());
        if p.status != "exists" {
            continue;
        }
        let find = |sql: &str| conn.prepare_cached(sql)?.query_row([&rel], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional();
        let book: Option<(i64, String, String)> = match find("SELECT id, label, rel_path FROM comics WHERE rel_path=?1")? {
            Some(b) => Some(b),
            None => find("SELECT id, label, rel_path FROM comics WHERE rel_path=?1 COLLATE NOCASE")?,
        };
        let (id, label, rel) = match book {
            Some((id, label, rel)) => (Some(id), Some(label), rel),
            None => (None, None, rel),
        };
        let inside = match (std::fs::canonicalize(from.path()), &root_real) {
            (Ok(f), Some(r)) => f.starts_with(r),
            _ => true,
        };
        let can_replace = first && !inside && p.problem.is_none() && root.join(&rel).is_file();
        p.there = Some(There { id, label, rel, can_replace });
    }
    Ok(())
}

/// How many characters a file name can have in `dir` before the whole path is too long.
fn files_room(dir: &Path) -> usize {
    crate::files::LONGEST_PATH.saturating_sub(dir.to_string_lossy().chars().count() + 1)
}

/// Send some of a plan's books somewhere else (the series picked under "Change", or with neither a
/// series nor a name, each to its own series in the library picked), and work out again whether
/// each is new there, already there, or has its name taken.
pub fn retarget(
    conn: &Connection,
    root: &Path,
    places: &mut [Placement],
    indices: &[usize],
    series: Option<i64>,
    name: Option<&str>,
    collection: Option<i64>,
) -> Result<()> {
    let col: Option<(String, bool)> = match collection {
        Some(id) => conn.query_row("SELECT name, at_top FROM collections WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?,
        None => None,
    };
    let in_library = |safe: String| match &col {
        Some((c, false)) => format!("{c}/{safe}"),
        _ => safe,
    };
    let one: Option<String> = match (series, name.map(str::trim).filter(|n| !n.is_empty())) {
        (Some(id), _) => {
            let rel: String = conn.query_row("SELECT rel_path FROM series WHERE id=?1", [id], |r| r.get(0))?;
            Some(series_folder(&rel, root))
        }
        (None, Some(name)) => {
            let safe = safe_folder(name);
            if safe.is_empty() {
                bail!("That name can't be a folder");
            }
            Some(in_library(safe))
        }
        // Neither: each book to the series its name suggests, in the library picked (one there
        // already by that name, or a new one).
        _ if col.is_some() => None,
        _ => bail!("Pick a series or type a name"),
    };
    let rules = crate::scan::organization::Rules::read(conn)?.unwrap_or_default();
    let pages = page_folders(conn)?;
    let known: Vec<Destination> = match (&one, collection) {
        (None, Some(id)) => {
            let mut st = conn.prepare("SELECT name, rel_path FROM series WHERE collection_id=?1")?;
            let rows = st.query_map([id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?.into_iter().map(|(n, rel)| Destination::new(String::new(),n,rel,root)).collect()
        }
        _ => Vec::new(),
    };
    let mut new_series = std::collections::HashMap::<String, String>::new();
    // Where the other books of this plan are going, so two can't land on one name.
    let mut planned: std::collections::HashMap<PathBuf, u64> = places
        .iter()
        .filter(|p| !indices.contains(&p.index) && matches!(p.status, "add" | "new-series" | "name-taken" | "exists"))
        .filter_map(|p| p.folder.as_ref().map(|f| (root.join(f).join(&p.file_name), p.size)))
        .collect();
    let mut paired: std::collections::HashSet<i64> =
        places.iter().filter(|p| !indices.contains(&p.index)).filter_map(|p| p.replaces.as_ref().map(|o| o.id)).collect();
    for p in places.iter_mut().filter(|p| indices.contains(&p.index) && p.from.is_some()) {
        let (folder, existing) = match &one {
            Some(f) => (f.clone(), series.is_some() || root.join(f).is_dir()),
            None => match match_book(&known, None, &p.guess, None, &p.file_name)? {
                Some(folder) => (folder, true),
                None => {
                    let safe = safe_folder(&p.guess);
                    if safe.is_empty() {
                        continue;
                    }
                    (new_series.entry(series_key(&p.guess)).or_insert_with(|| in_library(safe)).clone(), false)
                }
            },
        };
        let section = if existing { section_for(conn, &folder, &p.file_name) } else { None };
        let old = if existing { old_version(conn, &folder, &p.file_name, &paired) } else { None };
        let folder = match &section {
            Some(s) => format!("{folder}/{s}"),
            None => folder,
        };
        if rules.ignored(&folder) || pages.contains(&folder) { bail!("Choose a different folder. This one is ignored or holds loose pages."); }
        let dest = root.join(&folder).join(&p.file_name);
        let twin = planned.get(&dest).copied();
        planned.entry(dest.clone()).or_insert(p.size);
        p.status = if twin == Some(p.size) {
            "exists"
        } else if twin.is_some() {
            "name-taken"
        } else if dest.exists() {
            if dest.metadata().map(|m| m.len()).ok() == Some(p.size) { "exists" } else { "name-taken" }
        } else if !root.join(&folder).exists() {
            "new-series"
        } else {
            "add"
        };
        p.folder = Some(folder);
        p.section = section;
        p.replaces = old.filter(|_| p.status == "add");
        if let Some(o) = &p.replaces {
            paired.insert(o.id);
        }
        p.problem = None;
        p.fixed_name = None;
        p.there_size = None;
        check_place(p, root);
    }
    Ok(())
}

/// A new, empty library: a folder at the top of the comics folder. Returns its id. A folder of that
/// name that already holds something is left alone.
pub fn new_library(conn: &Connection, root: &Path, name: &str) -> Result<i64> {
    let safe = safe_folder(name);
    if safe.is_empty() {
        bail!("That name can't be a folder");
    }
    let layout = crate::db::get_setting(conn, crate::scan::Layout::SETTING)?;
    if crate::scan::Layout::parse(layout.as_deref()) == crate::scan::Layout::Series {
        bail!("Your folders are set to read as series. Change that in Settings to make libraries.");
    }
    let rules = crate::scan::organization::Rules::read(conn)?;
    if rules.as_ref().is_some_and(|r| r.ignored(&safe)) { bail!("This folder is ignored. Change its setting first."); }
    let dir = root.join(&safe);
    if dir.exists() && (!dir.is_dir() || std::fs::read_dir(&dir)?.next().is_some()) {
        bail!("Something called {safe} is already in your comics folder");
    }
    std::fs::create_dir_all(&dir)?;
    if let Some(mut rules) = rules {
        rules.0.insert(safe.clone(), crate::scan::organization::Role::Library);
        rules.save(conn)?;
    }
    let id = conn.query_row(
        "INSERT INTO collections(name, is_manga) VALUES(?1, ?2)
         ON CONFLICT(name) DO UPDATE SET name=excluded.name RETURNING id",
        rusqlite::params![safe, safe.eq_ignore_ascii_case("manga")],
        |r| r.get(0),
    )?;
    Ok(id)
}

/// How far a copy has got, for the note at the bottom of the window.
#[cfg(test)]
pub struct Progress;

/// Copy `r` into `w`, telling `moved` about each stretch.
fn pour(mut r: impl Read, w: &mut impl Write, moved: &mut dyn FnMut(u64)) -> Result<()> {
    let mut buf = vec![0u8; 4 << 20];
    loop {
        let n = r.read(&mut buf)?;
        if n == 0 {
            return Ok(());
        }
        w.write_all(&buf[..n])?;
        moved(n as u64);
    }
}

/// Write one book to `part`.
pub(crate) fn write_book(from: &Source, part: &Path, moved: &mut dyn FnMut(u64)) -> Result<()> {
    match from {
        Source::File(p) => {
            let mut w = std::io::BufWriter::new(File::create(part)?);
            pour(File::open(p)?, &mut w, moved)?;
            w.flush()?;
            // Keep the original's date, as a plain copy would.
            if let Ok(t) = p.metadata().and_then(|m| m.modified()) {
                let _ = File::options().write(true).open(part).and_then(|f| f.set_modified(t));
            }
        }
        Source::Zipped { zip, entry } => {
            let mut z = crate::archive::open_zip(zip)?;
            let f = crate::archive::zip_entry(&mut z, entry)?;
            let mut w = std::io::BufWriter::new(File::create(part)?);
            pour(f, &mut w, moved)?;
            w.flush()?;
        }
        Source::Rarred { rar, entry } => {
            let mut arc = unrar::Archive::new(rar).open_for_processing()?;
            while let Some(h) = arc.read_header()? {
                if h.entry().filename.to_string_lossy().replace('\\', "/") == *entry {
                    let size = h.entry().unpacked_size;
                    h.extract_to(part)?;
                    moved(size);
                    return Ok(());
                }
                arc = h.skip()?;
            }
            bail!("{entry} wasn't in {}", rar.display());
        }
        Source::SevenZipped { arc, entry } => {
            let mut w = std::io::BufWriter::new(File::create(part)?);
            let mut found = false;
            sevenz_rust2::ArchiveReader::open(arc, sevenz_rust2::Password::empty())?.for_each_entries(|e, r| {
                if e.name().replace('\\', "/") != *entry {
                    std::io::copy(r, &mut std::io::sink())?;
                    return Ok(true);
                }
                found = true;
                let mut buf = vec![0u8; 4 << 20];
                loop {
                    let n = r.read(&mut buf)?;
                    if n == 0 {
                        return Ok(false);
                    }
                    w.write_all(&buf[..n])?;
                    moved(n as u64);
                }
            })?;
            if !found {
                bail!("{entry} wasn't in {}", arc.display());
            }
            w.flush()?;
        }
        Source::Packed { arc, dir } => {
            let prefix = if dir.is_empty() { String::new() } else { format!("{dir}/") };
            let wanted = |name: &str| {
                name.strip_prefix(&prefix).is_some_and(|rest| !rest.contains('/') && crate::archive::is_image(rest)) && !skipped_entry(name)
            };
            let mut z = zip::ZipWriter::new(std::io::BufWriter::new(File::create(part)?));
            // Pages are already compressed images: stored as they are, which is quick. In the
            // archive's own order; the reader puts them in page order.
            let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored).large_file(true);
            let mut n = 0;
            match crate::archive::detect(arc)? {
                crate::archive::Kind::Zip => {
                    let mut a = crate::archive::open_zip(arc)?;
                    for i in 0..a.len() {
                        let mut f = a.by_index(i)?;
                        let Ok(name) = f.name().map(|n| n.replace('\\', "/")) else { continue };
                        if f.is_dir() || !wanted(&name) {
                            continue;
                        }
                        z.start_file(last_part(&name), opts)?;
                        pour(&mut f, &mut z, moved)?;
                        n += 1;
                    }
                }
                crate::archive::Kind::Rar => {
                    let mut a = unrar::Archive::new(arc).open_for_processing()?;
                    while let Some(h) = a.read_header()? {
                        let name = h.entry().filename.to_string_lossy().replace('\\', "/");
                        if h.entry().is_file() && wanted(&name) {
                            let (data, next) = h.read()?;
                            z.start_file(last_part(&name), opts)?;
                            z.write_all(&data)?;
                            moved(data.len() as u64);
                            n += 1;
                            a = next;
                        } else {
                            a = h.skip()?;
                        }
                    }
                }
                crate::archive::Kind::SevenZ => {
                    sevenz_rust2::ArchiveReader::open(arc, sevenz_rust2::Password::empty())?.for_each_entries(|e, r| {
                        let name = e.name().replace('\\', "/");
                        if e.is_directory() || !wanted(&name) {
                            std::io::copy(r, &mut std::io::sink())?;
                            return Ok(true);
                        }
                        z.start_file(last_part(&name), opts).map_err(std::io::Error::other)?;
                        let got = std::io::copy(r, &mut z)?;
                        moved(got);
                        n += 1;
                        Ok(true)
                    })?;
                }
                _ => bail!("{} isn't an archive", arc.display()),
            }
            if n == 0 {
                bail!("No pages for {dir} in {}", arc.display());
            }
            z.finish()?.flush()?;
        }
        Source::Pages(dir) => {
            let mut pages: Vec<PathBuf> = std::fs::read_dir(dir)?
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_file() && crate::archive::is_image(&p.file_name().unwrap_or_default().to_string_lossy()))
                .collect();
            pages.sort_by(|a, b| natord::compare_ignore_case(&a.to_string_lossy(), &b.to_string_lossy()));
            let mut z = zip::ZipWriter::new(std::io::BufWriter::new(File::create(part)?));
            // Pages are already compressed images: stored as they are, which is quick.
            let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored).large_file(true);
            for p in pages {
                z.start_file(p.file_name().unwrap_or_default().to_string_lossy(), opts)?;
                pour(File::open(&p)?, &mut z, moved)?;
            }
            z.finish()?.flush()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The books a plan adds, written straight in (the jobs do this for real, through files.rs).
    fn copy_in(root: &Path, placed: &[Placement], _: &mut dyn FnMut(&Progress)) -> Result<usize> {
        let mut n = 0;
        for p in placed.iter().filter(|p| matches!(p.status, "add" | "new-series")) {
            let dir = root.join(p.folder.as_ref().unwrap());
            std::fs::create_dir_all(as_folder(&dir))?;
            let dest = dir.join(&p.file_name);
            write_book(p.from.as_ref().unwrap(), &dest, &mut |_| {})?;
            n += 1;
        }
        Ok(n)
    }

    #[test]
    fn new_versions_are_paired_with_the_old_ones() {
        let base = std::env::temp_dir().join(format!("aion-versions-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (root, src) = (base.join("Comics"), base.join("Downloads"));
        for file in ["Kingdom v05 (2022) (KojoZero Scans).cbz", "Kingdom v06 (2022) (KojoZero Scans).cbz", "Kingdom v07.cbz", "Kingdom v07 (alt).cbz"] {
            std::fs::create_dir_all(root.join("Manga/Kingdom")).unwrap();
            std::fs::write(root.join("Manga/Kingdom").join(file), b"PK").unwrap();
        }
        std::fs::create_dir_all(&src).unwrap();
        let mut conn = crate::db::open(&base.join("t.db")).unwrap();
        crate::scan::scan(&mut conn, &root).unwrap();
        let id = |f: &str| conn.query_row("SELECT id FROM comics WHERE file_name=?1", [f], |r| r.get::<_, i64>(0)).unwrap();
        let paths: Vec<String> = [
            "Kingdom v05 (2026) (Digital) (1r0n).cbz",
            // Two new ones for the same volume: only the first is paired.
            "Kingdom v06 (2026) (Digital).cbz",
            "Kingdom v06 (2026) (Digital) (HD).cbz",
            // Two old ones it could be: neither.
            "Kingdom v07 (2026) (Digital).cbz",
            // Nothing with its number.
            "Kingdom v09 (2026) (Digital).cbz",
        ]
        .iter()
        .map(|n| {
            std::fs::write(src.join(n), b"PK new").unwrap();
            src.join(n).to_string_lossy().into_owned()
        })
        .collect();
        let placed = plan(&conn, &root, gather_all(&paths, &root), None, None, None).unwrap();
        let got: Vec<Option<i64>> = placed.iter().map(|p| p.replaces.as_ref().map(|o| o.id)).collect();
        assert_eq!(got, vec![Some(id("Kingdom v05 (2022) (KojoZero Scans).cbz")), Some(id("Kingdom v06 (2022) (KojoZero Scans).cbz")), None, None, None]);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn folder_art_is_not_a_book() {
        let base = std::env::temp_dir().join(format!("aion-art-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let saga = base.join("Saga");
        std::fs::create_dir_all(saga.join("Issues")).unwrap();
        std::fs::create_dir_all(saga.join("Saga 055")).unwrap();
        for f in ["cover.jpg", "folder.jpg"] {
            std::fs::write(saga.join(f), b"jpeg").unwrap();
        }
        std::fs::write(saga.join("Issues/Saga 054.cbz"), b"PK").unwrap();
        // A book of loose pages in a folder of its own still is one.
        for n in 1..=3 {
            std::fs::write(saga.join(format!("Saga 055/{n:02}.jpg")), b"jpeg").unwrap();
        }
        let mut names: Vec<String> = gather(&saga.to_string_lossy()).into_iter().map(|f| f.file_name).collect();
        names.sort();
        assert_eq!(names, ["Saga 054.cbz", "Saga 055.cbz"]);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn guesses_series() {
        assert_eq!(series_guess("Absolute Batman 018 (2026) (Digital) (Pyrate-DCP).cbz"), "Absolute Batman");
        assert_eq!(series_guess("Vinland Saga v12 (2021) (Digital).cbz"), "Vinland Saga");
        assert_eq!(series_guess("Saga 054 - The War for Phang.cbr"), "Saga");
        assert_eq!(series_guess("Batman - The Long Halloween.cbz"), "Batman - The Long Halloween");
        // A number in the name itself, before the volume.
        assert_eq!(series_guess("Kaiju No. 8 v14 (2025) (Digital).cbz"), "Kaiju No. 8");
        assert_eq!(series_guess("Spider-Man 2099 v02.cbz"), "Spider-Man 2099");
        assert_eq!(series_guess("Saga Vol. 3.cbz"), "Saga");
        assert_eq!(series_guess("Batman v Superman 001.cbz"), "Batman v Superman");
        assert_eq!(series_guess("v01.cbz"), "v01");
        assert_eq!(norm("The Walking Dead"), norm("Walking Dead"));
        assert_eq!(safe_folder("What If? Spider: Man."), "What If Spider Man");
    }

    #[test]
    fn notices_new_comics() {
        let root = std::env::temp_dir().join(format!("aion-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(".yacreaderlibrary")).unwrap();
        let changes = Changes::new();
        let _w = watch(&root, changes.clone()).unwrap();
        let wait = || std::thread::sleep(std::time::Duration::from_millis(600));
        std::fs::write(root.join(".yacreaderlibrary/library.ydb"), b"x").unwrap();
        std::fs::write(root.join("notes.txt"), b"x").unwrap();
        wait();
        assert!(!changes.settled(100), "hidden folders and other files don't count");
        std::fs::write(root.join("Saga 001.cbz"), b"x").unwrap();
        wait();
        assert!(changes.settled(100));
        assert!(!changes.settled(100), "reported once");
        std::fs::write(root.join("Saga 002.cbz"), b"x").unwrap();
        wait();
        assert!(changes.take(), "a scan starting now finds it");
        assert!(!changes.settled(0), "so it doesn't ask for another");
        assert!(!changes.take());
        std::fs::write(root.join("Saga 003.cbz"), b"x").unwrap();
        wait();
        assert!(changes.settled(100), "one that comes later does");
        drop(_w);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_renamed_series_folder_changes_the_names() {
        let root = std::env::temp_dir().join(format!("aion-names-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Marvel/Old name")).unwrap();
        std::fs::create_dir_all(root.join("$RECYCLE.BIN")).unwrap();
        let before = names_stamp(&root).unwrap();
        std::fs::write(root.join("$RECYCLE.BIN/x.cbz"), b"x").unwrap();
        assert_eq!(names_stamp(&root), Some(before));
        std::fs::rename(root.join("Marvel/Old name"), root.join("Marvel/New name")).unwrap();
        assert_ne!(names_stamp(&root), Some(before));
        std::fs::rename(root.join("Marvel/New name"), root.join("Marvel/Old name")).unwrap();
        assert_eq!(names_stamp(&root), Some(before));
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(names_stamp(&root), None, "a drive that's away isn't a change");
    }

    #[test]
    fn archives_of_page_folders_and_bundles_inside_bundles() {
        let base = std::env::temp_dir().join(format!("aion-nested-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (root, src) = (base.join("Comics"), base.join("Downloads"));
        std::fs::create_dir_all(root.join("Manga/Berserk")).unwrap();
        std::fs::write(root.join("Manga/Berserk/Berserk v01.cbz"), b"PK").unwrap();
        std::fs::create_dir_all(&src).unwrap();
        let _ = SCRATCH.set(std::env::temp_dir().join(format!("aion-scratch-{}", std::process::id())));
        let opts = zip::write::SimpleFileOptions::default();
        // Folders of pages in a zip: a book each.
        let mut z = zip::ZipWriter::new(File::create(src.join("Kaiju pages.zip")).unwrap());
        for dir in ["Kaiju 01", "Kaiju 02"] {
            for p in ["1.jpg", "2.jpg", "10.jpg"] {
                z.start_file(format!("{dir}/{p}"), opts).unwrap();
                z.write_all(format!("{dir} {p}").as_bytes()).unwrap();
            }
        }
        z.finish().unwrap();
        // A zip holding a zip of books.
        let mut inner = std::io::Cursor::new(Vec::new());
        {
            let mut zi = zip::ZipWriter::new(&mut inner);
            for b in ["Monstress 001.cbz", "Monstress 002.cbz"] {
                zi.start_file(b, opts).unwrap();
                zi.write_all(b"PK book").unwrap();
            }
            zi.finish().unwrap();
        }
        let mut z = zip::ZipWriter::new(File::create(src.join("Nested.zip")).unwrap());
        z.start_file("Inner bundle.zip", opts).unwrap();
        z.write_all(inner.get_ref()).unwrap();
        z.finish().unwrap();
        let mut conn = crate::db::open(&base.join("t.db")).unwrap();
        crate::scan::scan(&mut conn, &root).unwrap_or_default();
        let manga: i64 = conn.query_row("SELECT id FROM collections WHERE name='Manga'", [], |r| r.get(0)).unwrap();
        let paths = vec![src.join("Kaiju pages.zip").to_string_lossy().into_owned(), src.join("Nested.zip").to_string_lossy().into_owned()];
        let placed = plan(&conn, &root, gather_all(&paths, &root), None, Some(manga), None).unwrap();
        let got: Vec<_> = placed.iter().map(|p| (p.file_name.as_str(), p.folder.as_deref(), p.how)).collect();
        assert_eq!(
            got,
            vec![
                ("Kaiju 01.cbz", Some("Manga/Kaiju"), "pack"),
                ("Kaiju 02.cbz", Some("Manga/Kaiju"), "pack"),
                ("Monstress 001.cbz", Some("Manga/Monstress"), "unpack"),
                ("Monstress 002.cbz", Some("Manga/Monstress"), "unpack"),
            ]
        );
        assert_eq!(copy_in(&root, &placed, &mut |_| {}).unwrap(), 4);
        let packed = crate::archive::open_zip(&root.join("Manga/Kaiju/Kaiju 02.cbz")).unwrap();
        assert_eq!(packed.file_names().map(|n| n.unwrap().into_owned()).collect::<Vec<_>>(), ["1.jpg", "2.jpg", "10.jpg"]);
        assert_eq!(std::fs::read(root.join("Manga/Monstress/Monstress 002.cbz")).unwrap(), b"PK book");
        assert_eq!(packed_first_page(&src.join("Kaiju pages.zip"), "Kaiju 02").unwrap(), b"Kaiju 02 1.jpg");
        assert!(src.join("Nested.zip").exists() && src.join("Kaiju pages.zip").exists(), "the originals stay");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn two_numbers_keep_the_first_in_the_name() {
        assert_eq!(series_guess("Spider-Man 2099 001 (2014) (Digital).cbz"), "Spider-Man 2099");
        assert_eq!(series_guess("Batman 66 012.cbz"), "Batman 66");
        assert_eq!(series_guess("100 Bullets 001.cbz"), "100 Bullets");
        assert_eq!(series_guess("Saga 054 - Book 2.cbr"), "Saga");
    }

    #[test]
    fn adding_to_a_folder_whose_name_ends_in_a_space_makes_no_stray_folder() {
        let base = std::env::temp_dir().join(format!("aion-space-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (root, src) = (base.join("Comics"), base.join("Downloads"));
        std::fs::create_dir_all(format!("{}/DC/Arrow /", root.display())).unwrap();
        std::fs::write(format!("{}/DC/Arrow /Arrow 001.cbz", root.display()), b"PK").unwrap();
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("Arrow 002.cbz"), b"PK two").unwrap();
        let mut conn = crate::db::open(&base.join("t.db")).unwrap();
        crate::scan::scan(&mut conn, &root).unwrap();
        let id: i64 = conn.query_row("SELECT id FROM series", [], |r| r.get(0)).unwrap();
        let paths = vec![src.join("Arrow 002.cbz").to_string_lossy().into_owned()];
        let placed = plan(&conn, &root, gather_all(&paths, &root), Some(id), None, None).unwrap();
        assert_eq!(copy_in(&root, &placed, &mut |_| {}).unwrap(), 1);
        assert!(std::path::Path::new(&format!("{}/DC/Arrow /Arrow 002.cbz", root.display())).exists());
        let folders: Vec<String> = std::fs::read_dir(root.join("DC")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(folders, ["Arrow "], "no second folder beside it");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn seven_zip_bundles_and_books_with_a_stray_comic() {
        use std::io::Write as _;
        let base = std::env::temp_dir().join(format!("aion-7z-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (root, src) = (base.join("Comics"), base.join("Downloads"));
        std::fs::create_dir_all(root.join("Manga/Berserk")).unwrap();
        std::fs::write(root.join("Manga/Berserk/Berserk v01.cbz"), b"PK").unwrap();
        std::fs::create_dir_all(&src).unwrap();
        let mut conn = crate::db::open(&base.join("t.db")).unwrap();
        crate::scan::scan(&mut conn, &root).unwrap();
        let manga: i64 = conn.query_row("SELECT id FROM collections WHERE name='Manga'", [], |r| r.get(0)).unwrap();

        // A .7z of two books, with a cover picture beside them.
        let bundle = src.join("Berserk bundle.7z");
        let mut w = sevenz_rust2::ArchiveWriter::create(&bundle).unwrap();
        for (name, data) in [("Berserk/Berserk v02.cbz", "two"), ("Berserk/Berserk v03.cbz", "three"), ("cover.jpg", "c")] {
            w.push_archive_entry(sevenz_rust2::ArchiveEntry::new_file(name), Some(std::io::Cursor::new(data.as_bytes()))).unwrap();
        }
        w.finish().unwrap();
        let paths = vec![bundle.to_string_lossy().into_owned()];
        let placed = plan(&conn, &root, gather_all(&paths, &root), None, Some(manga), None).unwrap();
        let got: Vec<_> = placed.iter().map(|p| (p.file_name.as_str(), p.folder.as_deref(), p.status, p.how)).collect();
        assert_eq!(got, [("Berserk v02.cbz", Some("Manga/Berserk"), "add", "unpack"), ("Berserk v03.cbz", Some("Manga/Berserk"), "add", "unpack")]);
        assert_eq!(copy_in(&root, &placed, &mut |_| {}).unwrap(), 2);
        assert_eq!(std::fs::read(root.join("Manga/Berserk/Berserk v03.cbz")).unwrap(), b"three");
        assert!(!root.join("Manga/Berserk/cover.jpg").exists());

        // A comic with a stray PDF among its pages is a comic, of each kind that can hold one.
        let book = src.join("Saga 001.cbz");
        let mut z = zip::ZipWriter::new(File::create(&book).unwrap());
        for name in ["01.jpg", "02.jpg", "03.jpg", "04.jpg", "05.jpg", "06.jpg", "07.jpg", "08.jpg", "credits.pdf"] {
            z.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(b"x").unwrap();
        }
        z.finish().unwrap();
        let book7 = src.join("Saga 002.cb7");
        let mut w = sevenz_rust2::ArchiveWriter::create(&book7).unwrap();
        for name in ["01.jpg", "02.jpg", "03.jpg", "04.jpg", "05.jpg", "06.jpg", "07.jpg", "08.jpg", "credits.pdf"] {
            w.push_archive_entry(sevenz_rust2::ArchiveEntry::new_file(name), Some(std::io::Cursor::new(b"x".as_slice()))).unwrap();
        }
        w.finish().unwrap();
        let paths = vec![book.to_string_lossy().into_owned(), book7.to_string_lossy().into_owned()];
        let placed = plan(&conn, &root, gather_all(&paths, &root), None, Some(manga), None).unwrap();
        let got: Vec<_> = placed.iter().map(|p| (p.file_name.as_str(), p.how)).collect();
        assert_eq!(got, [("Saga 001.cbz", "copy"), ("Saga 002.cb7", "copy")]);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_book_already_there_can_be_replaced() {
        let base = std::env::temp_dir().join(format!("aion-there-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (root, src) = (base.join("Comics"), base.join("Downloads"));
        for (dir, name) in [(root.join("DC/Saga"), "Saga 001.cbz"), (src.join("a"), "saga 001.cbz"), (src.join("b"), "Saga 001.cbz"), (src.join("b"), "Saga 002.cbz")] {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(name), b"PK").unwrap();
        }
        let mut conn = crate::db::open(&base.join("t.db")).unwrap();
        crate::scan::scan(&mut conn, &root).unwrap();
        let series: i64 = conn.query_row("SELECT id FROM series", [], |r| r.get(0)).unwrap();
        let book: i64 = conn.query_row("SELECT id FROM comics", [], |r| r.get(0)).unwrap();
        let of = |p: &Path| p.to_string_lossy().into_owned();
        let paths = [of(&src.join("a/saga 001.cbz")), of(&src.join("b/Saga 001.cbz")), of(&src.join("b/Saga 002.cbz")), of(&root.join("DC/Saga/Saga 001.cbz"))];
        let marked = |paths: &[String]| {
            let mut p = plan(&conn, &root, gather_all(paths, &root), Some(series), None, None).unwrap();
            mark_there(&conn, &root, &mut p).unwrap();
            p
        };
        let p = marked(&paths[..3]);
        assert_eq!(p.iter().map(|p| p.status).collect::<Vec<_>>(), ["exists", "exists", "add"]);
        // Known however its name is spelled, and it keeps the library's spelling.
        let t = p[0].there.as_ref().unwrap();
        assert_eq!((t.id, t.rel.as_str(), t.can_replace), (Some(book), "DC/Saga/Saga 001.cbz", true));
        // Two for one place: only the first can go there.
        assert!(!p[1].there.as_ref().unwrap().can_replace);
        assert_eq!(p[2].there, None);
        // The library's own file can't take its own place.
        let own = marked(&paths[3..]);
        assert_eq!(own[0].there.as_ref().map(|t| (t.id, t.can_replace)), Some((Some(book), false)));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn adding_follows_the_folders() {
        let base = std::env::temp_dir().join(format!("aion-follows-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (root, src) = (base.join("Comics"), base.join("Downloads"));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&src).unwrap();
        let mut conn = crate::db::open(&base.join("t.db")).unwrap();
        crate::scan::scan(&mut conn, &root).unwrap();
        let drop_in = |name: &str| {
            std::fs::write(src.join(name), b"PK").unwrap();
            vec![src.join(name).to_string_lossy().into_owned()]
        };
        let folder = |p: Vec<Placement>| p[0].folder.clone();
        // Nothing here yet: a series straight in the comics folder, under the name asked for or its own.
        let saga = drop_in("Saga 001.cbz");
        assert_eq!(folder(plan(&conn, &root, gather_all(&saga, &root), None, None, None).unwrap()).as_deref(), Some("Saga"));
        assert_eq!(folder(plan(&conn, &root, gather_all(&saga, &root), None, None, Some("Mine")).unwrap()).as_deref(), Some("Mine"));
        copy_in(&root, &plan(&conn, &root, gather_all(&saga, &root), None, None, None).unwrap(), &mut |_| {}).unwrap();
        crate::scan::scan(&mut conn, &root).unwrap();
        let (id, at_top): (i64, bool) = conn.query_row("SELECT id, at_top FROM collections", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert!(at_top);
        // In the library with no folder of its own: new series stay at the top, not in a "Comics" folder.
        let maus = drop_in("Maus.cbz");
        assert_eq!(folder(plan(&conn, &root, gather_all(&maus, &root), None, Some(id), None).unwrap()).as_deref(), Some("Maus"));
        let more = drop_in("Saga 002.cbz");
        assert_eq!(folder(plan(&conn, &root, gather_all(&more, &root), None, Some(id), None).unwrap()).as_deref(), Some("Saga"));
        // A loose book's series gets a folder for the next one, which it joins by name.
        std::fs::write(root.join("Bone 001.cbz"), b"PK").unwrap();
        crate::scan::scan(&mut conn, &root).unwrap();
        let bone: i64 = conn.query_row("SELECT id FROM series WHERE rel_path='Bone 001.cbz'", [], |r| r.get(0)).unwrap();
        let next = drop_in("Bone 002.cbz");
        let placed = plan(&conn, &root, gather_all(&next, &root), Some(bone), None, None).unwrap();
        assert_eq!(placed[0].folder.as_deref(), Some("Bone"));
        copy_in(&root, &placed, &mut |_| {}).unwrap();
        crate::scan::scan(&mut conn, &root).unwrap();
        let books: i64 = conn.query_row("SELECT COUNT(*) FROM comics c JOIN series s ON s.id=c.series_id WHERE s.rel_path='Bone'", [], |r| r.get(0)).unwrap();
        assert_eq!(books, 2, "one series");
        // A new library, then a series in it: an ordinary library from then on.
        let favorites = new_library(&conn, &root, "Favorites").unwrap();
        crate::scan::scan(&mut conn, &root).unwrap();
        assert_eq!(new_library(&conn, &root, "Favorites").unwrap(), favorites, "still empty, so the same one");
        assert!(new_library(&conn, &root, "Saga").is_err(), "that folder holds something");
        assert!(new_library(&conn, &root, "..").is_err());
        let placed = plan(&conn, &root, gather_all(&maus, &root), None, Some(favorites), None).unwrap();
        assert_eq!(placed[0].folder.as_deref(), Some("Favorites/Maus"));
        copy_in(&root, &placed, &mut |_| {}).unwrap();
        crate::scan::scan(&mut conn, &root).unwrap();
        let found: i64 = conn.query_row("SELECT collection_id FROM series WHERE rel_path='Favorites/Maus'", [], |r| r.get(0)).unwrap();
        assert_eq!(found, favorites);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn annuals_and_specials_join_their_series() {
        assert_eq!(without_format("Saga Annual").as_deref(), Some("Saga"));
        assert_eq!(without_format("The Walking Dead Compendium").as_deref(), Some("The Walking Dead"));
        assert_eq!(without_format("Absolute Batman Deluxe Edition").as_deref(), Some("Absolute Batman"));
        assert_eq!(without_format("Saga"), None);
        assert_eq!(without_format("Annual"), None);
        let base = std::env::temp_dir().join(format!("aion-annuals-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (root, src) = (base.join("Comics"), base.join("Downloads"));
        for (dir, file) in [("Indie/Saga", "Saga 001.cbz"), ("Indie/Batman Annual", "Batman Annual 001.cbz"), ("Indie/Batman", "Batman 001.cbz")] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
            std::fs::write(root.join(dir).join(file), b"PK").unwrap();
        }
        std::fs::create_dir_all(&src).unwrap();
        let mut conn = crate::db::open(&base.join("t.db")).unwrap();
        crate::scan::scan(&mut conn, &root).unwrap();
        let indie: i64 = conn.query_row("SELECT id FROM collections WHERE name='Indie'", [], |r| r.get(0)).unwrap();
        let paths: Vec<String> = ["Saga Annual 001.cbz", "Saga One-Shot.cbz", "Batman Annual 002.cbz", "Brand New Annual 001.cbz"]
            .iter()
            .map(|n| {
                std::fs::write(src.join(n), b"PK new").unwrap();
                src.join(n).to_string_lossy().into_owned()
            })
            .collect();
        let got = |placed: Vec<Placement>| placed.into_iter().map(|p| (p.file_name, p.folder.unwrap_or_default(), p.status)).collect::<Vec<_>>();
        let s = |x: &str| x.to_string();
        let want = vec![
            // Saga's annual and one-shot: into Saga.
            (s("Saga Annual 001.cbz"), s("Indie/Saga"), "add"),
            (s("Saga One-Shot.cbz"), s("Indie/Saga"), "add"),
            // A series of that very name is there: it goes in that one.
            (s("Batman Annual 002.cbz"), s("Indie/Batman Annual"), "add"),
            // No "Brand New" either: a new series, named as before.
            (s("Brand New Annual 001.cbz"), s("Indie/Brand New Annual"), "new-series"),
        ];
        assert_eq!(got(plan(&conn, &root, gather_all(&paths, &root), None, Some(indie), None).unwrap()), want);
        // From Home, the same, except the new series, which waits for a library.
        let home = got(plan(&conn, &root, gather_all(&paths, &root), None, None, None).unwrap());
        assert_eq!(home[..3], want[..3]);
        assert_eq!(home[3].2, "no-place");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn new_books_go_in_the_subfolder_their_kind_is_kept_in() {
        let base = std::env::temp_dir().join(format!("aion-sections-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (root, src) = (base.join("Comics"), base.join("Downloads"));
        for (dir, file) in [
            ("Indie/Saga/Issues", "Saga 001.cbz"),
            ("Indie/Saga/Issues", "Saga 002.cbz"),
            ("Indie/Saga/Volumes", "Saga v01.cbz"),
            ("Indie/Saga/Specials", "Saga One-Shot.cbz"),
            ("Indie/Bone", "Bone 001.cbz"),
            ("Indie/Mixed", "Mixed 001.cbz"),
            ("Indie/Mixed/Issues", "Mixed 002.cbz"),
        ] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
            std::fs::write(root.join(dir).join(file), b"PK").unwrap();
        }
        std::fs::create_dir_all(&src).unwrap();
        let mut conn = crate::db::open(&base.join("t.db")).unwrap();
        crate::scan::scan(&mut conn, &root).unwrap();
        let indie: i64 = conn.query_row("SELECT id FROM collections WHERE name='Indie'", [], |r| r.get(0)).unwrap();
        let drop_in = |name: &str| {
            std::fs::write(src.join(name), b"PK new").unwrap();
            src.join(name).to_string_lossy().into_owned()
        };
        let paths: Vec<String> = ["Saga 003.cbz", "Saga v02.cbz", "Bone 002.cbz", "Mixed 003.cbz"].iter().map(|n| drop_in(n)).collect();
        let got = |placed: &[Placement]| placed.iter().map(|p| (p.file_name.clone(), p.folder.clone().unwrap_or_default(), p.section.clone())).collect::<Vec<_>>();
        let s = |x: &str| x.to_string();
        let want = vec![
            (s("Saga 003.cbz"), s("Indie/Saga/Issues"), Some(s("Issues"))),
            (s("Saga v02.cbz"), s("Indie/Saga/Volumes"), Some(s("Volumes"))),
            // No subfolders.
            (s("Bone 002.cbz"), s("Indie/Bone"), None),
            // Issues both loose and in a subfolder: not clear, so its own folder.
            (s("Mixed 003.cbz"), s("Indie/Mixed"), None),
        ];
        assert_eq!(got(&plan(&conn, &root, gather_all(&paths, &root), None, Some(indie), None).unwrap()), want);
        // The same from Home, and dropped on the series page.
        assert_eq!(got(&plan(&conn, &root, gather_all(&paths, &root), None, None, None).unwrap()), want);
        let saga: i64 = conn.query_row("SELECT id FROM series WHERE name='Saga'", [], |r| r.get(0)).unwrap();
        let onto = plan(&conn, &root, gather_all(&paths[..2], &root), Some(saga), None, None).unwrap();
        assert_eq!(got(&onto), want[..2].to_vec());
        // No annuals kept anywhere: the series' own folder.
        let annual = drop_in("Saga Annual 001.cbz");
        let onto = plan(&conn, &root, gather_all(&[annual], &root), Some(saga), None, None).unwrap();
        assert_eq!(got(&onto), vec![(s("Saga Annual 001.cbz"), s("Indie/Saga"), None)]);
        // A one-shot says so: Specials. A book with no number or word for what it is could be
        // anything until it's opened: the series' own folder, not Specials.
        let paths2: Vec<String> = ["Saga One-Shot 2.cbz", "Saga - The Halloween Story.cbz"].iter().map(|n| drop_in(n)).collect();
        let onto = plan(&conn, &root, gather_all(&paths2, &root), Some(saga), None, None).unwrap();
        assert_eq!(
            got(&onto),
            vec![(s("Saga One-Shot 2.cbz"), s("Indie/Saga/Specials"), Some(s("Specials"))), (s("Saga - The Halloween Story.cbz"), s("Indie/Saga"), None)]
        );
        // A book that's there already is noticed in its subfolder.
        std::fs::write(src.join("Saga 002.cbz"), b"PK").unwrap();
        let again = plan(&conn, &root, gather_all(&[src.join("Saga 002.cbz").to_string_lossy().into_owned()], &root), None, Some(indie), None).unwrap();
        assert_eq!(again[0].status, "exists");
        // Sent to Saga with Change: into Issues too.
        let other = drop_in("Something 010.cbz");
        let mut placed = plan(&conn, &root, gather_all(&[other], &root), None, Some(indie), None).unwrap();
        retarget(&conn, &root, &mut placed, &[0], Some(saga), None, Some(indie)).unwrap();
        assert_eq!((placed[0].folder.as_deref(), placed[0].section.as_deref(), placed[0].status), (Some("Indie/Saga/Issues"), Some("Issues"), "add"));
        // Copied in, it's one of Saga's issues.
        copy_in(&root, &placed, &mut |_| {}).unwrap();
        assert!(root.join("Indie/Saga/Issues/Something 010.cbz").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn one_new_series_spelled_two_ways() {
        let base = std::env::temp_dir().join(format!("aion-spelled-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (root, src) = (base.join("Comics"), base.join("Downloads"));
        std::fs::create_dir_all(root.join("Indie/Saga")).unwrap();
        std::fs::write(root.join("Indie/Saga/Saga 001.cbz"), b"PK").unwrap();
        std::fs::create_dir_all(&src).unwrap();
        let names = ["Vanya - The Lost Warrior 008 (2025) (Digital-HD).cbz", "Vanya the Lost Warrior 009 (2025) (Digital).cbz"];
        for n in names {
            std::fs::write(src.join(n), b"PK").unwrap();
        }
        let mut conn = crate::db::open(&base.join("t.db")).unwrap();
        crate::scan::scan(&mut conn, &root).unwrap();
        let indie: i64 = conn.query_row("SELECT id FROM collections WHERE name='Indie'", [], |r| r.get(0)).unwrap();
        let paths: Vec<String> = names.iter().map(|n| src.join(n).to_string_lossy().into_owned()).collect();
        let placed = plan(&conn, &root, gather_all(&paths, &root), None, Some(indie), None).unwrap();
        let folders: Vec<_> = placed.iter().map(|p| p.folder.as_deref()).collect();
        assert_eq!(folders, [Some("Indie/Vanya - The Lost Warrior"); 2]);
        // Dropped on Home: no series by that name anywhere, so no place, until a library is picked.
        std::fs::write(src.join("Saga 002.cbz"), b"PK two").unwrap();
        let mut all = paths.clone();
        all.push(src.join("Saga 002.cbz").to_string_lossy().into_owned());
        let mut placed = plan(&conn, &root, gather_all(&all, &root), None, None, None).unwrap();
        let statuses: Vec<_> = placed.iter().map(|p| p.status).collect();
        assert_eq!(statuses, ["no-place", "no-place", "add"]);
        let homeless: Vec<usize> = placed.iter().filter(|p| p.status == "no-place").map(|p| p.index).collect();
        retarget(&conn, &root, &mut placed, &homeless, None, None, Some(indie)).unwrap();
        let got: Vec<_> = placed.iter().map(|p| (p.folder.as_deref(), p.status)).collect();
        assert_eq!(
            got,
            [(Some("Indie/Vanya - The Lost Warrior"), "new-series"), (Some("Indie/Vanya - The Lost Warrior"), "new-series"), (Some("Indie/Saga"), "add")]
        );
        // Its own guess, matched to a series already in that library.
        std::fs::write(src.join("Saga 003.cbz"), b"PK three").unwrap();
        let three = vec![src.join("Saga 003.cbz").to_string_lossy().into_owned()];
        let mut placed = plan(&conn, &root, gather_all(&three, &root), None, None, None).unwrap();
        placed[0].status = "no-place";
        placed[0].folder = None;
        retarget(&conn, &root, &mut placed, &[0], None, None, Some(indie)).unwrap();
        assert_eq!((placed[0].folder.as_deref(), placed[0].status), (Some("Indie/Saga"), "add"));
        assert!(retarget(&conn, &root, &mut placed, &[0], None, None, None).is_err(), "no library, no series, no name");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn folders_and_bundles() {
        use std::io::Write as _;
        let base = std::env::temp_dir().join(format!("aion-bundles-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (root, src) = (base.join("Comics"), base.join("Downloads"));
        std::fs::create_dir_all(root.join("Manga/Berserk")).unwrap();
        std::fs::write(root.join("Manga/Berserk/Berserk v01.cbz"), b"PK").unwrap();
        // A folder of a series' books with names that say nothing but the number.
        std::fs::create_dir_all(src.join("Vinland Saga")).unwrap();
        std::fs::write(src.join("Vinland Saga/v01.cbz"), b"PK one").unwrap();
        std::fs::write(src.join("Vinland Saga/v02.cbz"), b"PK two").unwrap();
        // A .zip of books, with the leftovers a Mac adds.
        let mut z = zip::ZipWriter::new(File::create(src.join("Berserk bundle.zip")).unwrap());
        let opts = zip::write::SimpleFileOptions::default();
        for (name, data) in [("Berserk/Berserk v02.cbz", "two"), ("Berserk/Berserk v03.cbz", "three"), ("__MACOSX/Berserk/._Berserk v02.cbz", "x"), ("notes.txt", "hi")] {
            z.start_file(name, opts).unwrap();
            z.write_all(data.as_bytes()).unwrap();
        }
        z.finish().unwrap();
        // A book's loose pages.
        std::fs::create_dir_all(src.join("Some Book 01")).unwrap();
        for n in ["10.jpg", "2.jpg", "1.jpg"] {
            std::fs::write(src.join("Some Book 01").join(n), n).unwrap();
        }
        std::fs::write(src.join("notes.txt"), b"x").unwrap();

        let mut conn = crate::db::open(&base.join("t.db")).unwrap();
        crate::scan::scan(&mut conn, &root).unwrap();
        let manga: i64 = conn.query_row("SELECT id FROM collections WHERE name='Manga'", [], |r| r.get(0)).unwrap();
        let paths: Vec<String> = ["Vinland Saga", "Berserk bundle.zip", "Some Book 01", "notes.txt"]
            .iter()
            .map(|n| src.join(n).to_string_lossy().into_owned())
            .collect();
        let placed = plan(&conn, &root, gather_all(&paths, &root), None, Some(manga), None).unwrap();
        let got: Vec<(&str, Option<&str>, &str, &str)> =
            placed.iter().map(|p| (p.file_name.as_str(), p.folder.as_deref(), p.status, p.how)).collect();
        assert_eq!(
            got,
            vec![
                ("v01.cbz", Some("Manga/Vinland Saga"), "new-series", "copy"),
                ("v02.cbz", Some("Manga/Vinland Saga"), "new-series", "copy"),
                ("Berserk v02.cbz", Some("Manga/Berserk"), "add", "unpack"),
                ("Berserk v03.cbz", Some("Manga/Berserk"), "add", "unpack"),
                ("Some Book 01.cbz", Some("Manga/Some Book"), "new-series", "pack"),
                ("notes.txt", None, "not-comic", "copy"),
            ]
        );
        assert_eq!(copy_in(&root, &placed, &mut |_| {}).unwrap(), 5);
        assert_eq!(std::fs::read(root.join("Manga/Vinland Saga/v02.cbz")).unwrap(), b"PK two");
        assert_eq!(std::fs::read(root.join("Manga/Berserk/Berserk v03.cbz")).unwrap(), b"three");
        let packed = crate::archive::open_zip(&root.join("Manga/Some Book/Some Book 01.cbz")).unwrap();
        assert_eq!(packed.file_names().map(|n| n.unwrap().into_owned()).collect::<Vec<_>>(), ["1.jpg", "2.jpg", "10.jpg"]);
        assert!(src.join("Berserk bundle.zip").exists() && src.join("Some Book 01/1.jpg").exists(), "the originals stay");
        // Dropped again: all there already.
        // Named: everything goes into that one series, existing or new, and clashing names stay out.
        let into = |name| plan(&conn, &root, gather_all(&paths[..1], &root), None, Some(manga), Some(name)).unwrap();
        assert!(into(" BERSERK ").iter().all(|p| p.folder.as_deref() == Some("Manga/Berserk") && p.status == "add"));
        assert!(into("New: Name.").iter().all(|p| p.folder.as_deref() == Some("Manga/New Name") && p.status == "new-series"));
        assert!(into("..").iter().all(|p| p.status == "no-place"));
        std::fs::create_dir_all(src.join("Two/A")).unwrap();
        std::fs::create_dir_all(src.join("Two/B")).unwrap();
        std::fs::write(src.join("Two/A/01.cbz"), b"PK a").unwrap();
        std::fs::write(src.join("Two/B/01.cbz"), b"PK bigger").unwrap();
        let two = vec![src.join("Two").to_string_lossy().into_owned()];
        let statuses: Vec<_> = plan(&conn, &root, gather_all(&two, &root), None, Some(manga), Some("Two")).unwrap().iter().map(|p| p.status).collect();
        assert_eq!(statuses, ["new-series", "name-taken"]);
        let again = plan(&conn, &root, gather_all(&paths[..3], &root), None, Some(manga), None).unwrap();
        assert!(again.iter().all(|p| p.status == "exists"), "{:?}", again.iter().map(|p| p.status).collect::<Vec<_>>());
        let _ = std::fs::remove_dir_all(&base);
    }
}

#[cfg(test)]
mod real_sections {
    use super::*;
    /// Every book of a real library (AION_TEST_DB) in a series with subfolders: would a copy of it
    /// dropped on its series go in the subfolder it's actually in? Read-only.
    #[test]
    #[ignore]
    fn sections_against_a_real_library() {
        let Some(db) = std::env::var_os("AION_TEST_DB") else { return };
        let conn = rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let mut st = conn.prepare("SELECT s.rel_path, c.rel_path, c.file_name FROM comics c JOIN series s ON s.id=c.series_id").unwrap();
        let rows: Vec<(String, String, String)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(|r| r.unwrap()).collect();
        let (mut right, mut top_instead, mut wrong, mut into_sub_from_top, mut both_top) = (0, 0, Vec::new(), Vec::new(), 0);
        for (series, rel, file) in &rows {
            let Some(inside) = rel.strip_prefix(&format!("{series}/")) else { continue };
            let actual = inside.rsplit_once('/').map(|(d, _)| d.to_string());
            match (actual, section_for(&conn, series, file)) {
                (Some(a), Some(g)) if a == g => right += 1,
                (Some(_), None) => top_instead += 1,
                (Some(a), Some(g)) => wrong.push(format!("{rel}: in {a}, would go in {g}")),
                (None, Some(g)) => into_sub_from_top.push(format!("{rel}: loose, would go in {g}")),
                (None, None) => both_top += 1,
            }
        }
        println!("in a subfolder: {right} to the right one, {top_instead} to the series' own folder, {} to a different one", wrong.len());
        println!("loose in the series' folder: {both_top} stay there, {} would go in a subfolder", into_sub_from_top.len());
        for w in wrong.iter().take(15) { println!("  wrong: {w}"); }
        for w in into_sub_from_top.iter().take(10) { println!("  loose: {w}"); }
    }
}

#[cfg(test)]
mod real_guesses {
    use super::*;
    /// Every book in a real library (AION_TEST_DB): does the name read from its file match the series
    /// it's in, before the volume rule and after? Read-only.
    #[test]
    #[ignore]
    fn guesses_against_a_real_library() {
        let Some(db) = std::env::var_os("AION_TEST_DB") else { return };
        let conn = rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let mut st = conn.prepare("SELECT c.file_name, s.name FROM comics c JOIN series s ON s.id=c.series_id").unwrap();
        let rows: Vec<(String, String)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(|r| r.unwrap()).collect();
        let before = |f: &str| {
            let stem = Path::new(f).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let clean = crate::scan::clean_name(&stem.replace('_', " "));
            if let Some(c) = TWO_NUMBERS.captures(&clean) {
                return c[1].trim().to_string();
            }
            let cut = NUMBER_TAIL.replace(&clean, "").trim().to_string();
            if cut.is_empty() { clean } else { cut }
        };
        let (mut was, mut now, mut gained, mut lost) = (0, 0, Vec::new(), Vec::new());
        for (f, s) in &rows {
            let (a, b) = (norm(&before(f)) == norm(s), norm(&series_guess(f)) == norm(s));
            was += usize::from(a);
            now += usize::from(b);
            if b && !a { gained.push(format!("{f} -> {s}")); }
            if a && !b { lost.push(format!("{f}: now {:?}, series {s}", series_guess(f))); }
        }
        println!("{} books: matched {was} before, {now} now; {} newly matched, {} no longer", rows.len(), gained.len(), lost.len());
        for g in gained.iter().take(8) { println!("  + {g}"); }
        // Names with a format word at the end ("Saga Annual"): which series the word-less name finds.
        let series: Vec<String> = { let mut st = conn.prepare("SELECT name FROM series").unwrap(); st.query_map([], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect() };
        let (mut joins, mut wrong) = (Vec::new(), Vec::new());
        for (f, s) in &rows {
            let g = series_guess(f);
            if norm(&g) == norm(s) || series.iter().any(|x| norm(x) == norm(&g)) {
                continue;
            }
            let Some(base) = without_format(&g) else { continue };
            match series.iter().find(|x| norm(x) == norm(&base)) {
                Some(x) if norm(x) == norm(s) => joins.push(format!("{f} -> {s}")),
                Some(x) => wrong.push(format!("{f}: would join {x}, is in {s}")),
                None => {}
            }
        }
        println!("format word: {} now join their own series, {} would join a different one", joins.len(), wrong.len());
        for j in joins.iter().take(8) { println!("  join {j}"); }
        for w in wrong.iter().take(15) { println!("  WRONG {w}"); }
        for l in lost.iter().take(20) { println!("  - {l}"); }
    }
}
