//! The window's shape and the light on its edge. Windows rounds a window's corners by one fixed
//! amount, so the app cuts rounder ones itself. The page stays an ordinary solid one: the lit line,
//! its glow and the shadow are drawn around it by four thin windows that let the mouse through. An
//! invisible ring just outside takes over from the window's own border for resizing.
//!
//! Maximized, snapped to a side or full screen, it's an ordinary square window with none of this;
//! maximized, the page draws the light falling inward itself (WindowEdge.svelte).
//!
//! Windows moves only the app's own window as it's minimized, restored or maximized, so the thin
//! windows stay away until it has landed. The page draws a plain line that travels with it meanwhile;
//! theirs starts out as the same line, and the light comes up from there.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, s, w};

// All in pixels at 100% scaling.
const RADIUS: f32 = 34.0;
/// The window is cut half a pixel inside its outline: as little as the line can cover, so that the
/// page's own line isn't lost with it.
const CUT: f32 = -0.5;
/// How far the shadow reaches past the window.
const OUT: f32 = 44.0;
/// How far in the light can reach along the top and bottom.
const DEEP: f32 = 60.0;

/// How the edge looks on a page. A light is how soft it is, and how strong.
struct Look {
    /// The gray of the page under the line.
    base: f32,
    line: f32,
    /// How strong the page's own line is (WindowEdge.svelte), as wide as this one and right under it.
    under: f32,
    /// How lit the line is along the top and along the bottom, in the middle and at the ends.
    top: (f32, f32),
    bottom: (f32, f32),
    /// What's left of the light down the sides, and how far in it reaches there.
    dim: f32,
    side: f32,
    /// The light falling inward, the shade under it, and the light spilling out.
    inner: &'static [(f32, f32)],
    shade: &'static [(f32, f32)],
    spill: &'static [(f32, f32)],
    shadow: (f32, f32),
}

static DARK: Look = Look {
    base: 20.0,
    line: 1.6,
    under: 0.42,
    top: (0.62, 0.46),
    bottom: (0.5, 0.38),
    dim: 0.28,
    side: 30.0,
    inner: &[(3.0, 0.22), (10.0, 0.1), (26.0, 0.05)],
    shade: &[],
    spill: &[(10.0, 0.08), (26.0, 0.04)],
    shadow: (40.0, 0.5),
};
/// White light hardly shows on cream, so it's stronger there, and the page beside it a little darker.
static PAPER: Look = Look {
    base: 229.0,
    line: 2.6,
    under: 1.0,
    top: (1.0, 1.0),
    bottom: (1.0, 1.0),
    dim: 0.8,
    side: 60.0,
    inner: &[(8.0, 1.3), (16.0, 0.6)],
    shade: &[(56.0, 0.34)],
    spill: &[(7.0, 0.9), (18.0, 0.4)],
    shadow: (40.0, 0.6),
};
/// The gray of the shade.
const INK: f32 = 24.0;
/// How wide the ring for resizing is, and how far from a corner it still pulls both ways.
const GRIP: f32 = 8.0;
const CORNER: f32 = 30.0;

/// Whether the page is Paper rather than dark.
static LIGHT: AtomicBool = AtomicBool::new(false);
const REDRAW: u32 = WM_APP + 0x3e1;
const SHOW: usize = 0x3e2;
const FADE: usize = 0x3e4;
/// How long Windows takes to move a window back into place, and how long the light then takes to come up.
const LANDING: u32 = 220;
const RISE: Duration = Duration::from_millis(130);
const SUBCLASS: usize = 0x3e3;

/// The window's shape, for the page: square, rounded with the light around it, or maximized.
static SHAPE: AtomicU8 = AtomicU8::new(PLAIN);
const PLAIN: u8 = 0;
const ROUND: u8 = 1;
const FULL: u8 = 2;

pub fn shape() -> &'static str {
    match SHAPE.load(Ordering::Relaxed) {
        ROUND => "round",
        FULL => "full",
        _ => "plain",
    }
}

struct Edge {
    strips: [HWND; 4],
    grip: HWND,
    shown: bool,
    /// Coming back from minimized or maximized: the strips wait for Windows' own animation, and a
    /// timer says when it's over.
    waiting: bool,
    timed: bool,
    /// The strips' pictures while their glow fades in, and since when.
    rising: Option<(Instant, Vec<Picture>)>,
    /// The place and scale last drawn for.
    at: RECT,
    dpi: u32,
}

