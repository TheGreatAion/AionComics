//! Comic Vine: finding a series, matching its books to issues, and filling in their metadata.
//!
//! Comic Vine asks for no more than about 200 requests per resource per hour and no bursts, so every
//! request goes through one throttle (at least a second apart, and under the hourly allowance) and
//! answers are cached on disk. Matching works at series level: one search, one issue list, and the
//! books are paired with issues by number and year. Credits, characters and story arcs need one
//! request per issue, so a background queue fills those in slowly and survives restarts. What you're
//! waiting for on screen always goes ahead of that queue (see `Ask`).

use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::db::{self, Meta};

const BASE: &str = "https://comicvine.gamespot.com/api";
const AGENT: &str = concat!("AionComics/", env!("CARGO_PKG_VERSION"));
const MIN_GAP: Duration = Duration::from_millis(1100);
const PER_HOUR: usize = 190;
/// How much of the hourly allowance the background leaves for what you ask for yourself.
const SPARE: usize = 15;
/// How long the background holds off after something you asked for: one look at a screen often
/// takes two or three requests, and it shouldn't slip in between them.
const QUIET: Duration = Duration::from_millis(2500);

/// How many books of a series have their details fetched while you check its matches: the rest
/// follow once it's saved, and a change of mind costs no more of the allowance than this.
const AHEAD: usize = 30;
/// Details this fresh needn't be asked for again on saving a match.
const JUST_NOW: Duration = Duration::from_secs(900);

pub const HOUR: Duration = Duration::from_secs(3600);
pub const DAY: Duration = Duration::from_secs(86_400);

/// Who a request is for, which decides its turn.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ask {
    /// Someone is waiting for it on screen: goes first, and fails with a clear message rather than
    /// wait out the hourly allowance.
    Now,
    /// Nobody is waiting: gives way to `Now`, and fails when the allowance is used up.
    Background,
    /// The same, but waits for the allowance to come back.
    Patient,
}

/// When requests went out, and which are on their way.
#[derive(Default)]
struct Pace {
    last: Option<Instant>,
    /// The last one someone was waiting for.
    asked: Option<Instant>,
    /// Recent request times per resource, for the hourly allowance.
    used: HashMap<String, VecDeque<Instant>>,
    /// Requests sent and not answered yet, by where their answer will be kept.
    flying: HashSet<PathBuf>,
}

impl Pace {
    /// How long until `resource` may be asked again (zero if now).
    fn wait_for(&mut self, resource: &str, ask: Ask, gap: Duration) -> Duration {
        let now = Instant::now();
        let left = |since: Option<Instant>, of: Duration| since.map_or(Duration::ZERO, |t| of.saturating_sub(now.duration_since(t)));
        let q = self.used.entry(resource.to_string()).or_default();
        while q.front().is_some_and(|t| now.duration_since(*t) > HOUR) {
            q.pop_front();
        }
        let most = if ask == Ask::Now { PER_HOUR } else { PER_HOUR - SPARE };
        let hourly = if q.len() >= most { left(Some(q[q.len() - most]), HOUR) + Duration::from_secs(1) } else { Duration::ZERO };
        let quiet = if ask == Ask::Now { Duration::ZERO } else { left(self.asked, QUIET) };
        hourly.max(quiet).max(left(self.last, gap))
    }
}

/// A request on its way; dropped once its answer is kept (or it failed).
struct Flight<'a> {
    client: &'a Client,
    cache: PathBuf,
}

impl Drop for Flight<'_> {
    fn drop(&mut self) {
        self.client.pace.lock().unwrap().flying.remove(&self.cache);
        self.client.landed.notify_all();
    }
}

pub struct Client {
    key: Mutex<Option<String>>,
    cache_dir: PathBuf,
    base: String,
    gap: Duration,
    /// Kept between requests, so they share a connection.
    http: Mutex<Option<reqwest::Client>>,
    pace: Mutex<Pace>,
    /// Told when a request has been answered.
    landed: Condvar,
    /// How many requests someone is waiting for haven't been sent yet.
    waiting: AtomicUsize,
    /// Wakes the background queue when there's new work or a new key; true until it has looked.
    wake: Condvar,
    woken: Mutex<bool>,
    /// Which look at a series' matches is being fetched ahead for (see `ahead`).
    looking: AtomicUsize,
}

impl Client {
    pub fn new(cache_dir: &Path, key: Option<String>) -> Self {
        let cache_dir = cache_dir.join("comicvine");
        let _ = std::fs::create_dir_all(&cache_dir);
        Self {
            key: Mutex::new(key.filter(|k| !k.trim().is_empty())),
            cache_dir,
            base: BASE.into(),
            gap: MIN_GAP,
            http: Mutex::new(None),
            pace: Mutex::default(),
            landed: Condvar::new(),
            waiting: AtomicUsize::new(0),
            wake: Condvar::new(),
            woken: Mutex::new(false),
            looking: AtomicUsize::new(0),
        }
    }

    pub fn has_key(&self) -> bool {
        self.key.lock().unwrap().is_some()
    }

    pub fn set_key(&self, key: Option<String>) {
        *self.key.lock().unwrap() = key.filter(|k| !k.trim().is_empty());
        self.nudge();
    }

    /// Tell the background queue there's something to do. Heard even if it's busy right now.
    pub fn nudge(&self) {
        *self.woken.lock().unwrap() = true;
        self.wake.notify_all();
    }

    /// The matches being checked changed: what was fetched ahead for the last ones stops.
    pub fn look(&self) -> usize {
        self.looking.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Wait for a nudge, a minute at most.
    fn rest(&self) {
        let mut woken = self.woken.lock().unwrap();
        if !*woken {
            woken = self.wake.wait_timeout(woken, Duration::from_secs(60)).unwrap().0;
        }
        *woken = false;
    }

    /// Wait until `resource` may be asked. None when the same request was on its way already: its
    /// answer is kept by now, so there's nothing to ask.
    fn turn(&self, resource: &str, cache: &Path, ask: Ask) -> Result<Option<Flight<'_>>> {
        struct Waiting<'a>(&'a AtomicUsize);
        impl Drop for Waiting<'_> {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
        }
        let _waiting = (ask == Ask::Now).then(|| {
            self.waiting.fetch_add(1, Ordering::SeqCst);
            Waiting(&self.waiting)
        });
        let mut pace = self.pace.lock().unwrap();
        loop {
            if pace.flying.contains(cache) {
                while pace.flying.contains(cache) {
                    pace = self.landed.wait(pace).unwrap();
                }
                return Ok(None);
            }
            let mut wait = pace.wait_for(resource, ask, self.gap);
            if ask != Ask::Now && self.waiting.load(Ordering::SeqCst) > 0 {
                wait = wait.max(Duration::from_millis(100));
            }
            if wait.is_zero() {
                let now = Instant::now();
                pace.last = Some(now);
                if ask == Ask::Now {
                    pace.asked = Some(now);
                }
                pace.used.entry(resource.to_string()).or_default().push_back(now);
                pace.flying.insert(cache.to_path_buf());
                return Ok(Some(Flight { client: self, cache: cache.to_path_buf() }));
            }
            if ask != Ask::Patient && wait > Duration::from_secs(5) {
                bail!("Comic Vine's hourly limit for {resource} is used up. Try again in {} minutes.", wait.as_secs() / 60 + 1);
            }
            pace = self.landed.wait_timeout(pace, wait.min(Duration::from_secs(30))).unwrap().0;
        }
    }

    /// The answer kept for a request, if it's no older than `keep`. Asks nothing.
    pub fn kept(&self, path: &str, query: &[(&str, String)], keep: Duration) -> Option<Value> {
        Self::read_kept(&self.cache_path(path, query), keep)
    }

    fn read_kept(cache: &Path, keep: Duration) -> Option<Value> {
        let age = std::fs::metadata(cache).ok()?.modified().ok()?.elapsed().ok()?;
        if age >= keep {
            return None;
        }
        serde_json::from_slice(&std::fs::read(cache).ok()?).ok()
    }

    /// GET a Comic Vine endpoint, or the answer kept from the last time if it's no older than `keep`.
    pub fn get(&self, path: &str, query: &[(&str, String)], keep: Duration, ask: Ask) -> Result<Value> {
        let resource = path.split('/').next().unwrap_or(path);
        let cache = self.cache_path(path, query);
        let (key, _flight) = loop {
            if let Some(v) = Self::read_kept(&cache, keep) {
                return Ok(v);
            }
            let key = self.key.lock().unwrap().clone().ok_or_else(|| anyhow!("No API key yet"))?;
            if let Some(flight) = self.turn(resource, &cache, ask)? {
                break (key, flight);
            }
        };

        let mut params: Vec<(&str, &str)> = Vec::with_capacity(query.len() + 2);
        params.push(("api_key", &key));
        params.push(("format", "json"));
        for (k, v) in query {
            params.push((k, v.as_str()));
        }
        let url = reqwest::Url::parse_with_params(&format!("{}/{path}/", self.base), &params)?;
        let body = Self::request_json(self.http()?.get(url)).inspect_err(|_| {
            // The network may have changed under it (a VPN, another Wi-Fi): start over next time.
            *self.http.lock().unwrap() = None;
        })?;
        match body.get("status_code").and_then(|v| v.as_i64()) {
            Some(1) => {}
            Some(100) => bail!("Comic Vine didn't accept the API key."),
            Some(107) => bail!("Comic Vine's rate limit was reached. It will continue later."),
            _ => bail!("Comic Vine gave an unexpected answer."),
        }
        let _ = std::fs::write(&cache, serde_json::to_vec(&body)?);
        Ok(body)
    }

    fn http(&self) -> Result<reqwest::Client> {
        let mut http = self.http.lock().unwrap();
        if let Some(client) = http.as_ref() {
            return Ok(client.clone());
        }
        if tokio_rustls::rustls::crypto::CryptoProvider::get_default().is_none() {
            let _ = tokio_rustls::rustls::crypto::ring::default_provider().install_default();
        }
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(30))
            .user_agent(AGENT)
            .build()?;
        *http = Some(client.clone());
        Ok(client)
    }

    fn request_json(request: reqwest::RequestBuilder) -> Result<Value> {
        // The queue runs on a plain thread. Enter Tokio before send() creates its timeout.
        let text = tauri::async_runtime::block_on(async {
            let offline = |_| anyhow!("Couldn't reach Comic Vine. Check your connection.");
            let response = request.send().await.map_err(offline)?;
            match response.status().as_u16() {
                200..=299 => response.text().await.map_err(offline),
                401 => bail!("Comic Vine didn't accept the API key."),
                420 | 429 => bail!("Comic Vine says we're asking too often. It will continue later."),
                code => bail!("Comic Vine answered {code}."),
            }
        })?;
        Ok(serde_json::from_str(&text)?)
    }

    /// Drop a cached answer, so the next ask goes to Comic Vine.
    pub fn forget(&self, path: &str, query: &[(&str, String)]) {
        let _ = std::fs::remove_file(self.cache_path(path, query));
    }

    fn cache_path(&self, path: &str, query: &[(&str, String)]) -> PathBuf {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        path.hash(&mut h);
        query.hash(&mut h);
        self.cache_dir.join(format!("{:016x}.json", h.finish()))
    }
}

