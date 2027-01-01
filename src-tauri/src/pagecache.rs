//! Unified in-memory page cache, single-flight deduplication, and priority I/O scheduler.
//!
//! Replaces persistent per-book disk caching (`cache/pages/`) with a single byte-budgeted RAM
//! cache keyed by `(book_id, file_size, file_mtime)` so modified or replaced files never serve
//! stale pages. Active books are ref-counted across sessions (desktop window + remote devices).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// Unified RAM budget across raw pages, screen copies, and thumbnails during normal reading.
pub const NORMAL_BUDGET: usize = 256 << 20;
/// Expanded RAM budget while a single-stream solid CBR/CB7 is active, before spilling to temp.
pub const SOLID_RAM_BUDGET: usize = 384 << 20;
/// Cap for the tiny original-dimensions side table (8 bytes per entry ≈ 64 KB).
const MAX_DIMS: usize = 8192;
/// How many books are kept ready to open at once.
const MAX_READY: usize = 4;

/// Requests arriving within this window belong to the same page-turn burst and don't drop each other.
const BURST_WINDOW: Duration = Duration::from_millis(20);
/// A waiting foreground request at least this many pages from the newest turn is dropped as skipped.
const STALE: usize = 4;
/// Maximum concurrent foreground I/O reads (allows spreads and rapid turns without serializing).
const FG_READERS: usize = 4;
/// Maximum concurrent background reads (thumbnails, panel detection) when foreground is idle.
const BG_READERS: usize = 2;
/// Maximum queued background requests per book; oldest dropped when scrolling thumbnails fast.
const MAX_BG_QUEUE: usize = 24;

pub type FileStamp = (u64, u64);

#[derive(Clone)]
pub struct RawPage {
    pub bytes: Arc<[u8]>,
    pub mime: &'static str,
    pub dims: Option<(u32, u32)>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub enum CacheKey {
    Raw { id: i64, stamp: FileStamp, page: usize },
    Screen { id: i64, stamp: FileStamp, page: usize, height: u32 },
    Thumb { id: i64, stamp: FileStamp, page: usize },
}

impl CacheKey {
    pub fn book_id(&self) -> i64 {
        match *self {
            Self::Raw { id, .. } | Self::Screen { id, .. } | Self::Thumb { id, .. } => id,
        }
    }
}

#[derive(Clone)]
enum CacheVal {
    Raw(RawPage),
    /// `None` means the raw page already fits the screen height (zero-copy passthrough).
    Screen(Option<Arc<[u8]>>),
    Thumb(Arc<[u8]>),
}

impl CacheVal {
    fn byte_len(&self) -> usize {
        match self {
            Self::Raw(r) => r.bytes.len(),
            Self::Screen(Some(b)) => b.len(),
            Self::Screen(None) => 32,
            Self::Thumb(b) => b.len(),
        }
    }
}

struct Entry {
    val: CacheVal,
    bytes: usize,
    tick: u64,
}

struct CacheInner {
    map: HashMap<CacheKey, Entry>,
    lru: BTreeSet<(u64, CacheKey)>,
    total_bytes: usize,
    clock: u64,
    sessions: HashMap<i64, usize>,
    /// Books got ready to open (pointed at, or on top of Home's pile), the newest last.
    ready: Vec<i64>,
    solid_active: HashSet<i64>,
    dims: HashMap<(i64, FileStamp, usize), (u32, u32)>,
}

impl CacheInner {
    fn new() -> Self {
        Self {
            map: HashMap::new(),
            lru: BTreeSet::new(),
            total_bytes: 0,
            clock: 0,
            sessions: HashMap::new(),
            ready: Vec::new(),
            solid_active: HashSet::new(),
            dims: HashMap::new(),
        }
    }

    fn budget(&self) -> usize {
        if self.solid_active.is_empty() {
            NORMAL_BUDGET
        } else {
            SOLID_RAM_BUDGET
        }
    }

    fn touch(&mut self, key: CacheKey) -> Option<CacheVal> {
        let entry = self.map.get_mut(&key)?;
        self.lru.remove(&(entry.tick, key));
        self.clock += 1;
        entry.tick = self.clock;
        self.lru.insert((entry.tick, key));
        Some(entry.val.clone())
    }

