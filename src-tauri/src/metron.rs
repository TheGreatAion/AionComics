//! Metron fills in what Comic Vine leaves out of a comic: its alternate covers and missing credits.
//! It's asked about a book by the book's Comic Vine number, and only when something is missing.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{Value, json};

use crate::cv::DAY;
use crate::cvextra::Cover;
use crate::db::{self, Meta};

const BASE: &str = "https://metron.cloud/api";
/// The one place its covers are shown from (the window allows no other).
const PICTURES: &str = "https://static.metron.cloud/";
const AGENT: &str = concat!("AionComics/", env!("CARGO_PKG_VERSION"));
/// Metron allows 20 requests a minute.
const PER_MINUTE: usize = 18;
const MINUTE: Duration = Duration::from_secs(61);
/// How long an answer is kept, and how long one without other covers is.
const KEEP: Duration = Duration::from_secs(60 * DAY.as_secs());
const KEEP_NONE: Duration = Duration::from_secs(7 * DAY.as_secs());

#[derive(Default)]
struct Pace {
    /// Requests sent in the last minute.
    sent: VecDeque<Instant>,
    /// Metron asked for a pause until then.
    pause: Option<Instant>,
}

pub struct Client {
    key: Mutex<Option<String>>,
    /// The key was turned down: nothing is asked until there's another.
    refused: Mutex<bool>,
    cache_dir: PathBuf,
    base: String,
    http: Mutex<Option<reqwest::Client>>,
    /// Held for a whole lookup, so a book asked about twice at once is only looked up once.
    pace: Mutex<Pace>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub has_key: bool,
    pub refused: bool,
}

impl Client {
    pub fn new(cache_dir: &Path) -> Self {
        let cache_dir = cache_dir.join("metron");
        let _ = std::fs::create_dir_all(&cache_dir);
        Self {
            key: Mutex::new(None),
            refused: Mutex::new(false),
            cache_dir,
            base: BASE.into(),
            http: Mutex::new(None),
            pace: Mutex::default(),
        }
    }

    pub fn set_key(&self, key: Option<String>) {
        *self.key.lock().unwrap() = key.filter(|k| !k.trim().is_empty());
        *self.refused.lock().unwrap() = false;
    }

    pub fn status(&self) -> Status {
        Status { has_key: self.key.lock().unwrap().is_some(), refused: *self.refused.lock().unwrap() }
    }

    /// Whether there's a key to ask with.
    pub fn ready(&self) -> bool {
        let s = self.status();
        s.has_key && !s.refused
    }

    /// Whether Metron takes this client's key.
    pub fn check(&self) -> Result<()> {
        self.get(&mut self.pace.lock().unwrap(), "issue/?cv_id=1").map(|_| ())
    }

    /// What Metron has on a Comic Vine issue, or None when it doesn't have it.
    fn issue(&self, cv_id: &str) -> Result<Option<Value>> {
        let id: u64 = cv_id.parse()?;
        let cache = self.cache_dir.join(format!("{id}.json"));
        let read = |keep: Duration| -> Option<Value> {
            let age = std::fs::metadata(&cache).ok()?.modified().ok()?.elapsed().ok()?;
            if age >= keep {
                return None;
            }
            serde_json::from_slice(&std::fs::read(&cache).ok()?).ok()
        };
        let mut pace = self.pace.lock().unwrap();
        let kept = read(KEEP);
        if let Some(v) = kept.as_ref().filter(|v| !variants(v).is_empty()).cloned().or_else(|| read(KEEP_NONE)) {
            return Ok(Some(v).filter(|v| !v.is_null()));
        }
        match self.look_up(&mut pace, id) {
            Ok(found) => {
                let _ = std::fs::write(&cache, serde_json::to_vec(&found)?);
                Ok(found)
            }
            Err(e) => kept.map(|v| Some(v).filter(|v| !v.is_null())).ok_or(e),
        }
    }

