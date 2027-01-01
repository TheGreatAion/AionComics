//! Reading pages out of comic archives (CBZ/ZIP, CBR/RAR, CB7/7z, EPUB, PDF) and plain folders of images.
//!
//! ZIP archives, non-solid/multi-block CB7s, folders, PDFs, and non-solid CBRs are read on demand
//! into a unified byte-budgeted RAM cache (`pagecache.rs`) with zero persistent per-book disk
//! cache. Truly single-stream solid CBR/CB7 archives unpack straight into RAM first, spilling to
//! a per-session OS temp folder only when an archive exceeds the RAM budget (deleted on close/exit).
//! CBR header listings are kept on disk (`cache/listings/`) because listing a large CBR seeks
//! through every file header.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufReader, Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};

use crate::pagecache::{FileStamp, PageCache, Priority, RawPage, Scheduler, SOLID_RAM_BUDGET};

/// A page the solid unpacking is at most this many pages short of is waited for rather than read on
/// its own (which means reading through the archive up to it).
const RAR_SOON: usize = 6;
/// Open copies of one ZIP kept for reading pages side by side.
const ZIP_SPARE: usize = 4;
/// How long after a book closes its pages are swept from memory a second time.
const CLOSE_SWEEP_DELAY: Duration = Duration::from_secs(3);

/// The kinds of file that are comics.
pub const EXTENSIONS: [&str; 8] = ["cbz", "cbr", "cb7", "zip", "rar", "7z", "pdf", "epub"];

// unrar's C++ sources use registry/crypto APIs from advapi32. Tauri happens to
// link it already, but tests and tools built from this crate need it too.
#[cfg(windows)]
#[link(name = "advapi32")]
unsafe extern "system" {}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Kind {
    Zip,
    Rar,
    /// A directory of image files, read in natural order.
    Folder,
    SevenZ,
    Pdf,
}

/// Sniff the real archive type; plenty of `.cbz` files are RARs and vice versa.
pub fn detect(path: &Path) -> Result<Kind> {
    if path.is_dir() {
        return Ok(Kind::Folder);
    }
    let mut f = File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut b = [0u8; 8];
    let n = f.read(&mut b)?;
    if n >= 4 && &b[..2] == b"PK" {
        Ok(Kind::Zip)
    } else if n >= 4 && &b[..4] == b"Rar!" {
        Ok(Kind::Rar)
    } else if n >= 6 && b[..6] == [b'7', b'z', 0xBC, 0xAF, 0x27, 0x1C] {
        Ok(Kind::SevenZ)
    } else if n >= 5 && &b[..5] == b"%PDF-" {
        Ok(Kind::Pdf)
    } else {
        bail!("Unrecognized archive format")
    }
}

pub fn is_image(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    let file = l.rsplit('/').next().unwrap_or("");
    let ext_ok = [".jpg", ".jpeg", ".png", ".webp", ".gif"]
        .iter()
        .any(|e| l.ends_with(e));
    ext_ok && !l.contains("__macosx") && !file.starts_with('.')
}

pub fn mime_for(name: &str) -> &'static str {
    let l = name.to_ascii_lowercase();
    if l.ends_with(".png") {
        "image/png"
    } else if l.ends_with(".webp") {
        "image/webp"
    } else if l.ends_with(".gif") {
        "image/gif"
    } else {
        "image/jpeg"
    }
}

fn sort_pages(v: &mut [String]) {
    v.sort_by(|a, b| natord::compare_ignore_case(a, b));
}

fn rar_name(h: &unrar::FileHeader) -> String {
    h.filename.to_string_lossy().replace('\\', "/")
}

type Zip = zip::ZipArchive<BufReader<File>>;

/// Where an entry sits in a ZIP, by the name `file_names` gave it. Those names are decoded (an
/// older ZIP's names from the DOS character set), but a lookup by name compares the bytes stored
/// in the file, so a name with a character like a non-breaking space in it is only found by
/// going through the decoded names.
pub(crate) fn zip_index<R: std::io::Read + std::io::Seek>(z: &zip::ZipArchive<R>, name: &str) -> Option<usize> {
    z.index_for_name(name).or_else(|| z.file_names().position(|n| n.is_ok_and(|n| n == name)))
}

/// An entry of a ZIP, by the name `file_names` gave it (see `zip_index`).
pub(crate) fn zip_entry<'a, R: std::io::Read + std::io::Seek>(z: &'a mut zip::ZipArchive<R>, name: &str) -> Result<zip::read::ZipFile<'a, R>> {
    let i = zip_index(z, name).ok_or_else(|| anyhow::anyhow!("{name} not found in archive"))?;
    Ok(z.by_index(i)?)
}

/// Open a ZIP trusting it starts at byte 0. The crate's default "detect" mode
/// scans the whole file for stray signatures, which costs seconds per 50 MB.
pub(crate) fn open_zip(path: &Path) -> Result<Zip> {
    let known = zip::read::Config { archive_offset: zip::read::ArchiveOffset::Known(0) };
    match zip::ZipArchive::with_config(known, BufReader::new(File::open(path)?)) {
        Ok(z) => Ok(z),
        Err(_) => Ok(zip::ZipArchive::new(BufReader::new(File::open(path)?))?),
    }
}

#[derive(Serialize, Deserialize)]
pub struct Listing {
    pub kind: Kind,
    /// Solid RARs can only be decoded front to back; others allow seeking.
    pub solid: bool,
    /// Image entry names in reading order.
    pub pages: Vec<String>,
    /// A RAR's pages that can be got at directly, by page (see rarindex.rs).
    #[serde(default)]
    pub parts: Vec<Option<Part>>,
    /// Where a RAR's opening headers end.
    #[serde(default)]
    pub head: u64,
}

/// Where a RAR page sits in the file, so it can be read without walking the archive to it.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Part {
    /// Its block (header and data): where it starts, and how long it is.
    block: (u64, u64),
    /// Its bytes as they are, when stored uncompressed.
    data: Option<(u64, u64)>,
    crc: u32,
}

/// An attribute of an XML tag, by name.
fn xml_attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let wanted = format!("{name}=");
    let (start, _) = tag.match_indices(&wanted).find(|(i, _)| tag[..*i].ends_with(char::is_whitespace))?;
    let value = &tag[start + wanted.len()..];
    let quote = value.chars().next()?;
    let rest = &value[1..];
    Some(&rest[..rest.find(quote)?])
}

/// A path as an EPUB writes it (relative to `base`, maybe with %20s) as the name inside the ZIP.
fn epub_path(base: &str, href: &str) -> String {
    let mut bytes = Vec::new();
    let raw = href.split(['#', '?']).next().unwrap_or("").as_bytes();
    let mut i = 0;
    while i < raw.len() {
        let hex = (raw[i] == b'%' && i + 3 <= raw.len()).then(|| std::str::from_utf8(&raw[i + 1..i + 3]).ok()).flatten();
        match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(b) => {
                bytes.push(b);
                i += 3;
            }
            None => {
                bytes.push(raw[i]);
                i += 1;
            }
        }
    }
    let href = String::from_utf8_lossy(&bytes);
    let mut parts: Vec<&str> = if href.starts_with('/') { Vec::new() } else { base.split('/').filter(|p| !p.is_empty()).collect() };
    for p in href.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    parts.join("/")
}

/// An EPUB's pictures in reading order: each page its contents list, and the pictures on it.
fn epub_pages(z: &mut Zip) -> Option<Vec<String>> {
    fn text(z: &mut Zip, name: &str) -> Option<String> {
        let mut s = String::new();
        zip_entry(z, name).ok()?.read_to_string(&mut s).ok()?;
        Some(s)
    }
    let tag = regex::Regex::new(r"<[^>]+>").ok()?;
    let picture = regex::Regex::new(r#"(?is)<(?:img|image)\b[^>]*?\s(?:src|href|xlink:href)\s*=\s*["']([^"']+)["']"#).ok()?;
    let container = text(z, "META-INF/container.xml")?;
    let rootfile = tag.find_iter(&container).map(|m| m.as_str()).find(|t| t.starts_with("<rootfile") && !t.starts_with("<rootfiles"))?;
    let opf_name = xml_attr(rootfile, "full-path")?.to_string();
    let opf = text(z, &opf_name)?;
    let base = opf_name.rsplit_once('/').map_or("", |(d, _)| d).to_string();
    let mut items: HashMap<String, String> = HashMap::new();
    let mut spine = Vec::new();
    for t in tag.find_iter(&opf).map(|m| m.as_str()) {
        if t.starts_with("<item") && !t.starts_with("<itemref") {
            if let (Some(id), Some(href)) = (xml_attr(t, "id"), xml_attr(t, "href")) {
                items.insert(id.to_string(), epub_path(&base, href));
            }
        } else if t.starts_with("<itemref")
            && let Some(id) = xml_attr(t, "idref") {
            spine.push(id.to_string());
        }
    }
    let mut pages: Vec<String> = Vec::new();
    for id in spine {
        let Some(name) = items.get(&id) else { continue };
        if is_image(name) {
            pages.push(name.clone());
            continue;
        }
        let Some(page) = text(z, name) else { continue };
        let dir = name.rsplit_once('/').map_or("", |(d, _)| d);
        pages.extend(picture.captures_iter(&page).map(|c| epub_path(dir, &c[1])).filter(|p| is_image(p)));
    }
    let names: HashSet<String> = z.file_names().filter_map(|n| n.ok().map(|n| n.into_owned())).collect();
    let mut seen = HashSet::new();
    pages.retain(|p| names.contains(p) && seen.insert(p.clone()));
    (!pages.is_empty()).then_some(pages)
}

pub fn list(path: &Path) -> Result<Listing> {
    let kind = detect(path)?;
    let mut pages = Vec::new();
    let mut solid = false;
    let (mut parts, mut head) = (Vec::new(), 0);
    // An EPUB says what order its pages go in; anything else goes by their names.
    let mut in_order = false;
    match kind {
        Kind::Zip => {
            let mut z = open_zip(path)?;
            let epub = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("epub"));
            match epub.then(|| epub_pages(&mut z)).flatten() {
                Some(ordered) => {
                    pages = ordered;
                    in_order = true;
                }
                None => {
                    for n in z.file_names() {
                        let n = n?;
                        if is_image(&n) {
                            pages.push(n.into_owned());
                        }
                    }
                }
            }
        }
        Kind::SevenZ => {
            let arc = sevenz_rust2::Archive::open(path)?;
            pages = arc.files.iter().filter(|f| !f.is_directory() && is_image(f.name())).map(|f| f.name().to_string()).collect();
            solid = arc.is_solid && arc.blocks.len() <= 1;
            parts = vec![None; pages.len()];
        }
        Kind::Pdf => {
            pages = (1..=crate::pdf::page_count(path)?).map(|n| format!("{n:05}.png")).collect();
        }
        Kind::Folder => {
            for e in fs::read_dir(path)? {
                let e = e?;
                let n = e.file_name().to_string_lossy().into_owned();
                if e.file_type()?.is_file() && is_image(&n) {
                    pages.push(n);
                }
            }
        }
        Kind::Rar => {
            (pages, solid, parts, head) = match crate::rarindex::entries(path).ok().and_then(rar_listing) {
                Some(l) => l,
                None => rar_listing_unrar(path)?,
            };
        }
    }
    if pages.is_empty() {
        bail!("No pages found in this archive");
    }
    if !in_order {
        sort_pages(&mut pages);
    }
    Ok(Listing { kind, solid, pages, parts, head })
}

