//! The page each book was left on, kept as a picture, so it can still be shown while the drive
//! the book is on is away (see away.rs).

use crate::{archive, db, panels, panelmodel, AppState, CmdResult, Shared, PANELS_VERSION};
use serde::Serialize;
use std::path::{Path, PathBuf};

/// How many books' pages are kept, the ones left last.
const KEEP: usize = 40;
/// A panel is shown alone when it's this wide in the kept picture, and no more of the page than this.
const PANEL_WIDE: f32 = 560.0;
const PANEL_MOST: f32 = 0.8;
/// A page taller than this for its width is a strip.
const STRIP: f32 = 2.2;

pub(crate) fn dir(thumbs: &Path) -> PathBuf {
    thumbs.join("held")
}

fn file(thumbs: &Path, id: i64, page: usize) -> PathBuf {
    dir(thumbs).join(format!("{id}-{page}.jpg"))
}

/// The page a book is on, when it's been started and not finished.
fn left_on(state: &AppState, id: i64) -> Option<usize> {
    let c = db::card_by_id(&state.read(), id).ok()?;
    (!c.read && c.current_page > 0).then_some(c.current_page as usize)
}

fn store(thumbs: &Path, id: i64, page: usize, bytes: &[u8]) -> anyhow::Result<()> {
    let kept = archive::make_held_page(bytes)?;
    std::fs::create_dir_all(dir(thumbs))?;
    std::fs::write(file(thumbs, id, page), kept)?;
    // Only the page it's on now.
    let (prefix, own) = (format!("{id}-"), format!("{id}-{page}.jpg"));
    let mut all = Vec::new();
    for e in std::fs::read_dir(dir(thumbs))?.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with(&prefix) && name != own {
            let _ = std::fs::remove_file(e.path());
        } else if let Ok(at) = e.metadata().and_then(|m| m.modified()) {
            all.push((at, e.path()));
        }
    }
    all.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, old) in all.into_iter().skip(KEEP) {
        let _ = std::fs::remove_file(old);
    }
    Ok(())
}

/// As a book closes, before its pages are let go: keep the one it's left on.
pub(crate) fn keep(state: &Shared, id: i64) {
    if id < 0 {
        return;
    }
    let Some(page) = left_on(state, id) else { return };
    if file(&state.thumbs_dir, id, page).exists() {
        return;
    }
    let ready = state.archives.page_in_ram(id, page);
    let state = state.clone();
    std::thread::spawn(move || {
        if let Some(bytes) = ready.or_else(|| read(&state, id, page)) {
            let _ = store(&state.thumbs_dir, id, page, &bytes);
        }
    });
}

fn read(state: &AppState, id: i64, page: usize) -> Option<Vec<u8>> {
    if state.away.is_away() {
        return None;
    }
    let (path, _) = state.comic_path(id).ok()?;
    state.archives.page_if_ready(id, &path, page).ok()?
}

/// The books you're in the middle of that have no page kept yet, one at a time.
pub(crate) fn fill(state: &Shared, ids: impl IntoIterator<Item = i64>) {
    for id in ids.into_iter().take(KEEP) {
        if state.away.is_away() {
            return;
        }
        if let Some(page) = left_on(state, id)
            && !file(&state.thumbs_dir, id, page).exists()
            && let Some(bytes) = read(state, id, page)
        {
            let _ = store(&state.thumbs_dir, id, page, &bytes);
        }
    }
}