    fn look_up(&self, pace: &mut Pace, cv_id: u64) -> Result<Option<Value>> {
        let found = self.get(pace, &format!("issue/?cv_id={cv_id}"))?;
        let Some(id) = found["results"][0]["id"].as_u64() else { return Ok(None) };
        let issue = self.get(pace, &format!("issue/{id}/"))?;
        Ok(Some(issue).filter(|i| i["cv_id"].as_u64() == Some(cv_id)))
    }

    fn get(&self, pace: &mut Pace, path: &str) -> Result<Value> {
        let key = self.key.lock().unwrap().clone().ok_or_else(|| anyhow!("No Metron key yet"))?;
        if !key.bytes().all(|b| b.is_ascii_graphic()) {
            bail!("That doesn't look like a Metron key.");
        }
        let now = Instant::now();
        while pace.sent.front().is_some_and(|t| now.duration_since(*t) > MINUTE) {
            pace.sent.pop_front();
        }
        if pace.sent.len() >= PER_MINUTE || pace.pause.is_some_and(|t| t > now) {
            bail!("Metron only takes so many questions a minute. Try again shortly.");
        }
        pace.sent.push_back(now);
        let request = self.http()?.get(format!("{}/{path}", self.base)).bearer_auth(key).header("Accept", "application/json");
        tauri::async_runtime::block_on(async {
            let offline = |_| anyhow!("Couldn't reach Metron. Check your connection.");
            let response = request.send().await.map_err(offline)?;
            match response.status().as_u16() {
                200..=299 => Ok(serde_json::from_str(&response.text().await.map_err(offline)?)?),
                401 | 403 => {
                    *self.refused.lock().unwrap() = true;
                    bail!("Metron didn't accept the key.")
                }
                429 => {
                    let wait = response.headers().get("Retry-After").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok()).unwrap_or(60);
                    // A day at most, whatever it says.
                    pace.pause = Some(now + Duration::from_secs(wait).min(DAY));
                    bail!("Metron says we're asking too often. Try again later.")
                }
                code => bail!("Metron answered {code}."),
            }
        })
        .inspect_err(|_| *self.http.lock().unwrap() = None)
    }

    fn http(&self) -> Result<reqwest::Client> {
        let mut http = self.http.lock().unwrap();
        if let Some(client) = http.as_ref() {
            return Ok(client.clone());
        }
        if tokio_rustls::rustls::crypto::CryptoProvider::get_default().is_none() {
            let _ = tokio_rustls::rustls::crypto::ring::default_provider().install_default();
        }
        // A redirect would take the key along to another address.
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(15))
            .user_agent(AGENT)
            .build()?;
        *http = Some(client.clone());
        Ok(client)
    }
}

/// An issue's other covers: name and picture.
fn variants(issue: &Value) -> Vec<(Option<String>, String)> {
    let mut out: Vec<(Option<String>, String)> = Vec::new();
    for v in issue["variants"].as_array().into_iter().flatten() {
        let Some(url) = v["image"].as_str().filter(|u| u.starts_with(PICTURES)) else { continue };
        if out.iter().all(|(_, u)| u != url) {
            let name = v["name"].as_str().map(str::trim).filter(|n| !n.is_empty());
            out.push((name.map(str::to_string), url.to_string()));
        }
    }
    out
}

/// An issue's credits, under the library's own fields.
fn credits(issue: &Value) -> Meta {
    let mut by: Vec<(&str, Vec<&str>)> = Vec::new();
    for c in issue["credits"].as_array().into_iter().flatten() {
        let Some(name) = c["creator"].as_str().map(str::trim).filter(|n| !n.is_empty()) else { continue };
        for role in c["role"].as_array().into_iter().flatten().filter_map(|r| r["name"].as_str()) {
            let field = match role.to_ascii_lowercase().as_str() {
                "writer" | "story" | "script" | "plot" | "plotter" => "writer",
                "artist" | "penciller" | "illustrator" => "penciller",
                "inker" => "inker",
                "colorist" => "colorist",
                "letterer" => "letterer",
                "cover" => "cover_artist",
                _ => continue,
            };
            match by.iter_mut().find(|(f, _)| *f == field) {
                Some((_, names)) if names.contains(&name) => {}
                Some((_, names)) => names.push(name),
                None => by.push((field, vec![name])),
            }
        }
    }
    by.into_iter().map(|(f, names)| (f.to_string(), json!(names.join("\n")))).collect()
}