    fn insert(&mut self, key: CacheKey, val: CacheVal) {
        let bytes = val.byte_len();
        if let Some(old) = self.map.remove(&key) {
            self.lru.remove(&(old.tick, key));
            self.total_bytes = self.total_bytes.saturating_sub(old.bytes);
        }
        self.clock += 1;
        let tick = self.clock;
        self.map.insert(key, Entry { val, bytes, tick });
        self.lru.insert((tick, key));
        self.total_bytes += bytes;
        self.evict_to_budget(Some(key));
    }

    fn evict_to_budget(&mut self, protect: Option<CacheKey>) {
        let limit = self.budget();
        if self.total_bytes <= limit {
            return;
        }
        // First pass: evict oldest entries belonging to books with no open reader session.
        let inactive: Vec<(u64, CacheKey)> = self
            .lru
            .iter()
            .filter(|(_, k)| Some(*k) != protect && !self.sessions.contains_key(&k.book_id()))
            .copied()
            .collect();
        for (tick, key) in inactive {
            if self.total_bytes <= limit {
                return;
            }
            if let Some(old) = self.map.remove(&key) {
                self.lru.remove(&(tick, key));
                self.total_bytes = self.total_bytes.saturating_sub(old.bytes);
            }
        }
        // Second pass: evict oldest entries overall (except the just-inserted key).
        while self.total_bytes > limit {
            let Some(&(tick, key)) = self.lru.iter().find(|(_, k)| Some(*k) != protect) else {
                break;
            };
            self.lru.remove(&(tick, key));
            if let Some(old) = self.map.remove(&key) {
                self.total_bytes = self.total_bytes.saturating_sub(old.bytes);
            }
        }
    }

    fn remove_book(&mut self, id: i64) {
        let keys: Vec<CacheKey> = self.map.keys().copied().filter(|k| k.book_id() == id).collect();
        for key in keys {
            if let Some(old) = self.map.remove(&key) {
                self.lru.remove(&(old.tick, key));
                self.total_bytes = self.total_bytes.saturating_sub(old.bytes);
            }
        }
        self.solid_active.remove(&id);
        self.dims.retain(|(bid, _, _), _| *bid != id);
    }