// ---------- shapes sent to the interface ----------

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Volume {
    pub id: String,
    pub name: String,
    pub start_year: Option<String>,
    pub publisher: Option<String>,
    pub count: i64,
    pub image: Option<String>,
    pub deck: Option<String>,
    /// The full description, as Comic Vine writes it (HTML).
    pub description: Option<String>,
    /// The language of an edition outside English ("Spanish"), or "UK edition" for a British
    /// reprint, when it can be told (see `cvextra::language`); None otherwise.
    pub language: Option<String>,
    /// Its first and last issues: "1 · Episode One: The Black Hand".
    pub first_issue: Option<String>,
    pub last_issue: Option<String>,
    /// How well it fits the series (0–1+); results come best first.
    pub score: f64,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Issue {
    pub id: String,
    pub number: Option<String>,
    pub name: Option<String>,
    pub cover_date: Option<String>,
    /// The day it went on sale (the cover date runs a couple of months ahead).
    pub store_date: Option<String>,
    pub image: Option<String>,
    pub description: Option<String>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Pair {
    pub comic_id: i64,
    pub issue_id: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Proposal {
    pub comic_id: i64,
    pub label: String,
    pub section: String,
    pub issue_id: Option<String>,
    /// "sure" (number and year agree), "check" (number only), or "none".
    pub confidence: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IssuePlan {
    pub issues: Vec<Issue>,
    pub proposals: Vec<Proposal>,
}

fn s(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(|x| match x {
        Value::String(t) if !t.trim().is_empty() => Some(t.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    })
}

fn image(v: &Value) -> Option<String> {
    let img = v.get("image")?;
    let url = s(img, "small_url").or_else(|| s(img, "thumb_url")).or_else(|| s(img, "medium_url"))?;
    // Comic Vine's "no cover" placeholder is a picture of the word "blank"; show nothing instead.
    (!url.ends_with("-blank.png")).then_some(url)
}

// ---------- names, numbers and ranking ----------

fn norm_name(n: &str) -> String {
    let lower = n.to_lowercase().replace('&', " and ");
    let cleaned: String = lower.chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    let words: Vec<&str> = cleaned.split_whitespace().collect();
    let words = if words.first() == Some(&"the") { &words[1..] } else { &words[..] };
    words.join(" ")
}

/// How close a Comic Vine series' name (`a`) is to yours (`b`), 0 to 1. Mostly how much of your
/// name it has (so plain "X-Men" isn't a near miss for "X-Men: The Dark Phoenix Saga"), a little
/// how much it adds, a word off by one letter still counting ("Johnathan"). A subtitle of yours
/// on its own counts too, a little less ("The Sworn Sword" out of "The Hedge Knight II - The
/// Sworn Sword").
fn name_score(a: &str, b: &str) -> f64 {
    let whole = closeness(a, b);
    let parts: Vec<&str> = b.split([':', '-', '–']).map(str::trim).filter(|p| p.split_whitespace().count() >= 2).collect();
    if parts.len() < 2 {
        return whole;
    }
    parts.iter().map(|p| closeness(a, p) * 0.9).fold(whole, f64::max)
}

fn closeness(a: &str, b: &str) -> f64 {
    let (a, b) = (norm_name(a), norm_name(b));
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    let (ta, tb): (Vec<&str>, Vec<&str>) = (a.split(' ').collect(), b.split(' ').collect());
    let near = |x: &str, y: &str| x == y || (x.len() >= 5 && y.len() >= 5 && one_off(x, y));
    // Words for a format or edition say little about which series it is.
    let weight = |w: &str| if FORMAT_WORDS.contains(&w) { 0.3 } else { 1.0 };
    let share = |from: &[&str], into: &[&str]| {
        let total: f64 = from.iter().map(|w| weight(w)).sum();
        let found: f64 = from.iter().filter(|w| into.iter().any(|x| near(x, w))).map(|w| weight(w)).sum();
        found / total
    };
    0.68 * share(&tb, &ta) + 0.27 * share(&ta, &tb)
}

const FORMAT_WORDS: &[&str] = &[
    "the", "a", "of", "and", "by", "vol", "volume", "book", "omnibus", "deluxe", "edition", "compendium", "collection", "complete",
    "tpb", "hc", "hardcover", "paperback", "library", "digital", "colored", "color", "epic",
];

/// Two words one letter apart: one added, dropped or changed.
fn one_off(x: &str, y: &str) -> bool {
    let (x, y): (Vec<char>, Vec<char>) = (x.chars().collect(), y.chars().collect());
    let (short, long) = if x.len() <= y.len() { (&x, &y) } else { (&y, &x) };
    match long.len() - short.len() {
        0 => short.iter().zip(long.iter()).filter(|(a, b)| a != b).count() == 1,
        1 => {
            let i = short.iter().zip(long.iter()).take_while(|(a, b)| a == b).count();
            short[i..] == long[i + 1..]
        }
        _ => false,
    }
}

/// "012", "12.0" and "12" are the same issue number.
pub fn norm_number(n: &str) -> String {
    let t = n.trim().trim_start_matches('#').to_lowercase();
    let t = t.strip_suffix(".0").unwrap_or(&t).to_string();
    let trimmed = t.trim_start_matches('0');
    if trimmed.is_empty() || trimmed.starts_with('.') {
        if t.is_empty() { t } else { format!("0{trimmed}") }
    } else {
        trimmed.to_string()
    }
}

/// A book's number: what the metadata says, else the number in its label ("Vol. 12", "#3").
fn book_number(number: Option<String>, label: &str) -> Option<String> {
    number.filter(|n| n.chars().any(|c| c.is_ascii_digit())).or_else(|| {
        let digits: String = label
            .chars()
            .skip_while(|c| !c.is_ascii_digit())
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        (!digits.is_empty()).then_some(digits)
    }).map(|n| norm_number(&n))
}

struct Local {
    name: String,
    books: i64,
    year: Option<i64>,
    publisher: Option<String>,
    /// Comics only: whether the books here are collected editions (true) or single issues (false),
    /// when most of them are one or the other.
    collected: Option<bool>,
}

/// Books numbered as the series is: in its own folder, or in a subfolder named for its main format
/// ("Issues", "Chapters", "Volumes", "TPB"). Other subfolders ("Annuals", "Compendium") number their
/// books their own way, so they stay out of matching.
fn main_line(section: &str) -> bool {
    section.is_empty() || matches!(crate::editions::named_folder(section), Some("issue" | "chapter" | "volume"))
}

/// Whether a book is another edition of the same books (colored, fan-translated…: see
/// `editions::other_edition`). Its story is the original's, so it shares the original's details
/// (and its issue on Comic Vine) instead of needing one of its own.
fn variant(section: &str, file: &str, series: &str) -> bool {
    crate::editions::other_edition(section, file, series).is_some()
}

/// The same, as SQL on `comics`, with and without the `c.` before it.
const MAIN_SQL: &str = "(c.section='' OR lower(c.section) IN ('issues', 'chapters', 'volumes', 'tpb', 'tpbs', 'trades'))";
const MAIN_SQL_BARE: &str = "(section='' OR lower(section) IN ('issues', 'chapters', 'volumes', 'tpb', 'tpbs', 'trades'))";

fn local_series(conn: &Connection, series_id: i64) -> Result<Local> {
    let name: String = conn.query_row("SELECT name FROM series WHERE id=?1", [series_id], |r| r.get(0))?;
    let books: i64 = conn.query_row(&format!("SELECT COUNT(*) FROM comics WHERE series_id=?1 AND {MAIN_SQL_BARE}"), [series_id], |r| r.get(0))?;
    let year: Option<i64> = conn.query_row(
        "SELECT MIN(CAST(substr(year,1,4) AS INTEGER)) FROM comics WHERE series_id=?1 AND year GLOB '[12][0-9][0-9][0-9]*'",
        [series_id],
        |r| r.get(0),
    )?;
    let publisher: Option<String> = conn
        .query_row(
            "SELECT publisher FROM comics WHERE series_id=?1 AND publisher IS NOT NULL AND publisher!=''
             GROUP BY publisher ORDER BY COUNT(*) DESC LIMIT 1",
            [series_id],
            |r| r.get(0),
        )
        .optional()?;
    let kinds: Vec<&str> = series_books(conn, series_id, &format!("AND {MAIN_SQL}"))?.iter().filter(|b| !b.manga).map(|b| b.kind).collect();
    let trades = kinds.iter().filter(|k| matches!(**k, "volume" | "collection" | "deluxe" | "omnibus")).count();
    let issues = kinds.iter().filter(|k| **k == "issue").count();
    let collected = if trades * 3 >= kinds.len() * 2 && trades > 0 {
        Some(true)
    } else if issues * 3 >= kinds.len() * 2 && issues > 0 {
        Some(false)
    } else {
        None
    };
    Ok(Local { name, books, year, publisher, collected })
}

/// Words in a Comic Vine series' name, or its first issue's, that say it's collected editions.
static COLLECTED_SERIES: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r"(?i)\b(tpb|hc|trade paperback|hardcover|omnibus|compendium|deluxe|collection|library edition|absolute edition|epic collection|vol(ume)?\.? ?\d|book (one|two|three|\d))\b").unwrap()
});

/// Whether a Comic Vine series looks like collected editions rather than single issues.
fn looks_collected(v: &Volume) -> bool {
    COLLECTED_SERIES.is_match(&v.name) || v.first_issue.as_deref().is_some_and(|f| COLLECTED_SERIES.is_match(f) || COLLECTED_NAME.is_match(f.split(" · ").nth(1).unwrap_or("")))
}

/// The search term to start from: the series folder name without scene tags or a trailing year.
pub fn default_query(conn: &Connection, series_id: i64) -> Result<String> {
    let name: String = conn.query_row("SELECT name FROM series WHERE id=?1", [series_id], |r| r.get(0))?;
    Ok(TAGS_RE.replace_all(&name, "").trim().to_string())
}

const VOLUME_FIELDS: &str = "id,name,start_year,publisher,count_of_issues,image,deck,description,first_issue,last_issue";
/// How many search hits get their full record fetched.
const ENRICH: usize = 20;

fn volume(v: &Value) -> Option<Volume> {
    Some(Volume {
        id: s(v, "id")?,
        name: s(v, "name")?,
        start_year: s(v, "start_year"),
        publisher: v.get("publisher").and_then(|p| s(p, "name")),
        count: v.get("count_of_issues").and_then(|c| c.as_i64()).unwrap_or(0),
        image: image(v),
        deck: s(v, "deck"),
        language: crate::cvextra::language(v.get("publisher").and_then(|p| s(p, "name")).as_deref(), s(v, "description").as_deref()),
        description: s(v, "description"),
        first_issue: v.get("first_issue").and_then(issue_line),
        last_issue: v.get("last_issue").and_then(issue_line),
        score: 0.0,
    })
}

/// A first or last issue as "1 · Episode One: The Black Hand" (just "1" when it has no title).
fn issue_line(i: &Value) -> Option<String> {
    let n = s(i, "issue_number")?;
    Some(match s(i, "name") {
        Some(t) => format!("{} · {t}", norm_number(&n)),
        None => norm_number(&n),
    })
}

fn results(body: &Value) -> impl Iterator<Item = &Value> {
    body.get("results").and_then(|r| r.as_array()).into_iter().flatten()
}

/// Name first; then a start year near the books', enough issues to hold them, and the same publisher.
fn score(v: &Volume, local: &Local, query: &str) -> f64 {
    let mut score = name_score(&v.name, &local.name).max(name_score(&v.name, query));
    if let (Some(y), Some(ly)) = (v.start_year.as_deref().and_then(|y| y.parse::<i64>().ok()), local.year) {
        score += match (y - ly).abs() {
            0 => 0.3,
            1 => 0.2,
            2..=3 => 0.1,
            _ => 0.0,
        };
    }
    // A count of 0 means Comic Vine didn't say, not an empty series.
    if local.books > 0 && v.count > 0 {
        score += if v.count >= local.books { 0.15 } else if v.count * 2 < local.books { -0.2 } else { 0.0 };
    }
    if let (Some(p), Some(lp)) = (&v.publisher, &local.publisher)
        && (norm_name(lp).contains(&norm_name(p)) || norm_name(p).contains(&norm_name(lp))) {
        score += 0.15;
    }
    // Your books are the English editions; one in another language is rarely the one you want.
    if v.language.is_some() {
        score -= 0.6;
    }
    // Trades for trades, single issues for single issues.
    if let Some(collected) = local.collected {
        score += if looks_collected(v) == collected { 0.12 } else { -0.12 };
    }
    score
}

fn rank(list: &mut [Volume], local: &Local, query: &str) {
    for v in list.iter_mut() {
        v.score = score(v, local, query);
    }
    list.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
}

/// Search Comic Vine for series, ranked by how well each fits this one.
pub fn search(client: &Client, conn: &Connection, series_id: i64, query: &str) -> Result<Vec<Volume>> {
    let local = local_series(conn, series_id)?;
    let body = client.get(
        "search",
        &[
            ("resources", "volume".into()),
            ("query", query.into()),
            ("limit", "50".into()),
            ("field_list", VOLUME_FIELDS.into()),
        ],
        DAY,
        Ask::Now,
    )?;
    let mut out: Vec<Volume> = results(&body).filter_map(volume).collect();
    rank(&mut out, &local, query);

    // Search hits come back as stubs (placeholder cover, no issue count or publisher), so fetch the
    // full records of the likely ones in one go and rank again with them. Stubs are kept if that fails.
    let ids: Vec<&str> = out.iter().take(ENRICH).map(|v| v.id.as_str()).collect();
    if !ids.is_empty() {
        let full = client.get(
            "volumes",
            &[("filter", format!("id:{}", ids.join("|"))), ("field_list", VOLUME_FIELDS.into()), ("limit", "100".into())],
            DAY,
            Ask::Now,
        );
        if let Ok(body) = full {
            let full: std::collections::HashMap<String, Volume> =
                results(&body).filter_map(volume).map(|v| (v.id.clone(), v)).collect();
            for v in out.iter_mut() {
                if let Some(f) = full.get(&v.id) {
                    *v = f.clone();
                }
            }
            rank(&mut out, &local, query);
        }
    }
    Ok(out)
}

/// Every issue of a Comic Vine series, in order, from a cached listing up to `keep` old.
fn issues(client: &Client, volume_id: &str, keep: Duration, ask: Ask) -> Result<Vec<Issue>> {
    let mut out = Vec::new();
    let mut offset = 0;
    loop {
        let body = client.get(
            "issues",
            &[
                ("filter", format!("volume:{volume_id}")),
                ("field_list", "id,name,issue_number,cover_date,store_date,image,description,deck".into()),
                ("limit", "100".into()),
                ("offset", offset.to_string()),
                ("sort", "cover_date:asc".into()),
            ],
            keep,
            ask,
        )?;
        let page: Vec<Issue> = body
            .get("results")
            .and_then(|r| r.as_array())
            .into_iter()
            .flatten()
            .filter_map(|v| {
                Some(Issue {
                    id: s(v, "id")?,
                    number: s(v, "issue_number"),
                    name: s(v, "name"),
                    cover_date: s(v, "cover_date"),
                    store_date: s(v, "store_date"),
                    image: image(v),
                    description: s(v, "description").or_else(|| s(v, "deck")),
                })
            })
            .collect();
        let total = body.get("number_of_total_results").and_then(|n| n.as_i64()).unwrap_or(0);
        offset += page.len() as i64;
        let empty = page.is_empty();
        out.extend(page);
        if empty || offset >= total {
            break;
        }
    }
    // Natural order by number (Comic Vine sorts numbers as text: 1, 10, 2…).
    out.sort_by(|a, b| {
        let key = |i: &Issue| i.number.as_deref().and_then(|n| n.parse::<f64>().ok()).unwrap_or(f64::MAX);
        key(a).partial_cmp(&key(b)).unwrap_or(std::cmp::Ordering::Equal)
    });
    Ok(out)
}

/// A Comic Vine series' issues, for showing it while you choose: from the listing matching uses
/// too (kept a week), so looking first costs nothing later.
pub fn volume_issues(client: &Client, volume_id: &str) -> Result<Vec<Issue>> {
    issues(client, volume_id, DAY * 7, Ask::Now)
}

/// A series' issues on Comic Vine, and a proposed issue for each book. `fresh` wants a listing no
/// more than an hour old, so issues out lately are there (and the one just shown while you chose
/// isn't asked for twice). Books already paired with this Comic Vine
/// series keep their issue, and books you left unpaired stay that way. Books in sections
/// ("Annuals", "Compendium") and books of another format start unmatched.
pub fn plan(client: &Client, conn: &Connection, series_id: i64, volume_id: &str, fresh: bool) -> Result<IssuePlan> {
    let issues = issues(client, volume_id, if fresh { HOUR } else { DAY * 7 }, Ask::Now)?;
    let books = series_books(conn, series_id, "")?;
    let holds = holds(&books, &issues);
    let listed: HashSet<&str> = issues.iter().map(|i| i.id.as_str()).collect();
    let kept = |b: &Book| {
        b.cv_id
            .as_deref()
            .filter(|id| b.cv_volume_id.as_deref() == Some(volume_id) && listed.contains(id) && holds(b) == Some("sure"))
            .map(str::to_string)
    };
    // Another edition of a book shares its issue, so it doesn't take it from the original.
    let mut taken: HashSet<String> = books.iter().filter(|b| !b.variant).filter_map(kept).collect();
    let proposals = books
        .iter()
        .map(|b| {
            let (issue_id, confidence) = match (kept(b), holds(b)) {
                (Some(id), _) => (Some(id), "sure"),
                (None, None) => (None, "none"),
                (None, _) if b.settled => (None, "none"),
                (None, Some(cap)) => match pair(b, &issues, &mut taken) {
                    (Some(id), "sure") => (Some(id), cap),
                    other => other,
                },
            };
            Proposal { comic_id: b.id, label: b.label.clone(), section: b.section.clone(), issue_id, confidence }
        })
        .collect();
    Ok(IssuePlan { issues, proposals })
}

struct Book {
    id: i64,
    label: String,
    section: String,
    number: Option<String>,
    year: Option<String>,
    /// Its format (see `editions`): issue, volume, annual…
    kind: &'static str,
    manga: bool,
    /// The issue and series its Comic Vine details are from, if it has any.
    cv_id: Option<String>,
    cv_volume_id: Option<String>,
    /// You left it unpaired in the matcher.
    settled: bool,
    /// You left it unpaired in the other-books step.
    declined: bool,
    file: String,
    /// Another edition of the same books (colored, fan-translated…): see `variant`.
    variant: bool,
}

/// A series' books in order (sections last), optionally narrowed by a condition on `c`.
fn series_books(conn: &Connection, series_id: i64, and: &str) -> Result<Vec<Book>> {
    let mut st = conn.prepare(&format!(
        "SELECT c.id, c.label, c.section, c.number, c.year, c.file_name, COALESCE(c.num_pages, 0), o.kind, COALESCE(COALESCE(s.reading, col.reading)='manga', col.is_manga),
           json_extract(v.data, '$.cv_id'), json_extract(v.data, '$.cv_volume_id'),
           EXISTS (SELECT 1 FROM cv_auto a WHERE a.comic_id=c.id AND a.settled>=1), s.name,
           EXISTS (SELECT 1 FROM cv_auto a WHERE a.comic_id=c.id AND a.settled=2)
         FROM comics c JOIN series s ON s.id=c.series_id JOIN collections col ON col.id=s.collection_id
         LEFT JOIN edition_override o ON o.comic_id=c.id
         LEFT JOIN meta_layer v ON v.comic_id=c.id AND v.source='cv'
         WHERE c.series_id=?1 {and}
         ORDER BY c.section!='', c.sort_key"
    ))?;
    let books = st
        .query_map([series_id], |r| {
            let (section, file, pages, own, manga): (String, String, i64, Option<String>, bool) =
                (r.get(2)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?);
            let kind = own
                .as_deref()
                .and_then(|k| crate::editions::KINDS.iter().copied().find(|x| *x == k))
                .unwrap_or_else(|| crate::editions::kind(manga, &section, &file, pages));
            let series: String = r.get(12)?;
            Ok(Book {
                id: r.get(0)?,
                label: r.get(1)?,
                variant: variant(&section, &file, &series),
                section,
                number: r.get(3)?,
                year: r.get(4)?,
                kind,
                manga,
                cv_id: r.get(9)?,
                cv_volume_id: r.get(10)?,
                settled: r.get(11)?,
                declined: r.get(13)?,
                file,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(books)
}

/// Which books a Comic Vine series can hold, and how sure that is: `None` for a book it can't,
/// "check" for one it may. A manga's issues on Comic Vine are its volumes. A comic's are single
/// issues, unless that Comic Vine series is itself collected editions (most of its issues called
/// "Volume 1: …"). So "Vol. 1" of a trade doesn't get the details of issue #1, nor "Annual 2"
/// those of #2. When the books here are nothing but collected editions, they may be what the
/// Comic Vine series holds, or it may be the single issues they collect: worth a check.
fn holds(books: &[Book], issues: &[Issue]) -> impl Fn(&Book) -> Option<&'static str> + use<> {
    let collected_kind = |k: &str| matches!(k, "volume" | "collection" | "deluxe" | "omnibus");
    let named = issues
        .iter()
        .filter(|i| i.name.as_deref().is_some_and(|n| COLLECTED_NAME.is_match(n)))
        .count();
    let main: Vec<&Book> = books.iter().filter(|b| main_line(&b.section)).collect();
    let collected = named * 2 > issues.len();
    let all_collected = !main.is_empty() && main.iter().all(|b| collected_kind(b.kind));
    move |b: &Book| match (collected_kind(b.kind), b.kind == "issue") {
        (true, _) if b.manga || collected => Some("sure"),
        (true, _) if all_collected => Some("check"),
        (_, true) if !b.manga && !collected => Some("sure"),
        _ => None,
    }
}

static COLLECTED_NAME: std::sync::LazyLock<regex::Regex> =
    std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)^\s*(?:vol(?:ume)?\.?|book|tpb|part)\s*(?:\d|(?:one|two|three|four|five|six|seven|eight|nine|ten)\b)").unwrap()
    });

/// The issue a book most likely is, by number (and by year when a number repeats), with how sure
/// that is: "sure" (number and year agree), "check" (number only), or "none". Each issue goes to
/// one book. Books in other subfolders ("Annuals", "Compendium") stay unmatched: their numbers mean
/// something else (see `main_line`).
fn pair(b: &Book, issues: &[Issue], taken: &mut HashSet<String>) -> (Option<String>, &'static str) {
    if !main_line(&b.section) && !b.variant {
        return (None, "none");
    }
    let Some(n) = book_number(b.number.clone(), &b.label) else { return (None, "none") };
    let year = b.year.as_deref().and_then(|y| y.get(..4)).and_then(|y| y.parse::<i64>().ok());
    // Another edition (colored, fan-translated…) is the same issue as the original: it may share it.
    let same: Vec<&Issue> = issues
        .iter()
        .filter(|i| i.number.as_deref().map(norm_number).as_deref() == Some(n.as_str()) && (b.variant || !taken.contains(&i.id)))
        .collect();
    let issue_year = |i: &Issue| i.cover_date.as_deref().and_then(|d| d.get(..4)).and_then(|y| y.parse::<i64>().ok());
    // Several issues with this number (reprints, a relaunch in the same series): take the nearest year.
    let best = same.iter().min_by_key(|i| match (issue_year(i), year) {
        (Some(a), Some(b)) => (a - b).abs(),
        _ => 0,
    });
    let Some(i) = best else { return (None, "none") };
    // Another edition came out later than the original: its year says nothing.
    let close = match (issue_year(i), year) {
        (Some(a), Some(y)) => b.variant || (a - y).abs() <= 1,
        _ => true,
    };
    if !b.variant {
        taken.insert(i.id.clone());
    }
    (Some(i.id.clone()), if close && same.len() == 1 { "sure" } else { "check" })
}

/// After the matcher: books you left unpaired stay that way, and automatic pairing leaves them alone.
pub fn remember_choices(conn: &Connection, pairs: &[Pair], now: i64) -> Result<()> {
    remember(conn, pairs, now, 1)
}

/// The same after the other-books step (annuals, trades, issues in series of their own): marked
/// apart, so leaving a book unpaired with the series' own match doesn't stop it being looked for there.
fn remember(conn: &Connection, pairs: &[Pair], now: i64, mark: i64) -> Result<()> {
    for p in pairs {
        if p.issue_id.is_none() {
            conn.execute(
                "INSERT OR REPLACE INTO cv_auto(comic_id, tried_at, settled) VALUES(?1, ?2, ?3)",
                params![p.comic_id, now, mark],
            )?;
        } else {
            conn.execute("DELETE FROM cv_auto WHERE comic_id=?1", [p.comic_id])?;
        }
    }
    Ok(())
}

/// A book with Comic Vine details (an issue id in its Comic Vine layer), as a SQL condition on `c`.
const HAS_CV: &str =
    "EXISTS (SELECT 1 FROM meta_layer v WHERE v.comic_id=c.id AND v.source='cv' AND json_extract(v.data, '$.cv_id') IS NOT NULL)";

/// How long a book that found no issue waits before trying again: Comic Vine adds new issues
/// around their release, so a book that's newer than the listing usually turns up within a day.
const RETRY_SECS: i64 = 86_400;

/// Comic Vine without being asked. Books whose ComicInfo.xml names their Comic Vine issue go
/// straight into the details queue; books new to a series that's already matched are paired by
/// number against the series' issues, but only when the pairing is certain. Returns how many
/// books were queued.
pub fn auto_match(client: &Client, conn: &Connection, now: i64) -> Result<usize> {
    if !client.has_key() {
        return Ok(0);
    }
    // The file says which issue it is.
    let mut n = conn.execute(
        &format!(
            "INSERT OR IGNORE INTO cv_queue(comic_id, issue_id, added_at)
             SELECT c.id, json_extract(f.data, '$.cv_id'), ?1 FROM meta_layer f JOIN comics c ON c.id=f.comic_id
             WHERE f.source='file' AND json_extract(f.data, '$.cv_id') GLOB '[0-9]*' AND NOT {HAS_CV}"
        ),
        [now],
    )?;
    // New books in matched series.
    let mut st = conn.prepare("SELECT series_id, volume_id FROM cv_series")?;
    let matched = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    for (series_id, volume_id) in matched {
        // The series' own run, and other editions of it (colored, fan-translated…) wherever they are.
        let fresh: Vec<Book> = series_books(
            conn,
            series_id,
            &format!(
                "AND NOT {HAS_CV}
                 AND NOT EXISTS (SELECT 1 FROM cv_queue q WHERE q.comic_id=c.id)
                 AND NOT EXISTS (SELECT 1 FROM cv_auto a WHERE a.comic_id=c.id AND (a.settled>=1 OR a.tried_at>{}))",
                now - RETRY_SECS
            ),
        )?
        .into_iter()
        .filter(|b| main_line(&b.section) || b.variant)
        .collect();
        if fresh.is_empty() {
            continue;
        }
        // A day-old listing at most: the books are new, so their issues may be too.
        let issues = issues(client, &volume_id, DAY, Ask::Background)?;
        let all = series_books(conn, series_id, "")?;
        let holds = holds(&all, &issues);
        // Issues other books in the series already have aren't on offer (but another edition's
        // book shares its original's, so it doesn't take one).
        let mut taken: HashSet<String> = all.iter().filter(|b| !b.variant).filter_map(|b| b.cv_id.clone()).collect();
        let pairs: Vec<Pair> = fresh
            .iter()
            .filter(|b| holds(b) == Some("sure"))
            .filter_map(|b| match pair(b, &issues, &mut taken) {
                (Some(id), "sure") => Some(Pair { comic_id: b.id, issue_id: Some(id) }),
                _ => None,
            })
            .collect();
        if !pairs.is_empty() {
            n += apply(client, conn, series_id, &volume_id, &pairs, true, false, now)?;
        }
        for b in &fresh {
            conn.execute("INSERT OR REPLACE INTO cv_auto(comic_id, tried_at, settled) VALUES(?1, ?2, 0)", params![b.id, now])?;
        }
    }
    Ok(n)
}

/// How often a series is looked at for new issues.
const NEW_EVERY_SECS: i64 = 3 * 86_400;
/// Series read in this long, or on Want to read, are the ones looked at.
const FOLLOWED_SECS: i64 = 365 * 86_400;

/// Look at the next series due for new issues on Comic Vine: one you've read in the last year or
/// want to read, matched to a Comic Vine series. Returns whether what's new for it changed, or
/// None when no series is due.
pub fn check_new(client: &Client, conn: &Connection, now: i64) -> Result<Option<bool>> {
    let due: Option<(i64, String)> = conn
        .query_row(
            "SELECT s.series_id, s.volume_id FROM cv_series s LEFT JOIN cv_new n ON n.series_id=s.series_id
             WHERE (n.checked_at IS NULL OR n.checked_at<?1 OR n.checked_at<s.updated_at)
               AND (EXISTS (SELECT 1 FROM comics c WHERE c.series_id=s.series_id AND (c.read=1 OR c.current_page>0) AND c.last_read_at>?2)
                    OR EXISTS (SELECT 1 FROM want_series w WHERE w.series_id=s.series_id))
             ORDER BY n.checked_at IS NOT NULL, n.checked_at LIMIT 1",
            params![now - NEW_EVERY_SECS, now - FOLLOWED_SECS],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((series_id, volume_id)) = due else { return Ok(None) };
    let found = issues(client, &volume_id, DAY, Ask::Background)?;
    let numbers = new_numbers(&series_books(conn, series_id, "")?, &found, &date_after(now, 60));
    let json = serde_json::to_string(&numbers)?;
    let before: Option<String> = conn.query_row("SELECT numbers FROM cv_new WHERE series_id=?1", [series_id], |r| r.get(0)).optional()?;
    conn.execute("INSERT OR REPLACE INTO cv_new(series_id, numbers, checked_at) VALUES(?1, ?2, ?3)", params![series_id, json, now])?;
    Ok(Some(before.as_deref() != Some(json.as_str())))
}

/// A date as Comic Vine writes one ("2026-11-11"), `days` after `now` (seconds since the epoch).
fn date_after(now: i64, days: i64) -> String {
    // Days since 1970-01-01 to a calendar date (the civil_from_days method).
    let z = now.div_euclid(86_400) + days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// The numbers of the issues past the last one here that are out by `until`. Only books of the
/// kind the Comic Vine series holds count (single issues, or a manga's volumes), and an issue
/// already paired with a book here isn't new. A cover date runs about two months ahead of the day
/// an issue goes on sale, so `until` is two months from today.
fn new_numbers(books: &[Book], issues: &[Issue], until: &str) -> Vec<String> {
    let holds = holds(books, issues);
    let held: Vec<&Book> = books.iter().filter(|b| main_line(&b.section) && holds(b) == Some("sure")).collect();
    let value = |b: &Book| book_number(b.number.clone(), &b.label).and_then(|n| n.parse::<f64>().ok());
    let Some(last) = held.iter().filter_map(|b| value(b)).reduce(f64::max) else { return Vec::new() };
    let paired: HashSet<&str> = held.iter().filter_map(|b| b.cv_id.as_deref()).collect();
    issues
        .iter()
        .filter(|i| !paired.contains(i.id.as_str()))
        .filter(|i| i.cover_date.as_deref().is_none_or(|d| d <= until))
        .filter_map(|i| {
            let n = norm_number(i.number.as_deref()?);
            (n.parse::<f64>().ok()? > last).then_some(n)
        })
        .collect()
}

/// A Comic Vine series' own record. Asked for as soon as its issues are on screen to check, so
/// saving them doesn't have to wait for it.
pub fn series_record(client: &Client, volume_id: &str, keep: Duration, ask: Ask) -> Result<Value> {
    client.get(
        &format!("volume/4050-{volume_id}"),
        &[("field_list", "id,name,start_year,publisher,count_of_issues,image,description,deck".into())],
        keep,
        ask,
    )
}

/// Save matched books: the series' details, each book's issue details from the issue list, and a
/// queue of books whose credits, characters and story arcs are fetched in the background.
/// `link_series` also makes `volume_id` the series' own Comic Vine series; a single book matched on
/// its own (a trade among issues) leaves that alone. `fresh` (you asked) gets everything from
/// Comic Vine again rather than from what's been kept, short of the series itself, looked up for
/// this moments ago (see `series_record`).
///
/// A book paired with a different issue than before starts over, so nothing of the old issue (its
/// story arc, say) stays behind. A book given no issue loses the details it had from this Comic
/// Vine series, or from the one the series was matched to before.
#[allow(clippy::too_many_arguments)]
pub fn apply(
    client: &Client,
    conn: &Connection,
    series_id: i64,
    volume_id: &str,
    pairs: &[Pair],
    link_series: bool,
    fresh: bool,
    now: i64,
) -> Result<usize> {
    let ask = if fresh { Ask::Now } else { Ask::Background };
    let vol = series_record(client, volume_id, if fresh { HOUR } else { DAY * 7 }, ask)?;
    let before: Option<String> =
        conn.query_row("SELECT volume_id FROM cv_series WHERE series_id=?1", [series_id], |r| r.get(0)).optional()?;
    let v = vol.get("results").cloned().unwrap_or(Value::Null);
    let series = json!({
        "name": s(&v, "name"),
        "startYear": s(&v, "start_year"),
        "publisher": v.get("publisher").and_then(|p| s(p, "name")),
        "count": v.get("count_of_issues").and_then(|c| c.as_i64()),
        "description": s(&v, "description").or_else(|| s(&v, "deck")),
        "image": image(&v),
    });
    if link_series {
        conn.execute(
            "INSERT OR REPLACE INTO cv_series(series_id, volume_id, data, updated_at) VALUES(?1, ?2, ?3, ?4)",
            params![series_id, volume_id, series.to_string(), now],
        )?;
    }
    let by_id: HashMap<String, Issue> = issues(client, volume_id, DAY * 7, ask)?.into_iter().map(|i| (i.id.clone(), i)).collect();
    let single = by_id.len() < 2;
    let mut n = 0;
    for p in pairs {
        let had = db::read_layer(conn, p.comic_id, "cv")?;
        let had_id = had.get("cv_id").and_then(|v| v.as_str()).map(str::to_string);
        let had_volume = had.get("cv_volume_id").and_then(|v| v.as_str());
        let Some(issue) = p.issue_id.as_ref().and_then(|id| by_id.get(id)) else {
            if p.issue_id.is_none() && had_volume.is_some_and(|v| v == volume_id || Some(v) == before.as_deref()) {
                db::write_layer(conn, p.comic_id, "cv", &Meta::new(), now)?;
                conn.execute("DELETE FROM cv_queue WHERE comic_id=?1", [p.comic_id])?;
                db::apply_meta(conn, Some(&[p.comic_id]))?;
            }
            continue;
        };
        if had_id.as_deref() != Some(issue.id.as_str()) {
            db::write_layer(conn, p.comic_id, "cv", &Meta::new(), now)?;
        }
        let here = fresh && client.kept(&format!("issue/4000-{}", issue.id), &details_query(), JUST_NOW).is_some();
        if fresh && !here {
            client.forget(&format!("issue/4000-{}", issue.id), &details_query());
        }
        let mut m = Meta::new();
        let mut put = |k: &str, v: Option<String>| {
            if let Some(v) = v {
                m.insert(k.into(), Value::String(v));
            }
        };
        put("title", issue.name.clone().filter(|t| !crate::comicinfo::placeholder_title(t)));
        put("number", issue.number.clone());
        put("date", issue.cover_date.clone());
        put("year", issue.cover_date.as_deref().and_then(|d| d.get(..4)).map(str::to_string));
        // A one-shot often has its story only on the series page.
        put("synopsis", issue.description.clone().or_else(|| if single { series["description"].as_str().map(str::to_string) } else { None }));
        put("publisher", series["publisher"].as_str().map(str::to_string));
        put("volume", series["name"].as_str().map(str::to_string));
        put("cv_id", Some(issue.id.clone()));
        put("cv_volume_id", Some(volume_id.to_string()));
        db::merge_cv(conn, p.comic_id, &m, now)?;
        conn.execute(
            "INSERT OR REPLACE INTO cv_queue(comic_id, issue_id, added_at) VALUES(?1, ?2, ?3)",
            params![p.comic_id, issue.id, now],
        )?;
        // Fetched while you checked the match. An arc's parts may still have to be asked for, so
        // with those on it's left to the queue.
        if here
            && !arcs_on(conn)
            && let Ok(m) = details(client, &issue.id, false, ask)
        {
            save_details(conn, p.comic_id, &issue.id, m, now)?;
        }
        n += 1;
    }
    client.nudge();
    Ok(n)
}

/// Fetch the details of the issues you're checking the matches of, so they're here when you save.
/// Stops once there's a later `turn` (see `Client::look`): other issues, or none when you're done.
pub fn ahead(client: &Client, issues: &[String], turn: usize) {
    for (i, id) in issues.iter().take(AHEAD).enumerate() {
        if !client.has_key() || client.looking.load(Ordering::SeqCst) != turn {
            return;
        }
        let ask = if i == 0 { Ask::Now } else { Ask::Background };
        if client.get(&format!("issue/4000-{id}"), &details_query(), JUST_NOW, ask).is_err() {
            return;
        }
    }
}

// ---------- background details ----------

fn names(v: &Value, k: &str) -> Option<String> {
    let list: Vec<String> = v.get(k)?.as_array()?.iter().filter_map(|x| s(x, "name")).collect();
    (!list.is_empty()).then(|| list.join("\n"))
}

/// One issue's credits, characters, teams, locations and story arc, and its covers: the same answer
/// then does for the book's details, its covers and its first appearances (see `cvextra`).
pub fn details_query() -> [(&'static str, String); 1] {
    [(
        "field_list",
        "id,name,issue_number,cover_date,volume,description,deck,person_credits,character_credits,team_credits,location_credits,story_arc_credits,image,associated_images"
            .into(),
    )]
}

/// Whether story arcs are on (Settings, Beta). Off, an arc's parts aren't asked of Comic Vine.
pub const ARCS_SETTING: &str = "story_arcs";

pub fn arcs_on(conn: &Connection) -> bool {
    db::get_setting(conn, ARCS_SETTING).ok().flatten().is_some_and(|v| v == "1")
}

/// Story arcs turned on: books whose arc came while they were off ask Comic Vine again for their
/// part in it, and every arc's parts are put in book order. Returns how many were queued.
pub fn arcs_turned_on(conn: &Connection, now: i64) -> Result<usize> {
    let n = conn.execute(
        "INSERT OR IGNORE INTO cv_queue(comic_id, issue_id, added_at)
         SELECT v.comic_id, json_extract(v.data, '$.cv_id'), ?1 FROM meta_layer v
         WHERE v.source='cv' AND json_extract(v.data, '$.cv_id') IS NOT NULL
           AND json_extract(v.data, '$.cv_arc_id') IS NOT NULL AND json_extract(v.data, '$.arc_number') IS NULL",
        [now],
    )?;
    fix_all_arc_orders(conn, now)?;
    Ok(n)
}

fn details(client: &Client, issue_id: &str, arcs: bool, ask: Ask) -> Result<Meta> {
    let body = client.get(&format!("issue/4000-{issue_id}"), &details_query(), DAY * 30, ask)?;
    let r = body.get("results").cloned().unwrap_or(Value::Null);
    // The issue itself, so a book known only by its issue (a link in its ComicInfo.xml) gets the
    // basics too. For a book matched with its series these are the same values again.
    if s(&r, "id").is_none() {
        bail!("Comic Vine has no issue {issue_id}");
    }
    let mut m = Meta::new();
    let mut put = |k: &str, v: Option<String>| {
        if let Some(v) = v {
            m.insert(k.into(), Value::String(v));
        }
    };
    put("title", s(&r, "name").filter(|t| !crate::comicinfo::placeholder_title(t)));
    put("number", s(&r, "issue_number"));
    put("date", s(&r, "cover_date"));
    put("year", s(&r, "cover_date").and_then(|d| d.get(..4).map(str::to_string)));
    put("cv_id", Some(issue_id.to_string()));
    if let Some(v) = r.get("volume") {
        put("volume", s(v, "name"));
        put("cv_volume_id", s(v, "id"));
    }
    let mut roles: HashMap<&str, Vec<String>> = HashMap::new();
    for p in r.get("person_credits").and_then(|x| x.as_array()).into_iter().flatten() {
        let Some(name) = s(p, "name") else { continue };
        for role in s(p, "role").unwrap_or_default().split(',') {
            let field = match role.trim() {
                "writer" => "writer",
                "penciler" | "penciller" | "artist" => "penciller",
                "inker" => "inker",
                "colorist" => "colorist",
                "letterer" => "letterer",
                "cover" => "cover_artist",
                _ => continue,
            };
            let list = roles.entry(field).or_default();
            if !list.contains(&name) {
                list.push(name.clone());
            }
        }
    }
    for (k, v) in roles {
        m.insert(k.into(), Value::String(v.join("\n")));
    }
    for (field, key) in [("characters", "character_credits"), ("teams", "team_credits"), ("locations", "location_credits")] {
        if let Some(v) = names(&r, key) {
            m.insert(field.into(), Value::String(v));
        }
    }
    if let Some(d) = s(&r, "description").or_else(|| s(&r, "deck")) {
        m.insert("synopsis".into(), Value::String(d));
    }
    // The first story arc, and where this issue falls in it ("part 3 of 7").
    if let Some(arc) = r.get("story_arc_credits").and_then(|a| a.as_array()).and_then(|a| a.first())
        && let (Some(arc_id), Some(arc_name)) = (s(arc, "id"), s(arc, "name")) {
        m.insert("story_arc".into(), Value::String(arc_name));
        m.insert("cv_arc_id".into(), Value::String(arc_id.clone()));
        if arcs
            && let Ok(a) = client.get(&format!("story_arc/4045-{arc_id}"), &[("field_list", "id,issues".into())], DAY * 30, ask)
            && let Some(list) = a.get("results").and_then(|x| x.get("issues")).and_then(|x| x.as_array())
                && let Some(pos) = list.iter().position(|i| s(i, "id").as_deref() == Some(issue_id)) {
                    m.insert("arc_number".into(), Value::String((pos + 1).to_string()));
                    m.insert("arc_count".into(), Value::String(list.len().to_string()));
                }
    }
    Ok(m)
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub has_key: bool,
    pub queued: i64,
    /// Books matched to Comic Vine, of all the books there are.
    pub matched: i64,
    pub books: i64,
    pub last_error: Option<String>,
}

pub fn status(client: &Client, conn: &Connection) -> Result<Status> {
    Ok(Status {
        has_key: client.has_key(),
        queued: conn.query_row("SELECT COUNT(*) FROM cv_queue", [], |r| r.get(0))?,
        matched: conn.query_row("SELECT COUNT(*) FROM comics WHERE cv_id IS NOT NULL", [], |r| r.get(0))?,
        books: conn.query_row("SELECT COUNT(*) FROM comics", [], |r| r.get(0))?,
        last_error: conn
            .query_row("SELECT last_error FROM cv_queue WHERE last_error IS NOT NULL ORDER BY added_at DESC LIMIT 1", [], |r| r.get(0))
            .optional()?,
    })
}

/// Fields only an issue's details bring (not the series' issue list): a book paired with an issue
/// but with none of them, and no record of its details coming, never got them.
const DETAIL_FIELDS: [&str; 10] = ["writer", "penciller", "inker", "colorist", "letterer", "cover_artist", "characters", "teams", "locations", "story_arc"];

/// Books paired with an issue whose details never came go back in the queue; and a book that
/// failed three times gets another three tries a day later. Returns how many were queued.
pub fn requeue_missing(conn: &Connection, now: i64) -> Result<usize> {
    let none = DETAIL_FIELDS.iter().map(|f| format!("json_extract(v.data, '$.{f}') IS NULL")).collect::<Vec<_>>().join(" AND ");
    let n = conn.execute(
        &format!(
            "INSERT OR IGNORE INTO cv_queue(comic_id, issue_id, added_at)
             SELECT v.comic_id, json_extract(v.data, '$.cv_id'), ?1 FROM meta_layer v
             WHERE v.source='cv' AND json_extract(v.data, '$.cv_id') IS NOT NULL
               AND json_extract(v.data, '$.details_at') IS NULL AND {none}"
        ),
        [now],
    )?;
    let again = conn.execute("UPDATE cv_queue SET tries=0, added_at=?1 WHERE tries>=3 AND added_at<?2", params![now, now - 86_400])?;
    Ok(n + again)
}

/// Within a series, a story arc's parts follow the books' own order. Comic Vine's list of an arc's
/// issues is sometimes out of order (a later volume before an earlier one), so the part numbers the
/// books in one folder got from it are handed out again in the books' order.
pub fn fix_arc_order(conn: &Connection, comic_id: i64, now: i64) -> Result<()> {
    let row: Option<(i64, String, Option<String>)> = conn
        .query_row(
            "SELECT c.series_id, c.section, json_extract(v.data, '$.story_arc') FROM comics c
             JOIN meta_layer v ON v.comic_id=c.id AND v.source='cv' WHERE c.id=?1",
            [comic_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((series_id, section, Some(arc))) = row else { return Ok(()) };
    let mut st = conn.prepare(
        "SELECT c.id, json_extract(v.data, '$.arc_number') FROM comics c JOIN meta_layer v ON v.comic_id=c.id AND v.source='cv'
         WHERE c.series_id=?1 AND c.section=?2 AND json_extract(v.data, '$.story_arc')=?3 ORDER BY c.sort_key",
    )?;
    let books: Vec<(i64, Option<i64>)> = st
        .query_map(params![series_id, section, arc], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?)))?
        .map(|r| r.map(|(id, n)| (id, n.and_then(|n| n.trim().parse().ok()))))
        .collect::<rusqlite::Result<_>>()?;
    let numbers: Option<Vec<i64>> = books.iter().map(|(_, n)| *n).collect();
    let Some(numbers) = numbers else { return Ok(()) };
    let mut sorted = numbers.clone();
    sorted.sort_unstable();
    if sorted == numbers {
        return Ok(());
    }
    for ((id, _), n) in books.iter().zip(sorted) {
        let mut m = Meta::new();
        m.insert("arc_number".into(), Value::String(n.to_string()));
        db::merge_cv(conn, *id, &m, now)?;
    }
    Ok(())
}

/// Every arc's parts in book order (see `fix_arc_order`), for details saved before that was done.
pub fn fix_all_arc_orders(conn: &Connection, now: i64) -> Result<()> {
    let mut st = conn.prepare(
        "SELECT MIN(c.id) FROM comics c JOIN meta_layer v ON v.comic_id=c.id AND v.source='cv'
         WHERE json_extract(v.data, '$.story_arc') IS NOT NULL GROUP BY c.series_id, c.section, json_extract(v.data, '$.story_arc')",
    )?;
    let ids: Vec<i64> = st.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    for id in ids {
        fix_arc_order(conn, id, now)?;
    }
    Ok(())
}

/// Marks from before other editions could be paired: such a book left "unpaired" then had nothing
/// to be paired with, so the mark says nothing about what you wanted. Done once.
pub fn forget_old_variant_marks(conn: &Connection) -> Result<usize> {
    if db::get_setting(conn, "cv_variant_marks")?.is_some() {
        return Ok(0);
    }
    let mut st = conn.prepare(&format!(
        "SELECT c.id, c.section, c.file_name, s.name FROM cv_auto a JOIN comics c ON c.id=a.comic_id JOIN series s ON s.id=c.series_id
         WHERE a.settled=1 AND NOT {HAS_CV}"
    ))?;
    let marked: Vec<(i64, String, String, String)> =
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<rusqlite::Result<_>>()?;
    let mut n = 0;
    for (id, section, file, series) in marked {
        if variant(&section, &file, &series) {
            n += conn.execute("DELETE FROM cv_auto WHERE comic_id=?1", [id])?;
        }
    }
    db::set_setting(conn, "cv_variant_marks", "1")?;
    Ok(n)
}

/// Save the details that came for a book. False when it was matched to another issue (or
/// unmatched) while they were on their way, or has them already: they're dropped.
fn save_details(conn: &Connection, comic_id: i64, issue_id: &str, mut m: Meta, now: i64) -> Result<bool> {
    m.insert("details_at".into(), Value::String(now.to_string()));
    let still: Option<String> = conn.query_row("SELECT issue_id FROM cv_queue WHERE comic_id=?1", [comic_id], |r| r.get(0)).optional()?;
    if still.as_deref() != Some(issue_id) {
        return Ok(false);
    }
    db::merge_cv(conn, comic_id, &m, now)?;
    let _ = fix_arc_order(conn, comic_id, now);
    conn.execute("DELETE FROM cv_queue WHERE comic_id=?1", [comic_id])?;
    Ok(true)
}

/// A book that names its Comic Vine issue but has no artist, and never had its details from Comic
/// Vine itself: older imports and some files leave the artist out. Not one you left unpaired.
fn no_artist() -> String {
    format!(
        "TRIM(COALESCE(c.penciller, ''))='' AND c.cv_id GLOB '[0-9]*' AND NOT {HAS_CV}
         AND NOT EXISTS (SELECT 1 FROM cv_queue q WHERE q.comic_id=c.id)
         AND NOT EXISTS (SELECT 1 FROM cv_auto a WHERE a.comic_id=c.id AND a.settled>=1)"
    )
}

/// Ask Comic Vine who made a book that has no artist, and fill in the credits it's missing. Nothing
/// else about the book changes, its label included. It's asked about once, whatever comes. Returns
/// whether it was such a book.
fn fill_credits(client: &Client, conn: &Connection, comic_id: i64, now: i64, ask: Ask) -> Result<bool> {
    let lacking = || conn.query_row(&format!("SELECT c.cv_id FROM comics c WHERE c.id=?1 AND {}", no_artist()), [comic_id], |r| r.get::<_, String>(0)).optional();
    let Some(issue_id) = lacking()? else { return Ok(false) };
    let mut m = details(client, &issue_id, false, ask)?;
    // Matched, edited or removed while the answer was on its way.
    if lacking()?.as_ref() != Some(&issue_id) {
        return Ok(false);
    }
    let has = db::credits(conn, comic_id)?;
    m.retain(|k, _| db::CREDIT_FIELDS.contains(&k.as_str()) && !has.contains_key(k));
    m.insert("cv_id".into(), Value::String(issue_id));
    m.insert("details_at".into(), Value::String(now.to_string()));
    db::merge_cv(conn, comic_id, &m, now)?;
    Ok(true)
}

/// The next book without an artist to ask about, leaving out `skip`: the ones read last first, as
/// those are on Home, then the newest. With how many there are.
fn next_without_artist(conn: &Connection, skip: &HashSet<i64>) -> Result<Option<(i64, i64)>> {
    let mut st = conn.prepare(&format!("SELECT c.id FROM comics c WHERE {} ORDER BY COALESCE(c.last_read_at, 0) DESC, c.id DESC", no_artist()))?;
    let ids = st.query_map([], |r| r.get::<_, i64>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(ids.iter().find(|id| !skip.contains(id)).map(|id| (*id, ids.len() as i64)))
}

/// The details of a book you're looking at, if they're still to come: fetched ahead of the rest of
/// the queue. So are the credits of one without an artist. Returns whether they came.
pub fn details_now(client: &Client, conn: &Connection, comic_id: i64, now: i64) -> Result<bool> {
    if !client.has_key() {
        return Ok(false);
    }
    let queued: Option<String> = conn.query_row("SELECT issue_id FROM cv_queue WHERE comic_id=?1", [comic_id], |r| r.get(0)).optional()?;
    let Some(issue_id) = queued else { return fill_credits(client, conn, comic_id, now, Ask::Now) };
    let m = details(client, &issue_id, arcs_on(conn), Ask::Now)?;
    save_details(conn, comic_id, &issue_id, m, now)
}

/// The next book in the queue, with its issue and how often it's been tried: the ones matched last
/// come first, as those are on screen.
fn next_queued(conn: &Connection) -> Result<Option<(i64, String, i64)>> {
    Ok(conn
        .query_row(
            "SELECT comic_id, issue_id, tries FROM cv_queue WHERE tries < 3 ORDER BY tries, added_at DESC, comic_id LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?)
}

/// Work through the queue forever: one book at a time, as fast as Comic Vine allows.
/// `changed` is told which book just got its details.
pub fn run_queue(client: &Client, db_path: &Path, changed: impl Fn(i64, i64)) {
    let Ok(conn) = db::open(db_path) else { return };
    if let Err(e) = forget_old_variant_marks(&conn) {
        eprintln!("comic vine old marks: {e}");
    }
    if arcs_on(&conn)
        && let Err(e) = fix_all_arc_orders(&conn, crate::scan::now()) {
        eprintln!("comic vine arc order: {e}");
    }
    // Books without an artist that couldn't be asked about: left for the next start.
    let mut missed = HashSet::new();
    loop {
        let next = if client.has_key() { next_queued(&conn).unwrap_or(None) } else { None };
        let Some((comic_id, issue_id, tries)) = next else {
            // Nothing queued: books whose details never came are asked for again, then books that
            // can be matched without asking.
            if client.has_key() {
                match requeue_missing(&conn, crate::scan::now()) {
                    Ok(n) if n > 0 => continue,
                    Ok(_) => {}
                    Err(e) => eprintln!("comic vine requeue: {e}"),
                }
                match auto_match(client, &conn, crate::scan::now()) {
                    Ok(n) if n > 0 => {
                        changed(0, n as i64);
                        continue;
                    }
                    Ok(_) => {}
                    Err(e) => eprintln!("comic vine auto match: {e}"),
                }
                // Then, one series at a time, whether new issues are out.
                match check_new(client, &conn, crate::scan::now()) {
                    // Only a change is worth redrawing the screen for.
                    Ok(Some(news)) => {
                        if news {
                            changed(0, 0);
                        }
                        continue;
                    }
                    Ok(None) => {}
                    Err(e) => eprintln!("comic vine new issues: {e}"),
                }
                // Last, a book without an artist. One at a time with a rest after each, so most of
                // the hourly allowance stays free for what you ask for yourself.
                if let Ok(Some((id, left))) = next_without_artist(&conn, &missed) {
                    match fill_credits(client, &conn, id, crate::scan::now(), Ask::Patient) {
                        Ok(true) => changed(id, left),
                        Ok(false) => {}
                        Err(e) => {
                            eprintln!("comic vine credits: {e}");
                            missed.insert(id);
                        }
                    }
                }
            }
            client.rest();
            continue;
        };
        let now = crate::scan::now();
        let saved = details(client, &issue_id, arcs_on(&conn), Ask::Patient).and_then(|m| save_details(&conn, comic_id, &issue_id, m, now));
        match saved {
            Ok(false) => {}
            Ok(true) => {
                let left: i64 = conn.query_row("SELECT COUNT(*) FROM cv_queue WHERE tries < 3", [], |r| r.get(0)).unwrap_or(0);
                changed(comic_id, left);
            }
            Err(e) => {
                let _ = conn.execute(
                    "UPDATE cv_queue SET tries=?2, last_error=?3 WHERE comic_id=?1",
                    params![comic_id, tries + 1, e.to_string()],
                );
                // A key or network problem affects everything: pause before trying again.
                std::thread::sleep(Duration::from_secs(if tries == 0 { 10 } else { 60 }));
            }
        }
    }
}

// ---------- the other books: annuals, specials and trades ----------
//
// A series' annuals, specials and (often) trades aren't part of its own Comic Vine series: each annual
// run is a series of its own ("Titans Annual" 2016), so is each special, and many trades are too
// ("Y: The Last Man - Cycles"). Matching the series can't reach them, so they're looked for here: the
// annuals by the series' name and "Annual" and the year, each special by its own name, and trades in
// one collected series of the same name or else each by its subtitle.

/// A book the series' own match leaves out, with the Comic Vine series and issue proposed for it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OtherBook {
    pub comic_id: i64,
    pub label: String,
    /// "annual", "special" or the trade's format ("volume", "collection"…).
    pub kind: &'static str,
    pub file_name: String,
    /// What it was looked for by, to search again from.
    pub query: String,
    pub volume: Option<Volume>,
    pub issue: Option<Issue>,
    /// "sure", "check" or "none".
    pub confidence: &'static str,
}

/// One book of the other books, as saved: its Comic Vine series and issue.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OtherPair {
    pub comic_id: i64,
    pub volume_id: String,
    pub issue_id: Option<String>,
}

fn is_trade(kind: &str) -> bool {
    matches!(kind, "volume" | "collection" | "deluxe" | "omnibus")
}

/// The series' books its own Comic Vine match can't hold and that have no details from Comic Vine
/// yet: annuals and specials, and a comic's trades (a manga's volumes are its main run).
///
/// And a comic's single issues, when the series is matched to something that doesn't hold them (its
/// collected editions, say) so that none of them has an issue: they're a Comic Vine series of their own.
fn other_books(conn: &Connection, series_id: i64) -> Result<Vec<Book>> {
    let books = series_books(conn, series_id, "")?;
    let matched: bool = conn.query_row("SELECT EXISTS (SELECT 1 FROM cv_series WHERE series_id=?1)", [series_id], |r| r.get(0))?;
    let issues_elsewhere = matched && !books.iter().any(|b| b.kind == "issue" && b.cv_id.is_some());
    Ok(books
        .into_iter()
        .filter(|b| b.cv_id.is_none() && !b.declined && !b.variant)
        .filter(|b| matches!(b.kind, "annual" | "special") || (!b.manga && is_trade(b.kind)) || (!b.manga && b.kind == "issue" && issues_elsewhere))
        .collect())
}

/// How many of a series' books are the other books (to offer looking for them).
pub fn other_count(conn: &Connection, series_id: i64) -> Result<usize> {
    Ok(other_books(conn, series_id)?.len())
}

/// The year a book came out, from its details or its file name.
fn book_year(b: &Book) -> Option<i64> {
    b.year
        .as_deref()
        .and_then(|y| y.get(..4))
        .and_then(|y| y.parse().ok())
        .or_else(|| crate::scan::year_for(&b.file).and_then(|y| y.parse().ok()))
}

static TRADE_SUBTITLE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r"(?i)(?:\b|_)(?:vol(?:ume)?|v|book|tpb|part)\.?\s*0*\d{1,3}\s*[-–:.]\s*(.+)$").unwrap()
});
static TAGS_RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"\s*[\(\[][^\)\]]*[\)\]]").unwrap());
/// A site's name left in a file name by whoever shared it ("GetComics.INFO").
static SITE_RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"(?i)\s*\S+\.(?:info|com|net|org|to)").unwrap());