/// Rounds the app's window and lights its edge. On the thread that made the window.
pub fn attach(main: HWND) {
    unsafe {
        let instance = GetModuleHandleW(None).ok().map(|h| h.into());
        let class = |name: PCWSTR, proc: WNDPROC| {
            RegisterClassExW(&WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: proc,
                hInstance: instance.unwrap_or_default(),
                lpszClassName: name,
                ..Default::default()
            });
        };
        class(w!("AionEdge"), Some(strip_proc));
        class(w!("AionGrip"), Some(grip_proc));
        let make = |name: PCWSTR, ex: WINDOW_EX_STYLE| {
            CreateWindowExW(ex | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, name, PCWSTR::null(), WS_POPUP, 0, 0, 0, 0, Some(main), None, instance, None)
        };
        let mut strips = [HWND::default(); 4];
        for s in &mut strips {
            let Ok(h) = make(w!("AionEdge"), WS_EX_LAYERED | WS_EX_TRANSPARENT) else { return };
            *s = h;
        }
        // Nothing to draw, so it holds no picture; the mouse still finds it.
        let Ok(grip) = make(w!("AionGrip"), WS_EX_NOREDIRECTIONBITMAP) else { return };
        let edge = Box::new(Edge { strips, grip, shown: false, waiting: false, timed: false, rising: None, at: RECT::default(), dpi: 0 });
        let edge = Box::into_raw(edge);
        if !SetWindowSubclass(main, Some(main_proc), SUBCLASS, edge as usize).as_bool() {
            drop(Box::from_raw(edge));
            return;
        }
        update(main, &mut *edge, false);
    }
}

