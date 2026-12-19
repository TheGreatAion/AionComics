use super::*;
use serde::Deserialize;
use std::collections::HashSet;

#[derive(Default, Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    pub books: i64,
    pub read: i64,
    pub bookmarks: i64,
    pub ratings: i64,
    pub matched: i64,
    pub edits: i64,
    pub panels: i64,
    pub wanted: i64,
}

pub fn counts(c: &Connection) -> Result<Counts> {
    Ok(c.query_row(
        "SELECT count(*),count(*) FILTER(WHERE read=1),
        (SELECT count(*) FROM bookmarks),(SELECT count(*) FROM ratings)+(SELECT count(*) FROM series_ratings),
        (SELECT count(*) FROM meta_layer WHERE source='cv'),(SELECT count(*) FROM meta_layer WHERE source='user'),
        (SELECT count(*) FROM user_panels),(SELECT count(*) FROM want_books)+(SELECT count(*) FROM want_series) FROM comics",
        [],
        |r| {
            Ok(Counts {
                books: r.get(0)?,
                read: r.get(1)?,
                bookmarks: r.get(2)?,
                ratings: r.get(3)?,
                matched: r.get(4)?,
                edits: r.get(5)?,
                panels: r.get(6)?,
                wanted: r.get(7)?,
            })
        },
    )?)
}

#[derive(Default, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Details {
    pub reason: String,
    pub label: String,
    pub pinned: bool,
    pub counts: Option<Counts>,
    pub verified_at: Option<i64>,
    #[serde(default)]
    pub failed: bool,
}

// Damaged labels must neither hide a usable snapshot nor expose it to rotation.
pub fn unreadable() -> Details {
    Details { reason: "Backup details unavailable".into(), pinned: true, ..Default::default() }
}

pub fn read(path: &Path) -> Result<Details> {
    match fs::read(path.with_extension("json")) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Details::default()),
        Err(e) => Err(e.into()),
    }
}

pub fn write(path: &Path, info: &Details) -> Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    serde_json::to_writer(&mut tmp, info)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path.with_extension("json"))?;
    Ok(())
}

pub fn edit(data: &Path, name: &str, label: String, pinned: bool) -> Result<()> {
    let _guard = WRITER.lock().unwrap();
    let path = local(data, name)?;
    let mut info = read(&path).unwrap_or_else(|_| unreadable());
    ensure!(label.chars().count() <= 100, "Choose a shorter name.");
    info.label = label.trim().to_owned();
    info.pinned = pinned;
    write(&path, &info)
}

pub fn checked(data: &Path, name: &str, counts: Option<Counts>) -> Result<()> {
    let _guard = WRITER.lock().unwrap();
    let path = local(data, name)?;
    let mut info = read(&path).unwrap_or_else(|_| unreadable());
    info.failed = counts.is_none();
    info.verified_at = counts.as_ref().map(|_| crate::scan::now());
    info.counts = counts;
    write(&path, &info)
}

// Input is newest first. Zero selects calendar rotation. Keep a short undo
// history even if several changes were made in the same day.
pub fn retained(backups: &[Backup], limit: usize) -> HashSet<i64> {
    let mut result = HashSet::new();
    let (mut days, mut weeks, mut months) = (HashSet::new(), HashSet::new(), HashSet::new());
    let mut recent = 0;
    for b in backups {
        let t = b.made_at;
        if b.details.pinned || b.details.failed {
            result.insert(t);
            continue;
        }
        recent += 1;
        if limit != 0 {
            if recent <= limit {
                result.insert(t);
            }
            continue;
        }
        let day = t.div_euclid(86400);
        let week = (day + 3).div_euclid(7);
        let (y, m, _) = crate::stats::civil_from_days(day);
        let daily = days.len() < 7 && days.insert(day);
        let weekly = days.len() == 7 && !days.contains(&day) && weeks.len() < 4 && weeks.insert(week);
        let monthly = weeks.len() == 4 && !weeks.contains(&week) && months.len() < 6 && months.insert((y, m));
        if recent <= 7 || daily || weekly || monthly {
            result.insert(t);
        }
    }
    result
}

#[test]
fn pin_survives_rotation_and_damaged_labels_fail_safe() -> Result<()> {
    let home = tempfile::tempdir()?;
    let data = home.path();
    let c = db::open(&data.join("library.db"))?;
    db::set_setting(&c, "backups_keep", "1")?;
    let folder = dir(data);
    let first = create(&c, &folder, 100, "Automatic")?;
    edit(data, &first.name, "Before the move".into(), true)?;
    make(&c, &folder, 101)?;
    let all = list(&folder)?;
    assert_eq!(all.len(), 2);
    assert_eq!(all[1].details.label, "Before the move");
    assert_eq!(all[1].details.reason, "Automatic");
    fs::write(folder.join(&first.name).with_extension("json"), "{")?;
    make(&c, &folder, 102)?;
    assert!(list(&folder)?[1].details.pinned);
    edit(data, &first.name, String::new(), false)?;
    prune(&folder, 1)?;
    assert_eq!(list(&folder)?.len(), 1);
    Ok(())
}

#[test]
fn calendar_keeps_history_and_pins() {
    let mut all: Vec<_> =
        (0..400).rev().map(|d| Backup { name: String::new(), made_at: d * 86400, size: 1, details: Details::default() }).collect();
    all.last_mut().unwrap().details.pinned = true;
    let kept = retained(&all, 0);
    assert_eq!(kept.len(), 18);
    assert!(kept.contains(&0));
    assert_eq!(retained(&all, 7).len(), 8);
}