    fn clear_all(&mut self) {
        self.map.clear();
        self.lru.clear();
        self.total_bytes = 0;
        self.solid_active.clear();
        self.dims.clear();
    }
}

struct Flight {
    done: Mutex<Option<Result<RawPage, String>>>,
    cv: Condvar,
}

type FlightKey = (i64, FileStamp, usize);

pub struct PageCache {
    inner: Mutex<CacheInner>,
    flights: Mutex<HashMap<FlightKey, Arc<Flight>>>,
}

impl Default for PageCache {
    fn default() -> Self {
        Self::new()
    }
}

impl PageCache {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(CacheInner::new()),
            flights: Mutex::new(HashMap::new()),
        }
    }

    /// Increment active reader session count for `id`.
    pub fn open_session(&self, id: i64) {
        let mut inner = self.inner.lock().unwrap();
        *inner.sessions.entry(id).or_insert(0) += 1;
    }

    /// Decrement active reader session count for `id`. Returns `true` when no sessions remain.
    /// The caller frees the book's pages with `evict_if_closed` once its background work is stopped.
    pub fn close_session(&self, id: i64) -> bool {
        let mut inner = self.inner.lock().unwrap();
        if let Some(count) = inner.sessions.get_mut(&id) {
            if *count > 1 {
                *count -= 1;
                return false;
            }
            inner.sessions.remove(&id);
        }
        inner.solid_active.remove(&id);
        inner.ready.retain(|&r| r != id);
        true
    }

    /// Whether `id` has been got ready but isn't open.
    pub fn only_ready(&self, id: i64) -> bool {
        let inner = self.inner.lock().unwrap();
        inner.ready.contains(&id) && !inner.sessions.contains_key(&id)
    }

    /// Keep `id`'s first pages until other books have taken its place. Returns the book that loses
    /// its own, to be let go with `evict_if_closed`.
    pub fn keep_ready(&self, id: i64) -> Option<i64> {
        let mut inner = self.inner.lock().unwrap();
        inner.ready.retain(|&r| r != id);
        inner.ready.push(id);
        (inner.ready.len() > MAX_READY).then(|| inner.ready.remove(0))
    }

    pub fn has_session(&self, id: i64) -> bool {
        self.inner.lock().unwrap().sessions.contains_key(&id)
    }

    /// Drop every cached page, screen copy, thumbnail and size of `id` unless a reader reopened it.
    pub fn evict_if_closed(&self, id: i64) {
        let mut inner = self.inner.lock().unwrap();
        if !inner.sessions.contains_key(&id) && !inner.ready.contains(&id) {
            inner.remove_book(id);
        }
    }

    pub fn mark_solid_active(&self, id: i64, active: bool) {
        let mut inner = self.inner.lock().unwrap();
        if active {
            inner.solid_active.insert(id);
        } else {
            inner.solid_active.remove(&id);
            inner.evict_to_budget(None);
        }
    }

    pub fn total_bytes(&self) -> usize {
        self.inner.lock().unwrap().total_bytes
    }

    pub fn get_raw(&self, id: i64, stamp: FileStamp, page: usize) -> Option<RawPage> {
        let key = CacheKey::Raw { id, stamp, page };
        match self.inner.lock().unwrap().touch(key)? {
            CacheVal::Raw(r) => Some(r),
            _ => None,
        }
    }

    /// A page of a book as it was last read, whatever has become of the file since: the page itself,
    /// or its copy for the screen.
    pub fn any_page(&self, id: i64, page: usize) -> Option<Arc<[u8]>> {
        let inner = self.inner.lock().unwrap();
        let (mut raw, mut screen) = (None, None);
        for (key, e) in &inner.map {
            match (key, &e.val) {
                (CacheKey::Raw { id: i, page: p, .. }, CacheVal::Raw(r)) if (*i, *p) == (id, page) => raw = Some(r.bytes.clone()),
                (CacheKey::Screen { id: i, page: p, .. }, CacheVal::Screen(Some(b))) if (*i, *p) == (id, page) => screen = Some(b.clone()),
                _ => {}
            }
        }
        raw.or(screen)
    }

    pub fn put_raw(&self, id: i64, stamp: FileStamp, page: usize, raw: RawPage) {
        let mut inner = self.inner.lock().unwrap();
        if let Some(d) = raw.dims {
            if inner.dims.len() >= MAX_DIMS {
                inner.dims.clear();
            }
            inner.dims.insert((id, stamp, page), d);
        }
        inner.insert(CacheKey::Raw { id, stamp, page }, CacheVal::Raw(raw));
    }

    /// Look up `raw` or coalesce concurrent misses for the same `(id, stamp, page)` into one read.
    /// Without `keep` a page read here isn't stored, only its size: background passes over a whole
    /// book would otherwise push out the pages around the reader.
    pub fn get_or_load_raw<F>(&self, id: i64, stamp: FileStamp, page: usize, keep: bool, load: F) -> anyhow::Result<RawPage>
    where
        F: FnOnce() -> anyhow::Result<RawPage>,
    {
        if let Some(hit) = self.get_raw(id, stamp, page) {
            return Ok(hit);
        }
        let fkey = (id, stamp, page);
        let (flight, leader) = {
            let mut flights = self.flights.lock().unwrap();
            if let Some(existing) = flights.get(&fkey) {
                (existing.clone(), false)
            } else {
                let f = Arc::new(Flight { done: Mutex::new(None), cv: Condvar::new() });
                flights.insert(fkey, f.clone());
                (f, true)
            }
        };
        if !leader {
            let mut st = flight.done.lock().unwrap();
            while st.is_none() {
                st = flight.cv.wait(st).unwrap();
            }
            let raw = match st.as_ref().unwrap() {
                Ok(raw) => raw.clone(),
                Err(msg) => anyhow::bail!("{msg}"),
            };
            drop(st);
            // The read joined may have been a background one that doesn't store its page.
            if keep && self.get_raw(id, stamp, page).is_none() {
                self.put_raw(id, stamp, page, raw.clone());
            }
            return Ok(raw);
        }
        // Leader executes `load`; guard ensures waiters are always woken even on panic.
        struct FlightGuard<'a> {
            cache: &'a PageCache,
            key: FlightKey,
            flight: Arc<Flight>,
            finished: bool,
        }
        impl Drop for FlightGuard<'_> {
            fn drop(&mut self) {
                if !self.finished {
                    self.cache.flights.lock().unwrap().remove(&self.key);
                    let mut st = self.flight.done.lock().unwrap();
                    if st.is_none() {
                        *st = Some(Err("page load aborted".into()));
                    }
                    self.flight.cv.notify_all();
                }
            }
        }
        let mut guard = FlightGuard { cache: self, key: fkey, flight: flight.clone(), finished: false };
        let res = load();
        if let Ok(ref raw) = res {
            if keep {
                self.put_raw(id, stamp, page, raw.clone());
            } else if let Some(d) = raw.dims {
                self.put_dims(id, stamp, page, d);
            }
        }
        self.flights.lock().unwrap().remove(&fkey);
        {
            let mut st = flight.done.lock().unwrap();
            *st = Some(res.as_ref().cloned().map_err(|e| e.to_string()));
        }
        flight.cv.notify_all();
        guard.finished = true;
        res
    }

    /// `Some(Some(bytes))` = cached resized JPEG; `Some(None)` = passthrough; `None` = cache miss.
    pub fn get_screen(&self, id: i64, stamp: FileStamp, page: usize, height: u32) -> Option<Option<Arc<[u8]>>> {
        let key = CacheKey::Screen { id, stamp, page, height };
        match self.inner.lock().unwrap().touch(key)? {
            CacheVal::Screen(s) => Some(s),
            _ => None,
        }
    }

    pub fn put_screen(&self, id: i64, stamp: FileStamp, page: usize, height: u32, copy: Option<Arc<[u8]>>) {
        self.inner
            .lock()
            .unwrap()
            .insert(CacheKey::Screen { id, stamp, page, height }, CacheVal::Screen(copy));
    }

    pub fn get_thumb(&self, id: i64, stamp: FileStamp, page: usize) -> Option<Arc<[u8]>> {
        let key = CacheKey::Thumb { id, stamp, page };
        match self.inner.lock().unwrap().touch(key)? {
            CacheVal::Thumb(b) => Some(b),
            _ => None,
        }
    }

    pub fn put_thumb(&self, id: i64, stamp: FileStamp, page: usize, bytes: Arc<[u8]>) {
        self.inner
            .lock()
            .unwrap()
            .insert(CacheKey::Thumb { id, stamp, page }, CacheVal::Thumb(bytes));
    }

    pub fn get_dims(&self, id: i64, stamp: FileStamp, page: usize) -> Option<(u32, u32)> {
        self.inner.lock().unwrap().dims.get(&(id, stamp, page)).copied()
    }

    pub fn put_dims(&self, id: i64, stamp: FileStamp, page: usize, dims: (u32, u32)) {
        let mut inner = self.inner.lock().unwrap();
        if inner.dims.len() >= MAX_DIMS {
            inner.dims.clear();
        }
        inner.dims.insert((id, stamp, page), dims);
    }

    pub fn evict_book(&self, id: i64) {
        self.inner.lock().unwrap().remove_book(id);
    }

    pub fn clear(&self) {
        self.inner.lock().unwrap().clear_all();
    }
}