/// The page switched between dark and Paper.
pub fn set_light(main: HWND, light: bool) {
    if LIGHT.swap(light, Ordering::Relaxed) != light {
        unsafe {
            let _ = PostMessageW(Some(main), REDRAW, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe extern "system" fn main_proc(main: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, data: usize) -> LRESULT {
    unsafe {
        let edge = data as *mut Edge;
        match msg {
            WM_NCDESTROY => {
                let done = DefSubclassProc(main, msg, wp, lp);
                drop(Box::from_raw(edge));
                return done;
            }
            // Only full screen takes the sizing frame off the window. From maximized, the window library
            // would still leave the taskbar its room there, with a border of Windows' own in it.
            WM_NCCALCSIZE if GetWindowLongW(main, GWL_STYLE) as u32 & WS_THICKFRAME.0 == 0 => return LRESULT(0),
            // And back to maximized, it would stay as large as the screen.
            WM_STYLECHANGED if wp.0 as i32 == GWL_STYLE.0 => {
                let style = &*(lp.0 as *const STYLESTRUCT);
                let done = DefSubclassProc(main, msg, wp, lp);
                if style.styleOld & WS_THICKFRAME.0 == 0 && style.styleNew & WS_THICKFRAME.0 != 0 && style.styleNew & WS_MAXIMIZE.0 != 0 {
                    fit_maximized(main);
                }
                return done;
            }
            WM_WINDOWPOSCHANGED => {
                let done = DefSubclassProc(main, msg, wp, lp);
                update(main, &mut *edge, false);
                return done;
            }
            WM_TIMER if wp.0 == SHOW => {
                let edge = &mut *edge;
                let _ = KillTimer(Some(main), SHOW);
                if std::mem::take(&mut edge.timed) {
                    edge.waiting = false;
                    edge.rising = Some((Instant::now(), Vec::new()));
                    update(main, edge, true);
                    SetTimer(Some(main), FADE, 10, None);
                }
                return LRESULT(0);
            }
            WM_TIMER if wp.0 == FADE => {
                let edge = &mut *edge;
                let mut done = true;
                if let Some((since, pictures)) = &mut edge.rising {
                    let t = since.elapsed().as_secs_f32() / RISE.as_secs_f32();
                    done = t >= 1.0;
                    for (strip, picture) in edge.strips.iter().zip(pictures) {
                        picture.glow(t.min(1.0));
                        picture.show(*strip, None);
                    }
                }
                if done {
                    let _ = KillTimer(Some(main), FADE);
                    edge.rising = None;
                }
                return LRESULT(0);
            }
            REDRAW => {
                update(main, &mut *edge, true);
                return LRESULT(0);
            }
            _ => {}
        }
        DefSubclassProc(main, msg, wp, lp)
    }
}

/// Windows shows a window's own windows again as soon as it starts coming back from minimized.
fn shown_too_soon(msg: u32, lp: LPARAM) -> bool {
    msg == WM_SHOWWINDOW && lp.0 == SW_PARENTOPENING.0 as isize
}

unsafe extern "system" fn strip_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if shown_too_soon(msg, lp) {
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(h, msg, wp, lp) }
}

/// The ring says which edge the mouse is over, and hands the pull to the window itself.
unsafe extern "system" fn grip_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if shown_too_soon(msg, lp) {
        return LRESULT(0);
    }
    unsafe {
        match msg {
            WM_NCHITTEST => {
                let (x, y) = (lp.0 as i16 as i32, (lp.0 >> 16) as i16 as i32);
                let mut r = RECT::default();
                let _ = GetWindowRect(h, &mut r);
                let near = ((GRIP + CORNER) * GetDpiForWindow(h) as f32 / 96.0) as i32;
                let (left, right) = (x < r.left + near, x >= r.right - near);
                let (top, bottom) = (y < r.top + near, y >= r.bottom - near);
                LRESULT(match (left, right, top, bottom) {
                    (true, _, true, _) => HTTOPLEFT,
                    (_, true, true, _) => HTTOPRIGHT,
                    (true, _, _, true) => HTBOTTOMLEFT,
                    (_, true, _, true) => HTBOTTOMRIGHT,
                    (true, ..) => HTLEFT,
                    (_, true, ..) => HTRIGHT,
                    (_, _, true, _) => HTTOP,
                    _ => HTBOTTOM,
                } as isize)
            }
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK => {
                if let Ok(main) = GetWindow(h, GW_OWNER) {
                    let _ = SetForegroundWindow(main);
                    let _ = PostMessageW(Some(main), msg, wp, lp);
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(h, msg, wp, lp),
        }
    }
}

/// Snapped to a side or a corner of the screen. Not in the first versions of Windows 10.
fn snapped(main: HWND) -> bool {
    static ASK: OnceLock<Option<unsafe extern "system" fn(HWND) -> i32>> = OnceLock::new();
    let ask = ASK.get_or_init(|| unsafe {
        let user32 = GetModuleHandleW(w!("user32.dll")).ok()?;
        let f = GetProcAddress(user32, s!("IsWindowArranged"))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn(HWND) -> i32>(f))
    });
    ask.is_some_and(|f| unsafe { f(main) != 0 })
}

/// The visible window on the screen, without the border Windows keeps invisible around it.
unsafe fn visible(main: HWND) -> RECT {
    unsafe {
        let mut r = RECT::default();
        let _ = GetClientRect(main, &mut r);
        let mut at = POINT::default();
        let _ = ClientToScreen(main, &mut at);
        RECT { left: at.x, top: at.y, right: at.x + r.right, bottom: at.y + r.bottom }
    }
}

unsafe fn full_screen(main: HWND, r: &RECT) -> bool {
    unsafe {
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetMonitorInfoW(MonitorFromWindow(main, MONITOR_DEFAULTTONEAREST), &mut m).as_bool()
            && r.left <= m.rcMonitor.left
            && r.top <= m.rcMonitor.top
            && r.right >= m.rcMonitor.right
            && r.bottom >= m.rcMonitor.bottom
    }
}

/// Puts a maximized window where Windows does: over the screen less the taskbar, its border just outside.
unsafe fn fit_maximized(main: HWND) {
    unsafe {
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(MonitorFromWindow(main, MONITOR_DEFAULTTONEAREST), &mut m).as_bool() {
            return;
        }
        let dpi = GetDpiForWindow(main).max(96);
        let pad = GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
        let (x, y) = (GetSystemMetricsForDpi(SM_CXFRAME, dpi) + pad, GetSystemMetricsForDpi(SM_CYFRAME, dpi) + pad);
        let r = m.rcWork;
        let _ = SetWindowPos(main, None, r.left - x, r.top - y, r.right - r.left + x * 2, r.bottom - r.top + y * 2, SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    }
}

/// Whether Windows animates a window being minimized, restored or maximized.
fn animated() -> bool {
    let mut info = [size_of::<[u32; 2]>() as u32, 1];
    let asked = unsafe { SystemParametersInfoW(SPI_GETANIMATION, info[0], Some(info.as_mut_ptr() as *mut _), Default::default()) };
    asked.is_err() || info[1] != 0
}

/// The strips stay away until the window has landed.
unsafe fn wait(main: HWND, edge: &mut Edge) {
    edge.waiting = animated();
    if std::mem::take(&mut edge.timed) {
        unsafe {
            let _ = KillTimer(Some(main), SHOW);
        }
    }
}

unsafe fn update(main: HWND, edge: &mut Edge, redraw: bool) {
    unsafe {
        if IsIconic(main).as_bool() {
            // The strips go away with the window by themselves; the shape can stay as it is.
            hide(edge);
            wait(main, edge);
            return;
        }
        let r = visible(main);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let dpi = GetDpiForWindow(main).max(96);
        let s = dpi as f32 / 96.0;
        let deep = (DEEP * s).ceil() as i32;
        let zoomed = IsZoomed(main).as_bool();
        let square = zoomed || snapped(main) || full_screen(main, &r) || w < deep * 2 || h < deep * 2;
        SHAPE.store(if zoomed { FULL } else if square { PLAIN } else { ROUND }, Ordering::Relaxed);
        if !IsWindowVisible(main).as_bool() {
            hide(edge);
            return;
        }
        if square {
            hide(edge);
            wait(main, edge);
            edge.waiting &= zoomed;
            if edge.dpi != 0 {
                edge.dpi = 0;
                SetWindowRgn(main, None, true);
            }
            return;
        }
        let resized = edge.dpi != dpi || w != edge.at.right - edge.at.left || h != edge.at.bottom - edge.at.top;
        if !resized && !redraw && edge.shown && r == edge.at {
            return;
        }
        // Kept first: shaping the window comes back here.
        edge.at = r;
        edge.dpi = dpi;
        if resized {
            let mut outer = RECT::default();
            let _ = GetWindowRect(main, &mut outer);
            let (x, y) = (r.left - outer.left, r.top - outer.top);
            let rows = rounded(w, h, RADIUS * s, CUT);
            SetWindowRgn(main, Some(region(rows.map(|(top, bottom, cut)| RECT { left: x + cut, top: y + top, right: x + w - cut, bottom: y + bottom }))), true);
        }
        if edge.waiting {
            // Once: a window dragged off the top of the screen moves on while it waits.
            if !edge.timed {
                edge.timed = SetTimer(Some(main), SHOW, LANDING, None) != 0;
            }
            return;
        }
        let look = if LIGHT.load(Ordering::Relaxed) { &PAPER } else { &DARK };
        let (out, side) = ((OUT * s).ceil() as i32, (look.side * s).ceil() as i32);
        let place = [
            RECT { left: -out, top: -out, right: w + out, bottom: deep },
            RECT { left: -out, top: h - deep, right: w + out, bottom: h + out },
            RECT { left: -out, top: deep, right: side, bottom: h - deep },
            RECT { left: w - side, top: deep, right: w + out, bottom: h - deep },
        ];
        if resized || redraw || !edge.shown {
            let light = Light::new(w, h, s, look);
            // Fading in, they start from the page's plain line. Drawn again partway, they're simply there.
            let start = edge.rising.take().filter(|(_, pictures)| pictures.is_empty());
            let plain = start.as_ref().map(|_| Light::new(w, h, s, look).plain());
            let mut pictures = Vec::new();
            for (strip, at) in edge.strips.iter().zip(&place) {
                let Some(mut picture) = light.picture(at) else { continue };
                if let Some(plain) = &plain {
                    picture.dim(plain, at);
                }
                picture.show(*strip, Some(POINT { x: r.left + at.left, y: r.top + at.top }));
                pictures.push(picture);
            }
            edge.rising = start.filter(|_| pictures.len() == place.len()).map(|(since, _)| (since, pictures));
            let grip = (GRIP * s).round() as i32;
            // A row at a time, the window's own shape left out of the middle.
            let full = (w + grip * 2, h + grip * 2);
            let outer: Vec<_> = rounded(full.0, full.1, (RADIUS + GRIP) * s, 0.0).collect();
            let hole: Vec<_> = rounded(w, h, RADIUS * s, 0.0).map(|(top, bottom, cut)| (top + grip, bottom + grip, cut + grip)).collect();
            let mut ring = Vec::new();
            for &(top, bottom, cut) in &outer {
                let mut at = top;
                for &(from, to, inner) in &hole {
                    let (from, to) = (from.max(top), to.min(bottom));
                    if from >= to {
                        continue;
                    }
                    if from > at {
                        ring.push(RECT { left: cut, top: at, right: full.0 - cut, bottom: from });
                    }
                    ring.push(RECT { left: cut, top: from, right: inner, bottom: to });
                    ring.push(RECT { left: full.0 - inner, top: from, right: full.0 - cut, bottom: to });
                    at = to;
                }
                if at < bottom {
                    ring.push(RECT { left: cut, top: at, right: full.0 - cut, bottom });
                }
            }
            SetWindowRgn(edge.grip, Some(region(ring.into_iter())), false);
        }
        let grip = (GRIP * s).round() as i32;
        let flags = SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER | if edge.shown { SWP_NOREDRAW } else { SWP_SHOWWINDOW };
        // All in one go, so they keep up with the window as it's dragged.
        let Ok(mut all) = BeginDeferWindowPos(5) else { return };
        for (strip, at) in edge.strips.iter().zip(&place) {
            let Ok(next) = DeferWindowPos(all, *strip, None, r.left + at.left, r.top + at.top, at.right - at.left, at.bottom - at.top, flags) else { return };
            all = next;
        }
        if let Ok(all) = DeferWindowPos(all, edge.grip, None, r.left - grip, r.top - grip, w + grip * 2, h + grip * 2, flags) {
            let _ = EndDeferWindowPos(all);
        }
        edge.shown = true;
    }
}

unsafe fn hide(edge: &mut Edge) {
    edge.rising = None;
    if !std::mem::take(&mut edge.shown) {
        return;
    }
    for h in edge.strips.iter().chain([&edge.grip]) {
        unsafe {
            let _ = ShowWindow(*h, SW_HIDE);
        }
    }
}

/// How far a point is from the rounded outline: below zero inside it. `half` is half the size.
fn distance(x: f32, y: f32, half: (f32, f32), r: f32) -> f32 {
    let (qx, qy) = (x.abs() - half.0 + r, y.abs() - half.1 + r);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

/// A rounded rectangle as bands from top to bottom: where each starts and ends, and how much is cut
/// off its sides. `inside` leaves out the pixels nearest the curve, which the lit line covers: a cut
/// can't be smooth, the line over it is.
fn rounded(w: i32, h: i32, r: f32, inside: f32) -> impl Iterator<Item = (i32, i32, i32)> {
    let rows = r.ceil() as i32;
    let half = (w as f32 / 2.0, h as f32 / 2.0);
    let cut = move |row: i32| {
        // The outermost row is half a pixel in where it's straight.
        let keep = if row == 0 { inside.max(-0.499) } else { inside };
        (0..rows).find(|c| distance(*c as f32 + 0.5 - half.0, row as f32 + 0.5 - half.1, half, r) <= keep).unwrap_or(rows)
    };
    let top = (0..rows).map(move |row| (row, row + 1, cut(row)));
    let bottom = (0..rows).rev().map(move |row| (h - 1 - row, h - row, cut(row)));
    top.chain([(rows, h - rows, 0)]).chain(bottom)
}

/// Windows' own kind of shape, from its pieces.
unsafe fn region(pieces: impl Iterator<Item = RECT>) -> HRGN {
    #[repr(C)]
    struct Head {
        about: RGNDATAHEADER,
        first: [RECT; 0],
    }
    let pieces: Vec<RECT> = pieces.filter(|p| p.right > p.left && p.bottom > p.top).collect();
    let bounds = pieces.iter().fold(RECT { left: i32::MAX, top: i32::MAX, right: 0, bottom: 0 }, |a, p| RECT {
        left: a.left.min(p.left),
        top: a.top.min(p.top),
        right: a.right.max(p.right),
        bottom: a.bottom.max(p.bottom),
    });
    let head = size_of::<Head>();
    let about = RGNDATAHEADER {
        dwSize: head as u32,
        iType: RDH_RECTANGLES,
        nCount: pieces.len() as u32,
        nRgnSize: size_of_val(&pieces[..]) as u32,
        rcBound: bounds,
    };
    // Whole numbers of 32 bits throughout, so it lines up for all of them.
    let mut data = vec![0u32; (head + size_of_val(&pieces[..])) / 4];
    unsafe {
        std::ptr::copy_nonoverlapping(&about as *const _ as *const u8, data.as_mut_ptr() as *mut u8, head);
        std::ptr::copy_nonoverlapping(pieces.as_ptr() as *const u8, (data.as_mut_ptr() as *mut u8).add(head), size_of_val(&pieces[..]));
        ExtCreateRegion(None, (data.len() * 4) as u32, data.as_ptr() as *const RGNDATA)
    }
}

/// A strip's drawing, ready to put on the screen.
struct Picture {
    dc: HDC,
    old: HGDIOBJ,
    bitmap: HBITMAP,
    size: SIZE,
    bits: *mut u32,
    /// For the fade: the plain line, and the whole drawing.
    ends: Option<(Vec<u32>, Vec<u32>)>,
}

impl Picture {
    fn dots(&mut self) -> &mut [u32] {
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, (self.size.cx * self.size.cy) as usize)
        }
    }

    /// Back to the plain line, for the light to come up from.
    fn dim(&mut self, plain: &Light, at: &RECT) {
        let dots = self.dots();
        let whole = dots.to_vec();
        plain.fill(dots, at);
        self.ends = Some((dots.to_vec(), whole));
    }

    /// As much of the light as `t`, from none (0) to all of it (1).
    fn glow(&mut self, t: f32) {
        let Some((plain, whole)) = self.ends.take() else { return };
        for (dot, (a, b)) in self.dots().iter_mut().zip(plain.iter().zip(&whole)) {
            *dot = mix(*a, *b, (t * 256.0) as u32);
        }
        self.ends = Some((plain, whole));
    }

    /// `to` moves the strip there as well; without it, it stays where it is.
    unsafe fn show(&self, strip: HWND, to: Option<POINT>) {
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() };
        unsafe {
            let _ = UpdateLayeredWindow(strip, None, to.as_ref().map(|p| p as *const _), Some(&self.size), Some(self.dc), Some(&POINT::default()), COLORREF(0), Some(&blend), ULW_ALPHA);
        }
    }
}

/// Between two colors, `t` of 256 of the way, two channels at a time.
fn mix(a: u32, b: u32, t: u32) -> u32 {
    let two = |a: u32, b: u32| (((a & 0xff00ff) * (256 - t) + (b & 0xff00ff) * t) >> 8) & 0xff00ff;
    two(a >> 8, b >> 8) << 8 | two(a, b)
}

impl Drop for Picture {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.bitmap.into());
        }
    }
}