/// The Comic Vine number of a comic matched there. Metron has no manga, so none for those.
fn matched(conn: &Connection, comic_id: i64) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT json_extract(v.data, '$.cv_id') FROM comics c
             JOIN series s ON s.id=c.series_id JOIN collections col ON col.id=s.collection_id
             JOIN meta_layer v ON v.comic_id=c.id AND v.source='cv'
             WHERE c.id=?1 AND NOT COALESCE(COALESCE(s.reading, col.reading)='manga', col.is_manga)",
            [comic_id],
            |r| r.get(0),
        )
        .optional()?
        .flatten())
}

/// A comic's covers when Comic Vine has no others than its main one (`main`, if it has that):
/// that one, then the ones on Metron. Empty when there are none.
pub fn book_covers(client: &Client, conn: &Connection, comic_id: i64, main: Option<Cover>) -> Result<Vec<Cover>> {
    if !client.ready() {
        return Ok(Vec::new());
    }
    let Some(cv_id) = matched(conn, comic_id)? else { return Ok(Vec::new()) };
    let issue = match client.issue(&cv_id) {
        // A key that's turned down is Settings' to say, not every book's.
        Err(_) if !client.ready() => None,
        found => found?,
    };
    let Some(issue) = issue else { return Ok(Vec::new()) };
    let others = variants(&issue);
    if others.is_empty() {
        return Ok(Vec::new());
    }
    let cover = |name: Option<String>, url: String| Cover { small: url.clone(), large: url, name };
    let main = main.or_else(|| issue["image"].as_str().filter(|u| u.starts_with(PICTURES)).map(|u| cover(None, u.into())));
    let mut covers: Vec<Cover> = main.into_iter().collect();
    for (name, url) in others {
        if covers.iter().all(|c| c.small != url) {
            covers.push(cover(name, url));
        }
    }
    Ok(covers)
}

/// Missing credits that are worth asking about. Many comics have no inker of their own, so a
/// missing one alone isn't.
const WORTH_ASKING: [&str; 5] = ["writer", "penciller", "colorist", "letterer", "cover_artist"];

