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
    if options.yacreader_sync && !before.yacreader_sync {
        // YACReader catches up on what you've read here before, then hears of it as you go.
        yacsync::queue_all(&state.conn.lock().unwrap()).map_err(err)?;
        let state = state.inner().clone();
        std::thread::spawn(move || send_to_yacreader(&state));
    }
    if options.cache_days < before.cache_days {
        let state = state.inner().clone();
        std::thread::spawn(move || tidy_cache(&state, None));
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Storage {
    /// Pages kept so books open at once: unpacked CBR pages, screen copies, page previews.
    pages: u64,
    /// The covers printed behind collections' names.
    prints: u64,
    /// Books' page lists and Comic Vine answers.
    lists: u64,
}

pub(crate) fn dir_size(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => dir_size(&e.path()),
            _ => e.metadata().map(|m| m.len()).unwrap_or(0),
        })
        .sum()
}

/// How much room AionComics' cache takes, by kind.
#[tauri::command]
pub(crate) async fn storage(state: State<'_, Shared>) -> CmdResult<Storage> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let cache = state.thumbs_dir.parent().unwrap_or(&state.thumbs_dir).to_path_buf();
        Storage {
            pages: dir_size(&cache.join("pages")),
            // Covers mostly come from YACReader's cache in the comics folder: next to nothing here.
            prints: dir_size(&state.thumbs_dir),
            lists: dir_size(&cache.join("listings")) + dir_size(&cache.join("comicvine")),
        }
    })
    .await
    .map_err(err)
}

/// Clear every book's kept pages, except the book being read. They come back as books are opened.
#[tauri::command]
pub(crate) async fn clear_pages(state: State<'_, Shared>) -> CmdResult<()> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let reading = state.reading.lock().unwrap().map(|(book, _)| book);
        for (id, _) in state.archives.cached_books() {
            if Some(id) != reading {
                state.archives.forget_book(id);
            }
        }
    })
    .await
    .map_err(err)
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
        if old.is_some_and(|old| tidy(&old) != tidy(&path)) {
            // What's kept about the old folder's books goes with them, so keep a copy first.
            if let Err(e) = backup::make(&conn, &backup::dir(&state.data_dir), scan::now()) {
                eprintln!("backup failed: {e}");
            }
            db::note_new_root(&conn).map_err(err)?;
            // Another drive, perhaps: learned again on the next look.
            conn.execute("DELETE FROM settings WHERE key=?1", [LIBRARY_DRIVE]).map_err(err)?;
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

/// How the top folders are read (see `scan::Layout`); takes effect with a rescan.
#[tauri::command(async)]
pub(crate) fn set_layout(app: AppHandle, state: State<Shared>, layout: String) -> CmdResult<()> {
    db::set_setting(&state.conn.lock().unwrap(), scan::Layout::SETTING, &layout).map_err(err)?;
    start_scan(&app, &state);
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
pub(crate) fn backup_now(state: State<Shared>) -> CmdResult<backup::Backup> {
    backup::make(&state.conn.lock().unwrap(), &backup::dir(&state.data_dir), scan::now()).map_err(err)
}

/// Put a backup back: today's state is backed up first (so this can be undone), then AionComics
/// restarts and the copy goes in before the database opens.
#[tauri::command(async)]
pub(crate) fn restore_backup(app: AppHandle, state: State<Shared>, name: String) -> CmdResult<()> {
    let dir = backup::dir(&state.data_dir);
    backup::make(&state.conn.lock().unwrap(), &dir, scan::now()).map_err(err)?;
    backup::schedule(&state.data_dir, &name).map_err(err)?;
    relaunch().map_err(err)?;
    app.exit(0);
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

/// Switch reading from another device on or off; it stays that way across restarts.
#[tauri::command(async)]
pub(crate) fn set_remote(app: AppHandle, state: State<Shared>, on: bool) -> CmdResult<remote::Status> {
    let conn = state.conn.lock().unwrap();
    db::set_setting(&conn, remote::SETTING, if on { "1" } else { "0" }).map_err(err)?;
    let problem = if on { remote::start(&app, &conn).err().map(|e| e.to_string()) } else { remote::stop(); None };
    remote::status(&conn, problem).map_err(err)
}

/// A new code: every device has to type it to get back in.
#[tauri::command(async)]
pub(crate) fn new_remote_code(state: State<Shared>) -> CmdResult<remote::Status> {
    let conn = state.conn.lock().unwrap();
    remote::new_code(&conn).map_err(err)?;
    remote::status(&conn, None).map_err(err)
}