/// Steps in a pixel for the looked-up curves.
const FINE: f32 = 8.0;

struct Light {
    half: (f32, f32),
    s: f32,
    look: &'static Look,
    even: bool,
    /// By distance from the edge: the glow outside and its shadow, and the light inside and its shade.
    outside: Vec<(f32, f32)>,
    inside: Vec<(f32, f32)>,
}

/// How much of a blurred edge is left this far from it, as a page's box-shadow draws it.
fn blurred(d: f32, blur: f32) -> f32 {
    // A smooth step very close to the exact curve.
    1.0 / (1.0 + (d / (blur * 0.5) * 1.7).exp())
}

fn over(a: f32, b: f32) -> f32 {
    a + b * (1.0 - a)
}

/// Several lights together, this far from the edge.
fn together(lights: &[(f32, f32)], d: f32) -> f32 {
    lights.iter().fold(0.0, |a, (blur, k)| over(k * blurred(d, *blur), a))
}

impl Light {
    fn new(w: i32, h: i32, s: f32, look: &'static Look) -> Self {
        let steps = |reach: f32| 0..=(reach * s * FINE).ceil() as i32 + 1;
        let outside = steps(OUT * 1.5)
            .map(|i| {
                let d = i as f32 / FINE / s;
                // Down to nothing at the strips' own edge.
                let end = (1.0 - d / OUT).clamp(0.0, 1.0);
                (together(look.spill, d) * end, together(&[look.shadow], d) * end)
            })
            .collect();
        let inside = steps(look.side)
            .map(|i| {
                let d = i as f32 / FINE / s;
                let end = ((look.side - d) / 8.0).clamp(0.0, 1.0);
                (together(look.inner, d) * end, together(look.shade, d) * end)
            })
            .collect();
        Self { half: (w as f32 / 2.0, h as f32 / 2.0), s, look, even: false, outside, inside }
    }

