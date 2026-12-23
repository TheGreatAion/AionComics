//! The app's own settings: the comics folder, options, backups, updates, and reading from another device.

use crate::*;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Settings {
    library_root: Option<String>,
    last_scan: Option<serde_json::Value>,
    scanning: bool,
    options: Options,
    /// Where the library database and backups are kept.
    data_dir: String,
    /// The YACReader library in the comics folder, if there is one.
    yacreader: Option<YacStatus>,
    /// How the top folders are read: "auto", "libraries" or "series".
    layout: String,
    organized: bool,
    /// Running on a test home (AION_TEST_HOME): the window lets test scripts reach its file jobs.
    test_home: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct YacStatus {
    /// Books whose reading hasn't reached YACReader yet.
    pending: i64,
    /// Held back because YACReader is open.
    waiting: bool,
    last_sent: Option<yacsync::Sent>,
}

#[tauri::command(async)]
pub(crate) fn get_settings(state: State<Shared>) -> CmdResult<Settings> {
    let conn = state.read();
    let library_root = db::get_setting(&conn, "library_root").map_err(err)?;
    let options = Options::load(&conn);
    let yacreader = library_root.as_ref().filter(|r| yacsync::library(Path::new(r)).exists()).map(|_| YacStatus {
        pending: yacsync::pending(&conn),
        waiting: false,
        last_sent: yacsync::last_sent(&conn),
    });
    let settings = Settings {
        library_root,
        last_scan: db::get_setting(&conn, "last_scan")
            .map_err(err)?
            .and_then(|s| serde_json::from_str(&s).ok()),
        scanning: state.scanning.load(Ordering::SeqCst),
        organized: db::get_setting(&conn, scan::organization::SETTING).map_err(err)?.is_some(),
        layout: db::get_setting(&conn, scan::Layout::SETTING).map_err(err)?.unwrap_or_else(|| "auto".to_string()),
        test_home: test_home().is_some(),
        options,
        data_dir: state.data_dir.display().to_string(),
        yacreader,
    };
    drop(conn);
    // Asking Windows what's running takes a moment: only when something is waiting to go.
    let mut settings = settings;
    if let Some(y) = settings.yacreader.as_mut().filter(|y| options.yacreader_sync && y.pending > 0) {
        y.waiting = yacsync::yacreader_open();
    }
    Ok(settings)
}

pub(crate) fn reader_settings(state: State<Shared>) -> CmdResult<serde_json::Value> {
    let conn = state.read();
    Ok(serde_json::json!({
        "libraryRoot": db::get_setting(&conn, "library_root").map_err(err)?.map(|_| "library"),
        "scanning": state.scanning.load(Ordering::SeqCst),
        "options": Options::load(&conn),
        "testHome": false,
    }))
}

/// Save the Settings page's choices, and act on the ones that change something now.
#[tauri::command(async)]
pub(crate) fn set_options(app: AppHandle, state: State<Shared>, options: Options) -> CmdResult<()> {
    let before = {
        let conn = state.conn.lock().unwrap();
        let before = Options::load(&conn);
        options.save(&conn).map_err(err)?;
        before
    };
    if options.watch_folder != before.watch_folder {
        watch_library(&state);
    }
    if options.read_file_details && !before.read_file_details
        && let Some(root) = state.root() {
        let (app, state) = (app.clone(), state.inner().clone());
        std::thread::spawn(move || {
            if let Ok(c) = db::open(&state.db_path) {
                read_comic_info(&app, &state, c, &root);
            }
        });
    }
    if options.story_arcs && !before.story_arcs {
        let queued = cv::arcs_turned_on(&state.conn.lock().unwrap(), scan::now()).map_err(err)?;
        if queued > 0 {
            state.comicvine.wake.notify_all();
        }
    }
    if options.yacreader_sync && !before.yacreader_sync {
        // YACReader catches up on what you've read here before, then hears of it as you go.
        yacsync::queue_all(&state.conn.lock().unwrap()).map_err(err)?;
        let state = state.inner().clone();
        std::thread::spawn(move || send_to_yacreader(&state));
    }
    Ok(())
}

/// Show the folder with the library database and backups in Explorer.
#[tauri::command]
pub(crate) fn open_data_folder(state: State<Shared>) -> CmdResult<()> {
    #[cfg(windows)]
    std::process::Command::new("explorer").arg(&state.data_dir).spawn().map_err(err)?;
    #[cfg(not(windows))]
    let _ = &state;
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn set_library_root(app: AppHandle, state: State<Shared>, path: String) -> CmdResult<()> {
    if !Path::new(&path).is_dir() {
        return Err(format!("{path} isn't a folder"));
    }
    {
        let conn = state.conn.lock().unwrap();
        let tidy = |p: &str| p.replace('\\', "/").trim_end_matches('/').to_lowercase();
        let old = db::get_setting(&conn, "library_root").map_err(err)?;
        let changed = old.as_ref().is_none_or(|old| tidy(old) != tidy(&path));
        if old.is_some() && changed {
            // What's kept about the old folder's books goes with them, so keep a copy first.
            backup::create(&conn, &backup::dir(&state.data_dir), scan::now(), "Before changing library")
                .map_err(|e| format!("Couldn't back up the current library. {}", err(e)))?;
            state.mirror.wake();
            db::note_new_root(&conn).map_err(err)?;
            // Another drive, perhaps: learned again on the next look.
            conn.execute("DELETE FROM settings WHERE key=?1", [LIBRARY_DRIVE]).map_err(err)?;
        }
        if changed {
            scan::organization::Rules::default().save(&conn).map_err(err)?;
            db::set_setting(&conn, scan::Layout::SETTING, "auto").map_err(err)?;
        }
        db::set_setting(&conn, "library_root", &path).map_err(err)?;
    }
    state.invalidate_root();
    watch_library(&state);
    start_scan(&app, &state);
    Ok(())
}

/// Starting fresh: a Comics folder in Documents becomes the comics folder. Returns where it is.
#[tauri::command]
pub(crate) fn start_fresh(app: AppHandle, state: State<Shared>) -> CmdResult<String> {
    let documents = match test_home() {
        Some(home) => home.join("Documents"),
        None => app.path().document_dir().map_err(err)?,
    };
    let dir = documents.join("Comics");
    std::fs::create_dir_all(&dir).map_err(err)?;
    let path = dir.to_string_lossy().into_owned();
    set_library_root(app, state, path.clone())?;
    Ok(path)
}

#[tauri::command(async)]
pub(crate) fn preview_folders(state: State<Shared>, layout: scan::Layout, rules: Option<scan::organization::Rules>) -> CmdResult<scan::organization::Preview> {
    let root = state.root().ok_or("Choose a comics folder first.")?;
    let conn = Connection::open_with_flags(&state.db_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(err)?;
    scan::organization::preview(&conn, &root, layout, rules).map_err(err)
}

/// Save the reviewed rules and their scan together. A stale preview or a
/// failed scan leaves both the settings and the library as they were.
#[tauri::command(async)]
pub(crate) fn apply_folders(app: AppHandle, state: State<Shared>, layout: scan::Layout, rules: scan::organization::Rules, token: String) -> CmdResult<()> {
    let root = state.root().ok_or("Choose a comics folder first.")?;
    if state.jobs.busy.load(Ordering::SeqCst) || state.scanning.swap(true, Ordering::SeqCst) {
        return Err("Wait for the current scan or file job to finish.".into());
    }
    let result = (|| -> anyhow::Result<_> {
        let mut conn = db::open(&state.db_path)?;
        backup::create(&conn, &backup::dir(&state.data_dir), scan::now(), "Before reorganizing folders")?;
        state.mirror.wake();
        let stats = scan::scan_with(&mut conn, &root, layout, Some(rules), Some(&token))?;
        db::set_setting(&conn, "last_scan", &serde_json::to_string(&stats)?)?;
        Ok((conn,stats))
    })();
    state.scanning.store(false, Ordering::SeqCst);
    let (conn, stats) = result.map_err(err)?;
    finish_scan(&app, &state, stats);
    let shared = state.inner().clone();
    std::thread::spawn(move || after_scan(app, shared, conn, root));
    Ok(())
}

/// The comic Windows asked AionComics to open when it started, if any (asked once by the window).
#[tauri::command(async)]
pub(crate) fn take_open_request(state: State<Shared>) -> Option<String> {
    state.open_request.lock().unwrap().take()
}

/// A comic file among command-line arguments (how Windows passes "Open with").
pub(crate) fn comic_arg(args: impl IntoIterator<Item = String>) -> Option<String> {
    args.into_iter().skip(1).find(|a| {
        let p = Path::new(a);
        p.is_file() && p.extension().is_some_and(|e| archive::EXTENSIONS.contains(&e.to_string_lossy().to_ascii_lowercase().as_str()))
    })
}

#[tauri::command]
pub(crate) fn rescan(app: AppHandle, state: State<Shared>) {
    start_scan(&app, &state);
}

/// The database backups there are, newest first.
#[tauri::command(async)]
pub(crate) fn backups(state: State<Shared>) -> CmdResult<Vec<backup::Backup>> {
    backup::list(&backup::dir(&state.data_dir)).map_err(err)
}

#[tauri::command(async)]
pub(crate) fn edit_backup(state: State<Shared>, name: String, label: String, pinned: bool) -> CmdResult<()> {
    backup::timeline::edit(&state.data_dir, &name, label, pinned).map_err(err)?;
    state.mirror.wake();
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn backup_now(state: State<Shared>) -> CmdResult<backup::Backup> {
    let conn = db::open(&state.db_path).map_err(err)?;
    let saved = backup::make(&conn, &backup::dir(&state.data_dir), scan::now()).map_err(err)?;
    state.mirror.wake();
    Ok(saved)
}

#[tauri::command(async)]
pub(crate) fn export_backup(state: State<Shared>, name: String, path: PathBuf) -> CmdResult<()> {
    backup::export(&state.data_dir, &name, &path).map_err(err)
}

#[tauri::command(async)]
pub(crate) fn backup_destination(state: State<Shared>) -> CmdResult<backup::mirror::Status> {
    state.mirror.status(&state.data_dir).map_err(err)
}

#[tauri::command(async)]
pub(crate) fn set_backup_destination(state: State<Shared>, folder: Option<PathBuf>) -> CmdResult<()> {
    // Start with a fresh snapshot. Older libraries stay local.
    let since = if folder.is_some() {
        let conn = db::open(&state.db_path).map_err(err)?;
        backup::make(&conn, &backup::dir(&state.data_dir), scan::now()).map_err(err)?.made_at
    } else {
        0
    };
    state.mirror.configure(&state.data_dir, folder, since).map_err(err)
}

#[tauri::command(async)]
pub(crate) fn export_portable(state: State<Shared>, path: PathBuf, artwork: bool, password: String) -> CmdResult<()> {
    let conn = db::open(&state.db_path).map_err(err)?;
    let thumbs = artwork.then_some(state.thumbs_dir.as_path());
    backup::portable::export_current(&conn, &state.data_dir, thumbs, &path, password).map_err(err)
}

#[tauri::command(async)]
pub(crate) fn save_backup_preferences(state: State<Shared>, preferences: std::collections::BTreeMap<String, String>) -> CmdResult<()> {
    let json = serde_json::to_string(&preferences).map_err(err)?;
    if json.len() > 262144 || preferences.keys().any(|k| !backup::PREFERENCE_KEYS.contains(&k.as_str())) {
        return Err("Invalid reader preferences.".into());
    }
    let c = state.conn.lock().unwrap();
    if db::get_setting(&c, backup::selective::PREFS).map_err(err)?.as_ref() != Some(&json) {
        db::set_setting(&c, backup::selective::PREFS, &json).map_err(err)?;
    }
    Ok(())
}

/// How this copy gets new versions. "here": put in by the installer, it updates itself. "elsewhere":
/// an exe run from wherever it was saved, with AionComics also installed on this PC; the installer
/// updates that copy (it goes where the last install went) and opens it. "none": nothing installed,
/// so it can only point you to the download.
#[tauri::command(async)]
pub(crate) fn install_kind() -> &'static str {
    let here = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("uninstall.exe").exists()));
    if here == Some(true) {
        "here"
    } else if installed_elsewhere() {
        "elsewhere"
    } else {
        "none"
    }
}

/// Whether Windows lists AionComics as installed, and its uninstaller is still where it says.
#[cfg(windows)]
pub(crate) fn installed_elsewhere() -> bool {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().any(|root| {
        winreg::RegKey::predef(root)
            .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\AionComics")
            .and_then(|k| k.get_value::<String, _>("InstallLocation"))
            .is_ok_and(|dir| std::path::Path::new(dir.trim_matches('"')).join("uninstall.exe").exists())
    })
}

#[cfg(not(windows))]
pub(crate) fn installed_elsewhere() -> bool {
    false
}

/// A release's page on GitHub, in your browser: for the portable copy, to download a new version.
#[tauri::command]
pub(crate) fn open_release(version: String) -> CmdResult<()> {
    let tag: String = version.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '.').collect();
    let url = format!("https://github.com/TheGreatAion/AionComics/releases/tag/v{tag}");
    std::process::Command::new("explorer").arg(url).spawn().map_err(err)?;
    Ok(())
}

