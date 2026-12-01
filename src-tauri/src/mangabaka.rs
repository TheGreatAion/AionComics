//! Series details for manga from MangaBaka (mangabaka.org): a summary, who made it, when it ran,
//! whether it's finished and how many volumes it has, its English publisher and related series.
//!
//! Asked for one series at a time, when its page is opened (MangaBaka asks apps not to take the
//! whole database through its API), and kept here. It describes the series as a whole, so it sits
//! beside Comic Vine's details for each book rather than in their place. A series whose name isn't
//! an exact match waits for you to pick which one it is.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{bail, Result};
use regex::Regex;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::LazyLock;

const BASE: &str = "https://api.mangabaka.org/v1";
const AGENT: &str = concat!("AionComics/", env!("CARGO_PKG_VERSION"));
const MIN_GAP: Duration = Duration::from_millis(1000);
/// How long a series' details are kept before they're asked for again.
const KEEP_DAYS: i64 = 30;

pub struct Client {
    cache_dir: PathBuf,
    last: Mutex<Option<Instant>>,
}

impl Client {
    pub fn new(cache_dir: &Path) -> Self {
        let cache_dir = cache_dir.join("mangabaka");
        let _ = std::fs::create_dir_all(&cache_dir);
        Self { cache_dir, last: Mutex::new(None) }
    }

    /// GET a MangaBaka endpoint, from a saved answer up to `ttl_days` old when there is one. One
    /// request a second at most.
    fn get(&self, path: &str, query: &[(&str, String)], ttl_days: u64) -> Result<Value> {
        let cache = self.cache_path(path, query);
        if let Ok(meta) = std::fs::metadata(&cache) {
            let fresh = meta.modified().ok().and_then(|m| m.elapsed().ok()).is_some_and(|age| age.as_secs() < ttl_days * 86400);
            if fresh {
                if let Ok(v) = serde_json::from_slice::<Value>(&std::fs::read(&cache)?) {
                    return Ok(v);
                }
            }
        }
        {
            let mut last = self.last.lock().unwrap();
            if let Some(l) = *last {
                let gap = MIN_GAP.saturating_sub(l.elapsed());
                if !gap.is_zero() {
                    std::thread::sleep(gap);
                }
            }
            *last = Some(Instant::now());
        }
        let mut req = ureq::get(&format!("{BASE}/{path}")).timeout(Duration::from_secs(30)).set("User-Agent", AGENT);
        for (k, v) in query {
            req = req.query(k, v);
        }
        let body: Value = match req.call() {
            Ok(r) => serde_json::from_str(&r.into_string()?)?,
            Err(ureq::Error::Status(404, _)) => bail!("MangaBaka has no such series."),
            Err(ureq::Error::Status(429, _)) => bail!("MangaBaka says we're asking too often. Try again in a minute."),
            Err(ureq::Error::Status(code, _)) => bail!("MangaBaka answered {code}."),
            Err(e) => bail!("Couldn't reach MangaBaka: {e}"),
        };
        let _ = std::fs::write(&cache, serde_json::to_vec(&body)?);
        Ok(body)
    }

    pub(crate) fn cache_path(&self, path: &str, query: &[(&str, String)]) -> PathBuf {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        path.hash(&mut h);
        query.hash(&mut h);
        self.cache_dir.join(format!("{:016x}.json", h.finish()))
    }

    fn search(&self, q: &str) -> Result<Vec<Value>> {
        let body = self.get("series/search", &[("q", q.to_string())], 7)?;
        Ok(body.get("data").and_then(|d| d.as_array()).cloned().unwrap_or_default())
    }

    fn series(&self, id: i64, ttl_days: u64) -> Result<Value> {
        let body = self.get(&format!("series/{id}"), &[], ttl_days)?;
        Ok(body.get("data").cloned().unwrap_or(Value::Null))
    }
}

// ---------- what's kept and shown ----------

/// What MangaBaka says about a series.
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct About {
    pub id: i64,
    pub title: String,
    /// Its page on MangaBaka.
    pub url: Option<String>,
    pub description: Option<String>,
    pub authors: Vec<String>,
    pub artists: Vec<String>,
    /// When it ran in Japan (or wherever it first came out): "2001-08-07".
    pub start: Option<String>,
    pub end: Option<String>,
    /// "completed", "releasing", "hiatus", "cancelled"…
    pub status: Option<String>,
    pub final_volume: Option<String>,
    pub genres: Vec<String>,
    /// Who publishes it in English (not the apps it can be read on).
    pub publishers: Vec<String>,
    /// Related series: (MangaBaka id, how it's related), fan-made parodies left out.
    pub relations: Vec<(i64, String)>,
    pub cover: Option<String>,
}

