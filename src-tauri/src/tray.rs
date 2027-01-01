//! While another device can read (see remote.rs), closing the window only hides it: AionComics stays
//! by the clock, where it's opened again, sharing is stopped, or it's quit.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, mpsc};

use tauri::menu::{MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, Window};

use crate::{Options, Shared, db, files, remote, window};

const ICON: &str = "sharing";
/// Set once the note about staying open has been shown.
const NOTED_SETTING: &str = "close_note_shown";
static NOTED: AtomicBool = AtomicBool::new(false);
/// Dropped to let the PC sleep again.
static AWAKE: Mutex<Option<mpsc::Sender<()>>> = Mutex::new(None);

/// The icon and staying awake follow whether sharing is on: call after either changes.
pub fn sync(app: &AppHandle) {
    let on = remote::on();
    keep_awake(on && Options::load(&app.state::<Shared>().read()).remote_awake);
    let shown = match app.tray_by_id(ICON) {
        Some(icon) => icon.set_visible(on),
        None if on => build(app),
        None => Ok(()),
    };
    // Without the icon, starting AionComics again still brings the window back.
    if let Err(e) = shown {
        eprintln!("couldn't change the icon by the clock: {e}");
    }
}

/// Made once and hidden when sharing stops: every one made would answer the menu.
fn build(app: &AppHandle) -> tauri::Result<()> {
    let item = |id: &str, text: &str| MenuItemBuilder::with_id(id, text).build(app);
    let menu = MenuBuilder::new(app)
        .items(&[&item("open", "Open AionComics")?, &item("stop", "Stop sharing")?])
        .separator()
        .item(&item("quit", "Quit")?)
        .build()?;
    let mut icon = TrayIconBuilder::with_id(ICON)
        .tooltip("AionComics is sharing your library")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => open(app),
            "stop" => stop_sharing(app),
            "quit" => quit(app),
            _ => {}
        })
        .on_tray_icon_event(|icon, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                open(icon.app_handle());
            }
        });
    if let Some(picture) = app.default_window_icon() {
        icon = icon.icon(picture.clone());
    }
    icon.build(app)?;
    Ok(())
}

/// The window is closing. True if it stays, hidden or with the note about that, for other devices.
pub fn closing(w: &Window) -> bool {
    if !remote::on() {
        return false;
    }
    let state = w.state::<Shared>().inner().clone();
    if NOTED.swap(true, Ordering::SeqCst) || db::get_setting(&state.read(), NOTED_SETTING).ok().flatten().is_some() {
        hide(w.app_handle());
        return true;
    }
    // Closed from the taskbar, it may be minimized.
    let _ = w.unminimize();
    let _ = w.set_focus();
    let _ = w.emit("closing-shared", ());
    // Off the main thread: a scan can hold the database a while.
    std::thread::spawn(move || {
        let _ = db::set_setting(&state.conn.lock().unwrap(), NOTED_SETTING, "1");
    });
    true
}

pub fn hide(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
        window::hidden(&w.as_ref().window(), true);
    }
}

pub fn open(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        window::hidden(&w.as_ref().window(), false);
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// Stopped here, it stays off the next time too. With the window closed there's nothing left to stay open for.
fn stop_sharing(app: &AppHandle) {
    remote::stop();
    let app = app.clone();
    // Off the main thread: a scan can hold the database a while.
    std::thread::spawn(move || {
        remote::remember(&app.state::<Shared>().conn.lock().unwrap(), None);
        let after = app.clone();
        let _ = app.run_on_main_thread(move || if window::is_hidden() { quit(&after) } else { sync(&after) });
    });
}

pub fn quit(app: &AppHandle) {
    remote::stop();
    if let Some(state) = app.try_state::<Shared>() {
        window::save(&state.data_dir);
        state.panel_model.stop();
    }
    app.exit(0);
}

/// Windows keeps the PC up only for as long as the thread that asked is running.
fn keep_awake(on: bool) {
    let mut held = AWAKE.lock().unwrap();
    if !on {
        *held = None;
    } else if held.is_none() {
        let (release, released) = mpsc::channel::<()>();
        std::thread::spawn(move || {
            let _awake = files::Awake::hold();
            let _ = released.recv();
        });
        *held = Some(release);
    }
}