/// Whether another device can read, where it goes, its code and the square codes for a phone's camera.
#[tauri::command(async)]
pub(crate) fn remote_status(state: State<Shared>) -> CmdResult<remote::Status> {
    remote::status(&state.conn.lock().unwrap(), None).map_err(err)
}

/// Share only on the selected adapter until switched off or the app closes.
#[tauri::command(async)]
pub(crate) fn set_remote(app: AppHandle, state: State<Shared>, on: bool, address: Option<String>) -> CmdResult<remote::Status> {
    let conn = state.conn.lock().unwrap();
    let problem = if on { remote::start(&app, &conn, address.as_deref()).err().map(|e| e.to_string()) } else { remote::stop(); None };
    remote::status(&conn, problem).map_err(err)
}

/// A new code: every device has to type it to get back in.
#[tauri::command(async)]
pub(crate) fn new_remote_code(state: State<Shared>) -> CmdResult<remote::Status> {
    let conn = state.conn.lock().unwrap();
    remote::new_code().map_err(err)?;
    remote::status(&conn, None).map_err(err)
}

/// Status of the optional local neural panel detector (Kilo 89).
#[tauri::command(async)]
pub(crate) fn panel_model_status(state: State<Shared>) -> CmdResult<panelmodel::PanelModelStatus> {
    Ok(state.panel_model.status())
}