/// What a CBR listing finds: its pages, whether it's solid, where each page sits, and where its
/// opening headers end.
type RarListing = (Vec<String>, bool, Vec<Option<Part>>, u64);

/// A CBR listed from its headers alone (see rarindex.rs): read once, seeking past the pages, which
/// off a USB drive is several times quicker than unrar walking them, and needed anyway for where
/// each page sits. None when unrar must say: a name that may read differently there, or a page
/// with no checksum to check it by.
fn rar_listing(ix: crate::rarindex::Index) -> Option<RarListing> {
    if !ix.files.iter().all(|e| e.sure_name && e.crc.is_some()) {
        return None;
    }
    let mut pages: Vec<String> = ix.files.iter().filter(|e| is_image(&e.name)).map(|e| e.name.clone()).collect();
    sort_pages(&mut pages);
    let mut parts = vec![None; pages.len()];
    let mut head = 0;
    if !ix.solid {
        let at: HashMap<&str, Part> = ix
            .files
            .iter()
            .filter(|e| e.alone)
            .map(|e| (e.name.as_str(), Part { block: e.block, data: e.stored, crc: e.crc.unwrap_or_default() }))
            .collect();
        parts = pages.iter().map(|p| at.get(p.as_str()).copied()).collect();
        head = ix.head;
    }
    Some((pages, ix.solid, parts, head))
}

/// A CBR listed by unrar, with where each page sits from its headers when the two agree.
fn rar_listing_unrar(path: &Path) -> Result<RarListing> {
    let arc = unrar::Archive::new(path).open_for_listing()?;
    let solid = arc.is_solid();
    let mut pages = Vec::new();
    // Every file in archive order, to line up with the headers read for parts.
    let mut files = Vec::new();
    for e in arc {
        let e = e?;
        if e.is_file() {
            let n = rar_name(&e);
            if is_image(&n) {
                pages.push(n.clone());
            }
            files.push((n, e.unpacked_size, e.file_crc));
        }
    }
    // Only when the headers tell the same story as unrar: as many files, the same sizes.
    let found = crate::rarindex::entries(path).ok().filter(|ix| {
        ix.files.len() == files.len() && ix.files.iter().zip(&files).all(|(e, f)| e.unpacked == f.1)
    });
    sort_pages(&mut pages);
    let (mut parts, mut head) = (vec![None; pages.len()], 0);
    if let Some(ix) = found.filter(|_| !solid) {
        let at: HashMap<&str, Part> = ix
            .files
            .iter()
            .zip(&files)
            .filter(|(e, _)| e.alone)
            .map(|(e, f)| (f.0.as_str(), Part { block: e.block, data: e.stored, crc: f.2 }))
            .collect();
        parts = pages.iter().map(|p| at.get(p.as_str()).copied()).collect();
        head = ix.head;
    }
    Ok((pages, solid, parts, head))
}

/// Read a single named entry from a RAR by streaming until we reach it.
pub(crate) fn rar_read_one(path: &Path, want: &str) -> Result<Vec<u8>> {
    let mut arc = unrar::Archive::new(path).open_for_processing()?;
    while let Some(h) = arc.read_header()? {
        if rar_name(h.entry()) == want {
            let (data, _) = h.read()?;
            return Ok(data);
        }
        arc = h.skip()?;
    }
    bail!("{want} not found in archive")
}

/// How much of a page is read to learn its size.
const HEAD: u64 = 64 * 1024;

/// The pages looked at to tell whether a book's pages are long.
fn samples(n: usize) -> [usize; 3] {
    [n / 3, n / 2, n * 2 / 3]
}

fn head_size(bytes: Vec<u8>) -> Option<(u32, u32)> {
    image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?.into_dimensions().ok()
}

fn mostly_tall(sizes: &[(u32, u32)]) -> bool {
    const TALL: f64 = 2.0;
    sizes.iter().filter(|(w, h)| f64::from(*h) / f64::from((*w).max(1)) >= TALL).count() * 2 > sizes.len()
}

/// Tiny least-recently-used map; capacities here are single digits.
struct Lru<V> {
    cap: usize,
    items: Vec<(i64, V)>,
}

impl<V: Clone> Lru<V> {
    fn new(cap: usize) -> Self {
        Self { cap, items: Vec::new() }
    }
    fn get(&mut self, k: i64) -> Option<V> {
        let i = self.items.iter().position(|(key, _)| *key == k)?;
        let item = self.items.remove(i);
        let v = item.1.clone();
        self.items.push(item);
        Some(v)
    }
    /// Inserts and returns whatever got evicted.
    fn remove(&mut self, k: i64) -> Option<V> {
        let i = self.items.iter().position(|(key, _)| *key == k)?;
        Some(self.items.remove(i).1)
    }
    fn put(&mut self, k: i64, v: V) -> Option<V> {
        self.items.retain(|(key, _)| *key != k);
        self.items.push((k, v));
        if self.items.len() > self.cap {
            Some(self.items.remove(0).1)
        } else {
            None
        }
    }
}

/// Unpacking a truly solid CBR/CB7 straight into RAM first, spilling overflow pages to a
/// per-session temp folder deleted automatically on book close / release / app exit.
struct SolidJob {
    id: i64,
    stamp: FileStamp,
    temp_dir: Mutex<Option<PathBuf>>,
    state: Mutex<SolidState>,
    cv: Condvar,
    cancel: AtomicBool,
}

