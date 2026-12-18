//! Books whose files have gone, kept rather than forgotten. A file can vanish for lots of reasons
//! that aren't "I'm done with this book": the drive dropped out, it was moved in Explorer, it went
//! to the Recycle Bin and came back. So a missing book's whole row (its place, progress and
//! details) is set aside with its number, and everything kept about it under that number stays.
//! When a file turns up that's clearly the same book (same name and size, same size and date, or
//! the same fingerprint), it comes back under its old number with all of that. After 30 days, or
//! when you say so, it's forgotten for good.

use std::collections::HashMap;

use anyhow::Result;
use rusqlite::types::Value;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

/// How long a missing book is kept.
pub const KEEP_SECS: i64 = 30 * 86_400;

pub fn migrate(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS missing(
           id INTEGER PRIMARY KEY,
           row TEXT NOT NULL,
           rel_path TEXT NOT NULL,
           file_name TEXT NOT NULL,
           size INTEGER, mtime INTEGER, fp TEXT,
           series_id INTEGER,
           since INTEGER NOT NULL,
           reason TEXT NOT NULL
         );
         CREATE INDEX IF NOT EXISTS missing_size ON missing(size);
         CREATE TABLE IF NOT EXISTS missing_series(
           id INTEGER PRIMARY KEY,
           rel_path TEXT NOT NULL,
           row TEXT NOT NULL
         );",
    )?;
    if !conn.prepare("SELECT 1 FROM pragma_table_info('comics') WHERE name='fp'")?.exists([])? {
        conn.execute("ALTER TABLE comics ADD COLUMN fp TEXT", [])?;
    }
    Ok(())
}

/// A row as JSON, every column, so it can be put back exactly.
fn row_json(conn: &Connection, table: &str, id: i64) -> Result<Option<String>> {
    let mut st = conn.prepare(&format!("SELECT * FROM {table} WHERE id=?1"))?;
    let names: Vec<String> = st.column_names().map(str::to_string).collect();
    let row = st
        .query_row([id], |r| {
            let mut m = serde_json::Map::new();
            for (i, n) in names.iter().enumerate() {
                let v = match r.get::<_, Value>(i)? {
                    Value::Null | Value::Blob(_) => serde_json::Value::Null,
                    Value::Integer(n) => n.into(),
                    Value::Real(f) => f.into(),
                    Value::Text(s) => s.into(),
                };
                m.insert(n.clone(), v);
            }
            Ok(m)
        })
        .optional()?;
    Ok(row.map(|m| serde_json::Value::Object(m).to_string()))
}

/// Put a row back from its JSON, with some columns set anew.
fn insert_row(conn: &Connection, table: &str, json: &str, set: &[(&str, Value)]) -> Result<()> {
    let mut m: serde_json::Map<String, serde_json::Value> = serde_json::from_str(json)?;
    // Only columns the table still has.
    let have: Vec<String> = conn
        .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    m.retain(|k, _| have.contains(k));
    let mut cols: Vec<String> = Vec::new();
    let mut vals: Vec<Value> = Vec::new();
    for (k, v) in &m {
        if set.iter().any(|(c, _)| c == k) {
            continue;
        }
        cols.push(k.clone());
        vals.push(match v {
            serde_json::Value::Null => Value::Null,
            serde_json::Value::Bool(b) => Value::Integer(*b as i64),
            serde_json::Value::Number(n) => n.as_i64().map(Value::Integer).unwrap_or_else(|| Value::Real(n.as_f64().unwrap_or(0.0))),
            serde_json::Value::String(s) => Value::Text(s.clone()),
            other => Value::Text(other.to_string()),
        });
    }
    for (c, v) in set {
        cols.push(c.to_string());
        vals.push(v.clone());
    }
    let marks = (1..=cols.len()).map(|i| format!("?{i}")).collect::<Vec<_>>().join(",");
    conn.execute(&format!("INSERT INTO {table}({}) VALUES({marks})", cols.join(",")), rusqlite::params_from_iter(vals))?;
    Ok(())
}