// ---------- Priority I/O Scheduler ----------

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Priority {
    Foreground = 0,
    Prefetch = 1,
    Background = 2,
}

#[derive(Default)]
struct Waiter {
    ticket: u64,
    priority: u8,
    book: i64,
    arrived: Option<Instant>,
}

#[derive(Default)]
struct SchedState {
    next_ticket: u64,
    fg_running: usize,
    prefetch_running: usize,
    bg_running: usize,
    waiting: Vec<Waiter>,
    latest_by_book: HashMap<i64, (usize, Instant)>,
}

pub struct Scheduler {
    state: Mutex<SchedState>,
    cv: Condvar,
}

pub struct Permit<'a> {
    sched: &'a Scheduler,
    priority: Priority,
}

impl Drop for Permit<'_> {
    fn drop(&mut self) {
        let mut st = self.sched.state.lock().unwrap();
        match self.priority {
            Priority::Foreground => st.fg_running = st.fg_running.saturating_sub(1),
            Priority::Prefetch => st.prefetch_running = st.prefetch_running.saturating_sub(1),
            Priority::Background => st.bg_running = st.bg_running.saturating_sub(1),
        }
        self.sched.cv.notify_all();
    }
}

impl Default for Scheduler {
    fn default() -> Self {
        Self::new()
    }
}