    /// The page's own line: as bright all round, without the glow, shade and shadow.
    fn plain(mut self) -> Self {
        self.even = true;
        self.outside.clear();
        self.inside.clear();
        self
    }

    /// One pixel, `x` and `y` from the window's middle: how bright (already times how solid), and how solid.
    fn pixel(&self, x: f32, y: f32) -> (f32, f32) {
        let r = RADIUS * self.s;
        let d = distance(x, y, self.half, r);
        let look = self.look;
        let step = |i: f32| (i * FINE) as usize;
        let within = (0.5 - d).clamp(0.0, 1.0);
        let mut out = (0.0, 0.0);
        if within < 1.0 {
            let (spill, shadow) = self.outside.get(step(d.max(0.0))).copied().unwrap_or_default();
            out = (spill * 255.0, over(spill, shadow));
        }
        if within == 0.0 {
            return out;
        }
        let near = self.half.1 - y.abs();
        let fade = 1.0 - (1.0 - look.dim) * ((near - r * 0.3) / (r * 1.4)).clamp(0.0, 1.0);
        let (glow, shade) = self.inside.get(step((-d).max(0.0))).copied().unwrap_or_default();
        let (glow, shade) = (glow * fade, shade * fade);
        // Brightest in the middle of the top, a little less along the bottom.
        let (mid, end) = if y < 0.0 { look.top } else { look.bottom };
        let lit = if self.even { look.under } else { (mid + (end - mid) * (x.abs() / self.half.0).min(1.0)) * fade };
        let line = (d + look.line * self.s + 0.5).clamp(0.0, 1.0);
        // Where the line is only part of a pixel, what shows of the page's line is taken off it.
        let bright = (look.base + (255.0 - look.base) * (lit - look.under * (1.0 - line))).max(0.0);
        let inner = glow * 255.0 + shade * (1.0 - glow) * INK;
        let page = (inner * (1.0 - line) + bright * line, over(glow, shade) * (1.0 - line) + line);
        (page.0 * within + out.0 * (1.0 - within), page.1 * within + out.1 * (1.0 - within))
    }

