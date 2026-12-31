//! Your star ratings (1 to 5) for books and series, what they add up to, and the series on your
//! shelves they and your reading point to: ones you haven't started, by the same people or about the
//! same characters.

use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

pub fn migrate(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS ratings(comic_id INTEGER PRIMARY KEY, stars INTEGER NOT NULL, at INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS series_ratings(series_id INTEGER PRIMARY KEY, stars INTEGER NOT NULL, at INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS suggest_skipped(series_id INTEGER PRIMARY KEY, at INTEGER NOT NULL);",
    )?;
    Ok(())
}

fn clamp(stars: Option<i64>) -> Option<i64> {
    stars.filter(|s| (1..=5).contains(s))
}

/// Rate a book, or with None take its rating away.
pub fn set_book(conn: &Connection, comic_id: i64, stars: Option<i64>, now: i64) -> Result<()> {
    match clamp(stars) {
        Some(s) => conn.execute(
            "INSERT INTO ratings(comic_id, stars, at) VALUES(?1, ?2, ?3) ON CONFLICT(comic_id) DO UPDATE SET stars=excluded.stars, at=excluded.at",
            params![comic_id, s, now],
        )?,
        None => conn.execute("DELETE FROM ratings WHERE comic_id=?1", [comic_id])?,
    };
    Ok(())
}

/// Rate a series as a whole, or with None go back to the average of its books.
pub fn set_series(conn: &Connection, series_id: i64, stars: Option<i64>, now: i64) -> Result<()> {
    match clamp(stars) {
        Some(s) => conn.execute(
            "INSERT INTO series_ratings(series_id, stars, at) VALUES(?1, ?2, ?3) ON CONFLICT(series_id) DO UPDATE SET stars=excluded.stars, at=excluded.at",
            params![series_id, s, now],
        )?,
        None => conn.execute("DELETE FROM series_ratings WHERE series_id=?1", [series_id])?,
    };
    Ok(())
}

/// How a series stands: your own rating of it, and the average of its books you rated.
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SeriesStars {
    pub own: Option<i64>,
    pub average: Option<f64>,
    pub rated: i64,
}

pub fn series_stars(conn: &Connection, series_id: i64) -> Result<SeriesStars> {
    let own = conn.query_row("SELECT stars FROM series_ratings WHERE series_id=?1", [series_id], |r| r.get(0)).optional()?;
    let (rated, avg): (i64, Option<f64>) = conn.query_row(
        "SELECT COUNT(*), AVG(r.stars) FROM ratings r JOIN comics c ON c.id=r.comic_id WHERE c.series_id=?1",
        [series_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let books: i64 = conn.query_row("SELECT COUNT(*) FROM comics WHERE series_id=?1", [series_id], |r| r.get(0))?;
    Ok(SeriesStars { own, average: avg.filter(|_| rated >= 2.min(books.max(1))), rated })
}

fn people(writer: Option<String>, artist: Option<String>) -> HashSet<String> {
    [writer, artist]
        .into_iter()
        .flatten()
        .flat_map(|v| v.lines().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect::<Vec<_>>())
        .collect()
}

/// Everything you rated, book by book: a series rating counts for each of its books you haven't
/// rated yourself. (comic, series, series name, stars, writer, artist)
type Rated = (i64, i64, String, i64, Option<String>, Option<String>);

fn rated_books(conn: &Connection) -> Result<Vec<Rated>> {
    let mut st = conn.prepare_cached(
        "SELECT c.id, s.id, s.name, r.stars, c.writer, c.penciller
         FROM ratings r
         JOIN comics c ON c.id=r.comic_id
         JOIN series s ON s.id=c.series_id
         UNION ALL
         SELECT c.id, s.id, s.name, sr.stars, c.writer, c.penciller
         FROM series_ratings sr
         JOIN series s ON s.id=sr.series_id
         JOIN comics c ON c.series_id=s.id
         LEFT JOIN ratings r ON r.comic_id=c.id
         WHERE r.comic_id IS NULL AND (c.read=1 OR c.current_page>0)",
    )?;
    let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Favorite {
    pub name: String,
    pub average: f64,
    pub rated: i64,
}

/// The writers and artists you rate highest, from at least three rated books each.
pub fn favorite_creators(conn: &Connection) -> Result<Vec<Favorite>> {
    let mut by: HashMap<String, (i64, i64)> = HashMap::new();
    for (_, _, _, stars, writer, artist) in rated_books(conn)? {
        for p in people(writer, artist) {
            let e = by.entry(p).or_default();
            e.0 += stars;
            e.1 += 1;
        }
    }
    let mut v: Vec<Favorite> = by
        .into_iter()
        .filter(|(_, (_, n))| *n >= 3)
        .map(|(name, (sum, n))| Favorite { name, average: sum as f64 / n as f64, rated: n })
        .collect();
    v.sort_by(|a, b| b.average.total_cmp(&a.average).then(b.rated.cmp(&a.rated)).then_with(|| a.name.cmp(&b.name)));
    v.truncate(8);
    Ok(v)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub series_id: i64,
    pub name: String,
    pub books: i64,
    pub is_manga: bool,
    /// Its first books, for the covers.
    pub covers: Vec<i64>,
    /// The writer, artist or character it shares with a series you read or rated, and that series.
    pub who: String,
    pub because: String,
    /// `who` is a character, not one of the people who made it.
    pub character: bool,
    /// You rated `because` 4 or 5 stars, rather than having read some of it.
    pub loved: bool,
}

/// A name's words, in lowercase: letters and digits, with hyphens kept inside a word ("spider-man").
fn words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '-')
        .map(|w| w.trim_matches('-'))
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// A listed name without the note some sources put after it: "George Pérez [2913]", "Cheetah (Minerva)".
fn bare(s: &str) -> &str {
    let s = s.trim();
    match s.find(['[', '(']) {
        Some(at) if at > 0 && s.ends_with([']', ')']) => s[..at].trim_end(),
        _ => s,
    }
}

/// Words that tell one edition from another, not one story from another.
const EDITION: [&str; 20] = [
    "the", "a", "an", "deluxe", "omnibus", "edition", "complete", "collection", "collected", "definitive", "master",
    "remastered", "library", "color", "colour", "full", "digital", "epic", "volume", "vol",
];

/// A series as the suggestions see it.
#[derive(Default)]
struct Shelf {
    id: i64,
    collection: i64,
    name: String,
    is_manga: bool,
    books: i64,
    finished: i64,
    started: bool,
    stars: Option<f64>,
    /// Who made it, and how much of it is theirs (0.5 to 1).
    people: HashMap<String, f64>,
    /// Characters its name is about.
    leads: Vec<String>,
    /// Its name without the words for an edition, or for whose run it is.
    story: Vec<String>,
}

impl Shelf {
    /// How much you like it, from -2 to 3: by your stars, or else by how much of it you finished.
    fn taste(&self) -> f64 {
        match self.stars.map(|s| s.round() as i64) {
            Some(5) => 3.0,
            Some(4) => 2.0,
            Some(3) => 0.0,
            Some(2) => -1.0,
            Some(_) => -2.0,
            None if self.finished == 0 => 0.0,
            None => {
                let n = self.finished as f64;
                (0.5 + 0.25 * n.log2() + 0.5 * n / self.books as f64).min(1.5)
            }
        }
    }

    fn known(&self) -> bool {
        self.started || self.finished > 0 || self.stars.is_some()
    }

    fn shares_people(&self, other: &Shelf) -> bool {
        self.people.keys().any(|p| other.people.contains_key(p))
    }

    /// Another edition of the same story: the same name, and nothing to say other people made it.
    fn same_story(&self, other: &Shelf) -> bool {
        self.story == other.story && (self.people.is_empty() || other.people.is_empty() || self.shares_people(other))
    }
}

/// Every series, with who made it and who it's about.
fn shelves(conn: &Connection) -> Result<Vec<Shelf>> {
    let mut st = conn.prepare(
        "SELECT s.id, s.collection_id, s.name, COALESCE(COALESCE(s.reading, col.reading)='manga', col.is_manga), sr.stars
         FROM series s JOIN collections col ON col.id=s.collection_id LEFT JOIN series_ratings sr ON sr.series_id=s.id ORDER BY s.id",
    )?;
    let mut all: Vec<Shelf> = st
        .query_map([], |r| {
            Ok(Shelf {
                id: r.get(0)?,
                collection: r.get(1)?,
                name: r.get(2)?,
                is_manga: r.get(3)?,
                stars: r.get(4)?,
                ..Shelf::default()
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let at: HashMap<i64, usize> = all.iter().enumerate().map(|(i, s)| (s.id, i)).collect();

    // Anything of one to four words in a series' name might be a character's name.
    let titles: Vec<Vec<String>> = all.iter().map(|s| words(&s.name)).collect();
    let phrases = |t: &[String]| -> Vec<String> {
        (1..=4).flat_map(|n| t.windows(n).map(|w| w.join(" ")).collect::<Vec<_>>()).filter(|p| p.chars().count() >= 4).collect()
    };
    let in_titles: HashSet<String> = titles.iter().flat_map(|t| phrases(t)).collect();
    // phrase -> (as written, the series listing it)
    let mut cast: HashMap<String, (String, HashSet<usize>)> = HashMap::new();
    let mut met: HashMap<String, Option<String>> = HashMap::new(); // a listed name -> its phrase, if in a title
    let mut has_cast = vec![false; all.len()];

    #[derive(Default)]
    struct Credits {
        by: HashMap<String, f64>,
        books: f64,
    }
    impl Credits {
        fn add(&mut self, listed: Option<&str>) {
            let names: HashSet<&str> = listed.unwrap_or("").lines().map(bare).filter(|s| !s.is_empty()).collect();
            if names.is_empty() {
                return;
            }
            self.books += 1.0;
            for n in &names {
                *self.by.entry(n.to_string()).or_default() += 1.0 / (names.len() as f64).sqrt();
            }
        }
    }
    let mut writers: Vec<Credits> = all.iter().map(|_| Credits::default()).collect();
    let mut artists: Vec<Credits> = all.iter().map(|_| Credits::default()).collect();
    let mut stars: Vec<(i64, i64)> = vec![(0, 0); all.len()];

    let mut st = conn.prepare(
        "SELECT c.series_id, c.read, c.current_page>0, r.stars, c.writer, c.penciller, c.characters
         FROM comics c LEFT JOIN ratings r ON r.comic_id=c.id",
    )?;
    let mut rows = st.query([])?;
    while let Some(r) = rows.next()? {
        let Some(&i) = at.get(&r.get::<_, i64>(0)?) else { continue };
        let (read, begun): (bool, bool) = (r.get(1)?, r.get(2)?);
        let s = &mut all[i];
        s.books += 1;
        s.finished += read as i64;
        s.started |= read || begun;
        if let Some(n) = r.get::<_, Option<i64>>(3)? {
            stars[i].0 += n;
            stars[i].1 += 1;
        }
        writers[i].add(r.get_ref(4)?.as_str_or_null()?);
        artists[i].add(r.get_ref(5)?.as_str_or_null()?);
        for c in r.get_ref(6)?.as_str_or_null()?.unwrap_or("").lines().map(bare).filter(|c| !c.is_empty()) {
            has_cast[i] = true;
            if !met.contains_key(c) {
                let p = words(c).join(" ");
                met.insert(c.to_string(), in_titles.contains(&p).then_some(p));
            }
            if let Some(Some(p)) = met.get(c) {
                cast.entry(p.clone()).or_insert_with(|| (c.to_string(), HashSet::new())).1.insert(i);
            }
        }
    }

    let writer_names: HashMap<String, String> = writers
        .iter()
        .flat_map(|w| w.by.keys())
        .filter(|n| n.contains(' '))
        .map(|n| (words(n).join(" "), n.clone()))
        .collect();
    for (i, s) in all.iter_mut().enumerate() {
        if s.stars.is_none() && stars[i].1 > 0 {
            s.stars = Some(stars[i].0 as f64 / stars[i].1 as f64);
        }
        // Someone with a page or two in an anthology says little about it. Artists count for half.
        for (credits, part) in [(&artists[i], 0.5), (&writers[i], 1.0)] {
            for (p, n) in &credits.by {
                let share = (n / credits.books).min(1.0);
                if share >= 0.5 {
                    let e = s.people.entry(p.clone()).or_default();
                    *e = e.max(share * part);
                }
            }
        }
        // Whose run it is, when the name says so: "New Avengers By Jonathan Hickman", "Teen Titans (Geoff Johns)".
        let title = &titles[i];
        let mut story = title.clone();
        if let Some((n, who)) = (1..title.len()).find_map(|n| Some((n, writer_names.get(&title[n..].join(" "))?))) {
            s.people.insert(who.clone(), 1.0);
            story.truncate(if n > 1 && title[n - 1] == "by" { n - 1 } else { n });
        }
        story.retain(|w| !EDITION.contains(&w.as_str()));
        s.story = if story.is_empty() { title.clone() } else { story };

        let mut leads: Vec<(String, String)> = phrases(title)
            .into_iter()
            .filter_map(|p| {
                let (name, listed) = cast.get(&p)?;
                (listed.len() >= 3 && (!has_cast[i] || listed.contains(&i))).then(|| (p, name.clone()))
            })
            .collect();
        let longer: Vec<String> = leads.iter().map(|l| l.0.clone()).collect();
        leads.retain(|(p, _)| !longer.iter().any(|l| l != p && l.contains(p.as_str())));
        s.leads = leads.into_iter().map(|l| l.1).collect();
        s.leads.sort();
        s.leads.dedup();
    }
    all.retain(|s| s.books > 0);
    Ok(all)
}

/// What a suggestion rests on: someone who made it, or someone it's about.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Link {
    Person(String),
    Character(String),
}

struct Pick<'a> {
    score: f64,
    shelf: &'a Shelf,
    link: Link,
    because: &'a Shelf,
}

/// Every series you haven't started that something you read or rated points to, best first.
fn candidates<'a>(all: &'a [Shelf], skipped: &HashSet<i64>, wanted: &HashSet<i64>) -> Vec<Pick<'a>> {
    // How much you like each person and character, and the series that says so most.
    let mut likes: HashMap<Link, (f64, f64, Option<&Shelf>)> = HashMap::new();
    for s in all {
        let taste = s.taste();
        if taste == 0.0 {
            continue;
        }
        let people = s.people.iter().map(|(p, share)| (Link::Person(p.clone()), taste * share));
        for (link, v) in people.chain(s.leads.iter().map(|c| (Link::Character(c.clone()), taste))) {
            let e = likes.entry(link).or_insert((0.0, 0.0, None));
            e.0 += v;
            if v > e.1 {
                (e.1, e.2) = (v, Some(s));
            }
        }
    }
    // Passing over a series says a little about who made it.
    for s in all.iter().filter(|s| skipped.contains(&s.id)) {
        for p in s.people.keys() {
            if let Some(e) = likes.get_mut(&Link::Person(p.clone())).filter(|e| e.0 > 0.0) {
                e.0 *= 0.8;
            }
        }
    }
    let known: Vec<&Shelf> = all.iter().filter(|s| s.known()).collect();
    let mut out: Vec<Pick> = Vec::new();
    for s in all {
        if s.known() || skipped.contains(&s.id) || wanted.contains(&s.id) {
            continue;
        }
        let people = s.people.iter().map(|(p, share)| (Link::Person(p.clone()), *share));
        let mut links: Vec<(f64, Link)> = people
            .chain(s.leads.iter().map(|c| (Link::Character(c.clone()), 0.5)))
            .filter_map(|(link, part)| {
                // The tenth book by someone adds less than the second.
                let v = likes.get(&link)?.0;
                Some((if v > 0.0 { 2.5 * (1.0 - (-v / 2.5).exp()) } else { v } * part, link))
            })
            .collect();
        links.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        let score: f64 = links.iter().enumerate().map(|(i, (v, _))| if *v > 0.0 { v * 0.5f64.powi(i as i32) } else { *v }).sum();
        let Some((best, link)) = links.into_iter().next() else { continue };
        let Some(because) = likes[&link].2 else { continue };
        if best <= 0.0 || score <= 0.2 || known.iter().any(|k| k.same_story(s)) {
            continue;
        }
        out.push(Pick { score, shelf: s, link, because });
    }
    // The same story twice over, or a side story of one that's waiting too: the fuller, the first.
    let extra: HashSet<i64> = out
        .iter()
        .filter(|a| {
            out.iter().any(|b| {
                let (a, b) = (a.shelf, b.shelf);
                a.id != b.id
                    && a.shares_people(b)
                    && if a.story == b.story {
                        (a.books, -a.id) < (b.books, -b.id)
                    } else {
                        words(&b.name).len() == b.story.len() && a.story.starts_with(&b.story)
                    }
            })
        })
        .map(|p| p.shelf.id)
        .collect();
    out.retain(|p| !extra.contains(&p.shelf.id));
    out.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.shelf.name.cmp(&b.shelf.name)));
    out
}

/// A number from 0 to 1 that's the same all day for a series.
fn chance(id: i64, day: i64) -> f64 {
    let mut x = (id as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (day as u64).wrapping_mul(0xD1B5_4A32_D192_ED03);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((x ^ (x >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

/// The day's few: likelier the better they fit, from different libraries, people and reasons as far
/// as there are any.
fn of_the_day<'p, 'a>(from: &'p [Pick<'a>], day: i64, most: usize) -> Vec<&'p Pick<'a>> {
    let Some(top) = from.first() else { return Vec::new() };
    let good: Vec<&Pick> = from.iter().filter(|p| p.score >= top.score * 0.3).collect();
    // Forty Batman series don't make Batman forty times as likely.
    let mut alike: HashMap<(i64, &Link), f64> = HashMap::new();
    for p in &good {
        *alike.entry((p.shelf.collection, &p.link)).or_default() += 1.0;
    }
    let mut order: Vec<(f64, &Pick)> = good
        .iter()
        .map(|p| {
            let weight = p.score.powf(1.5) / alike[&(p.shelf.collection, &p.link)].sqrt();
            (-(chance(p.shelf.id, day) + 1e-12).ln() / weight, *p)
        })
        .collect();
    order.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.shelf.id.cmp(&b.1.shelf.id)));
    let mut out: Vec<&Pick> = Vec::new();
    for (per_library, repeats) in [(1, false), (2, false), (most, false), (most, true)] {
        for (_, p) in &order {
            if out.len() == most {
                return out;
            }
            if out.iter().any(|o| o.shelf.id == p.shelf.id)
                || out.iter().filter(|o| o.shelf.collection == p.shelf.collection).count() >= per_library
                || (!repeats && out.iter().any(|o| o.link == p.link || o.because.id == p.because.id))
            {
                continue;
            }
            out.push(p);
        }
    }
    out
}

/// Series on your shelves you haven't started, by the people behind what you read and rated, or about
/// the same characters: up to `most`, changing with the day. None until three books are finished or
/// rated 4 or 5 stars.
pub fn suggestions(conn: &Connection, day: i64, most: usize) -> Result<Vec<Suggestion>> {
    let enough: i64 = conn.query_row(
        "SELECT COUNT(*) FROM comics c LEFT JOIN ratings r ON r.comic_id=c.id WHERE c.read=1 OR r.stars>=4",
        [],
        |r| r.get(0),
    )?;
    if enough < 3 {
        return Ok(Vec::new());
    }
    let ids = |sql: &str| -> Result<HashSet<i64>> {
        Ok(conn.prepare(sql)?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
    };
    let skipped = ids("SELECT series_id FROM suggest_skipped")?;
    let wanted = ids("SELECT series_id FROM want_series")?;
    let all = shelves(conn)?;
    let from = candidates(&all, &skipped, &wanted);
    let mut covers = conn.prepare("SELECT id FROM comics WHERE series_id=?1 ORDER BY section!='', sort_key LIMIT 3")?;
    of_the_day(&from, day, most)
        .into_iter()
        .map(|p| {
            let (who, character) = match &p.link {
                Link::Person(n) => (n.clone(), false),
                Link::Character(n) => (n.clone(), true),
            };
            Ok(Suggestion {
                series_id: p.shelf.id,
                name: p.shelf.name.clone(),
                books: p.shelf.books,
                is_manga: p.shelf.is_manga,
                covers: covers.query_map([p.shelf.id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?,
                who,
                because: p.because.name.clone(),
                character,
                loved: p.because.stars.is_some(),
            })
        })
        .collect()
}

/// "Not interested": that series isn't suggested again.
pub fn skip(conn: &Connection, series_id: i64, now: i64) -> Result<()> {
    conn.execute("INSERT OR REPLACE INTO suggest_skipped(series_id, at) VALUES(?1, ?2)", params![series_id, now])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library() -> Connection {
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        conn.execute_batch(
            "INSERT INTO collections(id, name) VALUES (1, 'Manga');
             INSERT INTO series(id, collection_id, name, rel_path) VALUES
               (1, 1, 'Chainsaw Man', 'a'), (2, 1, 'Fire Punch', 'b'), (3, 1, 'Look Back', 'c'),
               (4, 1, 'Vinland Saga', 'd'), (5, 1, 'Planetes', 'e'), (6, 1, 'Chainsaw Man Deluxe', 'f'),
               (7, 1, 'Something Else', 'g');",
        )
        .unwrap();
        let book = |id: i64, series: i64, writer: &str, read: i64| {
            conn.execute(
                "INSERT INTO comics(id, series_id, section, rel_path, file_name, sort_key, label, size, mtime, added_at, writer, read, current_page)
                 VALUES(?1, ?2, '', ?3, ?3, ?3, ?3, 0, 0, 0, ?4, ?5, 0)",
                params![id, series, format!("{id}.cbz"), writer, read],
            )
            .unwrap();
        };
        book(1, 1, "Tatsuki Fujimoto", 1);
        book(2, 1, "Tatsuki Fujimoto", 1);
        book(3, 1, "Tatsuki Fujimoto", 1);
        book(4, 2, "Tatsuki Fujimoto", 0);
        book(5, 3, "Tatsuki Fujimoto", 0);
        book(6, 4, "Makoto Yukimura", 1);
        book(7, 5, "Makoto Yukimura", 0);
        book(8, 6, "Tatsuki Fujimoto", 0);
        book(9, 7, "Nobody", 0);
        conn
    }

    #[test]
    fn stars_and_averages() {
        let conn = library();
        set_book(&conn, 1, Some(5), 1).unwrap();
        assert!(series_stars(&conn, 1).unwrap().average.is_none(), "one of three books isn't an average yet");
        set_book(&conn, 2, Some(4), 1).unwrap();
        let s = series_stars(&conn, 1).unwrap();
        assert_eq!((s.own, s.average, s.rated), (None, Some(4.5), 2));
        set_series(&conn, 1, Some(3), 1).unwrap();
        assert_eq!(series_stars(&conn, 1).unwrap().own, Some(3));
        set_book(&conn, 2, None, 1).unwrap();
        set_book(&conn, 2, Some(9), 1).unwrap();
        assert_eq!(series_stars(&conn, 1).unwrap().rated, 1, "out of range takes it away");
        // A one-book series averages from its one book.
        set_book(&conn, 6, Some(5), 1).unwrap();
        assert_eq!(series_stars(&conn, 4).unwrap().average, Some(5.0));
    }

    #[test]
    fn suggestions_from_what_you_liked() {
        let conn = library();
        set_book(&conn, 1, Some(5), 1).unwrap();
        set_book(&conn, 2, Some(5), 1).unwrap();
        set_book(&conn, 6, Some(4), 1).unwrap();
        let names = |v: Vec<Suggestion>| -> Vec<String> {
            let mut n: Vec<String> = v.into_iter().map(|s| s.name).collect();
            n.sort();
            n
        };
        let got = suggestions(&conn, 0, 4).unwrap();
        let fp = got.iter().find(|s| s.name == "Fire Punch").unwrap();
        assert_eq!((fp.who.as_str(), fp.because.as_str()), ("Tatsuki Fujimoto", "Chainsaw Man"));
        assert!(fp.loved && !fp.character);
        // Not the deluxe edition of what you rated, not an unrelated series.
        assert_eq!(names(got), ["Fire Punch", "Look Back", "Planetes"]);
        skip(&conn, 2, 1).unwrap();
        crate::db::set_wanted(&conn, Some(3), None, true, 1).unwrap();
        assert_eq!(names(suggestions(&conn, 0, 4).unwrap()), ["Planetes"]);
        // Favorite creators need three rated books.
        let f = favorite_creators(&conn).unwrap();
        assert!(f.is_empty());
        set_book(&conn, 3, Some(4), 1).unwrap();
        let f = favorite_creators(&conn).unwrap();
        assert_eq!((f[0].name.as_str(), f[0].rated), ("Tatsuki Fujimoto", 3));
    }

    /// Series as (library, name, writer, characters, books, how many of them read), their ids from 1.
    fn shelf_of(series: &[(i64, &str, &str, &str, i64, i64)]) -> Connection {
        let conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        conn.execute_batch("INSERT INTO collections(id, name) VALUES (1, 'DC'), (2, 'Marvel'), (3, 'Indie'), (4, 'Manga');").unwrap();
        for (i, (library, name, writer, characters, books, read)) in series.iter().enumerate() {
            let id = i as i64 + 1;
            conn.execute("INSERT INTO series(id, collection_id, name, rel_path) VALUES(?1, ?2, ?3, ?4)", params![id, library, name, format!("{id}")])
                .unwrap();
            for n in 0..*books {
                conn.execute(
                    "INSERT INTO comics(series_id, section, rel_path, file_name, sort_key, label, size, mtime, added_at, writer, characters, read, current_page)
                     VALUES(?1, '', ?2, ?2, ?3, ?2, 0, 0, 0, ?4, ?5, ?6, 0)",
                    params![id, format!("{id}-{n}.cbz"), n, writer, characters, n < *read],
                )
                .unwrap();
            }
        }
        conn
    }

    fn named(conn: &Connection, day: i64, most: usize) -> Vec<String> {
        let mut n: Vec<String> = suggestions(conn, day, most).unwrap().into_iter().map(|s| s.name).collect();
        n.sort();
        n
    }

    #[test]
    fn suggestions_from_what_you_read() {
        let conn = shelf_of(&[(4, "Vinland Saga", "Makoto Yukimura", "", 10, 2), (4, "Planetes", "Makoto Yukimura", "", 2, 0), (4, "Other", "Nobody", "", 1, 0)]);
        assert!(named(&conn, 0, 4).is_empty(), "not until three are finished");
        conn.execute("UPDATE comics SET read=1 WHERE rel_path='1-2.cbz'", []).unwrap();
        let got = suggestions(&conn, 0, 4).unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].name.as_str(), got[0].who.as_str(), got[0].because.as_str()), ("Planetes", "Makoto Yukimura", "Vinland Saga"));
        assert!(!got[0].loved);
        // Your stars outrank having read it.
        set_series(&conn, 1, Some(2), 1).unwrap();
        assert!(named(&conn, 0, 4).is_empty());
    }

    #[test]
    fn suggestions_by_character_and_by_whose_run_it_is() {
        let conn = shelf_of(&[
            (1, "Absolute Batman", "Scott Snyder", "Batman\nAlfred Pennyworth", 5, 5),
            (1, "Batman - Gothic", "", "", 1, 0),
            (1, "Detective Comics", "Someone", "Batman", 1, 0),
            (1, "Justice League", "Someone", "Batman", 1, 0),
            (2, "Avengers", "Jonathan Hickman", "", 4, 4),
            (2, "New Avengers By Jonathan Hickman", "", "", 4, 0),
        ]);
        let got = suggestions(&conn, 0, 4).unwrap();
        assert_eq!(named(&conn, 0, 4), ["Batman - Gothic", "New Avengers By Jonathan Hickman"]);
        let gothic = got.iter().find(|s| s.name == "Batman - Gothic").unwrap();
        assert_eq!((gothic.who.as_str(), gothic.because.as_str(), gothic.character), ("Batman", "Absolute Batman", true));
        assert_eq!(got.iter().find(|s| s.series_id == 6).unwrap().who, "Jonathan Hickman");
    }

    #[test]
    fn suggestions_leave_out_what_you_have_read_already() {
        let conn = shelf_of(&[
            (3, "The Walking Dead Deluxe", "Robert Kirkman", "", 4, 4),
            (3, "The Walking Dead", "Robert Kirkman", "", 4, 0),
            (4, "Kingdom", "Yasuhisa Hara", "", 4, 4),
            (1, "Kingdom Come", "Robert Kirkman", "", 1, 0),
            // The same story twice, and a side story of one that's waiting.
            (3, "Preacher", "Robert Kirkman", "", 6, 0),
            (1, "Preacher Omnibus", "Robert Kirkman", "", 2, 0),
            (3, "Preacher - Saint of Killers", "Robert Kirkman", "", 1, 0),
        ]);
        assert_eq!(named(&conn, 0, 9), ["Kingdom Come", "Preacher"]);
    }

    #[test]
    fn suggestions_differ_from_one_another_and_from_day_to_day() {
        let conn = shelf_of(&[
            (1, "A One", "Ann Ash", "", 3, 3),
            (2, "B One", "Bob Birch", "", 3, 3),
            (3, "C One", "Cat Cedar", "", 3, 3),
            (4, "D One", "Dan Dogwood", "", 3, 3),
            (1, "A Two", "Ann Ash", "", 1, 0),
            (1, "A Three", "Ann Ash", "", 1, 0),
            (1, "A Four", "Ann Ash", "", 1, 0),
            (1, "A Five", "Ann Ash", "", 1, 0),
            (2, "B Two", "Bob Birch", "", 1, 0),
            (3, "C Two", "Cat Cedar", "", 1, 0),
            (4, "D Two", "Dan Dogwood", "", 1, 0),
        ]);
        let mut seen = HashSet::new();
        for day in 0..30 {
            let got = suggestions(&conn, day, 4).unwrap();
            let people: HashSet<&str> = got.iter().map(|s| s.who.as_str()).collect();
            assert_eq!((got.len(), people.len()), (4, 4), "one from each library, each by someone else");
            assert_eq!(named(&conn, day, 4), named(&conn, day, 4), "the same all day");
            seen.extend(got.into_iter().map(|s| s.name));
        }
        assert_eq!(seen.len(), 7, "all of them get a turn");
        // With nobody else to offer, the same person fills the row.
        conn.execute("DELETE FROM comics WHERE series_id IN (9, 10, 11)", []).unwrap();
        assert_eq!(named(&conn, 0, 4).len(), 4);
    }

    /// The picks on a copy of a real library, and how long they take: AION_LIBRARY_COPY=its library.db.
    #[test]
    #[ignore]
    fn suggestions_on_a_real_library() {
        let conn = crate::db::open_readonly(std::path::Path::new(&std::env::var("AION_LIBRARY_COPY").unwrap())).unwrap();
        let day = crate::scan::now().div_euclid(86_400);
        for d in 0..60 {
            let t = std::time::Instant::now();
            let got = suggestions(&conn, day + d, 4).unwrap();
            println!("day {d} ({} ms)", t.elapsed().as_millis());
            for s in got {
                println!("  {} | {}{} | {} {}", s.name, if s.character { "More " } else { "" }, s.who, if s.loved { "loved" } else { "read" }, s.because);
            }
        }
    }
}