/// Enable or disable enhanced panel detection.
#[tauri::command(async)]
pub(crate) fn set_panel_model_enabled(app: AppHandle, state: State<Shared>, enabled: bool) -> CmdResult<panelmodel::PanelModelStatus> {
    let flag = if enabled { "1" } else { "0" };
    db::set_setting(&state.conn.lock().unwrap(), panelmodel::SETTING, flag).map_err(err)?;
    state.panel_model.set_enabled(enabled);
    state.outside_panels.lock().unwrap().clear();
    let st = state.panel_model.status();
    let _ = app.emit("panel-model-changed", &st);
    Ok(st)
}

/// Install the panel model from a local .zip bundle or .onnx file.
#[tauri::command]
pub(crate) async fn install_panel_model(app: AppHandle, state: State<'_, Shared>, path: String) -> CmdResult<panelmodel::PanelModelStatus> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<panelmodel::PanelModelStatus> {
        state.panel_model.install_from_file(Path::new(&path))?;
        db::set_setting(&state.conn.lock().unwrap(), panelmodel::SETTING, "1")?;
        state.outside_panels.lock().unwrap().clear();
        let st = state.panel_model.status();
        let _ = app.emit("panel-model-changed", &st);
        Ok(st)
    })
    .await
    .map_err(err)?
    .map_err(err)
}