impl SolidJob {
    fn spill_dir(&self) -> Result<PathBuf> {
        let mut guard = self.temp_dir.lock().unwrap();
        if let Some(ref d) = *guard {
            return Ok(d.clone());
        }
        let d = std::env::temp_dir().join(format!("aion-solid-{}-{}", std::process::id(), self.id));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d)?;
        *guard = Some(d.clone());
        Ok(d)
    }

    fn read_spill(&self, index: usize) -> Option<Vec<u8>> {
        let dir = self.temp_dir.lock().unwrap().clone()?;
        fs::read(dir.join(index.to_string())).ok()
    }

    fn cleanup_spill(&self) {
        if let Some(dir) = self.temp_dir.lock().unwrap().take() {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

impl Drop for SolidJob {
    fn drop(&mut self) {
        self.cleanup_spill();
    }
}

#[derive(Default)]
struct SolidState {
    done: bool,
    error: Option<String>,
    /// The page unpacked last.
    last: Option<usize>,
    /// Pages unpacked so far (either in RAM cache or spill dir).
    ready: HashSet<usize>,
}

/// A remembered page list, valid while the file's size and modification time match.
#[derive(Serialize, Deserialize)]
struct SavedListing {
    size: u64,
    mtime: u64,
    listing: Listing,
}

pub(crate) fn file_stamp(path: &Path) -> Option<FileStamp> {
    let m = fs::metadata(path).ok()?;
    let mtime = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    Some((m.len(), mtime))
}

/// Open copies of one ZIP, free for the taking: each read takes one, so reads run side by side.
type ZipHandle = Arc<Mutex<Vec<Zip>>>;

pub struct Archives {
    listings_dir: PathBuf,
    listings: Mutex<Lru<Arc<Listing>>>,
    /// Books being listed: a second asker waits for the first rather than read it all again.
    listing_now: Mutex<std::collections::HashMap<i64, Arc<Mutex<()>>>>,
    /// Pages being shrunk to the screen, in the same way: (book, page, height).
    shrinking_now: Mutex<std::collections::HashMap<(i64, usize, u32), Arc<Mutex<()>>>>,
    zips: Mutex<Lru<ZipHandle>>,
    solids: Mutex<Lru<Arc<SolidJob>>>,
    /// Cached RAR opening header bytes (tiny, ~20-60 bytes) so `rar_direct` skips re-reading them.
    rar_heads: Mutex<Lru<Arc<[u8]>>>,
    pub cache: Arc<PageCache>,
    pub sched: Arc<Scheduler>,
    /// Numbers ephemeral temp files used by the rare `unrar` fallback.
    scratch: AtomicU64,
}

impl Archives {
    pub fn new(cache_dir: &Path) -> Self {
        let listings_dir = cache_dir.join("listings");
        Self {
            listings_dir,
            listings: Mutex::new(Lru::new(16)),
            listing_now: Mutex::default(),
            shrinking_now: Mutex::default(),
            zips: Mutex::new(Lru::new(4)),
            solids: Mutex::new(Lru::new(4)),
            rar_heads: Mutex::new(Lru::new(8)),
            cache: Arc::new(PageCache::new()),
            sched: Arc::new(Scheduler::new()),
            scratch: AtomicU64::new(0),
        }
    }

    /// Clean up all per-session solid temp folders owned by this process (called on app exit).
    pub fn cleanup_temp(&self) {
        let jobs: Vec<Arc<SolidJob>> = {
            let mut solids = self.solids.lock().unwrap();
            let list = solids.items.drain(..).map(|(_, j)| j).collect();
            list
        };
        for job in jobs {
            job.cancel.store(true, Ordering::Relaxed);
            job.cv.notify_all();
            job.cleanup_spill();
        }
        let prefix = format!("aion-solid-{}-", std::process::id());
        let rar_prefix = format!("aion-rar-{}-", std::process::id());
        for e in fs::read_dir(std::env::temp_dir()).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with(&prefix) {
                let _ = fs::remove_dir_all(e.path());
            } else if name.starts_with(&rar_prefix) {
                let _ = fs::remove_file(e.path());
            }
        }
    }

    pub fn open_session(&self, id: i64) {
        self.cache.open_session(id);
    }

    pub fn close_session(&self, id: i64) {
        if self.cache.close_session(id) {
            self.zips.lock().unwrap().remove(id);
            crate::pdf::release(id);
            if let Some(job) = self.solids.lock().unwrap().remove(id) {
                job.cancel.store(true, Ordering::Relaxed);
                job.cv.notify_all();
                job.cleanup_spill();
            }
            self.sched.clear_book(id);
            self.cache.evict_if_closed(id);
            // A page already being read when the book closed lands after the first sweep.
            let cache = self.cache.clone();
            std::thread::spawn(move || {
                std::thread::sleep(CLOSE_SWEEP_DELAY);
                cache.evict_if_closed(id);
            });
        }
    }

    /// Close a book's file, its pages staying in memory: an open one can't be renamed or moved in
    /// Explorer. Not while it's being read.
    pub fn close_file(&self, id: i64) {
        if self.cache.only_ready(id) {
            self.zips.lock().unwrap().remove(id);
            crate::pdf::release(id);
        }
    }

    /// Hold on to the first pages of a book that may be opened next, letting go of an earlier one's.
    pub fn keep_ready(&self, id: i64) {
        if let Some(old) = self.cache.keep_ready(id)
            && !self.cache.has_session(old)
        {
            self.zips.lock().unwrap().remove(old);
            crate::pdf::release(old);
            self.cache.evict_if_closed(old);
        }
    }

    /// Store an already-parsed listing (e.g. from `open_path`) so `open_comic` doesn't re-list it.
    pub fn cache_listing(&self, id: i64, listing: Listing) {
        self.listings.lock().unwrap().put(id, Arc::new(listing));
    }

    pub fn listing(&self, id: i64, path: &Path) -> Result<Arc<Listing>> {
        if let Some(l) = self.listings.lock().unwrap().get(id) {
            return Ok(l);
        }
        let gate = self.listing_now.lock().unwrap().entry(id).or_default().clone();
        let _turn = gate.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(l) = self.listings.lock().unwrap().get(id) {
            return Ok(l);
        }
        let listed = match self.saved_listing(id, path) {
            Some(l) => Ok(l),
            None => list(path).inspect(|l| self.save_listing(id, path, l)),
        }
        .map(Arc::new);
        if let Ok(l) = &listed {
            self.listings.lock().unwrap().put(id, l.clone());
        }
        self.listing_now.lock().unwrap().remove(&id);
        listed
    }

    // Only CBR header listings are kept on disk: listing a large CBR seeks every header, whereas
    // CBZ, CB7, PDF, and folders list in a few milliseconds without disk state.
    fn saved_listing(&self, id: i64, path: &Path) -> Option<Listing> {
        if id < 0 {
            return None;
        }
        let saved: SavedListing = serde_json::from_slice(&fs::read(self.listings_dir.join(format!("{id}.json"))).ok()?).ok()?;
        let current = saved.listing.kind == Kind::Rar && saved.listing.parts.len() == saved.listing.pages.len();
        (current && file_stamp(path)? == (saved.size, saved.mtime)).then_some(saved.listing)
    }

    fn save_listing(&self, id: i64, path: &Path, listing: &Listing) {
        if listing.kind != Kind::Rar {
            return;
        }
        let Some((size, mtime)) = file_stamp(path).filter(|_| id > 0) else { return };
        let saved = SavedListing {
            size,
            mtime,
            listing: Listing {
                kind: listing.kind,
                solid: listing.solid,
                pages: listing.pages.clone(),
                parts: listing.parts.clone(),
                head: listing.head,
            },
        };
        if let Ok(json) = serde_json::to_vec(&saved) {
            let _ = fs::create_dir_all(&self.listings_dir);
            let _ = fs::write(self.listings_dir.join(format!("{id}.json")), json);
        }
    }

    /// Prune legacy non-CBR listing JSONs from `cache/listings/` (called off the startup path).
    pub fn prune_non_rar_listings(&self) {
        for e in fs::read_dir(&self.listings_dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "json")
                && let Ok(bytes) = fs::read(&p)
                && let Ok(saved) = serde_json::from_slice::<SavedListing>(&bytes)
                && saved.listing.kind != Kind::Rar
            {
                let _ = fs::remove_file(&p);
            }
        }
    }

    /// Read a page with full-resolution bytes, backed by the unified RAM cache and `SingleFlight`.
    pub fn raw_page(&self, id: i64, path: &Path, index: usize, priority: Priority) -> Result<RawPage> {
        self.load_raw(id, path, index, priority, true)
    }

    /// A page for work in the background, not kept in RAM unless it already is: a pass over a whole
    /// book mustn't push out the pages around the reader.
    fn raw_page_passing(&self, id: i64, path: &Path, index: usize) -> Result<RawPage> {
        self.load_raw(id, path, index, Priority::Background, false)
    }

    fn load_raw(&self, id: i64, path: &Path, index: usize, priority: Priority, keep: bool) -> Result<RawPage> {
        let stamp = file_stamp(path).unwrap_or((0, 0));
        if let Some(hit) = self.cache.get_raw(id, stamp, index) {
            return Ok(hit);
        }
        let Some(_permit) = self.sched.enter(id, index, priority) else {
            bail!("skipped")
        };
        let listing = self.listing(id, path)?;
        let name = listing
            .pages
            .get(index)
            .ok_or_else(|| anyhow!("page {index} out of range"))?;
        let mime = mime_for(name);
        self.cache.get_or_load_raw(id, stamp, index, keep, || {
            let data = match listing.kind {
                Kind::Zip => self.zip_read(id, path, name)?,
                Kind::Rar => self.rar_read(id, path, stamp, &listing, index)?,
                Kind::SevenZ => self.sevenz_read(id, path, stamp, &listing, index)?,
                Kind::Folder => fs::read(path.join(name))?,
                Kind::Pdf => crate::pdf::page_png_for(id, path, index)?,
            };
            let dims = page_size(&data).ok();
            Ok(RawPage { bytes: Arc::from(data), mime, dims })
        })
    }

    pub fn page(&self, id: i64, path: &Path, index: usize) -> Result<(Vec<u8>, &'static str)> {
        let raw = self.raw_page(id, path, index, Priority::Foreground)?;
        Ok((raw.bytes.to_vec(), raw.mime))
    }

    /// Foreground page request used by the reader's `/page/` route.
    pub fn page_first(&self, id: i64, path: &Path, index: usize) -> Result<(Vec<u8>, &'static str)> {
        let raw = self.raw_page(id, path, index, Priority::Foreground)?;
        Ok((raw.bytes.to_vec(), raw.mime))
    }

    /// Screen-height page for `/screen/{id}/{n}/{h}`: renders PDFs directly at screen height as
    /// JPEG, passes normal-sized scans through unchanged, and SIMD-resizes oversized scans in RAM.
    pub fn screen_page(&self, id: i64, path: &Path, index: usize, height: u32, priority: Priority) -> Result<(Vec<u8>, &'static str, Option<(u32, u32)>)> {
        let stamp = file_stamp(path).unwrap_or((0, 0));
        if let Some(cached) = self.cache.get_screen(id, stamp, index, height) {
            let dims = self.cache.get_dims(id, stamp, index);
            match cached {
                Some(copy) => return Ok((copy.to_vec(), "image/jpeg", dims)),
                None => {
                    if let Some(raw) = self.cache.get_raw(id, stamp, index) {
                        return Ok((raw.bytes.to_vec(), raw.mime, raw.dims.or(dims)));
                    }
                }
            }
        }
        let listing = self.listing(id, path)?;
        if listing.kind == Kind::Pdf {
            if index >= listing.pages.len() {
                bail!("page {index} out of range");
            }
            let Some(_permit) = self.sched.enter(id, index, priority) else {
                bail!("skipped")
            };
            if let Some(Some(copy)) = self.cache.get_screen(id, stamp, index, height) {
                return Ok((copy.to_vec(), "image/jpeg", self.cache.get_dims(id, stamp, index)));
            }
            let (bytes, mime, dims) = crate::pdf::page_screen_for(id, path, index, height)?;
            self.cache.put_dims(id, stamp, index, dims);
            if mime == "image/jpeg" {
                self.cache.put_screen(id, stamp, index, height, Some(Arc::from(bytes.as_slice())));
            }
            return Ok((bytes, mime, Some(dims)));
        }
        let raw = self.raw_page(id, path, index, priority)?;
        let dims = raw.dims.or_else(|| page_size(&raw.bytes).ok());
        if let Some(d) = dims {
            self.cache.put_dims(id, stamp, index, d);
        }
        let key = (id, index, height);
        let gate = self.shrinking_now.lock().unwrap().entry(key).or_default().clone();
        let _turn = gate.lock().unwrap_or_else(|e| e.into_inner());
        let copy = match self.cache.get_screen(id, stamp, index, height) {
            Some(done) => Ok(done),
            None => make_screen_copy_fast(&raw.bytes, height, dims).map(|copy| {
                let copy: Option<Arc<[u8]>> = copy.map(Arc::from);
                self.cache.put_screen(id, stamp, index, height, copy.clone());
                copy
            }),
        };
        self.shrinking_now.lock().unwrap().remove(&key);
        Ok(match copy? {
            Some(copy) => (copy.to_vec(), "image/jpeg", dims),
            None => (raw.bytes.to_vec(), raw.mime, dims),
        })
    }

    /// Small 320x480 JPEG thumbnail backed by the RAM cache at Background priority. Only the
    /// thumbnail is kept, not the page it's made from.
    pub fn thumb_page(&self, id: i64, path: &Path, index: usize) -> Result<Vec<u8>> {
        let stamp = file_stamp(path).unwrap_or((0, 0));
        if let Some(hit) = self.cache.get_thumb(id, stamp, index) {
            return Ok(hit.to_vec());
        }
        let listing = self.listing(id, path)?;
        let bytes = if listing.kind == Kind::Pdf {
            Arc::from(self.screen_page(id, path, index, 480, Priority::Background)?.0)
        } else {
            self.raw_page_passing(id, path, index)?.bytes
        };
        let thumb = make_page_thumb(&bytes)?;
        self.cache.put_thumb(id, stamp, index, Arc::from(thumb.as_slice()));
        Ok(thumb)
    }

    /// Original page dimensions from cache, PDF metadata, or the page's first 64 KB (no full decode).
    pub fn peek_dims(&self, id: i64, path: &Path, index: usize) -> Option<(u32, u32)> {
        let stamp = file_stamp(path).unwrap_or((0, 0));
        if let Some(d) = self.cache.get_dims(id, stamp, index) {
            return Some(d);
        }
        if let Some(raw) = self.cache.get_raw(id, stamp, index) {
            let d = raw.dims.or_else(|| page_size(&raw.bytes).ok())?;
            self.cache.put_dims(id, stamp, index, d);
            return Some(d);
        }
        let listing = self.listing(id, path).ok()?;
        let d = match listing.kind {
            Kind::Pdf => crate::pdf::page_dims_for(id, path, index).ok()?,
            _ => {
                let head = self.page_head(id, path, &listing, index)?;
                page_size(&head).ok()?
            }
        };
        self.cache.put_dims(id, stamp, index, d);
        Some(d)
    }

    /// A page already in memory, even if its file can't be reached anymore.
    pub fn page_in_ram(&self, id: i64, index: usize) -> Option<Vec<u8>> {
        self.cache.any_page(id, index).map(|b| b.to_vec())
    }

    /// A page for background work (panels, Home resume thumbs) without starting a solid unpack or
    /// keeping the page in RAM.
    pub fn page_if_ready(&self, id: i64, path: &Path, index: usize) -> Result<Option<Vec<u8>>> {
        let stamp = file_stamp(path).unwrap_or((0, 0));
        if let Some(hit) = self.cache.get_raw(id, stamp, index) {
            return Ok(Some(hit.bytes.to_vec()));
        }
        let listing = self.listing(id, path)?;
        match listing.kind {
            Kind::Rar => {
                if let Some(job) = self.solids.lock().unwrap().get(id)
                    && let Some(data) = job.read_spill(index)
                {
                    return Ok(Some(data));
                }
                if listing.parts.get(index).is_some_and(|p| p.is_some()) {
                    return Ok(Some(self.raw_page_passing(id, path, index)?.bytes.to_vec()));
                }
                Ok(None)
            }
            Kind::SevenZ => {
                if listing.solid {
                    if let Some(job) = self.solids.lock().unwrap().get(id)
                        && let Some(data) = job.read_spill(index)
                    {
                        return Ok(Some(data));
                    }
                    return Ok(None);
                }
                Ok(Some(self.raw_page_passing(id, path, index)?.bytes.to_vec()))
            }
            _ => Ok(Some(self.raw_page_passing(id, path, index)?.bytes.to_vec())),
        }
    }

    /// Whether a book requires single-stream solid unpacking (used to avoid unpacking on Home / idle).
    pub fn is_solid_book(&self, id: i64, path: &Path) -> bool {
        self.listing(id, path).is_ok_and(|l| l.solid)
    }

    /// A CBR page got at directly (see rarindex.rs): read straight from the file if stored as-is,
    /// else unpacked purely in memory via `rar-reader` (falling back to `unrar` in OS temp).
    fn rar_direct(&self, id: i64, path: &Path, listing: &Listing, index: usize) -> Option<Vec<u8>> {
        use std::io::{Seek, SeekFrom};
        let part = listing.parts.get(index).copied().flatten()?;
        match part.data {
            Some((at, len)) => {
                let mut f = File::open(path).ok()?;
                f.seek(SeekFrom::Start(at)).ok()?;
                let mut buf = vec![0u8; len as usize];
                f.read_exact(&mut buf).ok()?;
                (crc32fast::hash(&buf) == part.crc).then_some(buf)
            }
            None => {
                let mut f = File::open(path).ok()?;
                let head_bytes = self.rar_head_bytes(id, &mut f, listing.head)?;
                let n = self.scratch.fetch_add(1, Ordering::Relaxed);
                let tmp = std::env::temp_dir().join(format!("aion-rar-{}-{n}.rar", std::process::id()));
                crate::rarindex::unpack_alone_with_head(&mut f, &head_bytes, part.block, &tmp).ok()
            }
        }
    }

    fn rar_head_bytes(&self, id: i64, f: &mut File, head: u64) -> Option<Arc<[u8]>> {
        if let Some(h) = self.rar_heads.lock().unwrap().get(id)
            && h.len() as u64 == head
        {
            return Some(h);
        }
        let mut buf = vec![0u8; head as usize];
        f.read_exact(&mut buf).ok()?;
        let arc: Arc<[u8]> = Arc::from(buf);
        self.rar_heads.lock().unwrap().put(id, arc.clone());
        Some(arc)
    }

    /// First page without kicking off a full RAR extraction (used for covers).
    pub fn cover_page(&self, id: i64, path: &Path) -> Result<Vec<u8>> {
        let mut listed = self.listings.lock().unwrap().get(id).is_some();
        if !listed
            && let Some(saved) = self.saved_listing(id, path)
        {
            self.listings.lock().unwrap().put(id, Arc::new(saved));
            listed = true;
        }
        if !listed
            && detect(path).ok() == Some(Kind::Rar)
            && let Some(page) = self.rar_cover(id, path)
        {
            return Ok(page);
        }
        self.first_page(id, path)
    }

    fn rar_cover(&self, id: i64, path: &Path) -> Option<Vec<u8>> {
        use std::io::{Seek, SeekFrom};
        let ix = crate::rarindex::entries(path).ok()?;
        let first = ix
            .files
            .iter()
            .filter(|e| is_image(&e.name))
            .min_by(|a, b| natord::compare_ignore_case(&a.name, &b.name))?;
        let (stored, alone, block, head) = (first.stored, first.alone, first.block, ix.head);
        if let Some((pages, solid, parts, lhead)) = rar_listing(ix)
            && !pages.is_empty()
        {
            let listing = Listing { kind: Kind::Rar, solid, pages, parts, head: lhead };
            self.save_listing(id, path, &listing);
            self.listings.lock().unwrap().put(id, Arc::new(listing));
        }
        match (stored, alone) {
            (Some((at, len)), _) => {
                let mut f = File::open(path).ok()?;
                f.seek(SeekFrom::Start(at)).ok()?;
                let mut buf = vec![0u8; len as usize];
                f.read_exact(&mut buf).ok()?;
                Some(buf)
            }
            (None, true) => {
                let n = self.scratch.fetch_add(1, Ordering::Relaxed);
                let tmp = std::env::temp_dir().join(format!("aion-rar-{}-cover-{n}.rar", std::process::id()));
                crate::rarindex::unpack_alone(path, head, block, &tmp).ok()
            }
            (None, false) => None,
        }
    }

    pub fn first_page(&self, id: i64, path: &Path) -> Result<Vec<u8>> {
        let listing = self.listing(id, path)?;
        match listing.kind {
            Kind::Zip => self.zip_read(id, path, &listing.pages[0]),
            Kind::Rar => match self.rar_direct(id, path, &listing, 0) {
                Some(data) => Ok(data),
                None => rar_read_one(path, &listing.pages[0]),
            },
            Kind::Folder => Ok(fs::read(path.join(&listing.pages[0]))?),
            Kind::SevenZ => Ok(sevenz_rust2::ArchiveReader::open(path, sevenz_rust2::Password::empty())?.read_file(&listing.pages[0])?),
            Kind::Pdf => crate::pdf::page_png_for(id, path, 0),
        }
    }

    /// Whether a book's pages are the long kind a webtoon is made of, from a few in the middle.
    /// Asks nothing of a book that would need unpacking first, or of a PDF, which has no such pages.
    pub fn pages_look_tall(&self, id: i64, path: &Path) -> bool {
        let Ok(listing) = self.listing(id, path) else { return false };
        let n = listing.pages.len();
        if listing.kind == Kind::Pdf || n < 3 {
            return false;
        }
        let sizes: Vec<(u32, u32)> = std::thread::scope(|s| {
            let looks: Vec<_> = samples(n)
                .into_iter()
                .map(|i| {
                    let listing = &listing;
                    s.spawn(move || {
                        self.page_head(id, path, listing, i)
                            .and_then(head_size)
                            .or_else(|| self.page_if_ready(id, path, i).ok().flatten().and_then(head_size))
                    })
                })
                .collect();
            looks.into_iter().filter_map(|h| h.join().ok().flatten()).collect()
        });
        mostly_tall(&sizes)
    }

    /// What opening a book for the first time has to find out, found out ahead of time: a CBR's page
    /// list is saved, and whether its pages are long is returned. None when it can't be read. Leaves
    /// the file closed.
    pub fn look_through(&self, id: i64, path: &Path) -> Option<bool> {
        let listing = match self.saved_listing(id, path) {
            Some(l) => l,
            None => {
                let l = list(path).ok()?;
                self.save_listing(id, path, &l);
                l
            }
        };
        let n = listing.pages.len();
        if listing.kind == Kind::Pdf || n < 3 {
            return Some(false);
        }
        let mut zip = if listing.kind == Kind::Zip { Some(open_zip(path).ok()?) } else { None };
        let sizes: Vec<(u32, u32)> = samples(n)
            .into_iter()
            .filter_map(|i| match zip.as_mut() {
                Some(z) => {
                    let mut head = Vec::new();
                    zip_entry(z, &listing.pages[i]).ok()?.take(HEAD).read_to_end(&mut head).ok()?;
                    head_size(head)
                }
                None => self
                    .page_head(id, path, &listing, i)
                    .and_then(head_size)
                    .or_else(|| self.page_if_ready(id, path, i).ok().flatten().and_then(head_size)),
            })
            .collect();
        Some(mostly_tall(&sizes))
    }

    /// Let go of a book's file handles, RAM entries, solid temp dir, and saved listing.
    pub fn release(&self, id: i64) {
        self.release_open(id);
        let _ = fs::remove_file(self.listings_dir.join(format!("{id}.json")));
    }

    /// After a scan: forget the books whose files changed, moved or went, and close idle file
    /// handles (a drive may have been away), keeping the pages held for every other book.
    pub fn release_changed(&self, changed: &[i64]) {
        self.zips.lock().unwrap().items.clear();
        crate::pdf::release_all();
        for &id in changed {
            self.release_open(id);
        }
    }

    fn release_open(&self, id: i64) {
        self.zips.lock().unwrap().remove(id);
        crate::pdf::release(id);
        self.listings.lock().unwrap().remove(id);
        self.rar_heads.lock().unwrap().remove(id);
        self.sched.clear_book(id);
        if let Some(job) = self.solids.lock().unwrap().remove(id) {
            job.cancel.store(true, Ordering::Relaxed);
            job.cv.notify_all();
            let st = job.state.lock().unwrap();
            let _ = job.cv.wait_timeout_while(st, Duration::from_secs(5), |s| !s.done);
            job.cleanup_spill();
        }
        self.cache.evict_book(id);
    }

    /// Evict all open file handles and RAM page entries (e.g. after root/path invalidation).
    pub fn release_all(&self) {
        self.zips.lock().unwrap().items.clear();
        crate::pdf::release_all();
        self.listings.lock().unwrap().items.clear();
        self.rar_heads.lock().unwrap().items.clear();
        self.cleanup_temp();
        self.cache.clear();
    }

    /// The first HEAD bytes of a page, without reading the rest: enough for its size. None when it
    /// can't be got at that way (a compressed CBR page, a solid CB7, a PDF).
    fn page_head(&self, id: i64, path: &Path, listing: &Listing, index: usize) -> Option<Vec<u8>> {
        use std::io::{Seek, SeekFrom};
        let start = |mut f: File, at: u64, len: u64| -> Option<Vec<u8>> {
            f.seek(SeekFrom::Start(at)).ok()?;
            let mut buf = Vec::new();
            f.take(len.min(HEAD)).read_to_end(&mut buf).ok()?;
            Some(buf)
        };
        let name = listing.pages.get(index)?;
        match listing.kind {
            Kind::Zip => self.zip_read_upto(id, path, name, Some(HEAD)).ok(),
            Kind::Folder => start(File::open(path.join(name)).ok()?, 0, HEAD),
            Kind::Rar => {
                let (at, len) = listing.parts.get(index).copied().flatten()?.data?;
                start(File::open(path).ok()?, at, len)
            }
            Kind::SevenZ | Kind::Pdf => None,
        }
    }

    fn zip_read(&self, id: i64, path: &Path, name: &str) -> Result<Vec<u8>> {
        self.zip_read_upto(id, path, name, None)
    }

    /// A ZIP page, or only its first `most` bytes.
    fn zip_read_upto(&self, id: i64, path: &Path, name: &str, most: Option<u64>) -> Result<Vec<u8>> {
        let handle = {
            let mut zips = self.zips.lock().unwrap();
            zips.get(id).unwrap_or_else(|| {
                let h: ZipHandle = Arc::default();
                zips.put(id, h.clone());
                h
            })
        };
        let free = handle.lock().unwrap().pop();
        let mut z = match free {
            Some(z) => z,
            None => open_zip(path)?,
        };
        let buf = {
            let mut f = zip_entry(&mut z, name)?;
            let want = most.map_or(f.size(), |m| m.min(f.size()));
            let mut buf = Vec::with_capacity(want as usize);
            (&mut f).take(want).read_to_end(&mut buf)?;
            buf
        };
        let mut spare = handle.lock().unwrap();
        if spare.len() < ZIP_SPARE {
            spare.push(z);
        }
        Ok(buf)
    }

    fn rar_read(&self, id: i64, path: &Path, stamp: FileStamp, listing: &Arc<Listing>, index: usize) -> Result<Vec<u8>> {
        // Every page can be got at by itself: zero full-book unpacking.
        if listing.parts.iter().all(|p| p.is_some()) {
            if let Some(data) = self.rar_direct(id, path, listing, index) {
                return Ok(data);
            }
            return rar_read_one(path, &listing.pages[index]);
        }
        self.solid_read(id, path, stamp, listing, index)
    }

    /// CB7 reading: direct random access for non-solid CB7, single-block decode into RAM for
    /// multi-block solid CB7, and RAM-first + per-session temp spill for single-stream solid CB7.
    fn sevenz_read(&self, id: i64, path: &Path, stamp: FileStamp, listing: &Arc<Listing>, index: usize) -> Result<Vec<u8>> {
        if listing.solid {
            return self.solid_read(id, path, stamp, listing, index);
        }
        let target_name = &listing.pages[index];
        let arc = sevenz_rust2::Archive::open(path)?;
        if !arc.is_solid {
            let mut reader = sevenz_rust2::ArchiveReader::open(path, sevenz_rust2::Password::empty())?;
            return Ok(reader.read_file(target_name)?);
        }
        // Multi-block solid 7z: decode only the single block containing `target_name` into RAM.
        let file_idx = arc
            .files
            .iter()
            .position(|f| f.name() == target_name)
            .ok_or_else(|| anyhow!("{target_name} not found in archive"))?;
        let Some(block_idx) = arc.stream_map.file_block_index.get(file_idx).copied().flatten() else {
            return Ok(Vec::new());
        };
        let page_map: HashMap<&str, usize> = listing.pages.iter().enumerate().map(|(i, n)| (n.as_str(), i)).collect();
        let mut f = File::open(path)?;
        let pw = sevenz_rust2::Password::empty();
        let mut target_data: Option<Vec<u8>> = None;
        sevenz_rust2::BlockDecoder::new(1, block_idx, &arc, &pw, &mut f).for_each_entries(&mut |entry, reader| {
            let Some(&pi) = page_map.get(entry.name()) else {
                std::io::copy(reader, &mut std::io::sink())?;
                return Ok(true);
            };
            let mut data = Vec::with_capacity(entry.size.min(16 << 20) as usize);
            reader.read_to_end(&mut data)?;
            if pi == index {
                target_data = Some(data);
            } else {
                let dims = page_size(&data).ok();
                let mime = mime_for(&listing.pages[pi]);
                self.cache.put_raw(id, stamp, pi, RawPage { bytes: Arc::from(data), mime, dims });
            }
            Ok(true)
        })?;
        target_data.ok_or_else(|| anyhow!("{target_name} not found in block"))
    }

    fn solid_read(&self, id: i64, path: &Path, stamp: FileStamp, listing: &Arc<Listing>, index: usize) -> Result<Vec<u8>> {
        let job = self.solid_job(id, path, stamp, listing, index);
        if let Some(hit) = self.cache.get_raw(id, stamp, index) {
            return Ok(hit.bytes.to_vec());
        }
        if let Some(data) = job.read_spill(index) {
            return Ok(data);
        }
        let mut st = job.state.lock().unwrap();
        let direct = listing.kind == Kind::Rar && listing.parts.get(index).is_some_and(|p| p.is_some());
        let soon = |st: &SolidState| !direct && st.last.is_some_and(|l| l < index && index - l <= RAR_SOON);
        let deadline = std::time::Instant::now() + Duration::from_millis(400);
        while !st.ready.contains(&index) && !st.done && (listing.solid || (soon(&st) && std::time::Instant::now() < deadline)) {
            st = job.cv.wait_timeout(st, Duration::from_millis(50)).unwrap().0;
        }
        let err = st.error.clone();
        drop(st);
        if let Some(hit) = self.cache.get_raw(id, stamp, index) {
            return Ok(hit.bytes.to_vec());
        }
        if let Some(data) = job.read_spill(index) {
            return Ok(data);
        }
        if listing.kind == Kind::Rar {
            if let Some(data) = self.rar_direct(id, path, listing, index) {
                return Ok(data);
            }
            if !listing.solid {
                return rar_read_one(path, &listing.pages[index]);
            }
        }
        bail!(err.unwrap_or_else(|| "page missing from archive".into()))
    }

    fn solid_job(&self, id: i64, path: &Path, stamp: FileStamp, listing: &Arc<Listing>, from: usize) -> Arc<SolidJob> {
        let mut solids = self.solids.lock().unwrap();
        if let Some(j) = solids.get(id)
            && j.stamp == stamp
        {
            return j;
        }
        self.cache.mark_solid_active(id, true);
        let job = Arc::new(SolidJob {
            id,
            stamp,
            temp_dir: Mutex::new(None),
            state: Mutex::default(),
            cv: Condvar::new(),
            cancel: AtomicBool::new(false),
        });
        if let Some(old) = solids.put(id, job.clone()) {
            old.cancel.store(true, Ordering::Relaxed);
            old.cv.notify_all();
            old.cleanup_spill();
        }
        drop(solids);
        let (j, path, listing, cache) = (job.clone(), path.to_path_buf(), listing.clone(), self.cache.clone());
        std::thread::spawn(move || {
            let res = if listing.kind == Kind::SevenZ {
                extract_7z(&j, &path, &listing, &cache)
            } else {
                extract_rar(&j, &path, &listing, from, &cache)
            };
            let mut st = j.state.lock().unwrap();
            st.done = true;
            st.error = res.err().map(|e| e.to_string());
            drop(st);
            j.cv.notify_all();
        });
        job
    }
}

