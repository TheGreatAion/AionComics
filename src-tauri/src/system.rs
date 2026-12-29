//! What the app asks of the system it runs on, the same way on Windows and on a Mac: opening a web
//! page or a folder, showing a file, and what things are called there.

use std::path::Path;

use anyhow::Result;

/// What deleted files go into.
pub const BIN: &str = if cfg!(windows) { "Recycle Bin" } else { "Trash" };

#[cfg(not(windows))]
const OPEN: &str = if cfg!(target_os = "macos") { "/usr/bin/open" } else { "xdg-open" };

/// Starts a helper program and lets it be. Waited for on a thread, or it stays listed after it ends.
#[cfg(not(windows))]
fn start(cmd: &mut std::process::Command) -> Result<()> {
    let mut child = cmd.spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// A web page, in the default browser.
pub fn open_url(url: &str) -> Result<()> {
    #[cfg(windows)]
    std::process::Command::new("explorer").arg(url).spawn()?;
    #[cfg(not(windows))]
    start(std::process::Command::new(OPEN).arg(url))?;
    Ok(())
}

/// A folder, in Explorer or Finder.
pub fn open_folder(dir: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Quoted as Explorer wants it: passed the usual way, a path with spaces makes it open your
        // Documents (or the C: drive) instead.
        std::process::Command::new("explorer").raw_arg(format!("\"{}\"", dir.display())).spawn()?;
    }
    #[cfg(not(windows))]
    start(std::process::Command::new(OPEN).arg(dir))?;
    Ok(())
}

/// A file selected in its folder, in Explorer or Finder.
pub fn reveal(file: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("explorer").raw_arg(format!("/select,\"{}\"", file.display())).spawn()?;
    }
    #[cfg(target_os = "macos")]
    start(std::process::Command::new(OPEN).arg("-R").arg(file))?;
    #[cfg(not(any(windows, target_os = "macos")))]
    open_folder(file.parent().unwrap_or(file))?;
    Ok(())
}

/// The AionComics.app this program is in, on a Mac.
#[cfg(target_os = "macos")]
pub fn bundle() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let app = exe.parent()?.parent()?.parent()?;
    app.extension().is_some_and(|e| e == "app").then(|| app.to_path_buf())
}

/// Start AionComics again a moment after this copy has gone (with only one copy allowed at a
/// time, a new one started straight away would hand over to this one and quit).
pub fn relaunch() -> Result<()> {
    let exe = std::env::current_exe()?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = std::process::Command::new("cmd");
        // cmd reads its own quoting, so the line goes through as written. No console window,
        // and not tied to this process.
        cmd.raw_arg(format!("/C ping -n 3 127.0.0.1 >nul & start \"\" \"{}\"", exe.display()));
        cmd.creation_flags(0x0800_0000 | 0x0000_0008);
        cmd.spawn()?;
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::process::CommandExt;
        let mut cmd = std::process::Command::new("/bin/sh");
        #[cfg(target_os = "macos")]
        let app = bundle();
        #[cfg(not(target_os = "macos"))]
        let app: Option<std::path::PathBuf> = None;
        match app {
            Some(app) => cmd.args(["-c", "sleep 2; exec \"$0\" \"$1\"", OPEN]).arg(app),
            None => cmd.args(["-c", "sleep 2; exec \"$0\""]).arg(exe),
        };
        cmd.process_group(0).spawn()?;
    }
    Ok(())
}