/// Set these books aside as missing (`reason`: "gone" when their files vanished, "deleted" when you
/// deleted them here), and take them out of the library. A series left with no books is set aside
/// too, so it comes back as it was.
pub fn set_aside(conn: &Connection, ids: &[i64], reason: &str, now: i64) -> Result<()> {
    let mut series = Vec::new();
    for id in ids {
        let Some(row) = row_json(conn, "comics", *id)? else { continue };
        let (rel, name, size, mtime, fp, sid): (String, String, Option<i64>, Option<i64>, Option<String>, i64) = conn.query_row(
            "SELECT rel_path, file_name, size, mtime, fp, series_id FROM comics WHERE id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )?;
        conn.execute(
            "INSERT OR REPLACE INTO missing(id, row, rel_path, file_name, size, mtime, fp, series_id, since, reason)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![id, row, rel, name, size, mtime, fp, sid, now, reason],
        )?;
        conn.execute("DELETE FROM comics WHERE id=?1", [id])?;
        if !series.contains(&sid) {
            series.push(sid);
        }
    }
    for sid in series {
        let empty: bool = conn.query_row("SELECT NOT EXISTS(SELECT 1 FROM comics WHERE series_id=?1)", [sid], |r| r.get(0))?;
        if !empty {
            continue;
        }
        if let Some(row) = row_json(conn, "series", sid)? {
            let rel: String = conn.query_row("SELECT rel_path FROM series WHERE id=?1", [sid], |r| r.get(0))?;
            conn.execute("INSERT OR REPLACE INTO missing_series(id, rel_path, row) VALUES(?1, ?2, ?3)", params![sid, rel, row])?;
        }
        conn.execute("DELETE FROM series WHERE id=?1", [sid])?;
    }
    Ok(())
}

/// One missing book, for matching a file that turns up.
pub struct Candidate {
    pub id: i64,
    pub file_name: String,
    pub mtime: i64,
    pub fp: Option<String>,
}

/// Missing books by size.
pub fn candidates(conn: &Connection) -> Result<HashMap<i64, Vec<Candidate>>> {
    let mut out: HashMap<i64, Vec<Candidate>> = HashMap::new();
    let mut st = conn.prepare("SELECT id, file_name, COALESCE(size, 0), COALESCE(mtime, 0), fp FROM missing WHERE reason!='ignored'")?;
    let rows = st.query_map([], |r| Ok((r.get::<_, i64>(2)?, Candidate { id: r.get(0)?, file_name: r.get(1)?, mtime: r.get(3)?, fp: r.get(4)? })))?;
    for row in rows {
        let (size, c) = row?;
        out.entry(size).or_default().push(c);
    }
    Ok(out)
}

/// Which missing book a file that's just turned up is, if exactly one could be: the same name, or
/// for a book of any size the same date, or else the same fingerprint (`fp` works it out, only
/// when needed). Two that could both be it are left alone, never guessed between.
pub fn which(cands: &[Candidate], name: &str, mtime: i64, fp: &mut dyn FnMut() -> Option<String>) -> Option<i64> {
    let one = |v: Vec<&Candidate>| (v.len() == 1).then(|| v[0].id);
    if let Some(id) = one(cands.iter().filter(|c| c.file_name == name).collect()) {
        return Some(id);
    }
    if let Some(id) = one(cands.iter().filter(|c| c.mtime == mtime && mtime != 0).collect()) {
        return Some(id);
    }
    if cands.iter().any(|c| c.fp.is_some()) {
        let f = fp()?;
        return one(cands.iter().filter(|c| c.fp.as_deref() == Some(f.as_str())).collect());
    }
    None
}

/// A series coming back: its old row, under its old number, before the scan files books into it.
pub fn series_back(conn: &Connection, rel: &str, collection_id: i64) -> Result<()> {
    let row: Option<(i64, String)> =
        conn.query_row("SELECT id, row FROM missing_series WHERE rel_path=?1", [rel], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    if let Some((id, row)) = row {
        let free: bool = conn.query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM series WHERE id=?1 OR rel_path=?2)",
            params![id, rel],
            |r| r.get(0),
        )?;
        if free {
            insert_row(conn, "series", &row, &[("collection_id", Value::Integer(collection_id))])?;
        }
        conn.execute("DELETE FROM missing_series WHERE id=?1", [id])?;
    }
    Ok(())
}