pub(crate) fn cleanup_stale_temp() {
    let my_pid = std::process::id().to_string();
    for e in fs::read_dir(std::env::temp_dir()).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if let Some(rest) = name.strip_prefix("aion-solid-") {
            let pid = rest.split('-').next().unwrap_or("");
            if pid != my_pid && is_older_than(&e.path(), Duration::from_secs(3600)) {
                let _ = fs::remove_dir_all(e.path());
            }
        } else if let Some(rest) = name.strip_prefix("aion-rar-") {
            let pid = rest.split('-').next().unwrap_or("");
            if pid != my_pid && is_older_than(&e.path(), Duration::from_secs(3600)) {
                let _ = fs::remove_file(e.path());
            }
        }
    }
}

fn is_older_than(p: &Path, age: Duration) -> bool {
    fs::metadata(p).and_then(|m| m.modified()).and_then(|t| t.elapsed().map_err(|_| std::io::Error::other("clock"))).is_ok_and(|e| e > age)
}

fn store_solid_page(job: &SolidJob, cache: &PageCache, listing: &Listing, i: usize, data: Vec<u8>) -> Result<()> {
    let mime = mime_for(&listing.pages[i]);
    let dims = page_size(&data).ok();
    if cache.total_bytes() + data.len() <= SOLID_RAM_BUDGET {
        cache.put_raw(job.id, job.stamp, i, RawPage { bytes: Arc::from(data), mime, dims });
    } else {
        if let Some(d) = dims {
            cache.put_dims(job.id, job.stamp, i, d);
        }
        let dir = job.spill_dir()?;
        let tmp = dir.join(format!("{i}.part"));
        fs::write(&tmp, &data)?;
        fs::rename(&tmp, dir.join(i.to_string()))?;
    }
    let mut st = job.state.lock().unwrap();
    st.last = Some(i);
    st.ready.insert(i);
    drop(st);
    job.cv.notify_all();
    Ok(())
}