/// Fill in the credits a comic is missing, once Comic Vine's details for it have come. Returns
/// whether any did.
pub fn fill(client: &Client, conn: &Connection, comic_id: i64, now: i64) -> Result<bool> {
    if !client.ready() {
        return Ok(false);
    }
    let Some(cv_id) = matched(conn, comic_id)? else { return Ok(false) };
    if conn.query_row("SELECT EXISTS(SELECT 1 FROM cv_queue WHERE comic_id=?1)", [comic_id], |r| r.get(0))? {
        return Ok(false);
    }
    let user = db::read_layer(conn, comic_id, "user")?;
    let before = db::credits(conn, comic_id)?;
    let missing = |f: &str| !before.contains_key(f) && !user.contains_key(f);
    if !WORTH_ASKING.iter().any(|f| missing(f)) {
        return Ok(false);
    }
    let Some(issue) = client.issue(&cv_id)? else { return Ok(false) };
    let mut layer = credits(&issue);
    layer.insert("cv_id".into(), json!(cv_id));
    if layer == db::read_layer(conn, comic_id, db::METRON)? {
        return Ok(false);
    }
    db::write_layer(conn, comic_id, db::METRON, &layer, now)?;
    db::apply_meta(conn, Some(&[comic_id]))?;
    Ok(db::credits(conn, comic_id)? != before)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::sync::Arc;

    /// Stands in for Metron on this computer: answers with a status, extra headers and a body, and
    /// notes each address and key.
    fn stand_in(name: &str, answer: impl Fn(&str) -> (u16, &'static str, Value) + Send + 'static) -> (Client, Arc<Mutex<Vec<String>>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut out = stream.try_clone().unwrap();
                let mut lines = BufReader::new(stream).lines().map_while(|l| l.ok());
                let Some(first) = lines.next() else { continue };
                let key = lines.by_ref().take_while(|l| !l.is_empty()).find(|l| l.to_lowercase().starts_with("authorization:")).unwrap_or_default();
                let url = first.split(' ').nth(1).unwrap_or("").to_string();
                assert!(key.ends_with("Bearer test"), "{key}");
                log.lock().unwrap().push(url.clone());
                let (code, extra, body) = answer(&url);
                let body = body.to_string();
                let _ = write!(out, "HTTP/1.1 {code} X\r\nConnection: close\r\n{extra}Content-Length: {}\r\n\r\n{body}", body.len());
            }
        });
        let dir = std::env::temp_dir().join(format!("aion-metron-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let client = Client { base, ..Client::new(&dir) };
        client.set_key(Some("test".into()));
        (client, seen)
    }

    /// A comic (1) and a manga volume (2), both matched on Comic Vine.
    fn library() -> Connection {
        let conn = db::open(Path::new(":memory:")).unwrap();
        conn.execute_batch(
            r##"INSERT INTO collections(id, name, is_manga) VALUES(1, 'DC', 0), (2, 'Manga', 1);
               INSERT INTO series(id, collection_id, name, rel_path) VALUES(1, 1, 'Batman', 'DC/Batman'), (2, 2, 'Kingdom', 'Manga/Kingdom');
               INSERT INTO comics(id, series_id, rel_path, file_name, label, meta_base) VALUES
                 (1, 1, 'DC/Batman/7.cbz', '7.cbz', '#7', '{"label":"#7"}'),
                 (2, 2, 'Manga/Kingdom/1.cbz', '1.cbz', 'Vol. 1', '{"label":"Vol. 1"}');"##,
        )
        .unwrap();
        for id in [1, 2] {
            let cv: Meta = serde_json::from_value(json!({ "cv_id": "500", "writer": "Scott Snyder", "details_at": "5" })).unwrap();
            db::merge_cv(&conn, id, &cv, 5).unwrap();
        }
        conn
    }

    fn issue_500() -> Value {
        let pic = |n: &str| format!("https://static.metron.cloud/media/{n}.jpg");
        json!({
            "id": 9, "cv_id": 500, "image": pic("main"),
            "credits": [
                { "creator": "Someone Else", "role": [{ "name": "Writer" }] },
                { "creator": "Jock", "role": [{ "name": "Artist" }, { "name": "Cover" }] },
                { "creator": "Ben Oliver", "role": [{ "name": "Cover" }] },
                { "creator": "Katie Kubert", "role": [{ "name": "Editor" }] }
            ],
            "characters": [{ "name": "Oswald Cobblepot (Earth Alpha)" }],
            "variants": [
                { "name": "Cover B", "image": pic("b") }, { "name": "", "image": pic("c") }, { "name": "Again", "image": pic("b") },
                { "name": "Elsewhere", "image": "https://example.com/d.jpg" }
            ]
        })
    }

    fn metron(url: &str) -> (u16, &'static str, Value) {
        (200, "", if url.starts_with("/issue/?") { json!({ "results": [{ "id": 9 }] }) } else { issue_500() })
    }

    fn cover(url: &str) -> Cover {
        Cover { small: url.into(), large: url.into(), name: None }
    }

    #[test]
    fn covers_come_after_the_main_one_and_are_asked_for_once() {
        let (client, seen) = stand_in("covers", metron);
        let conn = library();
        let covers = book_covers(&client, &conn, 1, Some(cover("cv-main"))).unwrap();
        let got: Vec<(&str, Option<&str>)> = covers.iter().map(|c| (c.small.as_str(), c.name.as_deref())).collect();
        assert_eq!(
            got,
            [
                ("cv-main", None),
                ("https://static.metron.cloud/media/b.jpg", Some("Cover B")),
                ("https://static.metron.cloud/media/c.jpg", None),
            ]
        );
        // Without one from Comic Vine, its own main cover stands first.
        assert_eq!(book_covers(&client, &conn, 1, None).unwrap()[0].small, "https://static.metron.cloud/media/main.jpg");
        assert!(book_covers(&client, &conn, 2, None).unwrap().is_empty(), "manga isn't asked about");
        assert_eq!(*seen.lock().unwrap(), ["/issue/?cv_id=500", "/issue/9/"]);
    }

    #[test]
    fn only_missing_credits_are_filled() {
        let (client, seen) = stand_in("fill", metron);
        let conn = library();
        conn.execute("INSERT INTO cv_queue(comic_id, issue_id, added_at) VALUES(1, '500', 0)", []).unwrap();
        assert!(!fill(&client, &conn, 1, 6).unwrap(), "Comic Vine's own come first");
        conn.execute("DELETE FROM cv_queue", []).unwrap();
        // Cleared by hand: stays empty.
        db::edit_meta(&conn, 1, &serde_json::from_value(json!({ "penciller": "" })).unwrap(), 6).unwrap();
        assert!(fill(&client, &conn, 1, 7).unwrap());
        let get = |f: &str| db::comic_meta(&conn, 1).unwrap().fields[f].clone();
        assert_eq!(get("writer"), "Scott Snyder");
        assert_eq!(get("cover_artist"), "Jock\nBen Oliver");
        assert_eq!(get("penciller"), Value::Null);
        assert_eq!(get("characters"), Value::Null);
        assert_eq!(db::comic_meta(&conn, 1).unwrap().from_metron, ["cover_artist"]);
        assert!(!fill(&client, &conn, 1, 8).unwrap(), "nothing new the second time");
        assert!(!fill(&client, &conn, 2, 8).unwrap());
        assert_eq!(seen.lock().unwrap().len(), 2);

        // Comic Vine catches up: its own take over.
        db::merge_cv(&conn, 1, &serde_json::from_value(json!({ "cover_artist": "Jock" })).unwrap(), 9).unwrap();
        assert_eq!(get("cover_artist"), "Jock");
        assert!(db::comic_meta(&conn, 1).unwrap().from_metron.is_empty());
        // Matched to another issue: the first one's credits go.
        db::write_layer(&conn, 1, "cv", &serde_json::from_value(json!({ "cv_id": "501" })).unwrap(), 10).unwrap();
        db::apply_meta(&conn, Some(&[1])).unwrap();
        assert_eq!(get("cover_artist"), Value::Null);
    }

    #[test]
    fn a_book_it_does_not_have() {
        let (client, seen) = stand_in("none", |_| (200, "", json!({ "results": [] })));
        let conn = library();
        assert!(book_covers(&client, &conn, 1, Some(cover("cv-main"))).unwrap().is_empty());
        assert!(!fill(&client, &conn, 1, 6).unwrap());
        assert_eq!(seen.lock().unwrap().len(), 1, "remembered");
    }

    #[test]
    fn a_key_turned_down_stops_the_asking() {
        let (client, seen) = stand_in("refused", |_| (401, "", json!({})));
        let conn = library();
        assert_eq!(client.check().unwrap_err().to_string(), "Metron didn't accept the key.");
        client.set_key(Some("test".into()));
        assert!(book_covers(&client, &conn, 1, None).unwrap().is_empty());
        assert!(!fill(&client, &conn, 1, 6).unwrap());
        assert!(client.status().refused);
        assert_eq!(seen.lock().unwrap().len(), 2);
    }

    #[test]
    fn holds_off_when_asked_to_or_after_enough_in_a_minute() {
        let (client, seen) = stand_in("busy", |_| (429, "Retry-After: 30\r\n", json!({})));
        let conn = library();
        assert!(book_covers(&client, &conn, 1, None).is_err());
        assert!(book_covers(&client, &conn, 1, None).is_err());
        assert_eq!(seen.lock().unwrap().len(), 1);

        let (client, seen) = stand_in("minute", |_| (200, "", json!({ "results": [] })));
        for id in 0..30 {
            assert_eq!(client.issue(&id.to_string()).is_ok(), id < PER_MINUTE);
        }
        assert_eq!(seen.lock().unwrap().len(), PER_MINUTE);
    }
}