    /// A strip's pixels, `at` from the window's top left corner. Only round the corners is every pixel
    /// its own; along the sides whole rows are alike, and along the top and bottom all but the line.
    fn fill(&self, dots: &mut [u32], at: &RECT) {
        let wide = (at.right - at.left) as usize;
        let dot = |col: usize, y: f32| {
            let (v, a) = self.pixel((at.left + col as i32) as f32 + 0.5 - self.half.0, y);
            let (a, v) = ((a * 255.0 + 0.5) as u32, (v + 0.5) as u32);
            let v = v.min(a);
            a << 24 | v << 16 | v << 8 | v
        };
        let across = |row: usize| (at.top + row as i32) as f32 + 0.5 - self.half.1;
        let tall = dots.len() / wide;
        if at.top >= (DEEP * self.s) as i32 && at.bottom <= (self.half.1 * 2.0 - DEEP * self.s) as i32 + 1 {
            // Two kinds of row: the upper half of the window's, and the lower.
            let lower = (0..tall).find(|row| across(*row) >= 0.0).unwrap_or(tall);
            for (from, to) in [(0, lower), (lower, tall)] {
                if from == to {
                    continue;
                }
                let first: Vec<u32> = (0..wide).map(|col| dot(col, across(from))).collect();
                for line in dots[from * wide..to * wide].chunks_exact_mut(wide) {
                    line.copy_from_slice(&first);
                }
            }
            return;
        }
        let corner = (((OUT + RADIUS.max(self.look.side)) * self.s).ceil() as usize + 1).min(wide / 2);
        for (row, line) in dots.chunks_exact_mut(wide).enumerate() {
            let y = across(row);
            for col in (0..corner).chain(wide - corner..wide) {
                line[col] = dot(col, y);
            }
            let d = y.abs() - self.half.1;
            if d > -(self.look.line * self.s + 1.0) && d < 0.5 {
                for col in corner..wide - corner {
                    line[col] = dot(col, y);
                }
            } else {
                line[corner..wide - corner].fill(dot(wide / 2, y));
            }
        }
    }