/// A series it might be, for you to pick from.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub id: i64,
    pub title: String,
    pub year: Option<i64>,
    pub volumes: Option<String>,
    pub authors: Vec<String>,
    pub cover: Option<String>,
}

#[derive(Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum SeriesAbout {
    /// Matched: by itself (an exact name) or by you.
    Found { about: About, picked: bool },
    /// The name isn't an exact match: these are the closest.
    Unsure { candidates: Vec<Candidate> },
    /// Nothing found, or you said it's none of them.
    None,
    /// Turned off in Settings.
    Off,
}

/// A related series, and yours when the library has it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Related {
    pub id: i64,
    pub title: String,
    /// sequel, prequel, spin_off, side_story, other…
    pub relation: String,
    pub year: Option<i64>,
    /// manga, novel, one_shot…
    pub kind: Option<String>,
    pub cover: Option<String>,
    pub series_id: Option<i64>,
}

fn s(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(|x| match x {
        Value::String(t) if !t.trim().is_empty() => Some(t.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    })
}

fn strings(v: &Value, k: &str) -> Vec<String> {
    v.get(k).and_then(|a| a.as_array()).into_iter().flatten().filter_map(|x| x.as_str()).map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect()
}

fn cover(v: &Value) -> Option<String> {
    let c = v.get("cover")?;
    c.get("x250").and_then(|x| s(x, "x1")).or_else(|| c.get("x150").and_then(|x| s(x, "x1"))).or_else(|| c.get("raw").and_then(|x| s(x, "url")))
}

/// Apps a series can be read on, which MangaBaka lists among its publishers.
static READING_APPS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)manga ?plus|shonen jump|k ?manga|comikey|azuki|mangamo|inky ?pen|webtoon|tapas|manga up|tappytoon|lezhin|pocket comics").unwrap()
});

/// Ways a series is related that aren't another part of its story to read.
const SKIP_RELATIONS: [&str; 3] = ["parody", "adaptation", "alternative"];

fn about_of(v: &Value) -> About {
    let published = v.get("published").cloned().unwrap_or(Value::Null);
    let mut publishers: Vec<String> = Vec::new();
    for p in v.get("publishers").and_then(|p| p.as_array()).into_iter().flatten() {
        let english = s(p, "language").is_some_and(|l| l.starts_with("en"));
        if let Some(name) = s(p, "name").filter(|n| english && !READING_APPS.is_match(n)) {
            if !publishers.contains(&name) {
                publishers.push(name);
            }
        }
    }
    let relations = v
        .get("relationships_v2")
        .and_then(|r| r.as_array())
        .into_iter()
        .flatten()
        .filter_map(|r| Some((r.get("to_series_id")?.as_i64()?, s(r, "relation_type")?)))
        .filter(|(_, t)| !SKIP_RELATIONS.contains(&t.as_str()))
        .collect();
    About {
        id: v.get("id").and_then(|i| i.as_i64()).unwrap_or_default(),
        title: s(v, "title").unwrap_or_default(),
        url: s(v, "canonical_url"),
        description: s(v, "description"),
        authors: strings(v, "authors"),
        artists: strings(v, "artists"),
        start: s(&published, "start_date").or_else(|| s(v, "year")),
        end: s(&published, "end_date"),
        status: s(v, "status"),
        final_volume: s(v, "final_volume"),
        genres: strings(v, "genres"),
        publishers,
        relations,
        cover: cover(v),
    }
}

fn candidate(v: &Value) -> Option<Candidate> {
    Some(Candidate {
        id: v.get("id")?.as_i64()?,
        title: s(v, "title")?,
        year: v.get("year").and_then(|y| y.as_i64()),
        volumes: s(v, "final_volume"),
        authors: strings(v, "authors"),
        cover: cover(v),
    })
}

// ---------- matching a series by its name ----------

pub(crate) fn norm(n: &str) -> String {
    let lower = n.to_lowercase().replace('&', " and ");
    let folded: String = lower
        .chars()
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ä' | 'ā' => 'a',
            'è' | 'é' | 'ê' | 'ë' | 'ē' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ò' | 'ó' | 'ô' | 'ö' | 'ō' => 'o',
            'ù' | 'ú' | 'û' | 'ü' | 'ū' => 'u',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .collect();
    let words: Vec<&str> = folded.split_whitespace().collect();
    let words = if words.first() == Some(&"the") { &words[1..] } else { &words[..] };
    words.join(" ")
}