impl Scheduler {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(SchedState::default()),
            cv: Condvar::new(),
        }
    }

    /// True if any foreground page turn is actively reading or queued.
    pub fn fg_busy(&self) -> bool {
        let st = self.state.lock().unwrap();
        st.fg_running > 0 || st.waiting.iter().any(|w| w.priority == Priority::Foreground as u8)
    }

    /// Acquire a scheduler slot at `priority`. Returns `None` if the request became stale while waiting.
    pub fn enter(&self, book: i64, page: usize, priority: Priority) -> Option<Permit<'_>> {
        let mut st = self.state.lock().unwrap();
        let now = Instant::now();
        let ticket = st.next_ticket;
        st.next_ticket += 1;

        if priority == Priority::Foreground {
            st.latest_by_book.insert(book, (page, now));
        } else if priority == Priority::Background {
            // Bound per-book background queue (e.g. fast Flow/Ticks scrubbing): drop oldest.
            let bg_count = st
                .waiting
                .iter()
                .filter(|w| w.book == book && w.priority == Priority::Background as u8)
                .count();
            if bg_count >= MAX_BG_QUEUE
                && let Some(pos) = st
                    .waiting
                    .iter()
                    .position(|w| w.book == book && w.priority == Priority::Background as u8)
            {
                st.waiting.remove(pos);
            }
        }

        st.waiting.push(Waiter {
            ticket,
            priority: priority as u8,
            book,
            arrived: Some(now),
        });
        self.cv.notify_all();

        loop {
            // Check if we were evicted from the queue (e.g. background queue overflow).
            if !st.waiting.iter().any(|w| w.ticket == ticket) {
                return None;
            }

            let fg_waiting = st.waiting.iter().any(|w| w.priority == Priority::Foreground as u8);

            match priority {
                Priority::Foreground => {
                    // Newest burst goes first (arrival order inside the 20ms burst window).
                    let newest_fg = st
                        .waiting
                        .iter()
                        .filter(|w| w.priority == Priority::Foreground as u8)
                        .filter_map(|w| w.arrived)
                        .max();
                    let pick = newest_fg.and_then(|top| {
                        st.waiting
                            .iter()
                            .filter(|w| {
                                w.priority == Priority::Foreground as u8
                                    && w.arrived.is_some_and(|a| top.saturating_duration_since(a) <= BURST_WINDOW)
                            })
                            .map(|w| w.ticket)
                            .min()
                    });
                    if st.fg_running < FG_READERS && pick == Some(ticket) {
                        st.waiting.retain(|w| w.ticket != ticket);
                        st.fg_running += 1;
                        return Some(Permit { sched: self, priority });
                    }
                    // Drop foreground requests from an earlier turn that the reader skipped past.
                    if let Some(&(latest, latest_at)) = st.latest_by_book.get(&book) {
                        let same_burst = latest_at.saturating_duration_since(now) <= BURST_WINDOW;
                        if !same_burst && page.abs_diff(latest) >= STALE {
                            st.waiting.retain(|w| w.ticket != ticket);
                            self.cv.notify_all();
                            return None;
                        }
                    }
                }
                Priority::Prefetch => {
                    // Single sequential prefetch slot (HDD-friendly), yields whenever foreground waits.
                    if let Some(&(latest, _)) = st.latest_by_book.get(&book)
                        && page.abs_diff(latest) > 8
                    {
                        st.waiting.retain(|w| w.ticket != ticket);
                        self.cv.notify_all();
                        return None;
                    }
                    let pick = st
                        .waiting
                        .iter()
                        .filter(|w| w.priority == Priority::Prefetch as u8)
                        .map(|w| w.ticket)
                        .min();
                    if !fg_waiting && st.fg_running == 0 && st.prefetch_running == 0 && pick == Some(ticket) {
                        st.waiting.retain(|w| w.ticket != ticket);
                        st.prefetch_running += 1;
                        return Some(Permit { sched: self, priority });
                    }
                }
                Priority::Background => {
                    // Lowest priority: never contends with active foreground page turns.
                    let pick = st
                        .waiting
                        .iter()
                        .filter(|w| w.priority == Priority::Background as u8)
                        .map(|w| w.ticket)
                        .min();
                    if !fg_waiting && st.fg_running == 0 && st.bg_running < BG_READERS && pick == Some(ticket) {
                        st.waiting.retain(|w| w.ticket != ticket);
                        st.bg_running += 1;
                        return Some(Permit { sched: self, priority });
                    }
                }
            }

            st = self.cv.wait(st).unwrap();
        }
    }

    pub fn clear_book(&self, book: i64) {
        let mut st = self.state.lock().unwrap();
        st.latest_by_book.remove(&book);
        st.waiting.retain(|w| w.book != book);
        self.cv.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn single_flight_coalesces_concurrent_loads() {
        let cache = Arc::new(PageCache::new());
        let calls = Arc::new(AtomicUsize::new(0));
        let mut handles = Vec::new();
        for _ in 0..4 {
            let (c, n) = (cache.clone(), calls.clone());
            handles.push(std::thread::spawn(move || {
                c.get_or_load_raw(1, (100, 1), 0, true, || {
                    n.fetch_add(1, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(30));
                    Ok(RawPage { bytes: Arc::from(vec![42u8; 16]), mime: "image/jpeg", dims: Some((800, 1200)) })
                })
                .unwrap()
            }));
        }
        for h in handles {
            let p = h.join().unwrap();
            assert_eq!(p.bytes.len(), 16);
            assert_eq!(p.dims, Some((800, 1200)));
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(cache.get_dims(1, (100, 1), 0), Some((800, 1200)));
    }

    #[test]
    fn a_page_read_in_passing_is_not_stored() {
        let page = || Ok(RawPage { bytes: Arc::from(vec![7u8; 16]), mime: "image/jpeg", dims: Some((800, 1200)) });
        let cache = Arc::new(PageCache::new());
        cache.get_or_load_raw(1, (100, 1), 0, false, page).unwrap();
        assert!(cache.get_raw(1, (100, 1), 0).is_none());
        assert_eq!(cache.get_dims(1, (100, 1), 0), Some((800, 1200)));
        assert_eq!(cache.total_bytes(), 0);
        // The reader asking for a page while it's being read in passing shares that read and keeps it.
        let (started, go) = (Arc::new(std::sync::Barrier::new(2)), cache.clone());
        let gate = started.clone();
        let passing = std::thread::spawn(move || {
            go.get_or_load_raw(1, (100, 1), 1, false, || {
                gate.wait();
                std::thread::sleep(Duration::from_millis(60));
                page()
            })
            .unwrap()
        });
        started.wait();
        cache.get_or_load_raw(1, (100, 1), 1, true, || panic!("read twice")).unwrap();
        passing.join().unwrap();
        assert!(cache.get_raw(1, (100, 1), 1).is_some());
    }

    #[test]
    fn stamp_change_invalidates_cached_page() {
        let cache = PageCache::new();
        cache.put_raw(1, (100, 1), 0, RawPage { bytes: Arc::from(vec![1u8; 8]), mime: "image/jpeg", dims: None });
        assert!(cache.get_raw(1, (100, 1), 0).is_some());
        assert!(cache.get_raw(1, (100, 2), 0).is_none());
    }

    #[test]
    fn foreground_preempts_background_and_drops_stale() {
        let sched = Arc::new(Scheduler::new());
        let mut held = Vec::new();
        for p in 0..FG_READERS {
            held.push(sched.enter(1, p, Priority::Foreground).unwrap());
        }
        let s1 = sched.clone();
        let bg = std::thread::spawn(move || s1.enter(1, 50, Priority::Background).is_some());
        let s2 = sched.clone();
        let stale = std::thread::spawn(move || s2.enter(1, 4, Priority::Foreground).is_some());
        // Both must be queued before the clock starts, or on a busy machine the stale one can
        // arrive in the fresh one's burst and wait for slots this test is still holding.
        while sched.state.lock().unwrap().waiting.len() < 2 {
            std::thread::yield_now();
        }
        std::thread::sleep(Duration::from_millis(40));
        let s3 = sched.clone();
        let fresh = std::thread::spawn(move || s3.enter(1, 20, Priority::Foreground).is_some());
        assert!(!stale.join().unwrap(), "skipped foreground page should be dropped");
        std::thread::sleep(Duration::from_millis(20));
        held.clear();
        assert!(fresh.join().unwrap(), "fresh foreground page runs next");
        assert!(bg.join().unwrap(), "background runs once foreground clears");
    }

    #[test]
    fn session_refcount_tracks_multiple_clients() {
        let cache = PageCache::new();
        cache.open_session(9);
        cache.open_session(9);
        assert!(!cache.close_session(9));
        assert!(cache.has_session(9));
        assert!(cache.close_session(9));
        assert!(!cache.has_session(9));
    }

    #[test]
    fn books_got_ready_are_kept_until_others_take_their_place() {
        let cache = PageCache::new();
        let page = || RawPage { bytes: Arc::from(vec![1u8; 64]), mime: "image/jpeg", dims: None };
        let here = |id: i64| cache.get_raw(id, (1, 1), 0).is_some();
        for id in 1..=MAX_READY as i64 {
            assert_eq!(cache.keep_ready(id), None);
            cache.put_raw(id, (1, 1), 0, page());
            cache.evict_if_closed(id);
            assert!(here(id) && cache.only_ready(id));
        }
        // Asked for again, a book is the newest: the one after it goes first.
        assert_eq!(cache.keep_ready(1), None);
        assert_eq!(cache.keep_ready(99), Some(2));
        cache.evict_if_closed(2);
        assert!(!here(2) && here(1));
        // Read and closed, it isn't ready any more.
        cache.open_session(1);
        assert!(!cache.only_ready(1));
        assert!(cache.close_session(1));
        cache.evict_if_closed(1);
        assert!(!here(1));
    }

    #[test]
    fn closing_the_last_reader_frees_the_book() {
        let cache = PageCache::new();
        let page = |n: u8| RawPage { bytes: Arc::from(vec![n; 64]), mime: "image/jpeg", dims: Some((800, 1200)) };
        cache.open_session(3);
        cache.open_session(3);
        cache.open_session(4);
        cache.put_raw(3, (1, 1), 0, page(1));
        cache.put_screen(3, (1, 1), 0, 1440, Some(Arc::from(vec![2u8; 32])));
        cache.put_thumb(3, (1, 1), 0, Arc::from(vec![3u8; 16]));
        cache.put_raw(4, (1, 1), 0, page(4));
        // Another device still reading book 3 keeps its pages.
        assert!(!cache.close_session(3));
        cache.evict_if_closed(3);
        assert!(cache.get_raw(3, (1, 1), 0).is_some());
        assert!(cache.close_session(3));
        cache.evict_if_closed(3);
        assert!(cache.get_raw(3, (1, 1), 0).is_none());
        assert!(cache.get_screen(3, (1, 1), 0, 1440).is_none());
        assert!(cache.get_thumb(3, (1, 1), 0).is_none());
        assert!(cache.get_dims(3, (1, 1), 0).is_none());
        // Other open books are untouched.
        assert!(cache.get_raw(4, (1, 1), 0).is_some());
        assert_eq!(cache.total_bytes(), 64);
    }
}