/// A book coming back: its old row, under its old number, at its new place in `series_id`.
pub fn book_back(conn: &Connection, id: i64, rel: &str, series_id: i64) -> Result<()> {
    let row: String = conn.query_row("SELECT row FROM missing WHERE id=?1", [id], |r| r.get(0))?;
    insert_row(
        conn,
        "comics",
        &row,
        &[("rel_path", Value::Text(rel.to_string())), ("series_id", Value::Integer(series_id)), ("seen", Value::Integer(1))],
    )?;
    conn.execute("DELETE FROM missing WHERE id=?1", [id])?;
    Ok(())
}

/// Forget missing books for good: their rows, and everything kept about them except your reading
/// history.
pub fn forget(conn: &Connection, ids: &[i64]) -> Result<()> {
    for id in ids {
        conn.execute("DELETE FROM missing WHERE id=?1", [id])?;
    }
    conn.execute("DELETE FROM missing_series WHERE id NOT IN (SELECT series_id FROM missing WHERE series_id IS NOT NULL)", [])?;
    crate::removal::clear_leftovers(conn)?;
    Ok(())
}

/// Forget what's been missing longer than it's kept.
pub fn expire(conn: &Connection, now: i64) -> Result<usize> {
    let old: Vec<i64> = conn
        .prepare("SELECT id FROM missing WHERE reason!='ignored' AND since < ?1")?
        .query_map([now - KEEP_SECS], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    if old.is_empty() {
        return Ok(0);
    }
    forget(conn, &old)?;
    Ok(old.len())
}

/// Missing books as Settings lists them, newest first.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Missing {
    pub id: i64,
    pub label: String,
    pub series: String,
    pub rel_path: String,
    pub since: i64,
    pub until: i64,
    /// "gone" or "deleted".
    pub reason: String,
}