fn extract_rar(job: &SolidJob, path: &Path, listing: &Listing, from: usize, cache: &PageCache) -> Result<()> {
    let index: HashMap<&str, usize> = listing.pages.iter().enumerate().map(|(i, n)| (n.as_str(), i)).collect();
    let from = if listing.solid { 0 } else { from };
    for first_pass in [true, false] {
        if !first_pass && from == 0 {
            break;
        }
        let mut arc = unrar::Archive::new(path).open_for_processing()?;
        while let Some(h) = arc.read_header()? {
            if job.cancel.load(Ordering::Relaxed) {
                return Ok(());
            }
            let page = index.get(rar_name(h.entry()).as_str()).copied();
            let already = page.is_some_and(|i| job.state.lock().unwrap().ready.contains(&i));
            let Some(i) = page.filter(|&i| (i >= from) == first_pass && !already) else {
                arc = if listing.solid { h.read()?.1 } else { h.skip()? };
                continue;
            };
            let (data, next) = h.read()?;
            store_solid_page(job, cache, listing, i, data)?;
            arc = next;
        }
    }
    Ok(())
}

/// A single-stream solid CB7 unpacked front to back into RAM (spilling to session temp if oversized).
fn extract_7z(job: &SolidJob, path: &Path, listing: &Listing, cache: &PageCache) -> Result<()> {
    let index: HashMap<&str, usize> = listing.pages.iter().enumerate().map(|(i, n)| (n.as_str(), i)).collect();
    let mut arc = sevenz_rust2::ArchiveReader::open(path, sevenz_rust2::Password::empty())?;
    arc.for_each_entries(|entry, reader| {
        if job.cancel.load(Ordering::Relaxed) {
            return Ok(false);
        }
        let page = index.get(entry.name()).copied().filter(|i| !job.state.lock().unwrap().ready.contains(i));
        let Some(i) = page else {
            std::io::copy(reader, &mut std::io::sink())?;
            return Ok(true);
        };
        let mut data = Vec::with_capacity(entry.size.min(16 << 20) as usize);
        reader.read_to_end(&mut data)?;
        store_solid_page(job, cache, listing, i, data).map_err(|e| sevenz_rust2::Error::Other(e.to_string().into()))?;
        Ok(true)
    })?;
    Ok(())
}

// ---------- SIMD image decoding, resizing, and JPEG encoding ----------

/// Decode an image no smaller than `long_side` on its long side.
pub fn decode_at_least(bytes: &[u8], long_side: u32) -> Result<image::DynamicImage> {
    if bytes.starts_with(&[0xFF, 0xD8]) {
        if let Ok(img) = decode_jpeg_scaled(bytes, long_side) {
            return Ok(img);
        }
        if let Ok(img) = decode_jpeg_rgb_simd(bytes) {
            return Ok(img);
        }
    }
    Ok(image::load_from_memory(bytes)?)
}

fn decode_jpeg_rgb_simd(bytes: &[u8]) -> Result<image::DynamicImage> {
    use zune_core::bytestream::ZCursor;
    use zune_core::colorspace::ColorSpace;
    use zune_core::options::DecoderOptions;
    let opts = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGB);
    let mut d = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(bytes), opts);
    d.decode_headers().map_err(|e| anyhow!("{e:?}"))?;
    let px = d.decode().map_err(|e| anyhow!("{e:?}"))?;
    let info = d.info().ok_or_else(|| anyhow!("no JPEG header"))?;
    image::RgbImage::from_raw(info.width as u32, info.height as u32, px)
        .map(image::DynamicImage::ImageRgb8)
        .ok_or_else(|| anyhow!("invalid RGB buffer"))
}

fn decode_jpeg_scaled(bytes: &[u8], long_side: u32) -> Result<image::DynamicImage> {
    use jpeg_decoder::PixelFormat;
    let mut d = jpeg_decoder::Decoder::new(bytes);
    d.read_info()?;
    let info = d.info().ok_or_else(|| anyhow!("no JPEG header"))?;
    let (w, h) = (info.width as u32, info.height as u32);
    let s = (long_side as f64 / w.max(h) as f64).min(1.0);
    let want = |v: u32| ((v as f64 * s).ceil() as u16).max(1);
    let (sw, sh) = d.scale(want(w), want(h))?;
    let (sw, sh) = (sw as u32, sh as u32);
    // Only use scalar `jpeg-decoder` when IDCT scaling actually shrinks to 1/4 or smaller;
    // at 1/2 or full size, SIMD `zune-jpeg` + SIMD `fast_image_resize` is faster.
    if sw * 2 > w {
        bail!("use SIMD decoder");
    }
    let px = d.decode()?;
    let img = match d.info().map(|i| i.pixel_format) {
        Some(PixelFormat::RGB24) => image::RgbImage::from_raw(sw, sh, px).map(image::DynamicImage::ImageRgb8),
        Some(PixelFormat::L8) => image::GrayImage::from_raw(sw, sh, px).map(image::DynamicImage::ImageLuma8),
        _ => None,
    };
    img.ok_or_else(|| anyhow!("unsupported JPEG pixel format"))
}