/// A trade's own title after its volume number: "Y - The Last Man vol. 02 - Cycles (2003)" is "Cycles".
fn trade_subtitle(file: &str) -> Option<String> {
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
    let stem = TAGS_RE.replace_all(stem, "");
    let stem = SITE_RE.replace_all(&stem, "");
    let sub = TRADE_SUBTITLE.captures(stem.trim())?.get(1)?.as_str().trim().trim_end_matches(['-', '–', ':', ' ']);
    (sub.chars().filter(|c| c.is_alphabetic()).count() >= 3).then(|| sub.to_string())
}

/// A special's own name: "Titans Special 01 (2018) (digital)" is "Titans Special".
fn special_name(file: &str) -> String {
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
    let clean = TAGS_RE.replace_all(stem, "");
    let guess = crate::intake::series_guess(&format!("{}.cbz", clean.trim()));
    if guess.trim().is_empty() { clean.trim().to_string() } else { guess }
}

/// Comic Vine series found by a search, as full records, English editions only, and never the one
/// the series itself is matched to (these books are what that one doesn't hold).
fn found(client: &Client, conn: &Connection, series_id: i64, query: &str) -> Result<Vec<Volume>> {
    let own: Option<String> = conn.query_row("SELECT volume_id FROM cv_series WHERE series_id=?1", [series_id], |r| r.get(0)).optional()?;
    Ok(search(client, conn, series_id, query)?.into_iter().filter(|v| v.language.is_none() && Some(&v.id) != own.as_ref()).collect())
}