pub fn list(conn: &Connection) -> Result<Vec<Missing>> {
    let mut st = conn.prepare(
        "SELECT id, row, rel_path, since, reason FROM missing WHERE reason!='ignored' ORDER BY since DESC, rel_path COLLATE NOCASE",
    )?;
    let rows = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?, r.get::<_, String>(4)?)))?;
    let mut out = Vec::new();
    for row in rows {
        let (id, json, rel, since, reason) = row?;
        let v: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
        let label = v["label"].as_str().filter(|s| !s.is_empty()).map(str::to_string).unwrap_or_else(|| {
            std::path::Path::new(&rel).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
        });
        let parts: Vec<&str> = rel.split('/').collect();
        let series = parts[..parts.len().saturating_sub(1)].join(" › ");
        // "#1" on its own says nothing here: "Batman #1".
        let label = match parts.len().checked_sub(2).map(|i| parts[i]) {
            Some(name) if label.chars().count() <= 12 && !label.to_lowercase().contains(&name.to_lowercase()) => format!("{name} {label}"),
            _ => label,
        };
        out.push(Missing { id, label, series, rel_path: rel, since, until: since + KEEP_SECS, reason });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(name: &str) -> (std::path::PathBuf, std::path::PathBuf, Connection) {
        let base = std::env::temp_dir().join(format!("aion-missing-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("Comics");
        for f in ["DC/Saga/Saga 001.cbz", "DC/Saga/Saga 002.cbz", "DC/Maus/Maus.cbz", "DC/Thor/Thor 001.cbz"] {
            std::fs::create_dir_all(root.join(f).parent().unwrap()).unwrap();
            std::fs::write(root.join(f), format!("PK {f}")).unwrap();
        }
        let mut conn = crate::db::open(&base.join("t.db")).unwrap();
        crate::scan::scan(&mut conn, &root).unwrap();
        (base, root, conn)
    }
    fn id_of(c: &Connection, file: &str) -> Option<i64> {
        c.query_row("SELECT id FROM comics WHERE file_name=?1", [file], |r| r.get(0)).optional().unwrap()
    }

    #[test]
    fn a_book_that_comes_back_keeps_everything() {
        let (base, root, mut conn) = setup("back");
        let id = id_of(&conn, "Saga 002.cbz").unwrap();
        let maus = id_of(&conn, "Maus.cbz").unwrap();
        let maus_series: i64 = conn.query_row("SELECT series_id FROM comics WHERE id=?1", [maus], |r| r.get(0)).unwrap();
        conn.execute("UPDATE comics SET current_page=17, label='The War' WHERE id=?1", [id]).unwrap();
        conn.execute("INSERT INTO bookmarks(comic_id, page, created_at) VALUES(?1, 5, 1)", [id]).unwrap();
        conn.execute("INSERT INTO want_series(series_id, at) VALUES(?1, 1)", [maus_series]).unwrap();
        // Saga 002 moved away, Maus (a whole series) deleted.
        let away = base.join("away");
        std::fs::create_dir_all(&away).unwrap();
        std::fs::rename(root.join("DC/Saga/Saga 002.cbz"), away.join("Saga 002.cbz")).unwrap();
        std::fs::rename(root.join("DC/Maus/Maus.cbz"), away.join("Maus.cbz")).unwrap();
        crate::scan::scan(&mut conn, &root).unwrap();
        assert!(id_of(&conn, "Saga 002.cbz").is_none(), "gone from the library");
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM missing", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 2);
        let marks: i64 = conn.query_row("SELECT COUNT(*) FROM bookmarks WHERE comic_id=?1", [id], |r| r.get(0)).unwrap();
        assert_eq!(marks, 1, "its bookmark is kept while it's missing");
        // Back, under another name and in another folder: known by its size and fingerprint.
        conn.execute("UPDATE missing SET fp=?2 WHERE id=?1", params![id, crate::files::fingerprint(&away.join("Saga 002.cbz")).unwrap()]).unwrap();
        std::fs::rename(away.join("Saga 002.cbz"), root.join("DC/Saga/Saga #2.cbz")).unwrap();
        std::fs::rename(away.join("Maus.cbz"), root.join("DC/Maus/Maus.cbz")).unwrap();
        crate::scan::scan(&mut conn, &root).unwrap();
        assert_eq!(id_of(&conn, "Saga #2.cbz"), Some(id), "the same number");
        let (page, label): (i64, String) = conn.query_row("SELECT current_page, label FROM comics WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((page, label.as_str()), (17, "The War"));
        assert_eq!(id_of(&conn, "Maus.cbz"), Some(maus));
        let s: i64 = conn.query_row("SELECT series_id FROM comics WHERE id=?1", [maus], |r| r.get(0)).unwrap();
        assert_eq!(s, maus_series, "its series comes back under its old number");
        let wanted: i64 = conn.query_row("SELECT COUNT(*) FROM want_series WHERE series_id=?1", [s], |r| r.get(0)).unwrap();
        assert_eq!(wanted, 1, "and is still on Want to read");
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM missing", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn forgotten_after_thirty_days() {
        let (base, root, mut conn) = setup("expire");
        let id = id_of(&conn, "Thor 001.cbz").unwrap();
        conn.execute("INSERT INTO bookmarks(comic_id, page, created_at) VALUES(?1, 5, 1)", [id]).unwrap();
        std::fs::remove_file(root.join("DC/Thor/Thor 001.cbz")).unwrap();
        crate::scan::scan(&mut conn, &root).unwrap();
        assert_eq!(expire(&conn, crate::scan::now()).unwrap(), 0);
        assert_eq!(expire(&conn, crate::scan::now() + KEEP_SECS + 1).unwrap(), 1);
        let marks: i64 = conn.query_row("SELECT COUNT(*) FROM bookmarks WHERE comic_id=?1", [id], |r| r.get(0)).unwrap();
        assert_eq!(marks, 0);
        // A new series never takes a missing one's number.
        let before: i64 = conn.query_row("SELECT MAX(id) FROM series", [], |r| r.get(0)).unwrap();
        std::fs::create_dir_all(root.join("DC/Hulk")).unwrap();
        std::fs::write(root.join("DC/Hulk/Hulk 001.cbz"), b"PK hulk").unwrap();
        crate::scan::scan(&mut conn, &root).unwrap();
        let hulk: i64 = conn.query_row("SELECT series_id FROM comics WHERE file_name='Hulk 001.cbz'", [], |r| r.get(0)).unwrap();
        assert!(hulk > before);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn two_lookalikes_are_never_guessed_between() {
        let c = |id, name: &str, mtime| Candidate { id, file_name: name.into(), mtime, fp: None };
        let cands = [c(1, "a.cbz", 5), c(2, "b.cbz", 5)];
        assert_eq!(which(&cands, "a.cbz", 9, &mut || None), Some(1));
        assert_eq!(which(&cands, "c.cbz", 5, &mut || None), None, "same date for both");
        assert_eq!(which(&cands[..1], "c.cbz", 5, &mut || None), Some(1));
    }
}
