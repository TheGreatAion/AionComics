//! The window comes back the size and place you left it, or maximized if it was. Kept in a small
//! file in the app's data folder.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{PhysicalPosition, PhysicalSize, WebviewWindow, Window};

/// In screen pixels: the size and place as an ordinary window, even while maximized.
#[derive(Serialize, Deserialize, Clone, Copy, Default)]
struct Place {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    maximized: bool,
}

/// How much of the title strip must be on a screen for a saved place to be any use.
const STILL_SEEN: i32 = 80;
/// Maximizing moves the window a moment before it says it's maximized. A new size or place counts
/// once this long has gone by without that happening.
const SETTLE: Duration = Duration::from_millis(300);

#[derive(Default)]
struct Tracker {
    place: Place,
    known: bool,
    /// The latest size and place, until it's sure it isn't just the start of maximizing.
    fresh: Option<(Instant, i32, i32, u32, u32)>,
}

impl Tracker {
    fn settle(&mut self) {
        if let Some((_, x, y, width, height)) = self.fresh.take() {
            (self.place.x, self.place.y, self.place.width, self.place.height) = (x, y, width, height);
            self.known = true;
        }
    }
}

static NOW: Mutex<Option<Tracker>> = Mutex::new(None);

fn file(data_dir: &Path) -> PathBuf {
    data_dir.join("window.json")
}

/// Saved window placement translated into logical coordinates for `WebviewWindowBuilder` so the
/// native window can be shown immediately at its saved size/position before WebView2 finishes booting.
pub struct InitialPlacement {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub maximized: bool,
    phys: Place,
}

pub fn initial_placement(app: &tauri::AppHandle, data_dir: &Path) -> Option<InitialPlacement> {
    let p = std::fs::read(file(data_dir))
        .ok()
        .and_then(|b| serde_json::from_slice::<Place>(&b).ok())
        .filter(|p| p.width > 0 && p.height > 0)?;
    let monitors = app.available_monitors().unwrap_or_default();
    let monitor = monitors.iter().find(|m| {
        let (at, size) = (m.position(), m.size());
        p.x + p.width as i32 - STILL_SEEN > at.x
            && p.x + STILL_SEEN < at.x + size.width as i32
            && p.y >= at.y - STILL_SEEN
            && p.y + STILL_SEEN < at.y + size.height as i32
    })?;
    let scale = monitor.scale_factor().max(1.0);
    *NOW.lock().unwrap() = Some(Tracker { place: p, known: true, fresh: None });
    Some(InitialPlacement {
        x: p.x as f64 / scale,
        y: p.y as f64 / scale,
        width: p.width as f64 / scale,
        height: p.height as f64 / scale,
        maximized: p.maximized,
        phys: p,
    })
}

/// How big the window is the first time. A MacBook's screen can be smaller than that, and the
/// window's own buttons would end up under the menu bar.
pub fn first_size(app: &tauri::AppHandle) -> (f64, f64) {
    let (width, height) = (1400.0, 900.0);
    let screen = if cfg!(target_os = "macos") { app.primary_monitor().ok().flatten() } else { None };
    let Some(screen) = screen else { return (width, height) };
    let room = screen.work_area().size.to_logical::<f64>(screen.scale_factor());
    (width.min(room.width - 40.0), height.min(room.height - 40.0))
}

/// Fine-tune exact physical outer size on borderless Windows frames after creation, if needed.
pub fn settle_physical(window: &WebviewWindow, initial: &InitialPlacement) {
    if initial.maximized {
        return;
    }
    let p = initial.phys;
    let Ok(got) = window.outer_size() else { return };
    if got.width == p.width && got.height == p.height {
        return;
    }
    let (mut w, mut h) = (p.width as i64 - (got.width as i64 - p.width as i64), p.height as i64 - (got.height as i64 - p.height as i64));
    for _ in 0..3 {
        let _ = window.set_size(PhysicalSize::new(w.max(1) as u32, h.max(1) as u32));
        let Ok(got) = window.outer_size() else { break };
        let (off_w, off_h) = (got.width as i64 - p.width as i64, got.height as i64 - p.height as i64);
        if off_w == 0 && off_h == 0 {
            break;
        }
        (w, h) = (w - off_w, h - off_h);
    }
    let _ = window.set_position(PhysicalPosition::new(p.x, p.y));
}

/// The window moved or changed size. Full screen and minimized aren't places to come back to.
pub fn note(window: &Window) {
    if window.is_fullscreen().unwrap_or(false) || window.is_minimized().unwrap_or(false) {
        return;
    }
    let maximized = window.is_maximized().unwrap_or(false);
    let mut now = NOW.lock().unwrap();
    let t = now.get_or_insert_with(Tracker::default);
    t.place.maximized = maximized;
    if maximized {
        t.fresh = None;
        t.known = true;
        return;
    }
    if t.fresh.is_some_and(|f| f.0.elapsed() >= SETTLE) {
        t.settle();
    }
    if let (Ok(at), Ok(size)) = (window.outer_position(), window.outer_size()) {
        // Windows parks a minimized window far off the screen.
        if at.x > -30000 && size.width > 0 && size.height > 0 {
            t.fresh = Some((Instant::now(), at.x, at.y, size.width, size.height));
        }
    }
}

/// Whether the page has been told it's out of sight (see `rest`).
static RESTING: AtomicBool = AtomicBool::new(false);
/// Closed, but still running for other devices (see tray.rs).
static HIDDEN: AtomicBool = AtomicBool::new(false);

pub fn is_hidden() -> bool {
    HIDDEN.load(Ordering::SeqCst)
}

pub fn hidden(window: &Window, yes: bool) {
    HIDDEN.store(yes, Ordering::SeqCst);
    rest(window);
}

/// Minimized or hidden, the page is told it can't be seen, so it stops drawing, and WebView2 gives back the
/// memory held for what was on screen. Both are undone as the window comes back. Not while a clip
/// is being recorded for a report: a page out of sight can't have its picture taken.
pub fn rest(window: &Window) {
    let away = (is_hidden() || window.is_minimized().unwrap_or(false)) && !crate::reports::recording();
    if RESTING.swap(away, Ordering::SeqCst) == away {
        return;
    }
    #[cfg(windows)]
    if let Some(page) = tauri::Manager::get_webview_window(window, window.label()) {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL, ICoreWebView2_19,
        };
        use windows::core::Interface;
        let _ = page.with_webview(move |view| unsafe {
            let controller = view.controller();
            let _ = controller.SetIsVisible(!away);
            // Not in older versions of WebView2, where only the drawing stops.
            if let Ok(web) = controller.CoreWebView2().and_then(|w| w.cast::<ICoreWebView2_19>()) {
                let level = if away { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL };
                let _ = web.SetMemoryUsageTargetLevel(level);
            }
        });
    }
}

/// Keep the place for next time.
pub fn save(data_dir: &Path) {
    let mut now = NOW.lock().unwrap();
    let Some(t) = now.as_mut() else { return };
    t.settle();
    if !t.known {
        return;
    }
    if let Ok(json) = serde_json::to_vec(&t.place) {
        let _ = std::fs::write(file(data_dir), json);
    }
}