    unsafe fn picture(&self, at: &RECT) -> Option<Picture> {
        let size = SIZE { cx: at.right - at.left, cy: at.bottom - at.top };
        if size.cx <= 0 || size.cy <= 0 {
            return None;
        }
        unsafe {
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: size.cx,
                    biHeight: -size.cy,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            let dots = std::slice::from_raw_parts_mut(bits as *mut u32, (size.cx * size.cy) as usize);
            self.fill(dots, at);
            let dc = CreateCompatibleDC(None);
            let old = SelectObject(dc, bitmap.into());
            Some(Picture { dc, old, bitmap, size, bits: bits as *mut u32, ends: None })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_covers_the_cut() {
        for (s, look) in [1.0f32, 1.25, 1.5, 2.0].into_iter().flat_map(|s| [(s, &DARK), (s, &PAPER)]) {
            let light = Light::new((1400.0 * s) as i32, (900.0 * s) as i32, s, look);
            let r = RADIUS * s;
            for row in 0..r as i32 {
                for col in 0..r as i32 {
                    let (x, y) = (col as f32 + 0.5 - light.half.0, row as f32 + 0.5 - light.half.1);
                    let d = distance(x, y, light.half, r);
                    let solid = light.pixel(x, y).1;
                    // The pixels just inside the outline that the cut takes away are the line's, fully solid.
                    if d > CUT - 0.3 && d <= CUT {
                        assert!(solid > 0.99, "{s}: {col},{row} is {solid}");
                    }
                    // Well past the outline there's only the glow and shadow.
                    if d > 0.5 {
                        assert!(solid < 0.75, "{s}: {col},{row} is {solid}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_pages_own_line_adds_nothing() {
        for look in [&DARK, &PAPER] {
            // With the glow, shade and shadow away, only the line is left to compare.
            let mut light = Light::new(1400, 900, 1.0, look);
            light.inside.clear();
            let plain = Light::new(1400, 900, 1.0, look).plain();
            for (x, y, lit) in [(0.0, -450.0, look.top.0), (0.0, 450.0, look.bottom.0), (-700.0, 0.0, look.bottom.1 * look.dim)] {
                for deep in [0.5, 1.5, 2.5, 3.5] {
                    let (x, y) = if x < 0.0 { (x + deep, y) } else { (x, y - f32::signum(y) * deep) };
                    let part = (look.line + 0.5 - deep).clamp(0.0, 1.0);
                    let page = |lit: f32| look.base + (255.0 - look.base) * lit * part;
                    for (light, lit) in [(&light, lit), (&plain, look.under)] {
                        let (v, a) = light.pixel(x, y);
                        let seen = v + page(look.under) * (1.0 - a);
                        assert!((seen - page(lit)).abs() < 1.5, "{x},{y}: {seen}, not {}", page(lit));
                    }
                }
            }
            assert_eq!(plain.pixel(0.0, -455.0), (0.0, 0.0));
        }
    }

    #[test]
    fn a_mix_goes_from_one_color_to_the_other() {
        let (a, b) = (0x80402010, 0xff80c0ff);
        assert_eq!((mix(a, b, 0), mix(a, b, 256), mix(a, b, 128)), (a, b, 0xbf607087));
    }

    #[test]
    fn a_strip_is_the_same_as_pixel_by_pixel() {
        for (w, h, s, look) in [(1500, 940, 1.0f32, &DARK), (1331, 777, 1.25, &DARK), (1500, 940, 1.0, &PAPER), (1331, 777, 1.25, &PAPER)] {
            let light = Light::new(w, h, s, look);
            let (out, side, deep) = ((OUT * s).ceil() as i32, (look.side * s).ceil() as i32, (DEEP * s).ceil() as i32);
            for at in [
                RECT { left: -out, top: -out, right: w + out, bottom: deep },
                RECT { left: -out, top: h - deep, right: w + out, bottom: h + out },
                RECT { left: w - side, top: deep, right: w + out, bottom: h - deep },
            ] {
                let wide = (at.right - at.left) as usize;
                let mut dots = vec![0u32; wide * (at.bottom - at.top) as usize];
                light.fill(&mut dots, &at);
                for (i, dot) in dots.iter().enumerate() {
                    let (x, y) = (at.left + (i % wide) as i32, at.top + (i / wide) as i32);
                    let (v, a) = light.pixel(x as f32 + 0.5 - light.half.0, y as f32 + 0.5 - light.half.1);
                    assert!(((dot >> 24) as f32 - a * 255.0).abs() <= 1.0, "{x},{y} at {s}");
                    assert!(((dot & 255) as f32 - v).abs() <= 1.0, "{x},{y} at {s}");
                }
            }
        }
    }

    #[test]
    fn light_and_shadow_end_before_the_strips_do() {
        for look in [&DARK, &PAPER] {
            let light = Light::new(1400, 900, 1.0, look);
            assert!(light.pixel(0.0, -450.0 - OUT + 0.5).1 < 0.01);
            assert!(light.pixel(-700.0 + look.side - 0.5, 0.0).1 < 0.01);
            // Brighter along the top than down the sides.
            assert!(light.pixel(0.0, -449.5).0 > light.pixel(-699.5, 0.0).0);
        }
    }
}
