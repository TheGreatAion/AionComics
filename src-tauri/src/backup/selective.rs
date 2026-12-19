//! Restore on a private copy. Row IDs can differ between scans and installations.
use super::*;
use serde::Deserialize;
use timeline::Counts;

pub const PREFS: &str = "reader_preferences";

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Selection {
    pub reading: bool,
    pub bookmarks: bool,
    pub ratings: bool,
    pub wanted: bool,
    pub matches: bool,
    pub edits: bool,
    pub guided: bool,
    pub preferences: bool,
}

#[derive(Serialize, PartialEq, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Comparison {
    current: Counts,
    pub matched: i64,
    missing: i64,
    added: i64,
    newer: i64,
    conflicts: i64,
    examples: Vec<String>,
}

fn attach(c: &Connection, source: &Path) -> Result<()> {
    c.execute("ATTACH DATABASE ?1 AS saved", [source.to_string_lossy()])?;
    c.execute_batch(
        "CREATE TEMP TABLE books(old INTEGER PRIMARY KEY, live INTEGER UNIQUE);
        INSERT INTO books SELECT b.id,c.id FROM saved.comics b JOIN main.comics c ON b.rel_path=c.rel_path
          WHERE b.size IS NULL OR c.size IS NULL OR b.size=c.size;
        CREATE TEMP TABLE series_map(old INTEGER PRIMARY KEY,live INTEGER UNIQUE);
        INSERT INTO series_map SELECT b.id,c.id FROM saved.series b JOIN main.series c ON b.rel_path=c.rel_path;",
    )?;
    Ok(())
}

pub fn compare(current: &Path, source: &Path) -> Result<Comparison> {
    let c = Connection::open_with_flags(current, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    c.execute_batch("BEGIN")?;
    attach(&c, source)?;
    let current = timeline::counts(&c)?;
    let count = |sql: &str| c.query_row(sql, [], |r| r.get::<_, i64>(0));
    let matched = count("SELECT count(*) FROM books")?;
    let newer = count(
        "SELECT count(*) FROM books m JOIN main.comics a ON a.id=m.live JOIN saved.comics b ON b.id=m.old
        WHERE coalesce(a.last_read_at,0)>coalesce(b.last_read_at,0) AND (a.current_page!=b.current_page OR a.read!=b.read)",
    )?;
    let conflicts = count(
        "SELECT count(*) FROM books m JOIN main.meta_layer a ON a.comic_id=m.live AND a.source='user'
        LEFT JOIN saved.meta_layer b ON b.comic_id=m.old AND b.source='user' WHERE a.data IS NOT b.data",
    )?;
    let examples = c
        .prepare(
            "SELECT rel_path FROM main.comics WHERE id NOT IN (SELECT live FROM books)
        UNION ALL SELECT rel_path FROM saved.comics WHERE id NOT IN (SELECT old FROM books) LIMIT 5",
        )?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Comparison {
        matched,
        missing: count("SELECT count(*) FROM saved.comics")? - matched,
        added: current.books - matched,
        newer,
        conflicts,
        current,
        examples,
    })
}

// Only fixed table and column names from the calls below enter these statements.
fn replace(c: &Connection, table: &str, columns: &str, series: bool) -> Result<()> {
    let (key, map) = if series { ("series_id", "series_map") } else { ("comic_id", "books") };
    c.execute_batch(&format!(
        "DELETE FROM main.{table} WHERE {key} IN (SELECT live FROM {map});
        INSERT INTO main.{table}({key},{columns}) SELECT m.live,{columns} FROM saved.{table} s JOIN {map} m ON s.{key}=m.old;"
    ))?;
    Ok(())
}