/// Resize an RGB8 buffer using SIMD (`fast_image_resize` AVX2/SSE4.1 CatmullRom).
fn resize_rgb_simd(src_rgb: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Result<Vec<u8>> {
    use fast_image_resize::{
        images::{TypedImage, TypedImageRef},
        pixels::U8x3,
        FilterType, ResizeAlg, ResizeOptions, Resizer,
    };
    if (sw, sh) == (dw, dh) {
        return Ok(src_rgb.to_vec());
    }
    let src = TypedImageRef::<U8x3>::from_buffer(sw, sh, src_rgb).map_err(|e| anyhow!("{e}"))?;
    let mut out = vec![0u8; dw as usize * dh as usize * 3];
    let mut dst = TypedImage::<U8x3>::from_buffer(dw, dh, &mut out).map_err(|e| anyhow!("{e}"))?;
    let opts = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::CatmullRom));
    let mut resizer = Resizer::new();
    resizer.resize_typed(&src, &mut dst, Some(&opts)).map_err(|e| anyhow!("{e}"))?;
    Ok(out)
}

/// Encode an RGB8 buffer as JPEG using AVX2-accelerated `jpeg-encoder`.
fn encode_jpeg_simd(rgb: &[u8], w: u32, h: u32, quality: u8) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(((w as usize * h as usize) / 8).max(4096));
    if w <= u16::MAX as u32 && h <= u16::MAX as u32 {
        let enc = jpeg_encoder::Encoder::new(&mut out, quality);
        enc.encode(rgb, w as u16, h as u16, jpeg_encoder::ColorType::Rgb)
            .map_err(|e| anyhow!("{e}"))?;
        return Ok(out);
    }
    let img = image::RgbImage::from_raw(w, h, rgb.to_vec()).ok_or_else(|| anyhow!("invalid RGB dimensions"))?;
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode_image(&img)?;
    Ok(out)
}

/// Decode directly to grayscale (Y-only for full-res JPEGs via SIMD `zune-jpeg`, or IDCT-scaled
/// when `long_side` allows `jpeg-decoder` to decode at 1/4 or 1/8).
pub fn decode_luma_at_least(bytes: &[u8], long_side: u32) -> Result<image::GrayImage> {
    if bytes.starts_with(&[0xFF, 0xD8]) {
        if let Ok(img) = decode_jpeg_scaled(bytes, long_side) {
            return Ok(img.to_luma8());
        }
        if let Ok(gray) = decode_jpeg_luma_simd(bytes) {
            return Ok(gray);
        }
    }
    Ok(image::load_from_memory(bytes)?.to_luma8())
}

fn decode_jpeg_luma_simd(bytes: &[u8]) -> Result<image::GrayImage> {
    use zune_core::bytestream::ZCursor;
    use zune_core::colorspace::ColorSpace;
    use zune_core::options::DecoderOptions;
    let opts = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::Luma);
    let mut d = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(bytes), opts);
    d.decode_headers().map_err(|e| anyhow!("{e:?}"))?;
    if d.output_colorspace() != Some(ColorSpace::Luma) {
        bail!("JPEG output not luma");
    }
    let px = d.decode().map_err(|e| anyhow!("{e:?}"))?;
    let info = d.info().ok_or_else(|| anyhow!("no JPEG header"))?;
    image::GrayImage::from_raw(info.width as u32, info.height as u32, px)
        .ok_or_else(|| anyhow!("invalid luma buffer"))
}

/// Dimensions fitted inside `max_w x max_h` preserving aspect ratio (matching `DynamicImage::thumbnail`).
fn fit_dims(w: u32, h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    let (w, h) = (w.max(1), h.max(1));
    let ratio = (max_w as f64 / w as f64).min(max_h as f64 / h as f64);
    if ratio >= 1.0 {
        return (w, h);
    }
    (((w as f64 * ratio).round() as u32).max(1), ((h as f64 * ratio).round() as u32).max(1))
}

/// A page this much taller than the screen, or more, gets a copy at screen height.
const SCREEN_SLACK: f64 = 1.25;

/// A copy of a page at screen height `h` (a JPEG), built on the fly with SIMD resize + encode.
/// Returns `None` when the page isn't much taller than the screen so raw bytes pass straight through.
pub fn make_screen_copy_fast(bytes: &[u8], h: u32, known_dims: Option<(u32, u32)>) -> Result<Option<Vec<u8>>> {
    let Some((pw, ph)) = known_dims.or_else(|| page_size(bytes).ok()) else {
        return Ok(None);
    };
    if h == 0 || (ph as f64) < h as f64 * SCREEN_SLACK {
        return Ok(None);
    }
    let w = ((pw as f64 * h as f64 / ph as f64).round() as u32).max(1);
    let img = decode_at_least(bytes, w.max(h))?;
    let rgb = img.to_rgb8();
    let resized = resize_rgb_simd(rgb.as_raw(), rgb.width(), rgb.height(), w, h)?;
    Ok(Some(encode_jpeg_simd(&resized, w, h, 85)?))
}

#[cfg(test)]
pub fn make_screen_copy(bytes: &[u8], h: u32) -> Result<Option<Vec<u8>>> {
    make_screen_copy_fast(bytes, h, None)
}

/// A page's size from its header, without decoding it.
pub(crate) fn page_size(bytes: &[u8]) -> Result<(u32, u32)> {
    if bytes.starts_with(&[0xFF, 0xD8]) {
        let mut d = jpeg_decoder::Decoder::new(bytes);
        d.read_info()?;
        let info = d.info().ok_or_else(|| anyhow!("no JPEG header"))?;
        return Ok((info.width as u32, info.height as u32));
    }
    Ok(image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?.into_dimensions()?)
}

/// Downscale a page into a JPEG thumbnail for the library grid.
/// Returns the JPEG and the cover's shape (height / width).
pub fn make_thumbnail(bytes: &[u8]) -> Result<(Vec<u8>, f64)> {
    let (out, ratio, _) = make_thumbnail_with_color(bytes)?;
    Ok((out, ratio))
}

/// Downscale a page into a JPEG thumbnail and compute its dominant cover color in one pass
/// (without re-decoding the freshly encoded JPEG).
pub fn make_thumbnail_with_color(bytes: &[u8]) -> Result<(Vec<u8>, f64, Option<String>)> {
    let long_side = page_size(bytes)
        .map(|(w, h)| {
            let (tw, th) = fit_dims(w, h, 400, 900);
            tw.max(th)
        })
        .unwrap_or(900);
    let img = decode_at_least(bytes, long_side)?;
    let rgb = img.to_rgb8();
    let ratio = rgb.height() as f64 / rgb.width().max(1) as f64;
    let (tw, th) = fit_dims(rgb.width(), rgb.height(), 400, 900);
    let resized = resize_rgb_simd(rgb.as_raw(), rgb.width(), rgb.height(), tw, th)?;
    let thumb = image::RgbImage::from_raw(tw, th, resized).ok_or_else(|| anyhow!("invalid thumb dimensions"))?;
    let color = Some(cover_color_from_rgb(&thumb));
    let out = encode_jpeg_simd(thumb.as_raw(), tw, th, 84)?;
    Ok((out, ratio, color))
}

/// The color a cover reads as at a glance, as "#rrggbb": the strongest hue among its vivid
/// pixels (by how much of the cover it covers and how saturated it is), averaged within that hue.
/// A cover with next to no color (black and white manga, say) gets its plain average.
pub fn cover_color(bytes: &[u8]) -> Result<String> {
    let img = image::load_from_memory(bytes)?.thumbnail(48, 72).to_rgb8();
    Ok(cover_color_from_small(&img))
}

pub fn cover_color_from_rgb(img: &image::RgbImage) -> String {
    let (tw, th) = fit_dims(img.width(), img.height(), 48, 72);
    let small = image::imageops::thumbnail(img, tw, th);
    cover_color_from_small(&small)
}

fn cover_color_from_small(img: &image::RgbImage) -> String {
    const BINS: usize = 24;
    let mut weight = [0f64; BINS];
    let mut sums = [[0f64; 3]; BINS];
    let (mut all, mut n) = ([0f64; 3], 0f64);
    for p in img.pixels() {
        let [r, g, b] = p.0.map(|c| c as f64 / 255.0);
        for (s, c) in all.iter_mut().zip([r, g, b]) {
            *s += c;
        }
        n += 1.0;
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let (v, chroma) = (max, max - min);
        if v < 0.12 || chroma < 0.08 {
            continue;
        }
        let s = chroma / v;
        let h = if max == r {
            ((g - b) / chroma).rem_euclid(6.0)
        } else if max == g {
            (b - r) / chroma + 2.0
        } else {
            (r - g) / chroma + 4.0
        } / 6.0;
        let bin = ((h * BINS as f64) as usize).min(BINS - 1);
        let w = s * s * v.sqrt();
        weight[bin] += w;
        for (acc, c) in sums[bin].iter_mut().zip([r, g, b]) {
            *acc += c * w;
        }
    }
    // Neighboring bins count toward a hue, so a gradient across two bins isn't split in half.
    let best = (0..BINS)
        .max_by(|&a, &b| {
            let around = |i: usize| weight[i] + 0.5 * (weight[(i + 1) % BINS] + weight[(i + BINS - 1) % BINS]);
            around(a).total_cmp(&around(b))
        })
        .unwrap_or(0);
    let total: f64 = weight.iter().sum();
    let rgb = if total > n * 0.02 {
        sums[best].map(|c| c / weight[best])
    } else {
        all.map(|c| c / n.max(1.0))
    };
    let [r, g, b] = rgb.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// A cover blown up behind a collection's name: in gray (the page inks it in the cover's color)
/// and 1100 pixels across at most, a small fraction of the full page's weight.
pub fn make_print(bytes: &[u8]) -> Result<Vec<u8>> {
    let long_side = page_size(bytes)
        .map(|(w, h)| {
            let (tw, th) = fit_dims(w, h, 1100, 1800);
            tw.max(th)
        })
        .unwrap_or(1800);
    let gray = decode_luma_at_least(bytes, long_side)?;
    let (tw, th) = fit_dims(gray.width(), gray.height(), 1100, 1800);
    let print = image::imageops::thumbnail(&gray, tw, th);
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 72).encode_image(&print)?;
    Ok(out)
}

/// A page to show large while its book can't be reached (see held.rs): a sharp copy, not a full one.
pub fn make_held_page(bytes: &[u8]) -> Result<Vec<u8>> {
    const WIDE: u32 = 1800;
    let tall = page_size(bytes).map_or(1600, |(w, h)| if h as f64 / w as f64 > 2.2 { 9000 } else { 1600 });
    let long_side = page_size(bytes)
        .map(|(w, h)| {
            let (tw, th) = fit_dims(w, h, WIDE, tall);
            tw.max(th)
        })
        .unwrap_or(WIDE);
    let rgb = decode_at_least(bytes, long_side)?.to_rgb8();
    let (tw, th) = fit_dims(rgb.width(), rgb.height(), WIDE, tall);
    encode_jpeg_simd(&resize_rgb_simd(rgb.as_raw(), rgb.width(), rgb.height(), tw, th)?, tw, th, 84)
}