/// A book's own name, when it's another series' book in this folder (a reading order's "027 - Nova
/// Annual (2008)" in "Marvel Cosmic"): without the place in the order. None when it's this series'.
fn own_series(file: &str, series: &str) -> Option<String> {
    let title = plain_title(file);
    let title = ORDER_PREFIX.replace(&title, "").trim().to_string();
    if bare_name(&title).contains(&bare_name(series)) {
        return None;
    }
    let named = special_name(&format!("{title}.cbz"));
    (named.chars().filter(|c| c.is_alphabetic()).count() >= 3).then_some(named)
}
static ORDER_PREFIX: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"^\d{1,4}\s*[-–.]?\s+").unwrap());

/// A book's file name without tags or a site's name: "Doom Patrol 001 Director's Cut".
fn plain_title(file: &str) -> String {
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
    let stem = TAGS_RE.replace_all(stem, "");
    SITE_RE.replace_all(&stem, "").trim().to_string()
}

fn start_year(v: &Volume) -> Option<i64> {
    v.start_year.as_deref().and_then(|y| y.parse().ok())
}

/// Of the series named like `name`, the one that began nearest before `year` (an annual run started
/// before its later annuals), favoring the publisher of the books here.
fn pick_by_year<'a>(list: &'a [Volume], name: &str, year: Option<i64>, publisher: Option<&str>) -> Option<&'a Volume> {
    let named: Vec<&Volume> = list.iter().filter(|v| closeness(&v.name, name) >= 0.8).collect();
    let same_pub = |v: &Volume| match (publisher, v.publisher.as_deref()) {
        (Some(a), Some(b)) => norm_name(a).contains(&norm_name(b)) || norm_name(b).contains(&norm_name(a)),
        _ => true,
    };
    // The name itself first ("Titans Annual", not "Teen Titans Annual"; a year in it doesn't count),
    // then the publisher, then a start before the book (a run's later annuals came after it began).
    let fit = |v: &&Volume| -> (i64, i64, i64) {
        let gap = match (start_year(v), year) {
            (Some(s), Some(y)) if s <= y => (y - s) * 2,
            (Some(s), Some(y)) if s == y + 1 => 1,
            (Some(s), Some(y)) => 200 + (s - y),
            _ => 100,
        };
        (i64::from(bare_name(&v.name) != bare_name(name)), i64::from(!same_pub(v)), gap)
    };
    named.into_iter().min_by_key(fit)
}

/// A name without years in it, to compare: "Absolute Batman 2025 Annual" is "absolute batman annual".
fn bare_name(n: &str) -> String {
    norm_name(n).split(' ').filter(|w| !(w.len() == 4 && w.chars().all(|c| c.is_ascii_digit()))).collect::<Vec<_>>().join(" ")
}

/// Whether a Comic Vine series' name says it's another edition than the series here: an edition word
/// the series' own name doesn't have ("Absolute Batman" is a series, not an Absolute Edition).
fn another_edition(cv_name: &str, series: &str) -> bool {
    let own = series.to_lowercase();
    EDITION_WORDS.find_iter(cv_name).any(|m| !own.contains(&m.as_str().to_lowercase()))
}

/// Words for an edition of its own (a deluxe hardcover holds two trades): a series named so isn't
/// where a series' plain trades are.
static EDITION_WORDS: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r"(?i)\b(deluxe|omnibus|compendium|absolute|hardcover|hc|library edition|oversized|treasury|artist'?s edition|gallery edition)\b").unwrap()
});

/// The issue a book is in a Comic Vine series: by its number, or the only issue there is.
fn issue_for(issues: &[Issue], b: &Book) -> (Option<Issue>, &'static str) {
    if let Some(n) = book_number(b.number.clone(), &b.label)
        && let Some(i) = issues.iter().find(|i| i.number.as_deref().map(norm_number).as_deref() == Some(n.as_str())) {
        return (Some(i.clone()), "sure");
    }
    match issues {
        [only] => (Some(only.clone()), "check"),
        _ => (None, "none"),
    }
}

/// What to search Comic Vine for to find one book: for an annual, a special or a trade that's a
/// series of its own on Comic Vine, that series' name ("Titans Annual", "Y - The Last Man Cycles");
/// for anything else, the series' own name.
pub fn book_query(conn: &Connection, comic_id: i64) -> Result<String> {
    let series_id: i64 = conn.query_row("SELECT series_id FROM comics WHERE id=?1", [comic_id], |r| r.get(0))?;
    let name = default_query(conn, series_id)?;
    let Some(b) = series_books(conn, series_id, "")?.into_iter().find(|b| b.id == comic_id) else { return Ok(name) };
    Ok(match b.kind {
        "annual" => own_series(&b.file, &name).unwrap_or_else(|| format!("{name} Annual")),
        "special" => match special_name(&b.file) {
            q if bare_name(&q) == bare_name(&name) => plain_title(&b.file),
            q => q,
        },
        k if is_trade(k) && !b.manga => own_series(&b.file, &name).or_else(|| trade_subtitle(&b.file).map(|sub| format!("{name} {sub}"))).unwrap_or(name),
        _ => name,
    })
}