pub(crate) fn picture(state: &AppState, id: i64, page: usize) -> anyhow::Result<Vec<u8>> {
    Ok(std::fs::read(file(&state.thumbs_dir, id, page))?)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Held {
    series: String,
    label: String,
    page_count: Option<i64>,
    /// The page it opens on.
    page: usize,
    /// The page there's a picture of: that one, or the one before it. None: its cover stands in.
    shown: Option<usize>,
    size: Option<(u32, u32)>,
    /// The part of that page to show until the drive is back. None: all of it.
    panel: Option<panels::Panel>,
}

/// What to show for a book that can't be opened until the drive is back.
#[tauri::command(async)]
pub(crate) fn held_page(state: tauri::State<Shared>, id: i64) -> CmdResult<Held> {
    let conn = state.read();
    let c = db::card_by_id(&conn, id).map_err(crate::err)?;
    let page = if c.read { 0 } else { c.current_page.max(0) as usize };
    let spot = db::guided_spot(&conn, id).ok().flatten();
    let rtl = db::reading_facts(&conn, id).is_ok_and(|f| db::reads_as(f.said.as_deref(), f.tall == Some(true), c.is_manga).0);
    drop(conn);
    let mut held = Held { series: c.series_name.trim().to_string(), label: c.label.clone(), page_count: c.num_pages, page, shown: None, size: None, panel: None };
    // The drive can go while you're reading: a page that was on screen may still be in memory.
    for p in [page, page.saturating_sub(1)] {
        if p == 0 {
            break;
        }
        let bytes = picture(&state, id, p).ok().or_else(|| {
            let ram = state.archives.page_in_ram(id, p)?;
            store(&state.thumbs_dir, id, p, &ram).ok()?;
            picture(&state, id, p).ok()
        });
        let Some(bytes) = bytes else { continue };
        let Ok(size) = archive::page_size(&bytes) else { continue };
        held.shown = Some(p);
        held.size = Some(size);
        let found = found_panels(&state, id, p as i64, &bytes);
        let stop = spot.filter(|s| s.page == p as i64 && s.panel >= 0).map(|s| s.panel as usize);
        held.panel = pick(if rtl { panels::reorder(found, true) } else { found }, stop, size);
        break;
    }
    Ok(held)
}

/// The page's panels as already known, or found in the kept picture.
fn found_panels(state: &AppState, id: i64, page: i64, bytes: &[u8]) -> Vec<panels::Panel> {
    let conn = state.read();
    let kept = [
        db::user_panels(&conn, id, page),
        db::model_panels(&conn, id, page, panelmodel::ML_PANELS_VERSION),
        db::cached_panels(&conn, id, page, false, PANELS_VERSION),
    ];
    drop(conn);
    let kept = kept.into_iter().find_map(|k| k.ok().flatten()).and_then(|j| serde_json::from_str(&j).ok());
    kept.unwrap_or_else(|| panels::detect(bytes, false).unwrap_or_default())
}

/// The panel Guided View was left on, or the page's largest, when one alone makes a picture.
fn pick(found: Vec<panels::Panel>, stop: Option<usize>, (w, h): (u32, u32)) -> Option<panels::Panel> {
    let (w, h) = (w as f32, h as f32);
    if h / w > STRIP {
        return Some(panels::Panel { x: 0.0, y: 0.0, w: 1.0, h: (w / h * 0.7).min(1.0), poly: None });
    }
    let fits = |p: &panels::Panel| p.w * w >= PANEL_WIDE && p.w * p.h <= PANEL_MOST;
    stop.and_then(|s| found.get(s).cloned())
        .filter(|p| fits(p))
        .or_else(|| found.into_iter().filter(|p| fits(p)).max_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel(x: f32, y: f32, w: f32, h: f32) -> panels::Panel {
        panels::Panel { x, y, w, h, poly: None }
    }

    #[test]
    fn the_panel_shown_is_the_one_left_on_or_the_largest() {
        let page = (1100, 1600);
        let all = vec![panel(0.0, 0.0, 1.0, 0.3), panel(0.0, 0.3, 0.3, 0.3), panel(0.0, 0.6, 1.0, 0.4)];
        assert_eq!(pick(all.clone(), Some(0), page).unwrap().h, 0.3);
        assert_eq!(pick(all.clone(), None, page).unwrap().y, 0.6);
        // Too small to fill the screen with: the largest instead.
        assert_eq!(pick(all.clone(), Some(1), page).unwrap().y, 0.6);
        assert_eq!(pick(all, Some(9), page).unwrap().y, 0.6);
        // One panel that's the whole page is the whole page.
        assert!(pick(vec![panel(0.0, 0.0, 1.0, 1.0)], None, page).is_none());
        assert!(pick(vec![], None, page).is_none());
        // A strip shows its top.
        assert_eq!(pick(vec![], None, (800, 8000)).unwrap().y, 0.0);
    }

    #[test]
    fn only_the_page_a_book_is_on_is_kept() {
        let thumbs = std::env::temp_dir().join(format!("aion-held-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&thumbs);
        let mut page = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut page).encode_image(&image::RgbImage::new(900, 2400)).unwrap();
        store(&thumbs, 7, 3, &page).unwrap();
        store(&thumbs, 71, 3, &page).unwrap();
        store(&thumbs, 7, 4, &page).unwrap();
        assert!(!file(&thumbs, 7, 3).exists() && file(&thumbs, 7, 4).exists() && file(&thumbs, 71, 3).exists());
        let size = archive::page_size(&std::fs::read(file(&thumbs, 7, 4)).unwrap()).unwrap();
        assert_eq!(size, (900, 2400), "strips keep their width");
        for id in 100..100 + KEEP as i64 + 5 {
            store(&thumbs, id, 1, &page).unwrap();
        }
        assert_eq!(std::fs::read_dir(dir(&thumbs)).unwrap().count(), KEEP);
        std::fs::remove_dir_all(&thumbs).unwrap();
    }
}