/// Download and install the optional panel model pack in the background.
#[tauri::command]
pub(crate) fn download_panel_model(app: AppHandle, state: State<'_, Shared>) -> CmdResult<panelmodel::PanelModelStatus> {
    let state = state.inner().clone();
    let initial = state.panel_model.status();
    if initial.downloading {
        return Ok(initial);
    }
    let bg = state.clone();
    std::thread::spawn(move || {
        let app_emit = app.clone();
        let res = bg.panel_model.download_pack(|st| {
            let _ = app_emit.emit("panel-model-changed", &st);
        });
        if res.is_ok() {
            let _ = db::set_setting(&bg.conn.lock().unwrap(), panelmodel::SETTING, "1");
            bg.outside_panels.lock().unwrap().clear();
            let _ = app.emit("panel-model-changed", bg.panel_model.status());
        }
    });
    Ok(state.panel_model.status())
}

/// Cancel an in-progress panel model download.
#[tauri::command]
pub(crate) fn cancel_panel_model_download(state: State<'_, Shared>) -> CmdResult<panelmodel::PanelModelStatus> {
    state.panel_model.cancel_download();
    Ok(state.panel_model.status())
}

/// Remove the downloaded panel model files and switch back to built-in rules.
#[tauri::command]
pub(crate) async fn remove_panel_model(app: AppHandle, state: State<'_, Shared>) -> CmdResult<panelmodel::PanelModelStatus> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<panelmodel::PanelModelStatus> {
        state.panel_model.remove()?;
        db::set_setting(&state.conn.lock().unwrap(), panelmodel::SETTING, "0")?;
        state.outside_panels.lock().unwrap().clear();
        let st = state.panel_model.status();
        let _ = app.emit("panel-model-changed", &st);
        Ok(st)
    })
    .await
    .map_err(err)?
    .map_err(err)
}