/// Look for the other books on Comic Vine: a proposal for each. About a request a second, so a
/// series with many trades takes a little while.
pub fn find_others(client: &Client, conn: &Connection, series_id: i64) -> Result<Vec<OtherBook>> {
    let books = other_books(conn, series_id)?;
    let local = local_series(conn, series_id)?;
    let name = default_query(conn, series_id)?;
    let publisher = local.publisher.clone();
    let mut out: Vec<OtherBook> = Vec::new();
    let mut listed: HashMap<String, Vec<Issue>> = HashMap::new();
    let mut listing = |id: &str| -> Result<Vec<Issue>> {
        if let Some(l) = listed.get(id) {
            return Ok(l.clone());
        }
        let l = issues(client, id, DAY * 7, Ask::Now)?;
        listed.insert(id.to_string(), l.clone());
        Ok(l)
    };
    let propose = |b: &Book, query: String, v: Option<&Volume>, picked: (Option<Issue>, &'static str)| OtherBook {
        comic_id: b.id,
        label: b.label.clone(),
        kind: b.kind,
        file_name: b.file.clone(),
        query,
        volume: v.cloned(),
        confidence: if v.is_some() { picked.1 } else { "none" },
        issue: picked.0,
    };

    // Annuals: one search for the series' annuals, each book to the run of its year.
    let annuals: Vec<&Book> = books.iter().filter(|b| b.kind == "annual").collect();
    if !annuals.is_empty() {
        let q = format!("{name} Annual");
        let list = found(client, conn, series_id, &q)?;
        for b in annuals {
            // Another series' annual in this folder: by its own name.
            if let Some(own) = own_series(&b.file, &name) {
                let list = found(client, conn, series_id, &own)?;
                let v = pick_by_year(&list, &own, book_year(b), publisher.as_deref());
                let picked = match v {
                    Some(v) => issue_for(&listing(&v.id)?, b),
                    None => (None, "none"),
                };
                out.push(propose(b, own, v, picked));
                continue;
            }
            let v = pick_by_year(&list, &q, book_year(b), publisher.as_deref());
            let picked = match v {
                Some(v) => issue_for(&listing(&v.id)?, b),
                None => (None, "none"),
            };
            out.push(propose(b, q.clone(), v, picked));
        }
    }

    // Specials and one-shots: each by its own name.
    for b in books.iter().filter(|b| b.kind == "special") {
        let q = match special_name(&b.file) {
            q if bare_name(&q) == bare_name(&name) => plain_title(&b.file),
            q => q,
        };
        let list = found(client, conn, series_id, &q)?;
        let v = pick_by_year(&list, &q, book_year(b), publisher.as_deref());
        let picked = match v {
            Some(v) => issue_for(&listing(&v.id)?, b),
            None => (None, "none"),
        };
        out.push(propose(b, q, v, picked));
    }

    // Trades: one collected series holding them by number, if there is one; the rest each by its subtitle.
    let trades: Vec<&Book> = books.iter().filter(|b| is_trade(b.kind)).collect();
    if !trades.is_empty() {
        let mut left: Vec<&Book> = trades.clone();
        let list = found(client, conn, series_id, &name)?;
        let plain = trades.iter().all(|b| matches!(b.kind, "volume" | "collection"));
        let collected: Vec<&Volume> = list
            .iter()
            .filter(|v| closeness(&v.name, &name) >= 0.9 && v.count >= 2 && looks_collected(v) && !(plain && another_edition(&v.name, &name)))
            .take(2)
            .collect();
        for v in collected {
            let issues = listing(&v.id)?;
            let held: Vec<(&Book, Issue)> = left
                .iter()
                .filter_map(|b| match issue_for(&issues, b) {
                    (Some(i), "sure") => Some((*b, i)),
                    _ => None,
                })
                .collect();
            // Most of them, or it's another run that only happens to share numbers.
            if held.len() * 2 >= left.len() && !held.is_empty() {
                for (b, i) in held {
                    out.push(propose(b, name.clone(), Some(v), (Some(i), "check")));
                    left.retain(|x| x.id != b.id);
                }
                break;
            }
        }
        for b in left {
            // Another series' trade in this folder: by its own name.
            if let (None, Some(own)) = (trade_subtitle(&b.file), own_series(&b.file, &name)) {
                let list = found(client, conn, series_id, &own)?;
                let v = pick_by_year(&list, &own, book_year(b), publisher.as_deref());
                let picked = match v {
                    Some(v) => {
                        let (i, c) = issue_for(&listing(&v.id)?, b);
                        (i, if c == "none" { "none" } else { "check" })
                    }
                    None => (None, "none"),
                };
                out.push(propose(b, own, v, picked));
                continue;
            }
            let Some(sub) = trade_subtitle(&b.file) else {
                let same: Vec<Volume> = list.iter().filter(|v| looks_collected(v) && !another_edition(&v.name, &name)).cloned().collect();
                let v = pick_by_year(&same, &name, book_year(b), publisher.as_deref()).filter(|v| bare_name(&v.name) == bare_name(&name));
                let picked = match v {
                    Some(v) => {
                        let (i, c) = issue_for(&listing(&v.id)?, b);
                        (i, if c == "none" { "none" } else { "check" })
                    }
                    None => (None, "none"),
                };
                out.push(propose(b, name.clone(), v, picked));
                continue;
            };
            let q = format!("{name} {sub}");
            let list = found(client, conn, series_id, &q)?;
            // Its own series: named for the subtitle, the series' name or not.
            let v = list
                .iter()
                .filter(|v| closeness(&v.name, &q) >= 0.7 || closeness(&v.name, &sub) >= 0.9)
                .min_by_key(|v| (i64::from(v.count != 1), start_year(v).zip(book_year(b)).map_or(50, |(s, y)| (s - y).abs())));
            let picked = match v {
                Some(v) => {
                    let (i, c) = issue_for(&listing(&v.id)?, b);
                    (i, if c == "none" { "none" } else { "check" })
                }
                None => (None, "none"),
            };
            out.push(propose(b, q, v, picked));
        }
    }
    // Single issues whose series is matched to something else: the issue series of the same name,
    // the one started nearest before the first of them, each issue by its number.
    let singles: Vec<&Book> = books.iter().filter(|b| b.kind == "issue").collect();
    if !singles.is_empty() {
        let own: Option<String> = conn.query_row("SELECT volume_id FROM cv_series WHERE series_id=?1", [series_id], |r| r.get(0)).optional()?;
        let list = found(client, conn, series_id, &name)?;
        let runs: Vec<Volume> = list.iter().filter(|v| !looks_collected(v) && Some(&v.id) != own.as_ref() && v.count >= 1).cloned().collect();
        let first = singles.iter().filter_map(|b| book_year(b)).min();
        let v = pick_by_year(&runs, &name, first, publisher.as_deref()).filter(|v| bare_name(&v.name) == bare_name(&name));
        let issues = match v {
            Some(v) => listing(&v.id)?,
            None => Vec::new(),
        };
        for b in singles {
            let picked = match v {
                Some(_) => {
                    let (i, c) = issue_for(&issues, b);
                    // "The only issue there is" isn't a reason to give it to a numbered issue.
                    if c == "sure" { (i, "sure") } else { (None, "none") }
                }
                None => (None, "none"),
            };
            out.push(propose(b, name.clone(), picked.0.as_ref().and(v), picked));
        }
    }
    // In the series page's order.
    let order: HashMap<i64, usize> = books.iter().enumerate().map(|(i, b)| (b.id, i)).collect();
    out.sort_by_key(|o| order.get(&o.comic_id).copied().unwrap_or(usize::MAX));
    Ok(out)
}

/// Save the other books: each Comic Vine series' books together, without changing what the series
/// itself is matched to. Returns how many got details.
pub fn apply_others(client: &Client, conn: &Connection, pairs: &[OtherPair], now: i64) -> Result<usize> {
    let mut by_volume: Vec<(String, Vec<Pair>)> = Vec::new();
    for p in pairs {
        let pair = Pair { comic_id: p.comic_id, issue_id: p.issue_id.clone() };
        match by_volume.iter_mut().find(|(v, _)| *v == p.volume_id) {
            Some((_, list)) => list.push(pair),
            None => by_volume.push((p.volume_id.clone(), vec![pair])),
        }
    }
    let mut n = 0;
    for (volume_id, list) in &by_volume {
        let series_id: i64 = conn.query_row("SELECT series_id FROM comics WHERE id=?1", [list[0].comic_id], |r| r.get(0))?;
        remember(conn, list, now, 2)?;
        n += apply(client, conn, series_id, volume_id, list, false, false, now)?;
    }
    Ok(n)
}

// ---------- story arcs and missing issues ----------
//
// A story arc on Comic Vine lists every issue in it, in reading order, across all the series it
// runs through. A series lists every issue it has. Against the books here, those say what to read
// next and what isn't in the library yet.

/// A book here that's one of an arc's parts.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ArcBook {
    pub id: i64,
    pub series_id: i64,
    pub label: String,
    pub read: bool,
    pub current_page: i64,
    pub num_pages: Option<i64>,
}

/// One part of a story arc, in reading order.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArcPart {
    pub part: usize,
    pub issue_id: String,
    pub series: Option<String>,
    pub number: Option<String>,
    pub name: Option<String>,
    /// When it went on sale (or its cover date).
    pub date: Option<String>,
    pub image: Option<String>,
    /// Your copy, if you have it.
    pub book: Option<ArcBook>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArcView {
    pub id: String,
    pub name: String,
    pub deck: Option<String>,
    pub image: Option<String>,
    pub publisher: Option<String>,
    pub parts: Vec<ArcPart>,
}

/// An arc's name without the series Comic Vine files it under ('"Bleach" Soul Society').
fn without_series(n: &str) -> &str {
    n.strip_prefix('"').and_then(|r| r.split_once('"')).map(|(_, rest)| rest.trim_start()).unwrap_or(n)
}

/// The arc's id on Comic Vine: from a book here that has it, else by its name.
fn arc_id(client: &Client, conn: &Connection, name: &str) -> Result<Option<String>> {
    let kept: Option<String> = conn
        .query_row(
            "SELECT json_extract(v.data, '$.cv_arc_id') FROM comics c JOIN meta_layer v ON v.comic_id=c.id AND v.source='cv'
             WHERE c.story_arc=?1 AND json_extract(v.data, '$.cv_arc_id') IS NOT NULL LIMIT 1",
            [name],
            |r| r.get(0),
        )
        .optional()?;
    if kept.is_some() {
        return Ok(kept);
    }
    // Comic Vine's filter takes no commas in a value.
    let body = client.get("story_arcs", &[("filter", format!("name:{}", name.replace(',', " "))), ("field_list", "id,name".into()), ("limit", "20".into())], DAY * 30, Ask::Now)?;
    let list: Vec<(String, String)> = results(&body).filter_map(|a| Some((s(a, "id")?, s(a, "name")?))).collect();
    // The same name, or the same once the series it's filed under is set aside ('"Bleach" Soul
    // Society' for "Soul Society"). A name only part of theirs is too loose a match to show.
    let bare = |n: &str| norm_name(without_series(n));
    let want = norm_name(name);
    Ok(list
        .iter()
        .find(|(_, n)| norm_name(n) == want)
        .or_else(|| list.iter().find(|(_, n)| bare(n) == bare(name)))
        .map(|(id, _)| id.clone()))
}

/// A story arc's parts in reading order, with the books here among them. None when Comic Vine
/// doesn't know it.
pub fn arc_view(client: &Client, conn: &Connection, name: &str) -> Result<Option<ArcView>> {
    let Some(id) = arc_id(client, conn, name)? else { return Ok(None) };
    let body = client.get(&format!("story_arc/4045-{id}"), &[("field_list", "id,name,deck,image,issues,publisher".into())], DAY * 7, Ask::Now)?;
    let arc = body.get("results").cloned().unwrap_or(Value::Null);
    let ids: Vec<String> = arc.get("issues").and_then(|i| i.as_array()).into_iter().flatten().filter_map(|i| s(i, "id")).collect();
    // Each part's series, number, date and cover, a hundred at a time.
    let mut about: HashMap<String, Value> = HashMap::new();
    for chunk in ids.chunks(100) {
        let body = client.get(
            "issues",
            &[
                ("filter", format!("id:{}", chunk.join("|"))),
                ("field_list", "id,issue_number,name,volume,cover_date,store_date,image".into()),
                ("limit", "100".into()),
            ],
            DAY * 7,
            Ask::Now,
        )?;
        for i in results(&body) {
            if let Some(iid) = s(i, "id") {
                about.insert(iid, i.clone());
            }
        }
    }
    // Comic Vine's list sometimes has a series' own issues out of order: within each series, its
    // issues take that series' places in the list in number order (as `fix_arc_order` does for the
    // books here).
    let mut ids = ids;
    let volume_of = |id: &String| about.get(id).and_then(|i| i.get("volume")).and_then(|v| s(v, "id"));
    let number_of = |id: &String| about.get(id).and_then(|i| s(i, "issue_number")).and_then(|n| n.parse::<f64>().ok());
    let mut places: HashMap<String, Vec<usize>> = HashMap::new();
    for (k, id) in ids.iter().enumerate() {
        if let Some(v) = volume_of(id) {
            places.entry(v).or_default().push(k);
        }
    }
    for slots in places.values() {
        let mut own: Vec<String> = slots.iter().map(|&k| ids[k].clone()).collect();
        if own.iter().all(|id| number_of(id).is_some()) {
            own.sort_by(|a, b| number_of(a).partial_cmp(&number_of(b)).unwrap_or(std::cmp::Ordering::Equal));
            for (&k, id) in slots.iter().zip(own) {
                ids[k] = id;
            }
        }
    }
    // The books here: by their Comic Vine issue, or (not matched yet) by the part number their own
    // details give in this arc.
    let book = |r: &rusqlite::Row| -> rusqlite::Result<ArcBook> {
        Ok(ArcBook { id: r.get(0)?, series_id: r.get(1)?, label: r.get(2)?, read: r.get::<_, i64>(3)? != 0, current_page: r.get(4)?, num_pages: r.get(5)? })
    };
    let mut by_issue: HashMap<String, ArcBook> = HashMap::new();
    {
        let mut st = conn.prepare(
            "SELECT c.id, c.series_id, c.label, c.read, c.current_page, c.num_pages, json_extract(v.data, '$.cv_id')
             FROM comics c JOIN meta_layer v ON v.comic_id=c.id AND v.source='cv' WHERE json_extract(v.data, '$.cv_id') IS NOT NULL",
        )?;
        let wanted: HashSet<&str> = ids.iter().map(String::as_str).collect();
        for r in st.query_map([], |r| Ok((book(r)?, r.get::<_, String>(6)?)))? {
            let (b, cv) = r?;
            if wanted.contains(cv.as_str()) {
                by_issue.insert(cv, b);
            }
        }
    }
    let mut by_part: HashMap<usize, ArcBook> = HashMap::new();
    {
        let mut st = conn.prepare("SELECT c.id, c.series_id, c.label, c.read, c.current_page, c.num_pages, c.arc_number FROM comics c WHERE c.story_arc=?1")?;
        for r in st.query_map([name], |r| Ok((book(r)?, r.get::<_, Option<String>>(6)?)))? {
            let (b, n) = r?;
            if let Some(n) = n.and_then(|n| n.trim().parse::<usize>().ok()) {
                by_part.insert(n, b);
            }
        }
    }
    let parts = ids
        .iter()
        .enumerate()
        .map(|(k, iid)| {
            let i = about.get(iid);
            let get = |key: &str| i.and_then(|i| s(i, key));
            ArcPart {
                part: k + 1,
                issue_id: iid.clone(),
                series: i.and_then(|i| i.get("volume")).and_then(|v| s(v, "name")),
                number: get("issue_number").map(|n| norm_number(&n)),
                name: get("name").filter(|t| !crate::comicinfo::placeholder_title(t)),
                date: get("store_date").or_else(|| get("cover_date")),
                image: i.and_then(image),
                book: by_issue.get(iid).cloned().or_else(|| by_part.get(&(k + 1)).cloned()),
            }
        })
        .collect();
    Ok(Some(ArcView {
        id,
        name: s(&arc, "name").unwrap_or_else(|| name.to_string()),
        deck: s(&arc, "deck"),
        image: image(&arc),
        publisher: arc.get("publisher").and_then(|p| s(p, "name")),
        parts,
    }))
}

/// An issue of a series that isn't in the library.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MissingIssue {
    pub issue_id: String,
    pub number: Option<String>,
    pub name: Option<String>,
    pub date: Option<String>,
    pub image: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeriesMissing {
    /// The format the Comic Vine series is (issues, or a manga's volumes): the tab it belongs on.
    pub kind: &'static str,
    /// Issues out so far, and how many of them are here.
    pub total: usize,
    pub have: usize,
    pub missing: Vec<MissingIssue>,
}