/// Small JPEG of a page for the reader's page strip, ticks hover, bookmarks, and Home resume pile.
pub fn make_page_thumb(bytes: &[u8]) -> Result<Vec<u8>> {
    let long_side = page_size(bytes)
        .map(|(w, h)| {
            let (tw, th) = fit_dims(w, h, 320, 480);
            tw.max(th)
        })
        .unwrap_or(480);
    let img = decode_at_least(bytes, long_side)?;
    let rgb = img.to_rgb8();
    let (tw, th) = fit_dims(rgb.width(), rgb.height(), 320, 480);
    let resized = resize_rgb_simd(rgb.as_raw(), rgb.width(), rgb.height(), tw, th)?;
    encode_jpeg_simd(&resized, tw, th, 80)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ZIP of stored files whose names are raw bytes, flagged as the old DOS character set (not
    /// UTF-8), as older tools wrote them.
    fn dos_zip(path: &Path, files: &[(&[u8], &[u8])]) {
        let (mut body, mut dir) = (Vec::new(), Vec::new());
        for (name, data) in files {
            let crc = crc32fast::hash(data);
            let at = body.len() as u32;
            let le16 = |v: usize| (v as u16).to_le_bytes();
            let mut head = Vec::new();
            head.extend(b"PK\x03\x04");
            head.extend([20, 0, 0, 0, 0, 0, 0, 0, 0, 0]); // version, flags 0 (not UTF-8), stored, time, date
            head.extend(crc.to_le_bytes());
            head.extend((data.len() as u32).to_le_bytes());
            head.extend((data.len() as u32).to_le_bytes());
            head.extend(le16(name.len()));
            head.extend([0, 0]);
            head.extend(*name);
            body.extend(&head);
            body.extend(*data);
            dir.extend(b"PK\x01\x02");
            dir.extend([20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            dir.extend(crc.to_le_bytes());
            dir.extend((data.len() as u32).to_le_bytes());
            dir.extend((data.len() as u32).to_le_bytes());
            dir.extend(le16(name.len()));
            dir.extend([0; 12]); // extra, comment, disk, internal and external attributes
            dir.extend(at.to_le_bytes());
            dir.extend(*name);
        }
        let mut out = body.clone();
        out.extend(&dir);
        out.extend(b"PK\x05\x06");
        out.extend([0, 0, 0, 0]);
        out.extend((files.len() as u16).to_le_bytes());
        out.extend((files.len() as u16).to_le_bytes());
        out.extend((dir.len() as u32).to_le_bytes());
        out.extend((body.len() as u32).to_le_bytes());
        out.extend([0, 0]);
        fs::write(path, out).unwrap();
    }

    /// A page whose name has a character outside plain ASCII in an old ZIP (Conan Omnibus v05:
    /// 0xFF, a non-breaking space in the DOS character set) is listed and read like any other.
    #[test]
    fn pages_named_in_the_old_character_set() {
        let dir = std::env::temp_dir().join(format!("aion-dosname-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let book = dir.join("book.cbz");
        dos_zip(&book, &[(b"Conan\xffv05/001.jpg", b"first page"), (b"Conan\xffv05/002.jpg", b"second page")]);
        let listing = list(&book).unwrap();
        assert_eq!(listing.pages, ["Conan\u{a0}v05/001.jpg", "Conan\u{a0}v05/002.jpg"]);
        let archives = Archives::new(&dir.join("cache"));
        assert_eq!(archives.page(1, &book, 1).unwrap().0, b"second page");
        assert_eq!(archives.first_page(1, &book).unwrap(), b"first page");
        let _ = fs::remove_dir_all(&dir);
    }

    /// A page well over screen height gets a copy at it, the same shape; one near it gets none.
    #[test]
    fn screen_copies() {
        let page = jpeg(|x, y| [(x % 256) as u8, (y % 256) as u8, 90]);
        let copy = make_screen_copy(&page, 100).unwrap().expect("300 tall on a 100 tall screen");
        let img = image::load_from_memory(&copy).unwrap();
        assert_eq!((img.width(), img.height()), (67, 100));
        assert!(make_screen_copy(&page, 280).unwrap().is_none(), "300 tall on a 280 tall screen");
        let thumb = make_page_thumb(&page).unwrap();
        assert!(image::load_from_memory(&thumb).is_ok());
    }

    fn jpeg(paint: impl Fn(u32, u32) -> [u8; 3]) -> Vec<u8> {
        let img = image::RgbImage::from_fn(200, 300, |x, y| image::Rgb(paint(x, y)));
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90).encode_image(&img).unwrap();
        out
    }

    #[test]
    fn cover_colors() {
        // A red title block over a mostly black cover reads as red, not as the dark average.
        let red = cover_color(&jpeg(|_, y| if y < 90 { [200, 40, 30] } else { [10, 10, 10] })).unwrap();
        let [r, g, b] = [1, 3, 5].map(|i| u8::from_str_radix(&red[i..i + 2], 16).unwrap());
        assert!(r > 150 && g < 80 && b < 80, "{red}");
        // A black and white cover gets its gray.
        let gray = cover_color(&jpeg(|x, _| if x < 100 { [240, 240, 240] } else { [20, 20, 20] })).unwrap();
        let [r, g, b] = [1, 3, 5].map(|i| u8::from_str_radix(&gray[i..i + 2], 16).unwrap());
        assert!(r.abs_diff(g) < 6 && g.abs_diff(b) < 6 && (90..170).contains(&r), "{gray}");
    }
}


#[cfg(test)]
mod new_kinds {
    use super::*;
    use std::io::Write as _;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("aion-kinds-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }
    /// A small real picture, `w` by `h`.
    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image::RgbImage::new(w, h).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn cbz(file: &Path, pages: usize) {
        let mut w = zip::ZipWriter::new(File::create(file).unwrap());
        for n in 0..pages {
            w.start_file(format!("{n:02}.png"), zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(&png(200, 300)).unwrap();
        }
        w.finish().unwrap();
    }

    #[test]
    fn previews_leave_the_pages_out_of_memory() {
        let d = dir("previews");
        let file = d.join("Book 001.cbz");
        cbz(&file, 6);
        let archives = Archives::new(&d.join("cache"));
        let stamp = file_stamp(&file).unwrap();
        archives.raw_page(1, &file, 0, Priority::Foreground).unwrap();
        for n in 0..6 {
            archives.thumb_page(1, &file, n).unwrap();
            assert!(archives.page_if_ready(1, &file, n).unwrap().is_some());
        }
        let held = |n| archives.cache.get_raw(1, stamp, n).is_some();
        assert!(held(0), "the page being read stays");
        assert!((1..6).all(|n| !held(n)));
        assert!((0..6).all(|n| archives.cache.get_thumb(1, stamp, n).is_some()));
        assert_eq!(archives.cache.get_dims(1, stamp, 5), Some((200, 300)));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_scan_forgets_only_changed_books() {
        let d = dir("scanned");
        let archives = Archives::new(&d.join("cache"));
        let files: Vec<_> = (1..=2i64).map(|id| (id, d.join(format!("Book {id}.cbz")))).collect();
        for (id, file) in &files {
            cbz(file, 2);
            archives.raw_page(*id, file, 1, Priority::Foreground).unwrap();
        }
        let held = |i: usize| archives.cache.get_raw(files[i].0, file_stamp(&files[i].1).unwrap(), 1).is_some();
        archives.release_changed(&[]);
        assert!(held(0) && held(1));
        archives.release_changed(&[2]);
        assert!(held(0) && !held(1));
        // The page list of the changed book is read again.
        cbz(&files[1].1, 5);
        assert_eq!(archives.listing(2, &files[1].1).unwrap().pages.len(), 5);
        archives.raw_page(1, &files[0].1, 0, Priority::Foreground).unwrap();
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn cb7_pages() {
        let d = dir("cb7");
        let file = d.join("Book 001.cb7");
        let mut w = sevenz_rust2::ArchiveWriter::create(&file).unwrap();
        for name in ["pages/10.png", "pages/2.png", "pages/1.png", "notes.txt"] {
            w.push_archive_entry(sevenz_rust2::ArchiveEntry::new_file(name), Some(Cursor::new(name.as_bytes().to_vec()))).unwrap();
        }
        w.finish().unwrap();
        let listing = list(&file).unwrap();
        assert_eq!(listing.kind, Kind::SevenZ);
        assert_eq!(listing.pages, ["pages/1.png", "pages/2.png", "pages/10.png"]);
        let archives = Archives::new(&d.join("cache"));
        assert_eq!(archives.page(1, &file, 2).unwrap().0, b"pages/10.png");
        assert_eq!(archives.page(1, &file, 0).unwrap().0, b"pages/1.png");
        assert_eq!(archives.first_page(1, &file).unwrap(), b"pages/1.png");
        archives.release(1);
        fs::remove_file(&file).unwrap();
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_finished_book_can_be_opened_again() {
        // Closing a book evicts its session state; opening it again must still read every page.
        let d = dir("reopen");
        let file = d.join("Book.cb7");
        let mut w = sevenz_rust2::ArchiveWriter::create(&file).unwrap();
        for name in ["1.png", "2.png"] {
            w.push_archive_entry(sevenz_rust2::ArchiveEntry::new_file(name), Some(Cursor::new(name.as_bytes().to_vec()))).unwrap();
        }
        w.finish().unwrap();
        let archives = Archives::new(&d.join("cache"));
        archives.open_session(7);
        assert_eq!(archives.page(7, &file, 0).unwrap().0, b"1.png");
        assert_eq!(archives.page(7, &file, 1).unwrap().0, b"2.png");
        archives.close_session(7);
        assert_eq!(archives.page(7, &file, 1).unwrap().0, b"2.png");
        archives.release(7);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn epub_pages_follow_its_contents() {
        let d = dir("epub");
        let file = d.join("Book.epub");
        let mut z = zip::ZipWriter::new(File::create(&file).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        let opf = r#"<?xml version="1.0"?><package><manifest>
            <item id="b" href="text/b.xhtml" media-type="application/xhtml+xml"/>
            <item media-type="application/xhtml+xml" id="a" href="text/a.xhtml"/>
            <item id="c" href="images/z%20cover.jpg" media-type="image/jpeg"/>
          </manifest><spine><itemref idref="c"/><itemref idref="b"/><itemref idref="a"/></spine></package>"#;
        for (name, data) in [
            ("META-INF/container.xml", r#"<container><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="x"/></rootfiles></container>"#),
            ("OEBPS/content.opf", opf),
            ("OEBPS/text/b.xhtml", r#"<html><body><img class="p" src="../images/b.jpg"/><svg><image xlink:href="../images/b2.png"/></svg></body></html>"#),
            ("OEBPS/text/a.xhtml", r#"<html><body><img src='../images/a.jpg'/><img src="../images/missing.jpg"/></body></html>"#),
            ("OEBPS/images/z cover.jpg", "cover"),
            ("OEBPS/images/b.jpg", "b"),
            ("OEBPS/images/b2.png", "b2"),
            ("OEBPS/images/a.jpg", "a"),
            ("OEBPS/images/extra.jpg", "extra"),
        ] {
            z.start_file(name, o).unwrap();
            z.write_all(data.as_bytes()).unwrap();
        }
        z.finish().unwrap();
        let listing = list(&file).unwrap();
        assert_eq!(listing.kind, Kind::Zip);
        assert_eq!(listing.pages, ["OEBPS/images/z cover.jpg", "OEBPS/images/b.jpg", "OEBPS/images/b2.png", "OEBPS/images/a.jpg"]);
        let archives = Archives::new(&d.join("cache"));
        assert_eq!(archives.page(2, &file, 1).unwrap().0, b"b");
        archives.release(2);

        // With no contents to go by, its pictures in name order.
        let plain = d.join("Plain.epub");
        let mut z = zip::ZipWriter::new(File::create(&plain).unwrap());
        for name in ["10.jpg", "2.jpg"] {
            z.start_file(name, o).unwrap();
            z.write_all(b"x").unwrap();
        }
        z.finish().unwrap();
        assert_eq!(list(&plain).unwrap().pages, ["2.jpg", "10.jpg"]);
        let _ = fs::remove_dir_all(&d);
    }

    #[cfg(windows)]
    #[test]
    fn pdf_pages_are_drawn() {
        // A small real PDF: two pages, the second wider than it is tall.
        let d = dir("pdf");
        let file = d.join("Book.pdf");
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 600] >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 800 400] >>".to_string(),
        ];
        let mut pdf = String::from("%PDF-1.4\n");
        let mut at = Vec::new();
        for (i, o) in objects.iter().enumerate() {
            at.push(pdf.len());
            pdf.push_str(&format!("{} 0 obj\n{o}\nendobj\n", i + 1));
        }
        let xref = pdf.len();
        pdf.push_str(&format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1));
        for a in at {
            pdf.push_str(&format!("{a:010} 00000 n \n"));
        }
        pdf.push_str(&format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1));
        fs::write(&file, pdf).unwrap();

        let listing = list(&file).unwrap();
        assert_eq!(listing.kind, Kind::Pdf);
        assert_eq!(listing.pages.len(), 2);
        let archives = Archives::new(&d.join("cache"));
        let (bytes, mime) = archives.page(3, &file, 1).unwrap();
        assert_eq!(mime, "image/png");
        let img = image::load_from_memory(&bytes).unwrap();
        assert_eq!((img.width(), img.height()), (2400, 1200));
        // Screen-height render uses JPEG at the target height.
        let (sbytes, smime, sdims) = archives.screen_page(3, &file, 1, 600, Priority::Foreground).unwrap();
        assert_eq!(smime, "image/jpeg");
        assert_eq!(sdims, Some((2400, 1200)));
        let simg = image::load_from_memory(&sbytes).unwrap();
        assert_eq!((simg.width(), simg.height()), (1200, 600));
        assert!(image::load_from_memory(&archives.first_page(3, &file).unwrap()).is_ok());
        archives.release(3);
        let _ = fs::remove_dir_all(&d);
    }

    /// Your real PDFs and EPUB, only read: their pages, and a first page of each drawn into a temporary
    /// cache. `cargo test --lib real_new_kinds -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_new_kinds() {
        let d = dir("real");
        let archives = Archives::new(&d.join("cache"));
        for (id, f) in [
            (11, r"H:\Comics\Indie\The Legend of Zelda Encyclopedia\The Legend of Zelda Encyclopedia (2018).pdf"),
            (12, r"H:\Comics\Manga\Fullmetal Alchemist\Fullmetal Alchemist - The Abducted Alchemist.epub"),
        ] {
            let started = std::time::Instant::now();
            let listing = list(Path::new(f)).unwrap();
            let middle = listing.pages.len() / 2;
            let (bytes, mime) = archives.page(id, Path::new(f), middle).unwrap();
            let img = image::load_from_memory(&bytes).unwrap();
            println!("{f}: {:?}, {} pages; page {middle} is {mime}, {}x{}, {} KB, in {:?}", listing.kind, listing.pages.len(), img.width(), img.height(), bytes.len() / 1024, started.elapsed());
            archives.release(id);
        }
        let _ = fs::remove_dir_all(&d);
    }

    /// Windows' own "compressed folder" packs big books with Deflate64 (method 9).
    #[test]
    fn deflate64_books_open() {
        let d = dir("deflate64");
        let file = d.join("Big.cbz");
        // Packs smaller, without a repeat long enough for the two formats to write it differently.
        let mut n = 1u32;
        let page: Vec<u8> = (0..20_000)
            .map(|_| {
                n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (n >> 28) as u8
            })
            .collect();
        let mut z = zip::ZipWriter::new(File::create(&file).unwrap());
        for p in 1..=3 {
            z.start_file(format!("{p}.png"), zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(&page).unwrap();
        }
        z.finish().unwrap();
        // Nothing here writes Deflate64, but a stream without the longest matches reads the same in
        // both, so the entries are only marked as it, in their own headers and the directory's.
        let mut bytes = fs::read(&file).unwrap();
        for (sign, at) in [(b"PK\x03\x04", 8), (b"PK\x01\x02", 10)] {
            let starts: Vec<usize> = (0..bytes.len() - 4).filter(|&i| &bytes[i..i + 4] == sign).collect();
            assert_eq!(starts.len(), 3);
            for i in starts {
                assert_eq!(bytes[i + at], 8);
                bytes[i + at] = 9;
            }
        }
        fs::write(&file, bytes).unwrap();
        let archives = Archives::new(&d.join("cache"));
        assert!(archives.cover_page(1, &file).unwrap() == page);
        assert!(archives.page(1, &file, 2).unwrap().0.to_vec() == page);
        let _ = fs::remove_dir_all(&d);
    }

    /// Every page of the books in AION_TEST_BOOKS (paths, split by ;) unpacks and is a picture. Read-only.
    #[test]
    #[ignore]
    fn real_books_open() {
        let Some(books) = std::env::var_os("AION_TEST_BOOKS") else { return };
        for book in std::env::split_paths(&books) {
            let listing = list(&book).unwrap();
            let mut z = open_zip(&book).unwrap();
            for name in &listing.pages {
                let mut b = Vec::new();
                zip_entry(&mut z, name).unwrap().read_to_end(&mut b).unwrap_or_else(|e| panic!("{name}: {e}"));
                image::load_from_memory(&b).unwrap_or_else(|e| panic!("{name}: {e}"));
            }
            let (pages, t) = (listing.pages.len(), std::time::Instant::now());
            let d = dir("real-books");
            make_thumbnail(&Archives::new(&d).cover_page(1, &book).unwrap()).unwrap();
            println!("{}: {pages} pages, cover in {:?}", book.display(), t.elapsed());
            let _ = fs::remove_dir_all(&d);
        }
    }

    #[test]
    fn tall_pages_are_noticed() {
        let d = dir("tall");
        let book = |name: &str, w: u32, h: u32| {
            let file = d.join(name);
            let mut z = zip::ZipWriter::new(File::create(&file).unwrap());
            for p in 1..=6 {
                z.start_file(format!("{p}.png"), zip::write::SimpleFileOptions::default()).unwrap();
                z.write_all(&png(w, h)).unwrap();
            }
            z.finish().unwrap();
            file
        };
        let archives = Archives::new(&d.join("cache"));
        assert!(archives.pages_look_tall(4, &book("Webtoon.cbz", 80, 400)));
        assert!(!archives.pages_look_tall(5, &book("Comic.cbz", 200, 300)));
        assert!(!archives.pages_look_tall(6, &book("Wide.cbz", 400, 200)));
        // The same answers ahead of time, with no file left open.
        assert_eq!(archives.look_through(8, &d.join("Webtoon.cbz")), Some(true));
        assert_eq!(archives.look_through(9, &d.join("Comic.cbz")), Some(false));
        assert_eq!(archives.look_through(10, &d.join("Gone.cbz")), None);
        assert!(archives.zips.lock().unwrap().get(8).is_none());
        // A big page: only its start is read, and its size is still known from that.
        let big = d.join("Big.cbz");
        let mut z = zip::ZipWriter::new(File::create(&big).unwrap());
        for p in 1..=6 {
            z.start_file(format!("{p}.png"), zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored)).unwrap();
            z.write_all(&png(80, 400)).unwrap();
            z.write_all(&vec![7u8; 300 * 1024]).unwrap();
        }
        z.finish().unwrap();
        let listing = archives.listing(7, &big).unwrap();
        let head = archives.page_head(7, &big, &listing, 2).unwrap();
        assert_eq!(head.len(), 64 * 1024);
        assert_eq!(image::ImageReader::new(Cursor::new(head)).with_guessed_format().unwrap().into_dimensions().unwrap(), (80, 400));
        assert!(archives.pages_look_tall(7, &big));
        let _ = fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod real_rar_listings {
    use super::*;
    /// Every CBR in a real library (AION_TEST_DB, comics folder AION_TEST_ROOT) listed both ways:
    /// from its headers alone and by unrar. Pages, order, solid and where each page sits must agree.
    /// Read-only.
    #[test]
    #[ignore]
    fn headers_alone_agree_with_unrar() {
        let (Some(db), Some(root)) = (std::env::var_os("AION_TEST_DB"), std::env::var_os("AION_TEST_ROOT")) else { return };
        let root = PathBuf::from(root);
        let conn = rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let mut st = conn.prepare("SELECT rel_path FROM comics WHERE lower(rel_path) LIKE '%.cbr' ORDER BY id").unwrap();
        let rels: Vec<String> = st.query_map([], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect();
        let (mut own, mut fell_back, mut bad, mut unreadable) = (0, 0, Vec::new(), 0);
        let (mut own_ms, mut unrar_ms) = (0.0, 0.0);
        for rel in &rels {
            let path = root.join(rel);
            if detect(&path).ok() != Some(Kind::Rar) {
                continue;
            }
            let t = std::time::Instant::now();
            let mine = crate::rarindex::entries(&path).ok().and_then(rar_listing);
            own_ms += t.elapsed().as_secs_f64() * 1000.0;
            let t = std::time::Instant::now();
            let theirs = rar_listing_unrar(&path);
            unrar_ms += t.elapsed().as_secs_f64() * 1000.0;
            let Ok(theirs) = theirs else {
                unreadable += 1;
                continue;
            };
            match mine {
                None => fell_back += 1,
                Some(m) => {
                    own += 1;
                    let same_parts = theirs.2.iter().all(|p| p.is_none()) || m.2 == theirs.2;
                    if m.0 != theirs.0 || m.1 != theirs.1 || !same_parts || (theirs.2.iter().any(|p| p.is_some()) && m.3 != theirs.3) {
                        bad.push(format!("{rel}: pages same {} solid {}/{} parts same {}", m.0 == theirs.0, m.1, theirs.1, same_parts));
                    }
                }
            }
        }
        println!("{} CBRs: {own} listed from headers alone, {fell_back} by unrar instead, {unreadable} unrar couldn't read; {} disagree", rels.len(), bad.len());
        println!("headers-alone pass {:.0} ms in all (first, from the drive), unrar pass {:.0} ms", own_ms, unrar_ms);
        for b in bad.iter().take(20) {
            println!("  {b}");
        }
        assert!(bad.is_empty());
    }
}