pub fn merge(target: &Path, source: &Path, sel: &Selection) -> Result<()> {
    let books_selected = sel.reading || sel.bookmarks || sel.ratings || sel.wanted || sel.matches || sel.edits || sel.guided;
    ensure!(books_selected || sel.preferences, "Select something to restore.");
    let mut c = db::open(target)?;
    attach(&c, source)?;
    let tx = c.transaction()?;
    if books_selected {
        ensure!(tx.prepare("SELECT 1 FROM books")?.exists([])?, "No matching books were found.");
    }
    if sel.reading {
        tx.execute_batch(
            "UPDATE main.comics AS c SET current_page=b.current_page, read=b.read,last_read_at=b.last_read_at
            FROM books m JOIN saved.comics b ON b.id=m.old WHERE c.id=m.live;",
        )?;
        replace(&tx, "reading_hidden", "at", false)?;
        replace(&tx, "reading_sessions", "started_at,ended_at,first_page,last_page,pages,finished", false)?;
        replace(&tx, "guided_spots", "page,panel,part", false)?;
    }
    if sel.bookmarks {
        replace(&tx, "bookmarks", "page,created_at", false)?;
    }
    if sel.ratings {
        replace(&tx, "ratings", "stars,at", false)?;
        replace(&tx, "series_ratings", "stars,at", true)?;
    }
    if sel.wanted {
        replace(&tx, "want_books", "at", false)?;
        replace(&tx, "want_series", "at", true)?;
    }
    if sel.guided {
        replace(&tx, "user_panels", "page,data", false)?;
    }
    if sel.matches {
        replace(&tx, "cv_series", "volume_id,data,updated_at", true)?;
        replace(&tx, "cv_new", "numbers,checked_at", true)?;
        replace(&tx, "cv_auto", "tried_at,settled", false)?;
        replace(&tx, "cv_queue", "issue_id,added_at,tries,last_error", false)?;
    }
    if sel.matches || sel.edits {
        let mut ids = std::collections::HashSet::<i64>::new();
        for (layer, selected) in [("user", sel.edits), ("cv", sel.matches)] {
            if !selected {
                continue;
            }
            let mut changed = tx.prepare(
                "SELECT live FROM books m LEFT JOIN main.meta_layer a ON a.comic_id=m.live AND a.source=?1
                LEFT JOIN saved.meta_layer b ON b.comic_id=m.old AND b.source=?1 WHERE a.data IS NOT b.data",
            )?;
            for id in changed.query_map([layer], |r| r.get::<_, i64>(0))? {
                ids.insert(id?);
            }
            tx.execute("DELETE FROM main.meta_layer WHERE source=?1 AND comic_id IN (SELECT live FROM books)", [layer])?;
            tx.execute(
                "INSERT INTO main.meta_layer(comic_id,source,data,updated_at)
                SELECT live,source,data,updated_at FROM saved.meta_layer JOIN books ON comic_id=old WHERE source=?1",
                [layer],
            )?;
        }
        db::apply_meta(&tx, Some(&ids.into_iter().collect::<Vec<_>>()))?;
    }
    if sel.preferences {
        tx.execute_batch(
            "DELETE FROM main.settings WHERE key IN ('watch_folder','read_file_details','story_arcs');
            INSERT OR REPLACE INTO main.settings(key,value) SELECT key,value FROM saved.settings
            WHERE key IN ('watch_folder','read_file_details','story_arcs','reader_preferences')",
        )?;
    }
    tx.commit()?;
    c.execute_batch("DETACH saved; PRAGMA journal_mode=DELETE")?;
    c.close().map_err(|(_, e)| e)?;
    verify(target)
}

#[test]
fn maps_by_path_and_preserves_unselected_changes() -> Result<()> {
    let t = tempfile::tempdir()?;
    let (live, saved) = (t.path().join("live.db"), t.path().join("saved.db"));
    for (path, id) in [(&live, 5), (&saved, 1)] {
        let c = db::open(path)?;
        c.execute_batch(&format!(
            "INSERT INTO collections(id,name) VALUES(1,'Books');
            INSERT INTO series(id,collection_id,name,rel_path) VALUES({id},1,'S','S');
            INSERT INTO comics(id,series_id,file_name,rel_path,current_page,last_read_at) VALUES({id},{id},'a','S/a',{id},{id});
            INSERT INTO bookmarks VALUES({id},{id},1);
            INSERT INTO ratings VALUES({id},{id},1);
            INSERT INTO reading_sessions(comic_id,started_at,ended_at,first_page,last_page,pages) VALUES({id},1,1,1,1,1);
            INSERT INTO series_ratings VALUES({id},{id},1);"
        ))?;
        db::edit_meta(&c, id, &serde_json::from_value(serde_json::json!({"title":id.to_string()}))?, 1)?;
    }
    db::open(&live)?.execute_batch("INSERT INTO comics(id,series_id,file_name,rel_path,read) VALUES(1,5,'other','S/other',1)")?;
    let preview = compare(&live, &saved)?;
    assert_eq!((preview.matched, preview.added, preview.newer, preview.conflicts), (1, 1, 1, 1));
    merge(&live, &saved, &Selection { reading: true, ..Default::default() })?;
    let check = |sql: &str| -> Result<i64> { Ok(db::open_readonly(&live)?.query_row(sql, [], |r| r.get(0))?) };
    assert_eq!(check("SELECT current_page FROM comics WHERE id=5")?, 1);
    assert_eq!(check("SELECT read FROM comics WHERE id=1")?, 1);
    assert_eq!(check("SELECT page FROM bookmarks")?, 5);
    merge(
        &live,
        &saved,
        &Selection {
            bookmarks: true,
            ratings: true,
            edits: true,
            matches: true,
            wanted: true,
            preferences: true,
            guided: true,
            ..Default::default()
        },
    )?;
    assert_eq!(check("SELECT page FROM bookmarks WHERE comic_id=5")?, 1);
    assert_eq!(check("SELECT stars FROM series_ratings WHERE series_id=5")?, 1);
    assert_eq!(check("SELECT CAST(title AS INTEGER) FROM comics WHERE id=5")?, 1);
    Ok(())
}