/// The issues of a matched series that are out but not in the library. A book that's here but not
/// paired with its issue still counts by its number, so nothing you have is called missing. None for
/// a series not matched to Comic Vine.
pub fn series_missing(client: &Client, conn: &Connection, series_id: i64, now: i64) -> Result<Option<SeriesMissing>> {
    let volume: Option<String> = conn.query_row("SELECT volume_id FROM cv_series WHERE series_id=?1", [series_id], |r| r.get(0)).optional()?;
    let Some(volume) = volume else { return Ok(None) };
    let all = issues(client, &volume, DAY * 7, Ask::Now)?;
    let books = series_books(conn, series_id, "")?;
    let paired: Vec<&Book> = books.iter().filter(|b| b.cv_volume_id.as_deref() == Some(volume.as_str()) && b.cv_id.is_some()).collect();
    // The format they are here, most of them.
    let mut kinds: HashMap<&str, usize> = HashMap::new();
    for b in &paired {
        *kinds.entry(b.kind).or_default() += 1;
    }
    let manga = books.first().is_some_and(|b| b.manga);
    let kind = kinds.into_iter().max_by_key(|(_, n)| *n).map(|(k, _)| k).unwrap_or(if manga { "volume" } else { "issue" });
    let ids: HashSet<&str> = paired.iter().filter_map(|b| b.cv_id.as_deref()).collect();
    let numbers: HashSet<String> = books
        .iter()
        .filter(|b| b.kind == kind && main_line(&b.section))
        .filter_map(|b| book_number(b.number.clone(), &b.label))
        .collect();
    // Out already: on sale by today, or a cover date at most two months ahead (it runs ahead of sale).
    let today = date_after(now, 0);
    let soon = date_after(now, 60);
    let out: Vec<&Issue> = all
        .iter()
        .filter(|i| match (&i.store_date, &i.cover_date) {
            (Some(d), _) => d.as_str() <= today.as_str(),
            (None, Some(d)) => d.as_str() <= soon.as_str(),
            _ => true,
        })
        .collect();
    let here = |i: &Issue| ids.contains(i.id.as_str()) || i.number.as_deref().map(norm_number).is_some_and(|n| numbers.contains(&n));
    let missing: Vec<MissingIssue> = out
        .iter()
        .filter(|i| !here(i))
        .map(|i| MissingIssue {
            issue_id: i.id.clone(),
            number: i.number.as_deref().map(norm_number),
            name: i.name.clone().filter(|t| !crate::comicinfo::placeholder_title(t)),
            date: i.store_date.clone().or_else(|| i.cover_date.clone()),
            image: i.image.clone(),
        })
        .collect();
    Ok(Some(SeriesMissing { kind, total: out.len(), have: out.len() - missing.len(), missing }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_request_times_out_without_an_ambient_runtime() -> Result<()> {
        assert!(tokio::runtime::Handle::try_current().is_err());
        // Leave the connection unanswered so the request hits its own timeout.
        let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
        let _ = tokio_rustls::rustls::crypto::ring::default_provider().install_default();
        let client = reqwest::Client::builder().no_proxy().timeout(Duration::from_millis(100)).build()?;
        let request = client.get(format!("http://{}/?api_key=test", listener.local_addr()?));
        let err = Client::request_json(request).unwrap_err();
        assert_eq!(err.to_string(), "Couldn't reach Comic Vine. Check your connection.");
        Ok(())
    }

    /// Stands in for Comic Vine on this computer: answers each request with what `answer` makes of
    /// its address, after `delay`, and notes the addresses in order.
    pub(crate) fn stand_in(
        name: &str,
        gap: Duration,
        delay: Duration,
        answer: impl Fn(&str) -> Value + Send + Sync + 'static,
    ) -> (Client, std::sync::Arc<Mutex<Vec<String>>>) {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = std::sync::Arc::new(Mutex::new(Vec::new()));
        let (log, answer) = (seen.clone(), std::sync::Arc::new(answer));
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (log, answer) = (log.clone(), answer.clone());
                std::thread::spawn(move || {
                    let mut out = stream.try_clone().unwrap();
                    let mut lines = BufReader::new(stream).lines();
                    while let Some(Ok(first)) = lines.next() {
                        while lines.next().is_some_and(|l| l.is_ok_and(|l| !l.is_empty())) {}
                        let url = first.split(' ').nth(1).unwrap_or("").to_string();
                        log.lock().unwrap().push(url.clone());
                        std::thread::sleep(delay);
                        let mut body = answer(&url);
                        if body.get("status_code").is_none() {
                            body["status_code"] = json!(1);
                        }
                        let body = body.to_string();
                        let _ = write!(out, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len());
                    }
                });
            }
        });
        let dir = std::env::temp_dir().join(format!("aion-cv-standin-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let client = Client { base, gap, ..Client::new(&dir, Some("test".into())) };
        (client, seen)
    }

    #[test]
    fn what_you_wait_for_goes_ahead_of_the_queue() {
        let (client, seen) = stand_in("order", Duration::from_millis(150), Duration::from_millis(20), |_| json!({ "results": {} }));
        std::thread::scope(|s| {
            s.spawn(|| (0..3).for_each(|i| drop(client.get(&format!("issue/{i}"), &[], DAY, Ask::Patient).unwrap())));
            std::thread::sleep(Duration::from_millis(60));
            s.spawn(|| (0..3).for_each(|i| drop(client.get(&format!("volume/{i}"), &[], DAY, Ask::Now).unwrap())));
        });
        let order: Vec<String> = seen.lock().unwrap().iter().map(|u| u.split('?').next().unwrap().trim_matches('/').to_string()).collect();
        // The queue had sent its first; then everything you asked for, with nothing in between.
        assert_eq!(order, ["issue/0", "volume/0", "volume/1", "volume/2", "issue/1", "issue/2"]);
    }

    #[test]
    fn requests_keep_their_distance() {
        let gap = Duration::from_millis(120);
        let (client, seen) = stand_in("gap", gap, Duration::ZERO, |_| json!({ "results": {} }));
        let start = Instant::now();
        std::thread::scope(|s| {
            for i in 0..5 {
                let client = &client;
                s.spawn(move || client.get(&format!("volume/{i}"), &[], DAY, Ask::Now).unwrap());
            }
        });
        assert_eq!(seen.lock().unwrap().len(), 5);
        assert!(start.elapsed() >= gap * 4, "five at once still go out one gap apart");
    }

    #[test]
    fn the_same_question_is_asked_once() {
        let (client, seen) = stand_in("once", Duration::from_millis(50), Duration::from_millis(200), |_| json!({ "results": { "id": 7 } }));
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| assert_eq!(client.get("volume/7", &[], HOUR, Ask::Now).unwrap()["results"]["id"], 7));
            }
        });
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn the_background_leaves_some_of_the_allowance() {
        let mut pace = Pace::default();
        pace.used.insert("issue".into(), vec![Instant::now(); PER_HOUR - SPARE].into());
        assert!(pace.wait_for("issue", Ask::Patient, MIN_GAP) > Duration::from_secs(60));
        assert!(pace.wait_for("issue", Ask::Now, MIN_GAP).is_zero());
        assert!(pace.wait_for("volume", Ask::Patient, MIN_GAP).is_zero());
        pace.used.insert("issue".into(), vec![Instant::now(); PER_HOUR].into());
        assert!(pace.wait_for("issue", Ask::Now, MIN_GAP) > Duration::from_secs(60));
    }

    #[test]
    fn a_nudge_is_heard_while_busy() {
        let (_, client) = library("nudge");
        client.nudge();
        let start = Instant::now();
        client.rest();
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    /// An issue as Comic Vine answers it, with `n` characters.
    fn issue_answer(n: usize) -> Value {
        let who: Vec<Value> = (1..=n).map(|i| json!({ "id": i, "name": format!("Character {i}") })).collect();
        json!({ "results": {
            "id": 1002, "name": "The Zoo, Part Two", "issue_number": "2", "cover_date": "2024-12-20", "volume": { "id": 777, "name": "Absolute Batman" },
            "person_credits": [{ "name": "Scott Snyder", "role": "writer" }], "character_credits": who,
            "image": { "original_url": "https://x/a/uploads/original/1.jpg" },
            "associated_images": [{ "original_url": "https://x/a/uploads/original/2.jpg" }],
        }})
    }

    #[test]
    fn an_opened_book_gets_everything_in_two_requests() {
        let (conn, _) = library("opened");
        let (client, seen) = stand_in("opened", Duration::from_millis(20), Duration::ZERO, |url| {
            if url.starts_with("/issue/") {
                return issue_answer(40);
            }
            // Out of order, as a listing comes; 3 and 30 first appear in this issue.
            let all: Vec<Value> = (1..=40)
                .rev()
                .map(|i| json!({ "id": i, "name": format!("Character {i}"), "first_appeared_in_issue": { "id": if i == 3 || i == 30 { 1002 } else { 9 } } }))
                .collect();
            json!({ "results": all })
        });
        // Matched, and waiting behind another book in the queue.
        conn.execute_batch("INSERT INTO cv_queue(comic_id, issue_id, added_at) VALUES(2, '1002', 5), (3, '1009', 9);").unwrap();
        db::merge_cv(&conn, 2, &Meta::from_iter([("cv_id".to_string(), json!("1002"))]), 5).unwrap();
        assert!(details_now(&client, &conn, 2, 10).unwrap());
        assert_eq!(queued(&conn), [(3, "1009".to_string())]);
        assert_eq!(db::read_layer(&conn, 2, "cv").unwrap()["writer"], "Scott Snyder");
        assert_eq!(crate::cvextra::book_covers(&client, &conn, 2).unwrap().len(), 2);
        // The covers cost nothing more; only the first appearances have to be asked about.
        assert_eq!(seen.lock().unwrap().len(), 1);
        let faces = crate::cvextra::book_faces(&client, &conn, 2).unwrap();
        let firsts: Vec<_> = faces.iter().filter(|f| f.debut).collect();
        assert_eq!(firsts.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Character 3", "Character 30"]);
        assert_eq!(seen.lock().unwrap().len(), 2);
        // Open it again: it has its details, and the rest was kept.
        assert!(!details_now(&client, &conn, 2, 11).unwrap());
        crate::cvextra::book_covers(&client, &conn, 2).unwrap();
        crate::cvextra::book_faces(&client, &conn, 2).unwrap();
        assert_eq!(seen.lock().unwrap().len(), 2);
    }

    #[test]
    fn a_book_with_details_from_its_file_gets_pictures_alone() {
        let (conn, _) = library("filed");
        let (client, seen) = stand_in("filed", Duration::from_millis(5), Duration::ZERO, |url| {
            let list = |from: usize, to: usize| -> Vec<Value> {
                let pic = |i: usize| json!({ "medium_url": format!("https://x/a/uploads/scale_medium/{i}.jpg") });
                (from..=to).map(|i| json!({ "id": i, "name": format!("Character {i}"), "image": pic(i), "first_appeared_in_issue": { "id": 9 } })).collect()
            };
            match url.split(['/', '?']).nth(1) {
                Some("issue") => {
                    let mut a = issue_answer(130);
                    a["results"]["team_credits"] = json!([{ "id": 5, "name": "Justice League" }]);
                    a
                }
                Some("teams") => json!({ "results": [{ "id": 5, "name": "Justice League", "image": { "medium_url": "https://x/a/uploads/scale_medium/t.jpg" } }] }),
                // As Comic Vine does: a hundred at most, the ones asked for.
                _ if url.contains("130") => json!({ "results": list(101, 130) }),
                _ => json!({ "results": list(1, 100) }),
            }
        });
        let before = || conn.query_row("SELECT COUNT(*), (SELECT COALESCE(characters, '') FROM comics WHERE id=2) FROM meta_layer WHERE comic_id=2", [], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))).unwrap();
        // Not matched: nothing to ask.
        conn.execute("UPDATE comics SET cv_id=NULL WHERE id=2", []).unwrap();
        assert!(crate::cvextra::book_faces(&client, &conn, 2).unwrap().is_empty() && seen.lock().unwrap().is_empty());
        conn.execute("UPDATE comics SET cv_id='1002', characters='Character 1' WHERE id=2", []).unwrap();
        let was = before();
        let faces = crate::cvextra::book_faces(&client, &conn, 2).unwrap();
        assert_eq!((faces.len(), faces.iter().all(|f| f.image.is_some())), (130, true));
        let teams = crate::cvextra::book_teams(&client, &conn, 2).unwrap();
        assert_eq!((teams.len(), teams[0].name.as_str(), teams[0].image.is_some(), teams[0].debut), (1, "Justice League", true, false));
        // The issue, two lots of characters, and the teams; and all of it kept.
        assert_eq!(seen.lock().unwrap().len(), 4);
        crate::cvextra::book_faces(&client, &conn, 2).unwrap();
        crate::cvextra::book_teams(&client, &conn, 2).unwrap();
        assert_eq!((seen.lock().unwrap().len(), before()), (4, was));
    }

    #[test]
    fn an_issue_without_other_covers_is_asked_about_again_after_a_week() {
        let (conn, _) = library("coverless");
        let count = Mutex::new(0);
        let (client, seen) = stand_in("coverless", Duration::from_millis(5), Duration::ZERO, move |_| {
            let mut n = count.lock().unwrap();
            *n += 1;
            match *n {
                1 => json!({ "results": { "id": 1002, "image": { "original_url": "https://x/a/uploads/original/1.jpg" }, "associated_images": [] } }),
                // Comic Vine out of reach, as far as the client can tell.
                2 => json!({ "status_code": 107 }),
                _ => issue_answer(0),
            }
        });
        db::merge_cv(&conn, 2, &Meta::from_iter([("cv_id".to_string(), json!("1002"))]), 5).unwrap();
        let covers = || crate::cvextra::book_covers(&client, &conn, 2).unwrap().len();
        let age = |days: u32| {
            let file = std::fs::File::options().write(true).open(client.cache_path("issue/4000-1002", &details_query())).unwrap();
            file.set_modified(std::time::SystemTime::now() - DAY * days).unwrap();
        };
        // Its main one alone.
        assert_eq!(covers(), 1);
        age(6);
        assert_eq!((covers(), seen.lock().unwrap().len()), (1, 1));
        // Asked again, without an answer: what was known still stands.
        age(8);
        assert_eq!((covers(), seen.lock().unwrap().len()), (1, 2));
        assert_eq!((covers(), seen.lock().unwrap().len()), (2, 3));
        // Once there are some, they're kept as long as the rest.
        age(30);
        assert_eq!((covers(), seen.lock().unwrap().len()), (2, 3));
    }

    #[test]
    fn characters_are_asked_about_one_by_one_when_the_listing_says_too_little() {
        let (conn, _) = library("onebyone");
        let (client, seen) = stand_in("onebyone", Duration::from_millis(5), Duration::ZERO, |url| match url.split('/').nth(1) {
            Some("issue") => issue_answer(3),
            Some("character") => json!({ "results": { "id": 2, "name": "Character 2", "first_appeared_in_issue": { "id": 1002 } } }),
            // One of them without a first issue, and one nobody asked about.
            _ => json!({ "results": [{ "id": 1, "name": "Character 1" }, { "id": 99, "name": "Character 99", "first_appeared_in_issue": { "id": 1002 } }] }),
        });
        db::merge_cv(&conn, 2, &Meta::from_iter([("cv_id".to_string(), json!("1002"))]), 5).unwrap();
        let faces = crate::cvextra::book_faces(&client, &conn, 2).unwrap();
        let firsts: Vec<_> = faces.iter().filter(|f| f.debut).collect();
        assert!(firsts.iter().all(|f| f.name == "Character 2") && !firsts.is_empty());
        assert_eq!(seen.lock().unwrap().len(), 1 + 1 + 3);
    }

    #[test]
    fn matching_asks_for_each_thing_once() {
        let (conn, _) = library("onceeach");
        let (client, seen) = stand_in("onceeach", Duration::from_millis(5), Duration::ZERO, |url| {
            if url.starts_with("/volume/") {
                return json!({ "results": { "id": 777, "name": "Absolute Batman" } });
            }
            json!({ "number_of_total_results": 2, "results": [
                { "id": 1001, "issue_number": "1", "cover_date": "2024-12-01" }, { "id": 1002, "issue_number": "2", "cover_date": "2024-12-20" } ]})
        });
        // Look at the series, check its issues, save them: one listing and one record.
        volume_issues(&client, "777").unwrap();
        plan(&client, &conn, 1, "777", true).unwrap();
        series_record(&client, "777", HOUR, Ask::Now).unwrap();
        let pairs = [Pair { comic_id: 2, issue_id: Some("1002".into()) }];
        assert_eq!(apply(&client, &conn, 1, "777", &pairs, true, true, 10).unwrap(), 1);
        assert_eq!(seen.lock().unwrap().len(), 2);
    }

    #[test]
    fn details_fetched_while_checking_are_there_on_saving() {
        let (conn, _) = library("ahead");
        let (client, seen) = stand_in("ahead", Duration::from_millis(5), Duration::ZERO, |url| match url.split(['/', '?']).nth(1) {
            Some("volume") => json!({ "results": { "id": 777, "name": "Absolute Batman" } }),
            Some("issue") => issue_answer(2),
            _ => json!({ "number_of_total_results": 2, "results": [
                { "id": 1001, "issue_number": "1", "cover_date": "2024-12-01" }, { "id": 1002, "issue_number": "2", "cover_date": "2024-12-20" } ]}),
        });
        let save = || apply(&client, &conn, 1, "777", &[Pair { comic_id: 2, issue_id: Some("1002".into()) }], true, true, 10).unwrap();
        let asked = || seen.lock().unwrap().iter().filter(|u| u.starts_with("/issue/")).count();
        ahead(&client, &["1002".into()], client.look());
        assert_eq!(asked(), 1);
        save();
        // All there, with nothing left for the queue and nothing asked twice.
        assert_eq!(db::read_layer(&conn, 2, "cv").unwrap()["writer"], "Scott Snyder");
        assert!(queued(&conn).is_empty());
        assert_eq!(asked(), 1);
        // Matched again later on, its details are asked for again.
        let file = std::fs::File::options().write(true).open(client.cache_path("issue/4000-1002", &details_query())).unwrap();
        file.set_modified(std::time::SystemTime::now() - HOUR).unwrap();
        save();
        assert_eq!(queued(&conn), [(2, "1002".to_string())]);
    }

    #[test]
    fn fetching_ahead_stops_when_the_choice_changes() {
        let (client, seen) = stand_in("change", Duration::from_millis(60), Duration::from_millis(20), |_| issue_answer(0));
        let turn = client.look();
        std::thread::scope(|s| {
            s.spawn(|| ahead(&client, &(0..20).map(|i| i.to_string()).collect::<Vec<_>>(), turn));
            std::thread::sleep(Duration::from_millis(30));
            client.look();
        });
        assert!(seen.lock().unwrap().len() <= 2);
    }

    #[test]
    fn the_books_matched_last_come_first() {
        let (conn, _) = library("last");
        conn.execute_batch(
            "INSERT INTO cv_queue(comic_id, issue_id, added_at, tries) VALUES(1, 'a', 10, 0), (2, 'b', 20, 0), (3, 'c', 20, 0), (4, 'd', 30, 1), (5, 'e', 40, 3);",
        )
        .unwrap();
        let mut order = Vec::new();
        while let Some((id, _, _)) = next_queued(&conn).unwrap() {
            order.push(id);
            conn.execute("DELETE FROM cv_queue WHERE comic_id=?1", [id]).unwrap();
        }
        assert_eq!(order, [2, 3, 1, 4]);
    }

    fn vol(id: &str, name: &str, year: &str, publisher: &str, count: i64) -> Volume {
        Volume {
            id: id.into(),
            name: name.into(),
            start_year: Some(year.into()),
            publisher: Some(publisher.into()),
            count,
            image: None,
            deck: None,
            description: None,
            language: None,
            first_issue: None,
            last_issue: None,
            score: 0.0,
        }
    }

    /// `AION_TEST_DB=<copy of library.db> cargo test --lib real_others -- --ignored --nocapture`:
    /// looks for a few series' other books on Comic Vine (read only; nothing is saved).
    #[test]
    #[ignore]
    fn real_others() {
        let Ok(path) = std::env::var("AION_TEST_DB") else { return };
        let conn = Connection::open(&path).unwrap();
        let key: String = conn.query_row("SELECT value FROM settings WHERE key='cv_api_key'", [], |r| r.get(0)).unwrap();
        let cache = std::env::temp_dir().join("aion-real-others");
        let client = Client::new(&cache, Some(key));
        let names = std::env::var("AION_TEST_SERIES").unwrap_or_default();
        for name in names.split('|') {
            let Ok(id) = conn.query_row("SELECT id FROM series WHERE name=?1", [name], |r| r.get::<_, i64>(0)) else {
                println!("== {name}: no such series");
                continue;
            };
            println!("== {name}: {} other books", other_count(&conn, id).unwrap());
            match find_others(&client, &conn, id) {
                Ok(found) => {
                    for o in found {
                        let v = o.volume.as_ref().map(|v| format!("{} ({}) [{}]", v.name, v.start_year.clone().unwrap_or_default(), v.id)).unwrap_or("-".into());
                        let i = o.issue.as_ref().map(|i| format!("#{} {}", i.number.clone().unwrap_or_default(), i.name.clone().unwrap_or_default())).unwrap_or_default();
                        println!("   {:<6} {:<40} -> {v} {i}  [{}]  query: {}", o.kind, o.file_name.chars().take(40).collect::<String>(), o.confidence, o.query);
                    }
                }
                Err(e) => println!("   error: {e}"),
            }
        }
    }

    /// `AION_TEST_DB=<a COPY of library.db> cargo test --lib real_rules -- --ignored --nocapture`:
    /// the general rules on a real library. It writes to that copy only (arc order, the queue);
    /// Comic Vine is only read.
    #[test]
    #[ignore]
    fn real_rules() {
        let Ok(path) = std::env::var("AION_TEST_DB") else { return };
        let conn = Connection::open(&path).unwrap();
        let key: String = conn.query_row("SELECT value FROM settings WHERE key='cv_api_key'", [], |r| r.get(0)).unwrap();
        let client = Client::new(&std::env::temp_dir().join("aion-real-rules"), Some(key));
        let series = |name: &str| conn.query_row("SELECT id FROM series WHERE name=?1", [name], |r| r.get::<_, i64>(0)).unwrap();
        // Labels: how many books' saved label differs from their format, and some of them.
        let mut st = conn
            .prepare(
                "SELECT c.label, COALESCE(COALESCE(s.reading, col.reading)='manga', col.is_manga), c.section, c.file_name, COALESCE(c.num_pages, 0), o.kind, s.name
                 FROM comics c JOIN series s ON s.id=c.series_id JOIN collections col ON col.id=s.collection_id LEFT JOIN edition_override o ON o.comic_id=c.id",
            )
            .unwrap();
        let rows: Vec<(String, bool, String, String, i64, Option<String>, String)> =
            st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?))).unwrap().map(Result::unwrap).collect();
        let changed: Vec<String> = rows
            .iter()
            .filter_map(|(l, m, sec, f, p, o, s)| {
                let new = crate::db::styled_label(l, *m, sec, f, *p, o.as_deref());
                (new != *l).then(|| format!("{s}: {l} -> {new}"))
            })
            .collect();
        let mut by_series: HashMap<String, usize> = HashMap::new();
        for c in &changed {
            *by_series.entry(c.split(':').next().unwrap().to_string()).or_default() += 1;
        }
        println!("== labels: {} of {} books relabeled; by series: {by_series:?}", changed.len(), rows.len());
        let mut shown: HashMap<String, usize> = HashMap::new();
        for c in &changed {
            let n = shown.entry(c.split(':').next().unwrap().to_string()).or_default();
            *n += 1;
            if *n <= 2 {
                println!("   {c}");
            }
        }
        // Arc order: Bleach's Arrancar parts before and after.
        let bleach = series("Bleach");
        let parts = |conn: &Connection| -> Vec<(String, String)> {
            conn.prepare("SELECT label, COALESCE(arc_number, '') FROM comics WHERE series_id=?1 AND story_arc LIKE '%Arrancar%' ORDER BY sort_key")
                .unwrap()
                .query_map([bleach], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap()
                .map(Result::unwrap)
                .collect()
        };
        let before = parts(&conn);
        fix_all_arc_orders(&conn, crate::scan::now()).unwrap();
        let after = parts(&conn);
        println!("== Bleach Arrancar, volume: part before -> after");
        for ((l, a), (_, b)) in before.iter().zip(&after).filter(|((_, a), (_, b))| a != b) {
            println!("   {l}: {a} -> {b}");
        }
        // Details that never came.
        println!("== asked for again: {} books", requeue_missing(&conn, crate::scan::now()).unwrap());
        // Single issues elsewhere, and other editions sharing their originals' issues.
        println!("== old marks on other editions forgotten: {}", forget_old_variant_marks(&conn).unwrap());
        for name in ["The Sacrificers", "Death Note"] {
            let id = series(name);
            let others: Vec<String> = other_books(&conn, id).unwrap().iter().map(|b| format!("{} {}", b.label, b.kind)).collect();
            println!("== {name}: other books {others:?}");
            let volume: String = conn.query_row("SELECT volume_id FROM cv_series WHERE series_id=?1", [id], |r| r.get(0)).unwrap();
            let plan = plan(&client, &conn, id, &volume, false).unwrap();
            let books = series_books(&conn, id, "").unwrap();
            for p in plan.proposals.iter().filter(|p| books.iter().any(|b| b.id == p.comic_id && b.variant)) {
                println!("   other edition {} [{}] -> {:?} {}", p.label, p.section, p.issue_id, p.confidence);
            }
        }
        let sac = series("The Sacrificers");
        match find_others(&client, &conn, sac) {
            Ok(found) => {
                for o in found {
                    let v = o.volume.as_ref().map(|v| format!("{} ({}) [{}]", v.name, v.start_year.clone().unwrap_or_default(), v.id)).unwrap_or("-".into());
                    let i = o.issue.as_ref().map(|i| format!("#{}", i.number.clone().unwrap_or_default())).unwrap_or_default();
                    println!("   {:<6} {:<40} -> {v} {i} [{}]", o.kind, o.file_name.chars().take(40).collect::<String>(), o.confidence);
                }
            }
            Err(e) => println!("   error: {e}"),
        }
    }

    #[test]
    fn other_books_are_found_by_name_and_year() {
        // A trade's own title, after its volume number.
        assert_eq!(trade_subtitle("Y - The Last Man vol. 02 - Cycles (2003) (digital TPB) (Minutemen-Ghus).cbz").as_deref(), Some("Cycles"));
        assert_eq!(trade_subtitle("Cable & Deadpool Vol. 02 - The Burnt Offering (2004) GetComics.INFO.cbr").as_deref(), Some("The Burnt Offering"));
        assert_eq!(trade_subtitle("Injustice 2 v01 (TPB) (2017) GetComics.INFO.cbz"), None);
        // A special's own name.
        assert_eq!(special_name("Titans Special 01 (2018) (digital) (Minutemen-Thoth).cbz"), "Titans Special");
        assert_eq!(plain_title("Doom Patrol 001 Director's Cut (2017) (Digital) GetComics.INFO.cbz"), "Doom Patrol 001 Director's Cut");
        // Another series' book in a reading order's folder goes by its own name.
        assert_eq!(own_series("027 - Nova Annual (2008) (digital-Empire).cbr", "Marvel Cosmic").as_deref(), Some("Nova Annual"));
        assert_eq!(own_series("War of Kings (2010) GetComics.INFO.cbr", "Marvel Cosmic").as_deref(), Some("War of Kings"));
        assert_eq!(own_series("Titans Annual 002 (2018) (digital).cbz", "Titans"), None);
        assert_eq!(own_series("Injustice 2 Annual 002 (2019) (webrip-DCP).cbr", "Injustice 2"), None);
        // A number in a book's details that isn't one ("TPB") gives way to the one in its label.
        assert_eq!(book_number(Some("TPB".into()), "Vol. 1").as_deref(), Some("1"));
        // Of the "Titans Annual" runs (Comic Vine's real answers), the one started nearest before the book's year.
        let runs = [
            vol("116842", "Teen Titans Annual", "2019", "DC Comics", 2),
            vol("48069", "Titans Annual", "1976", "World Distributors", 2),
            vol("100388", "Titans Annual", "2016", "DC Comics", 2),
            vol("33770", "The Titans Annual", "2000", "DC Comics", 1),
            vol("165981", "Titans Annual", "2025", "DC Comics", 1),
            vol("41148", "Titans Annual", "2011", "DC Comics", 1),
            vol("4204", "The New Titans Annual", "1989", "DC Comics", 7),
        ];
        assert_eq!(pick_by_year(&runs, "Titans Annual", Some(2018), Some("DC Comics")).map(|v| v.id.as_str()), Some("100388"));
        assert_eq!(pick_by_year(&runs, "Titans Annual", Some(2025), Some("DC Comics")).map(|v| v.id.as_str()), Some("165981"));
        // A year in the name ("Absolute Batman 2025 Annual") still counts as the annual.
        let abs = [vol("168013", "Absolute Batman 2025 Annual", "2025", "DC Comics", 1), vol("160294", "Absolute Batman", "2024", "DC Comics", 25)];
        assert_eq!(pick_by_year(&abs, "Absolute Batman Annual", Some(2025), Some("DC Comics")).map(|v| v.id.as_str()), Some("168013"));
        // A deluxe hardcover isn't where plain trades are.
        assert!(EDITION_WORDS.is_match("Y: The Last Man - The Deluxe Edition"));
        assert!(!EDITION_WORDS.is_match("Injustice 2"));
        assert!(another_edition("Y: The Last Man - The Deluxe Edition", "Y - The Last Man"));
        assert!(!another_edition("Absolute Batman", "Absolute Batman"));
    }

    #[test]
    fn search_stubs() {
        // What /search returns today for "Absolute Batman": every hit a stub.
        let stub = serde_json::json!({
            "id": 160294, "name": "Absolute Batman", "start_year": "2024", "count_of_issues": 0, "publisher": null,
            "image": { "small_url": "https://comicvine.gamespot.com/a/uploads/scale_small/11122/111222211/6373148-blank.png" }
        });
        let v = volume(&stub).unwrap();
        assert_eq!(v.image, None);
        let local = Local { name: "Absolute Batman".into(), books: 17, year: Some(2024), publisher: Some("DC Comics".into()), collected: None };
        // A missing count costs nothing; the full record's count and publisher then lift it.
        assert!((score(&v, &local, "Absolute Batman") - 1.3).abs() < 1e-9);
        let full = Volume { count: 20, publisher: Some("DC Comics".into()), ..v };
        assert!((score(&full, &local, "Absolute Batman") - 1.6).abs() < 1e-9);
    }

    fn library(name: &str) -> (Connection, Client) {
        let dir = std::env::temp_dir().join(format!("aion-cv-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let conn = db::open(&dir.join("t.db")).unwrap();
        conn.execute_batch(
            "INSERT INTO collections(id, name, is_manga) VALUES(1, 'DC', 0);
             INSERT INTO series(id, collection_id, name, rel_path) VALUES(1, 1, 'Absolute Batman', 'DC/Absolute Batman'),
                                                                     (2, 1, 'Loose', 'DC/Loose');
             INSERT INTO cv_series(series_id, volume_id, data, updated_at) VALUES(1, '777', '{}', 0);
             INSERT INTO comics(id, series_id, section, rel_path, file_name, label, year, num_pages) VALUES
               (1, 1, '', 'DC/Absolute Batman/1.cbz', 'Absolute Batman 001 (2024).cbz', '#1', '2024', 30),
               (2, 1, '', 'DC/Absolute Batman/2.cbz', 'Absolute Batman 002 (2024).cbz', '#2', '2024', 30),
               (3, 1, '', 'DC/Absolute Batman/9.cbz', 'Absolute Batman 009 (2025).cbz', '#9', '2025', 30),
               (4, 1, 'Annuals', 'DC/Absolute Batman/Annuals/1.cbz', 'Absolute Batman Annual 001 (2025).cbz', '#1', '2025', 40),
               (5, 2, '', 'DC/Loose/x.cbz', 'x.cbz', 'x', NULL, NULL);
             INSERT INTO meta_layer(comic_id, source, data, updated_at) VALUES
               (1, 'cv', '{\"cv_id\":\"1001\"}', 0),
               (5, 'file', '{\"cv_id\":\"5555\",\"title\":\"From the file\"}', 0);",
        )
        .unwrap();
        let client = Client::new(&dir, Some("test".into()));
        // What Comic Vine would answer, already in the cache: no network in tests.
        let put = |path: &str, query: &[(&str, String)], body: Value| {
            std::fs::write(client.cache_path(path, query), body.to_string()).unwrap();
        };
        put(
            "issues",
            &[
                ("filter", "volume:777".into()),
                ("field_list", "id,name,issue_number,cover_date,store_date,image,description,deck".into()),
                ("limit", "100".into()),
                ("offset", "0".into()),
                ("sort", "cover_date:asc".into()),
            ],
            json!({ "number_of_total_results": 2, "results": [
                { "id": 1001, "issue_number": "1", "cover_date": "2024-12-01", "name": "The Zoo" },
                { "id": 1002, "issue_number": "2", "cover_date": "2024-12-20", "name": "The Zoo, Part Two" },
            ]}),
        );
        put(
            "volume/4050-777",
            &[("field_list", "id,name,start_year,publisher,count_of_issues,image,description,deck".into())],
            json!({ "results": { "id": 777, "name": "Absolute Batman", "publisher": { "name": "DC Comics" } } }),
        );
        (conn, client)
    }

    #[test]
    fn missing_issues_are_the_ones_out_and_not_here() {
        let (conn, client) = library("missing");
        let put = |path: &str, query: &[(&str, String)], body: Value| {
            std::fs::write(client.cache_path(path, query), body.to_string()).unwrap();
        };
        put(
            "issues",
            &[
                ("filter", "volume:777".into()),
                ("field_list", "id,name,issue_number,cover_date,store_date,image,description,deck".into()),
                ("limit", "100".into()),
                ("offset", "0".into()),
                ("sort", "cover_date:asc".into()),
            ],
            json!({ "number_of_total_results": 5, "results": [
                { "id": 1001, "issue_number": "1", "cover_date": "2024-12-01" },
                { "id": 1002, "issue_number": "2", "cover_date": "2024-12-20" },
                { "id": 1003, "issue_number": "3", "cover_date": "2025-01-20", "name": "#3" },
                { "id": 1004, "issue_number": "4", "cover_date": "2026-02-15", "name": "The Zoo, Part Four" },
                { "id": 1005, "issue_number": "5", "store_date": "2099-01-01" },
            ]}),
        );
        // 2026-01-01: #4's cover date is just ahead of it (on sale already), #5 isn't out.
        let m = series_missing(&client, &conn, 1, 1_767_225_600).unwrap().unwrap();
        assert_eq!(m.kind, "issue");
        assert_eq!((m.total, m.have), (4, 2));
        let missing: Vec<(Option<&str>, Option<&str>)> = m.missing.iter().map(|i| (i.number.as_deref(), i.name.as_deref())).collect();
        // #1 is here by its issue, #2 by its number; a placeholder name ("#3") says nothing.
        assert_eq!(missing, vec![(Some("3"), None), (Some("4"), Some("The Zoo, Part Four"))]);
        // A series not matched to Comic Vine has nothing to say.
        assert!(series_missing(&client, &conn, 2, 1_767_225_600).unwrap().is_none());
    }

    #[test]
    fn a_story_arc_reads_across_series() {
        let (conn, client) = library("arc");
        let put = |path: &str, query: &[(&str, String)], body: Value| {
            std::fs::write(client.cache_path(path, query), body.to_string()).unwrap();
        };
        // Book 1 is part 1 by its issue; book 2 isn't matched, but its own details say part 3.
        conn.execute_batch(
            "UPDATE comics SET read=1 WHERE id=1;
             UPDATE comics SET story_arc='The Zoo', arc_number='3' WHERE id=2;",
        )
        .unwrap();
        put(
            "story_arcs",
            &[("filter", "name:The Zoo".into()), ("field_list", "id,name".into()), ("limit", "20".into())],
            json!({ "results": [ { "id": 49, "name": "Zoo Story" }, { "id": 50, "name": "The Zoo" } ] }),
        );
        put(
            "story_arc/4045-50",
            &[("field_list", "id,name,deck,image,issues,publisher".into())],
            json!({ "results": { "id": 50, "name": "The Zoo", "deck": "Gotham's animals get loose.", "publisher": { "name": "DC Comics" },
                "issues": [ { "id": 1001 }, { "id": 3001 }, { "id": 1002 } ] } }),
        );
        put(
            "issues",
            &[
                ("filter", "id:1001|3001|1002".into()),
                ("field_list", "id,issue_number,name,volume,cover_date,store_date,image".into()),
                ("limit", "100".into()),
            ],
            json!({ "results": [
                { "id": 1002, "issue_number": "2", "volume": { "name": "Absolute Batman" }, "cover_date": "2024-12-20" },
                { "id": 3001, "issue_number": "7", "volume": { "name": "Batman" }, "store_date": "2024-12-10", "name": "Interlude" },
                { "id": 1001, "issue_number": "1", "volume": { "name": "Absolute Batman" }, "cover_date": "2024-12-01" },
            ]}),
        );
        assert_eq!(without_series("\"Bleach\" Soul Society"), "Soul Society");
        assert_eq!(without_series("Soul Society"), "Soul Society");
        // A name that only partly matches theirs isn't taken for it.
        put(
            "story_arcs",
            &[("filter", "name:Zoo".into()), ("field_list", "id,name".into()), ("limit", "20".into())],
            json!({ "results": [ { "id": 49, "name": "Zoo Story" }, { "id": 50, "name": "The Zoo" } ] }),
        );
        assert_eq!(arc_id(&client, &conn, "Zoo").unwrap().as_deref(), Some("50"));
        put(
            "story_arcs",
            &[("filter", "name:Agent".into()), ("field_list", "id,name".into()), ("limit", "20".into())],
            json!({ "results": [ { "id": 7, "name": "Secret Agent Man" } ] }),
        );
        assert_eq!(arc_id(&client, &conn, "Agent").unwrap(), None);
        let arc = arc_view(&client, &conn, "The Zoo").unwrap().unwrap();
        assert_eq!((arc.id.as_str(), arc.name.as_str(), arc.publisher.as_deref()), ("50", "The Zoo", Some("DC Comics")));
        let parts: Vec<(usize, Option<&str>, Option<&str>, Option<i64>)> =
            arc.parts.iter().map(|p| (p.part, p.series.as_deref(), p.number.as_deref(), p.book.as_ref().map(|b| b.id))).collect();
        assert_eq!(
            parts,
            vec![
                (1, Some("Absolute Batman"), Some("1"), Some(1)),
                (2, Some("Batman"), Some("7"), None),
                (3, Some("Absolute Batman"), Some("2"), Some(2)),
            ]
        );
        assert!(arc.parts[0].book.as_ref().unwrap().read);
        assert_eq!(arc.parts[1].date.as_deref(), Some("2024-12-10"));
    }

    #[test]
    fn another_edition_shares_the_originals_issue() {
        assert!(variant("Colored", "Death Note v01.cbz", "Death Note"));
        assert!(variant("", "Chainsaw Man v03 (Colored) (Digital).cbz", "Chainsaw Man"));
        assert!(variant("Fan Translation", "Kingdom v14.cbz", "Kingdom"));
        assert!(!variant("", "Colorful Days v01.cbz", "Colorful Days"));
        assert!(!variant("", "Fantastic Four 001 (2018).cbz", "Fantastic Four"));
        assert!(!variant("Annuals", "Absolute Batman Annual 001.cbz", "Absolute Batman"));
        let (conn, client) = library("variant");
        // #2 again, colored by fans, in a subfolder of its own.
        conn.execute(
            "INSERT INTO comics(id, series_id, section, rel_path, file_name, label, year, num_pages)
             VALUES(6, 1, 'Colored', 'DC/Absolute Batman/Colored/2.cbz', 'Absolute Batman 002 (2026).cbz', '#2', '2026', 30)",
            [],
        )
        .unwrap();
        let plan = plan(&client, &conn, 1, "777", false).unwrap();
        let got = |id: i64| plan.proposals.iter().find(|p| p.comic_id == id).map(|p| (p.issue_id.clone(), p.confidence)).unwrap();
        // The original keeps its issue, and the colored one gets the same, though it's years later.
        assert_eq!(got(2), (Some("1002".to_string()), "sure"));
        assert_eq!(got(6), (Some("1002".to_string()), "sure"));
        // Left "unpaired" before other editions could be paired: that mark meant nothing, and goes
        // (once). A mark on the original's own run stays.
        conn.execute("INSERT INTO cv_auto(comic_id, tried_at, settled) VALUES(6, 0, 1), (3, 0, 1)", []).unwrap();
        assert_eq!(forget_old_variant_marks(&conn).unwrap(), 1);
        let left: Vec<i64> = conn.prepare("SELECT comic_id FROM cv_auto").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert_eq!(left, vec![3]);
        conn.execute("INSERT INTO cv_auto(comic_id, tried_at, settled) VALUES(6, 0, 1)", []).unwrap();
        assert_eq!(forget_old_variant_marks(&conn).unwrap(), 0);
        conn.execute("DELETE FROM cv_auto", []).unwrap();
        // Matched by itself too, without taking the issue from the original.
        conn.execute("DELETE FROM meta_layer WHERE comic_id=1", []).unwrap();
        auto_match(&client, &conn, 1_000_000).unwrap();
        let q = queued(&conn);
        assert!(q.contains(&(2, "1002".into())) && q.contains(&(6, "1002".into())), "{q:?}");
    }

    #[test]
    fn single_issues_matched_elsewhere_are_other_books() {
        let (conn, _client) = library("issues-elsewhere");
        // The series is matched (to its trades, say) and none of its issues has an issue there.
        conn.execute("DELETE FROM meta_layer WHERE comic_id=1", []).unwrap();
        // Left unpaired with the series' own match: still looked for elsewhere. Left unpaired in the
        // other-books step: not offered again.
        conn.execute("INSERT INTO cv_auto(comic_id, tried_at, settled) VALUES(2, 0, 1), (3, 0, 2)", []).unwrap();
        let ids: Vec<i64> = other_books(&conn, 1).unwrap().iter().map(|b| b.id).collect();
        assert_eq!(ids, vec![1, 2, 4]);
        conn.execute("DELETE FROM cv_auto", []).unwrap();
        let ids: Vec<i64> = other_books(&conn, 1).unwrap().iter().map(|b| b.id).collect();
        assert_eq!(ids, vec![1, 2, 3, 4]);
        // Once one issue is paired with the series' own match, the rest belong to it, not elsewhere.
        conn.execute("INSERT INTO meta_layer(comic_id, source, data, updated_at) VALUES(1, 'cv', '{\"cv_id\":\"1001\"}', 0)", []).unwrap();
        let ids: Vec<i64> = other_books(&conn, 1).unwrap().iter().map(|b| b.id).collect();
        assert_eq!(ids, vec![4]);
    }

    #[test]
    fn arc_parts_follow_the_books_order() {
        let (conn, _client) = library("arc-order");
        // Comic Vine's list put volume 47 before 44: the parts it gave are 25, 26, 28, 24, 27.
        conn.execute("UPDATE comics SET sort_key=id", []).unwrap();
        for (id, part) in [(1, 25), (2, 26), (3, 28)] {
            conn.execute(
                "INSERT OR REPLACE INTO meta_layer(comic_id, source, data, updated_at) VALUES(?1, 'cv', ?2, 0)",
                params![id, json!({ "cv_id": format!("x{id}"), "story_arc": "Arrancar", "arc_number": part.to_string() }).to_string()],
            )
            .unwrap();
        }
        db::apply_meta(&conn, None).unwrap();
        fix_all_arc_orders(&conn, 5).unwrap();
        let parts: Vec<String> = conn
            .prepare("SELECT arc_number FROM comics WHERE id IN (1, 2, 3) ORDER BY id")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(parts, vec!["25", "26", "28"]);
        conn.execute("UPDATE meta_layer SET data=json_set(data, '$.arc_number', '24') WHERE comic_id=3", []).unwrap();
        conn.execute("UPDATE meta_layer SET data=json_set(data, '$.arc_number', '28') WHERE comic_id=1", []).unwrap();
        db::apply_meta(&conn, None).unwrap();
        fix_all_arc_orders(&conn, 6).unwrap();
        let parts: Vec<String> = conn
            .prepare("SELECT arc_number FROM comics WHERE id IN (1, 2, 3) ORDER BY id")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(parts, vec!["24", "26", "28"]);
    }

    #[test]
    fn details_that_never_came_are_asked_for_again() {
        let (conn, _client) = library("requeue");
        // Book 1 has its issue but no details; book 2 got its details (none to give, even).
        conn.execute("INSERT INTO meta_layer(comic_id, source, data, updated_at) VALUES(2, 'cv', '{\"cv_id\":\"1002\",\"details_at\":\"5\"}', 0)", []).unwrap();
        assert_eq!(requeue_missing(&conn, 1_000).unwrap(), 1);
        assert_eq!(queued(&conn), vec![(1, "1001".into())]);
        assert_eq!(requeue_missing(&conn, 1_001).unwrap(), 0);
        // Failed three times: tried again a day later.
        conn.execute("UPDATE cv_queue SET tries=3", []).unwrap();
        assert_eq!(requeue_missing(&conn, 1_002).unwrap(), 0);
        assert_eq!(requeue_missing(&conn, 1_000 + 86_401).unwrap(), 1);
    }

    #[test]
    fn books_without_an_artist_get_their_credits() {
        let (conn, _) = library("artists");
        // 1 is matched already, and 4 was left unpaired; 2 and 3 came with a writer alone.
        let base = |label: &str, id: &str| json!({ "label": label, "cv_id": id, "writer": "As imported", "title": "My title" }).to_string();
        for (id, label) in [(2, "#2"), (3, "The Zoo"), (4, "#1")] {
            conn.execute(
                "UPDATE comics SET label=?2, cv_id=?3, writer='As imported', title='My title', meta_base=?4, last_read_at=?5 WHERE id=?1",
                params![id, label, format!("100{id}"), base(label, &format!("100{id}")), (id == 2).then_some(50)],
            )
            .unwrap();
        }
        conn.execute("INSERT INTO cv_auto(comic_id, tried_at, settled) VALUES(4, 0, 1)", []).unwrap();
        let (client, seen) = stand_in("artists", Duration::from_millis(5), Duration::ZERO, |url| {
            let who = if url.contains("1002") {
                json!([{ "name": "Scott Snyder", "role": "writer" }, { "name": "James Harren", "role": "artist, cover" }, { "name": "Meredith McClaren", "role": "penciler" }])
            } else {
                json!([])
            };
            json!({ "results": { "id": 1, "name": "Another title", "issue_number": "7", "person_credits": who } })
        });
        // The one read last first.
        let mut skip = HashSet::new();
        assert_eq!(next_without_artist(&conn, &skip).unwrap(), Some((2, 2)));
        skip.insert(2);
        assert_eq!(next_without_artist(&conn, &skip).unwrap(), Some((3, 2)));
        assert!(details_now(&client, &conn, 2, 10).unwrap());
        let book = |id: i64| {
            conn.query_row("SELECT label, title, writer, penciller, cover_artist FROM comics WHERE id=?1", [id], |r| {
                Ok((0..5).map(|i| r.get::<_, Option<String>>(i).unwrap().unwrap_or_default()).collect::<Vec<_>>())
            })
            .unwrap()
        };
        // Its artists came, and what it had stays.
        assert_eq!(book(2), ["#2", "My title", "As imported", "James Harren\nMeredith McClaren", "James Harren"]);
        // No one credited there either: asked about once.
        assert!(details_now(&client, &conn, 3, 10).unwrap());
        assert_eq!(book(3), ["The Zoo", "My title", "As imported", "", ""]);
        for id in 1..=4 {
            assert!(!details_now(&client, &conn, id, 11).unwrap());
        }
        assert_eq!(next_without_artist(&conn, &HashSet::new()).unwrap(), None);
        assert_eq!(requeue_missing(&conn, 12).unwrap(), 1); // only book 1, which has none of its details
        assert_eq!(seen.lock().unwrap().len(), 2);
    }

    #[test]
    fn arcs_turned_on_ask_for_parts_missed_while_off() {
        let (conn, _client) = library("arcs-on");
        assert!(!arcs_on(&conn));
        // Book 2's arc came while arcs were off, so without its part; book 1 has its part.
        conn.execute(
            "INSERT OR REPLACE INTO meta_layer(comic_id, source, data, updated_at) VALUES
             (1, 'cv', '{\"cv_id\":\"1001\",\"details_at\":\"5\",\"story_arc\":\"The Zoo\",\"cv_arc_id\":\"50\",\"arc_number\":\"1\"}', 0),
             (2, 'cv', '{\"cv_id\":\"1002\",\"details_at\":\"5\",\"story_arc\":\"The Zoo\",\"cv_arc_id\":\"50\"}', 0)",
            [],
        )
        .unwrap();
        assert_eq!(arcs_turned_on(&conn, 1_000).unwrap(), 1);
        assert_eq!(queued(&conn), vec![(2, "1002".into())]);
        db::set_setting(&conn, ARCS_SETTING, "1").unwrap();
        assert!(arcs_on(&conn));
    }

    fn queued(conn: &Connection) -> Vec<(i64, String)> {
        let mut st = conn.prepare("SELECT comic_id, issue_id FROM cv_queue ORDER BY comic_id").unwrap();
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().collect::<rusqlite::Result<_>>().unwrap()
    }

    #[test]
    fn matches_new_books_by_itself() {
        let (conn, client) = library("auto");
        let n = auto_match(&client, &conn, 1_000_000).unwrap();
        // #2 pairs with its issue; the file's own link queues book 5; #9 has no issue yet, and the
        // annual's number means something else.
        assert_eq!(queued(&conn), vec![(2, "1002".into()), (5, "5555".into())]);
        assert_eq!(n, 2);
        let (label, title): (String, Option<String>) =
            conn.query_row("SELECT label, title FROM comics WHERE id=2", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((label.as_str(), title.as_deref()), ("#2", Some("The Zoo, Part Two")));
        // Nothing twice; #9 waits a day before looking again.
        assert_eq!(auto_match(&client, &conn, 1_000_100).unwrap(), 0);
        let tried: i64 = conn.query_row("SELECT COUNT(*) FROM cv_auto WHERE comic_id=3 AND settled=0", [], |r| r.get(0)).unwrap();
        assert_eq!(tried, 1);
        assert_eq!(queued(&conn).len(), 2);
    }

    #[test]
    fn issues_in_an_issues_folder_match_too() {
        let (conn, client) = library("issues-folder");
        // #2 kept in the series' Issues folder, as a book just added there would be.
        conn.execute("UPDATE comics SET section='Issues', rel_path='DC/Absolute Batman/Issues/2.cbz' WHERE id=2", []).unwrap();
        auto_match(&client, &conn, 1_000_000).unwrap();
        assert_eq!(queued(&conn), vec![(2, "1002".into()), (5, "5555".into())]);
        // A folder named for something else is still left alone: the annual stays unpaired.
        assert!(!main_line("Annuals") && !main_line("Compendium") && !main_line("Variant Covers"));
        assert!(main_line("") && main_line("Issues") && main_line("chapters") && main_line("TPB"));
    }

    #[test]
    fn collected_editions_keep_their_style() {
        let (conn, _) = library("trades");
        conn.execute("UPDATE comics SET label='Vol. 1' WHERE id=5", []).unwrap();
        let mut m = Meta::new();
        m.insert("number".into(), json!("1"));
        db::merge_cv(&conn, 5, &m, 0).unwrap();
        db::merge_cv(&conn, 2, &m, 0).unwrap();
        let label = |id: i64| conn.query_row("SELECT label FROM comics WHERE id=?1", [id], |r| r.get::<_, String>(0)).unwrap();
        assert_eq!((label(5).as_str(), label(2).as_str()), ("Vol. 1", "#1"));
    }

    /// How well searching finds the right Comic Vine series, on a copy of a real library
    /// (`AION_TEST_DB`, with its key; answers kept in `AION_TEST_CACHE`). The right series is known
    /// from an issue id a book already carries (YACReader's import, a ComicInfo.xml or a match).
    /// `AION_EVAL_N` series are tried (default 60), from `AION_EVAL_OFFSET` on. Prints where the right
    /// one ranked, then totals.
    #[test]
    #[ignore]
    fn search_quality() {
        let conn = db::open(std::path::Path::new(&std::env::var("AION_TEST_DB").unwrap())).unwrap();
        let key: Option<String> = conn.query_row("SELECT value FROM settings WHERE key='cv_api_key'", [], |r| r.get(0)).optional().unwrap();
        let client = Client::new(std::path::Path::new(&std::env::var("AION_TEST_CACHE").unwrap()), key);
        let n: usize = std::env::var("AION_EVAL_N").ok().and_then(|v| v.parse().ok()).unwrap_or(60);
        // One book with an issue id per series, spread across the library.
        let picks: Vec<(i64, String, String)> = {
            let mut st = conn
                .prepare(
                    "SELECT c.series_id, s.name, MIN(c.cv_id) FROM comics c JOIN series s ON s.id=c.series_id
                     WHERE c.cv_id GLOB '[0-9]*' AND c.section='' GROUP BY c.series_id ORDER BY c.series_id",
                )
                .unwrap();
            let all: Vec<(i64, String, String)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().collect::<rusqlite::Result<_>>().unwrap();
            let step = (all.len() / n).max(1);
            // AION_EVAL_OFFSET picks a different spread of series, to check on ones not tuned on.
            let offset: usize = std::env::var("AION_EVAL_OFFSET").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
            all.into_iter().skip(offset).step_by(step).take(n).collect()
        };
        let (mut first, mut top3, mut top10, mut missed, mut tried) = (0, 0, 0, 0, 0);
        for (sid, name, issue) in picks {
            let truth = match client.get(&format!("issue/4000-{issue}"), &[("field_list", "volume".into())], DAY * 60, Ask::Patient) {
                Ok(b) => b.get("results").and_then(|r| r.get("volume")).and_then(|v| s(v, "id")),
                Err(e) => {
                    println!("{name}: {e}");
                    continue;
                }
            };
            let Some(truth) = truth else { continue };
            let query = default_query(&conn, sid).unwrap();
            let found = match search(&client, &conn, sid, &query) {
                Ok(f) => f,
                Err(e) => {
                    println!("{name}: {e}");
                    continue;
                }
            };
            tried += 1;
            let at = found.iter().position(|v| v.id == truth);
            match at {
                Some(0) => first += 1,
                Some(1..=2) => top3 += 1,
                Some(3..=9) => top10 += 1,
                _ => missed += 1,
            }
            let top = found.first().map(|v| format!("{} ({}, {}, {})", v.name, v.start_year.as_deref().unwrap_or("?"), v.publisher.as_deref().unwrap_or("?"), v.count)).unwrap_or_default();
            let right = found.iter().find(|v| v.id == truth).map(|v| format!("{} ({}, {})", v.name, v.start_year.as_deref().unwrap_or("?"), v.count)).unwrap_or_else(|| format!("volume {truth}"));
            println!("{:>4} | {name} | searched {query:?} | top: {top} | right: {right}", at.map_or("-".into(), |a| (a + 1).to_string()));
        }
        println!("{tried} series: first {first}, in top 3 {}, in top 10 {}, not found {missed}", first + top3, first + top3 + top10);
    }

    /// What the matcher would now offer for each matched series in a copy of a real library,
    /// from Comic Vine answers already kept (`AION_TEST_DB`, `AION_TEST_CACHE`). Asks nothing new.
    #[test]
    #[ignore]
    fn real_plans() {
        let conn = db::open(std::path::Path::new(&std::env::var("AION_TEST_DB").unwrap())).unwrap();
        let client = Client::new(std::path::Path::new(&std::env::var("AION_TEST_CACHE").unwrap()), None);
        let matched: Vec<(i64, String, String)> = {
            let mut st = conn.prepare("SELECT v.series_id, s.name, v.volume_id FROM cv_series v JOIN series s ON s.id=v.series_id").unwrap();
            st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().collect::<rusqlite::Result<_>>().unwrap()
        };
        for (sid, name, vid) in matched {
            match plan(&client, &conn, sid, &vid, false) {
                Ok(p) => {
                    for b in p.proposals {
                        let now: Option<String> = conn
                            .query_row("SELECT json_extract(data, '$.cv_id') FROM meta_layer WHERE comic_id=?1 AND source='cv'", [b.comic_id], |r| r.get(0))
                            .optional()
                            .unwrap()
                            .flatten();
                        let mark = if now == b.issue_id { " " } else { "*" };
                        println!("{mark} {name} | {} | now {:?} -> offered {:?} ({})", b.label, now, b.issue_id, b.confidence);
                    }
                }
                Err(e) => println!("{name}: {e}"),
            }
        }
    }

    #[test]
    fn trades_and_annuals_arent_issues() {
        let (conn, client) = library("formats");
        // A trade and an annual sitting among the issues, numbered 1 and 2 like issues are.
        conn.execute_batch(
            "INSERT INTO comics(id, series_id, section, rel_path, file_name, label, year, num_pages) VALUES
               (6, 1, '', 'DC/Absolute Batman/v1.cbz', 'Absolute Batman v01 - The Zoo (2025).cbz', 'Vol. 1', '2024', 160),
               (7, 1, '', 'DC/Absolute Batman/a2.cbz', 'Absolute Batman Annual 002 (2024).cbz', '#2', '2024', 40);",
        )
        .unwrap();
        let plan = plan(&client, &conn, 1, "777", false).unwrap();
        let got = |id: i64| plan.proposals.iter().find(|p| p.comic_id == id).unwrap().issue_id.clone();
        assert_eq!((got(1).as_deref(), got(2).as_deref()), (Some("1001"), Some("1002")));
        assert_eq!((got(6), got(7)), (None, None));
    }

    #[test]
    fn which_books_a_series_holds() {
        let book = |kind: &'static str, section: &str, manga: bool| Book {
            id: 0,
            label: String::new(),
            section: section.into(),
            number: None,
            year: None,
            kind,
            manga,
            cv_id: None,
            cv_volume_id: None,
            settled: false,
            declined: false,
            file: String::new(),
            variant: false,
        };
        let issue = |name: Option<&str>| Issue { id: "1".into(), number: Some("1".into()), name: name.map(Into::into), cover_date: None, store_date: None, image: None, description: None };
        let singles = [issue(None), issue(Some("The Paper"))];
        let trades = [issue(Some("Volume 1: The Trench")), issue(Some("Vol. 2")), issue(Some("Book Three"))];
        // Issues and a trade side by side, matched to a series of single issues.
        let mixed = [book("issue", "", false), book("volume", "", false), book("annual", "", false)];
        let h = holds(&mixed, &singles);
        assert_eq!((h(&mixed[0]), h(&mixed[1]), h(&mixed[2])), (Some("sure"), None, None));
        // Trades, matched to a series of trades.
        let shelf = [book("volume", "", false), book("issue", "Incursion", false)];
        assert_eq!(holds(&shelf, &trades)(&shelf[0]), Some("sure"));
        // Trades, matched to a series that doesn't say: worth a check.
        assert_eq!(holds(&shelf, &singles)(&shelf[0]), Some("check"));
        // A manga's volumes are what Comic Vine lists; its chapters aren't.
        let manga = [book("volume", "", true), book("chapter", "", true)];
        let h = holds(&manga, &singles);
        assert_eq!((h(&manga[0]), h(&manga[1])), (Some("sure"), None));
    }

    #[test]
    fn matching_again_starts_clean() {
        let (conn, client) = library("again");
        let story = |id: i64| conn.query_row("SELECT story_arc FROM comics WHERE id=?1", [id], |r| r.get::<_, Option<String>>(0)).unwrap();
        // Book 1 was paired with #1 and got its story arc; book 2 with #2.
        let mut m = Meta::new();
        m.insert("story_arc".into(), json!("The Zoo"));
        m.insert("cv_volume_id".into(), json!("777"));
        db::merge_cv(&conn, 1, &m, 0).unwrap();
        apply(&client, &conn, 1, "777", &[Pair { comic_id: 2, issue_id: Some("1002".into()) }], true, false, 0).unwrap();
        // Matching again: book 1 is really #2, and book 2 is none of these.
        let pairs = [Pair { comic_id: 1, issue_id: Some("1002".into()) }, Pair { comic_id: 2, issue_id: None }];
        apply(&client, &conn, 1, "777", &pairs, true, false, 0).unwrap();
        assert_eq!(story(1), None, "nothing of the old issue stays");
        let title = |id: i64| conn.query_row("SELECT title, cv_id FROM comics WHERE id=?1", [id], |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, Option<String>>(1)?))).unwrap();
        assert_eq!(title(1), (Some("The Zoo, Part Two".into()), Some("1002".into())));
        assert_eq!(title(2), (None, None), "a book left unpaired loses its old details");
        assert_eq!(queued(&conn), vec![(1, "1002".into())]);
        // A match kept from before is offered again as it was.
        let plan = plan(&client, &conn, 1, "777", false).unwrap();
        assert_eq!(plan.proposals.iter().find(|p| p.comic_id == 1).unwrap().issue_id.as_deref(), Some("1002"));
    }

    #[test]
    fn leaves_your_choices_alone() {
        let (conn, client) = library("choices");
        // In the matcher you left #2 unpaired.
        remember_choices(&conn, &[Pair { comic_id: 2, issue_id: None }], 0).unwrap();
        auto_match(&client, &conn, 1_000_000).unwrap();
        assert_eq!(queued(&conn), vec![(5, "5555".into())]);
        // Books already unpaired in a matched series when this arrived count as your call too.
        conn.execute_batch("DROP TABLE cv_auto; DELETE FROM cv_queue;").unwrap();
        crate::db::migrate_for_tests(&conn).unwrap();
        let settled: Vec<i64> = {
            let mut st = conn.prepare("SELECT comic_id FROM cv_auto WHERE settled=1 ORDER BY comic_id").unwrap();
            st.query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap()
        };
        assert_eq!(settled, vec![2, 3, 4]);
    }

    #[test]
    fn new_issues_past_the_last_one_here() {
        assert_eq!(date_after(0, 0), "1970-01-01");
        assert_eq!(date_after(1_794_355_200, 60), "2027-01-10");
        let book = |id: i64, n: &str, cv: Option<&str>| Book {
            id,
            label: format!("#{n}"),
            section: String::new(),
            number: Some(n.into()),
            year: None,
            kind: "issue",
            manga: false,
            cv_id: cv.map(Into::into),
            cv_volume_id: None,
            settled: false,
            declined: false,
            file: String::new(),
            variant: false,
        };
        let issue = |id: &str, n: &str, date: &str| Issue {
            id: id.into(),
            number: Some(n.into()),
            name: None,
            cover_date: Some(date.into()),
            store_date: None,
            image: None,
            description: None,
        };
        let books = [book(1, "1", Some("a")), book(2, "2", Some("b")), book(3, "4", None)];
        let issues = [
            issue("a", "1", "2026-01-01"),
            issue("b", "2", "2026-02-01"),
            issue("c", "3", "2026-03-01"),
            issue("d", "4", "2026-04-01"),
            issue("e", "5", "2026-05-01"),
            issue("f", "6", "2026-12-01"),
            issue("g", "7", "2027-03-01"),
        ];
        // #3 is a gap, not new; #5 and #6 are out by mid-January; #7 isn't yet.
        assert_eq!(new_numbers(&books, &issues, "2027-01-10"), ["5", "6"]);
        // Nothing here of the kind it holds: nothing to compare with.
        let trades = [Book { kind: "volume", ..book(9, "1", None) }];
        assert!(new_numbers(&trades, &issues, "2027-01-10").is_empty());
    }

    #[test]
    fn names_that_cover_yours() {
        // The whole name beats a shorter one inside it.
        assert!(name_score("X-Men: Dark Phoenix Saga Complete Collection", "X-Men The Dark Phoenix Saga") > name_score("X-Men", "X-Men The Dark Phoenix Saga"));
        // A one-letter slip still matches.
        assert!(name_score("Fantastic Four By Jonathan Hickman", "Fantastic Four By Johnathan Hickman") > name_score("Fantastic Four", "Fantastic Four By Johnathan Hickman"));
        // A subtitle on its own.
        assert!(name_score("The Sworn Sword: The Graphic Novel", "The Hedge Knight II - The Sworn Sword") > name_score("Knight", "The Hedge Knight II - The Sworn Sword"));
        assert_eq!(name_score("Saga", "Saga"), 1.0);
        assert!(one_off("johnathan", "jonathan") && one_off("colour", "color") && !one_off("batman", "superman"));
    }

    #[test]
    fn numbers_and_names() {
        assert_eq!(norm_number("012"), "12");
        assert_eq!(norm_number("12.0"), "12");
        assert_eq!(norm_number("0"), "0");
        assert_eq!(norm_number("0.5"), "0.5");
        assert_eq!(book_number(None, "Vol. 12"), Some("12".into()));
        assert_eq!(book_number(Some("003".into()), "#3"), Some("3".into()));
        assert_eq!(book_number(None, "Compendium"), None);
        assert_eq!(name_score("The Black Beetle", "Black Beetle"), 1.0);
        assert!(name_score("Vinland Saga", "Vinland Saga Omnibus") >= 0.8);
        assert!(name_score("Saga", "Swamp Thing") < 0.3);
    }
}