/// Words that name an edition of a series, not the series: "BLAME! Master Edition".
static EDITION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\s*[-:(]?\s*\b(?:(?:master|complete|deluxe|perfect|collector'?s|ultimate|definitive|full[- ]colou?r|anniversary|hardcover)\s+)+edition\b\)?|\s*[-:(]?\s*\b(?:omnibus|box set|3-in-1|2-in-1)\b\)?").unwrap()
});

/// What to search for a folder's name: as it is, its part before " - " ("Ajin - Demi Human"), and
/// without edition words.
fn queries(name: &str) -> Vec<String> {
    let mut out = vec![name.trim().to_string()];
    let mut add = |q: String| {
        let q = q.trim().trim_end_matches(['-', ':', ',']).trim().to_string();
        if !q.is_empty() && !out.iter().any(|o| norm(o) == norm(&q)) {
            out.push(q);
        }
    };
    let bare = EDITION.replace_all(name, "").to_string();
    add(bare.clone());
    if let Some((head, _)) = name.split_once(" - ") {
        add(head.to_string());
    }
    if let Some((head, _)) = bare.split_once(" - ") {
        add(head.to_string());
    }
    out
}

/// Whether a search hit is the series by name: its title, or any of its other titles.
fn named(v: &Value, want: &str) -> bool {
    let mut names = vec![s(v, "title"), s(v, "romanized_title"), s(v, "native_title")];
    for t in v.get("titles").and_then(|t| t.as_array()).into_iter().flatten() {
        names.push(s(t, "title"));
    }
    names.into_iter().flatten().any(|n| norm(&n) == want)
}

/// The series a name is, when one hit has that exact name (or the name without edition words);
/// otherwise the closest few to pick from.
fn find(client: &Client, name: &str) -> Result<std::result::Result<Value, Vec<Candidate>>> {
    let mut closest: Vec<Candidate> = Vec::new();
    for q in queries(name) {
        let hits = client.search(&q)?;
        let want = norm(&q);
        if let Some(hit) = hits.iter().find(|h| named(h, &want)) {
            return Ok(Ok(hit.clone()));
        }
        if closest.is_empty() {
            closest = hits.iter().filter_map(candidate).take(4).collect();
        }
    }
    Ok(Err(closest))
}

// ---------- kept per series ----------

fn saved(conn: &Connection, series_id: i64) -> Result<Option<(Option<About>, String, i64)>> {
    let row: Option<(Option<String>, String, i64)> = conn
        .query_row("SELECT data, how, updated_at FROM mb_series WHERE series_id=?1", [series_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional()?;
    Ok(row.map(|(data, how, at)| (data.and_then(|d| serde_json::from_str(&d).ok()), how, at)))
}

fn save(conn: &Connection, series_id: i64, about: Option<&About>, how: &str, now: i64) -> Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO mb_series(series_id, mb_id, data, how, updated_at) VALUES(?1, ?2, ?3, ?4, ?5)",
        params![series_id, about.map(|a| a.id), about.map(|a| serde_json::to_string(a)).transpose()?, how, now],
    )?;
    Ok(())
}

/// On unless turned off in Settings (or, for test runs that must not reach the internet, with
/// AION_MANGABAKA=off).
pub fn enabled(conn: &Connection) -> bool {
    std::env::var("AION_MANGABAKA").as_deref() != Ok("off") && crate::db::get_setting(conn, "mangabaka").ok().flatten().as_deref() != Some("off")
}

/// What MangaBaka says about a series: kept from before, asked again after a month, or looked up by
/// its name the first time. If MangaBaka can't be reached, what's kept still shows.
pub fn about(client: &Client, conn: &Connection, series_id: i64, now: i64) -> Result<SeriesAbout> {
    if !enabled(conn) {
        return Ok(SeriesAbout::Off);
    }
    if let Some((about, how, at)) = saved(conn, series_id)? {
        if how == "none" {
            return Ok(SeriesAbout::None);
        }
        if let Some(mut about) = about {
            if now - at > KEEP_DAYS * 86400 {
                if let Ok(v) = client.series(about.id, 1) {
                    if v.get("id").is_some() {
                        about = about_of(&v);
                        save(conn, series_id, Some(&about), &how, now)?;
                    }
                }
            }
            return Ok(SeriesAbout::Found { about, picked: how == "picked" });
        }
    }
    let name: String = conn.query_row("SELECT name FROM series WHERE id=?1", [series_id], |r| r.get(0))?;
    Ok(match find(client, &name)? {
        Ok(hit) => {
            let about = about_of(&hit);
            save(conn, series_id, Some(&about), "auto", now)?;
            SeriesAbout::Found { about, picked: false }
        }
        Err(candidates) if candidates.is_empty() => SeriesAbout::None,
        Err(candidates) => SeriesAbout::Unsure { candidates },
    })
}

/// You picked the series it is (`None`: it's none of them, so it isn't asked again).
pub fn pick(client: &Client, conn: &Connection, series_id: i64, mb_id: Option<i64>, now: i64) -> Result<SeriesAbout> {
    let Some(id) = mb_id else {
        save(conn, series_id, None, "none", now)?;
        return Ok(SeriesAbout::None);
    };
    let v = client.series(id, 1)?;
    if v.get("id").is_none() {
        bail!("MangaBaka has no such series.");
    }
    let about = about_of(&v);
    save(conn, series_id, Some(&about), "picked", now)?;
    Ok(SeriesAbout::Found { about, picked: true })
}

/// Look for a series by name, to pick from.
pub fn search(client: &Client, q: &str) -> Result<Vec<Candidate>> {
    Ok(client.search(q.trim())?.iter().filter_map(candidate).take(8).collect())
}

/// A matched series' related series (up to ten), the ones in your library first.
pub fn related(client: &Client, conn: &Connection, series_id: i64) -> Result<Vec<Related>> {
    let Some((Some(about), _, _)) = saved(conn, series_id)? else { return Ok(Vec::new()) };
    // The library's manga series, by their MangaBaka match and by name.
    let mut by_id = std::collections::HashMap::new();
    for r in conn.prepare("SELECT mb_id, series_id FROM mb_series WHERE mb_id IS NOT NULL")?.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))? {
        let (mb, sid) = r?;
        by_id.insert(mb, sid);
    }
    let mut by_name = std::collections::HashMap::new();
    for r in conn.prepare("SELECT s.id, s.name FROM series s")?.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
        let (sid, name) = r?;
        by_name.entry(norm(&name)).or_insert(sid);
    }
    let mut out = Vec::new();
    for (id, relation) in about.relations.iter().take(10) {
        let Ok(v) = client.series(*id, KEEP_DAYS as u64) else { continue };
        let Some(title) = s(&v, "title") else { continue };
        let series_id = by_id.get(id).copied().or_else(|| by_name.get(&norm(&title)).copied()).filter(|s| *s != series_id);
        out.push(Related { id: *id, title, relation: relation.clone(), year: v.get("year").and_then(|y| y.as_i64()), kind: s(&v, "type"), cover: cover(&v), series_id });
    }
    out.sort_by_key(|r| r.series_id.is_none());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn library(name: &str) -> (Connection, Client) {
        let dir = std::env::temp_dir().join(format!("aion-mb-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("t.db")).unwrap();
        conn.execute_batch(
            "INSERT INTO collections(id, name, is_manga) VALUES(1, 'Manga', 1);
             INSERT INTO series(id, collection_id, name, rel_path) VALUES
               (1, 1, 'Bleach', 'Manga/Bleach'), (2, 1, 'BLAME! Master Edition', 'Manga/BLAME'),
               (3, 1, 'Tomie - Complete Deluxe Edition', 'Manga/Tomie'), (4, 1, 'Burn the Witch', 'Manga/Burn the Witch');",
        )
        .unwrap();
        (conn, Client::new(&dir))
    }

    fn put(client: &Client, path: &str, query: &[(&str, String)], body: Value) {
        std::fs::write(client.cache_path(path, query), body.to_string()).unwrap();
    }

    fn bleach() -> Value {
        json!({ "id": 2410, "title": "BLEACH", "romanized_title": "BLEACH", "canonical_url": "https://mangabaka.org/manga/2410/BLEACH",
            "description": "Ichigo can see ghosts.", "authors": ["Tite Kubo"], "artists": ["Tite Kubo"], "year": 2001,
            "published": { "start_date": "2001-08-07", "end_date": "2016-08-23" }, "status": "completed", "final_volume": "74",
            "genres": ["action", "supernatural"],
            "publishers": [ { "name": "MANGA Plus", "language": "en" }, { "name": "VIZ Media", "language": "en" }, { "name": "Glénat", "language": "fr" } ],
            "relationships_v2": [ { "to_series_id": 9001, "relation_type": "parody" }, { "to_series_id": 9002, "relation_type": "other" }, { "to_series_id": 9003, "relation_type": "side_story" } ] })
    }

    #[test]
    fn a_series_is_matched_by_its_exact_name() {
        let (conn, client) = library("exact");
        put(&client, "series/search", &[("q", "Bleach".into())], json!({ "data": [ { "id": 5, "title": "Bleach dj - Iris" }, bleach() ] }));
        let SeriesAbout::Found { about, picked } = about(&client, &conn, 1, 1_000).unwrap() else { panic!("not found") };
        assert!(!picked);
        assert_eq!((about.id, about.title.as_str(), about.final_volume.as_deref()), (2410, "BLEACH", Some("74")));
        // The publisher, not the app; and no fan-made parody among the related.
        assert_eq!(about.publishers, vec!["VIZ Media".to_string()]);
        assert_eq!(about.relations.iter().map(|(id, _)| *id).collect::<Vec<_>>(), vec![9002, 9003]);
        // Kept: asked again only after a month.
        std::fs::remove_file(client.cache_path("series/search", &[("q", "Bleach".into())])).unwrap();
        assert!(matches!(about_again(&client, &conn, 1, 2_000), SeriesAbout::Found { .. }));
    }

    fn about_again(client: &Client, conn: &Connection, id: i64, now: i64) -> SeriesAbout {
        about(client, conn, id, now).unwrap()
    }

    #[test]
    fn edition_words_are_set_aside() {
        assert_eq!(queries("BLAME! Master Edition"), vec!["BLAME! Master Edition".to_string(), "BLAME!".into()]);
        assert_eq!(queries("Tomie - Complete Deluxe Edition"), vec!["Tomie - Complete Deluxe Edition".to_string(), "Tomie".into()]);
        assert_eq!(queries("No Longer Human Omnibus"), vec!["No Longer Human Omnibus".to_string(), "No Longer Human".into()]);
        assert_eq!(queries("Ajin - Demi Human"), vec!["Ajin - Demi Human".to_string(), "Ajin".into()]);
        assert_eq!(norm("Übel Blatt"), "ubel blatt");
        let (conn, client) = library("edition");
        put(&client, "series/search", &[("q", "BLAME! Master Edition".into())], json!({ "data": [] }));
        put(&client, "series/search", &[("q", "BLAME!".into())], json!({ "data": [ { "id": 77, "title": "BLAME!", "final_volume": "10" } ] }));
        assert!(matches!(about(&client, &conn, 2, 1_000).unwrap(), SeriesAbout::Found { about, .. } if about.id == 77));
    }

    #[test]
    fn a_name_that_isnt_exact_waits_for_a_pick() {
        let (conn, client) = library("unsure");
        for q in ["Tomie - Complete Deluxe Edition", "Tomie"] {
            put(&client, "series/search", &[("q", q.into())], json!({ "data": [ { "id": 31, "title": "Tomie: Takeover", "year": 2018 }, { "id": 32, "title": "Museum of Terror" } ] }));
        }
        let SeriesAbout::Unsure { candidates } = about(&client, &conn, 3, 1_000).unwrap() else { panic!("not unsure") };
        assert_eq!(candidates.iter().map(|c| c.id).collect::<Vec<_>>(), vec![31, 32]);
        // Nothing kept until you pick; "none of these" is kept, so it isn't asked again.
        assert!(saved(&conn, 3).unwrap().is_none());
        pick(&client, &conn, 3, None, 1_000).unwrap();
        assert!(matches!(about(&client, &conn, 3, 2_000).unwrap(), SeriesAbout::None));
        put(&client, "series/31", &[], json!({ "data": { "id": 31, "title": "Tomie: Takeover" } }));
        assert!(matches!(pick(&client, &conn, 3, Some(31), 3_000).unwrap(), SeriesAbout::Found { picked: true, .. }));
        // Turned off: nothing asked.
        crate::db::set_setting(&conn, "mangabaka", "off").unwrap();
        assert!(matches!(about(&client, &conn, 1, 4_000).unwrap(), SeriesAbout::Off));
    }

    #[test]
    fn related_series_in_the_library_come_first() {
        let (conn, client) = library("related");
        put(&client, "series/search", &[("q", "Bleach".into())], json!({ "data": [ bleach() ] }));
        about(&client, &conn, 1, 1_000).unwrap();
        put(&client, "series/9002", &[], json!({ "data": { "id": 9002, "title": "Burn the Witch", "year": 2020, "type": "manga" } }));
        put(&client, "series/9003", &[], json!({ "data": { "id": 9003, "title": "Bleach: The Unforgivens", "year": 2010, "type": "novel" } }));
        let rel = related(&client, &conn, 1).unwrap();
        let got: Vec<(i64, Option<i64>)> = rel.iter().map(|r| (r.id, r.series_id)).collect();
        assert_eq!(got, vec![(9002, Some(4)), (9003, None)]);
    }
}
