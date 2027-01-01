//! Whether the drive the comics are on is there: noticed as it goes and as it comes back, so the
//! window can say so and carry on by itself afterwards.

use crate::{db, files, Shared};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, RwLock};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

/// How often the list of drives is looked at. Windows keeps it, so this never touches a drive.
const EVERY: Duration = Duration::from_secs(1);
/// With the folder gone but its drive there, how many of those pass between looks at the folder.
const LOOKS_APART: u32 = 4;

/// Why the comics can't be reached.
#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Why {
    /// The drive isn't plugged in.
    Unplugged,
    /// It's plugged in under another letter.
    Moved,
    /// The drive is there, but the comics folder isn't on it.
    Folder,
    /// A folder on the network that isn't answering.
    Offline,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Away {
    pub why: Why,
    /// The letter it's missed under ("H:"), when that says which drive is meant.
    pub letter: Option<String>,
    /// The letter it has now.
    pub elsewhere: Option<String>,
}

#[derive(Default)]
pub struct Watch {
    now: RwLock<Option<Away>>,
    asked: Mutex<bool>,
    wake: Condvar,
}

impl Watch {
    pub fn now(&self) -> Option<Away> {
        self.now.read().unwrap().clone()
    }

    pub fn is_away(&self) -> bool {
        self.now.read().unwrap().is_some()
    }

    /// Look at the folder itself at once: something on it couldn't be read.
    pub fn look(&self) {
        *self.asked.lock().unwrap() = true;
        self.wake.notify_all();
    }

    /// Waits for the next turn. True when a look was asked for.
    fn wait(&self) -> bool {
        let asked = self.asked.lock().unwrap();
        let (mut asked, _) = self.wake.wait_timeout_while(asked, EVERY, |a| !*a).unwrap();
        std::mem::take(&mut *asked)
    }
}

/// The drive letters in use, one bit each from A.
#[cfg(windows)]
fn letters() -> u32 {
    unsafe { windows::Win32::Storage::FileSystem::GetLogicalDrives() }
}
#[cfg(not(windows))]
fn letters() -> u32 {
    0
}

/// The letter a path starts with, as its bit.
fn letter_bit(path: &Path) -> Option<u32> {
    let s = path.to_string_lossy();
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
    let b = s.as_bytes();
    (b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic()).then(|| 1 << (b[0].to_ascii_uppercase() - b'A'))
}

/// The letters the folder can't be reached without: its own, and the one a link leads to.
fn needs(root: &Path) -> u32 {
    if !cfg!(windows) {
        return 0;
    }
    letter_bit(root).unwrap_or(0) | letter_bit(&files::real(root)).unwrap_or(0)
}

#[cfg(windows)]
fn on_network(letter: &str) -> bool {
    const DRIVE_REMOTE: u32 = 4;
    unsafe { windows::Win32::Storage::FileSystem::GetDriveTypeW(&windows::core::HSTRING::from(format!("{letter}\\"))) == DRIVE_REMOTE }
}
#[cfg(not(windows))]
fn on_network(_: &str) -> bool {
    false
}

/// Takes as long as the drive does: one that's asleep is waking up, not gone.
fn there(root: &Path) -> bool {
    std::fs::read_dir(root).is_ok()
}

fn why(state: &Shared, root: &Path) -> Away {
    let known = db::get_setting(&state.read(), crate::commands::filework::LIBRARY_DRIVE).ok().flatten().and_then(|v| v.parse::<u32>().ok());
    let letter = letter_bit(root).map(|_| root.to_string_lossy().trim_start_matches(r"\\?\")[..2].to_ascii_uppercase());
    let on = files::drive(root);
    if let Some(d) = &on
        && known.is_none_or(|k| k == d.serial)
    {
        return Away { why: Why::Folder, letter: Some(d.letter.clone()), elsewhere: None };
    }
    // Under another letter, and with the comics on it.
    let found = known.and_then(files::find_drive).filter(|d| {
        let s = root.to_string_lossy();
        let rest = s.trim_start_matches(r"\\?\").get(2..).unwrap_or("").to_string();
        Path::new(&format!("{}{rest}", d.letter)).is_dir()
    });
    if let Some(d) = found {
        return Away { why: Why::Moved, letter, elsewhere: Some(d.letter) };
    }
    match letter {
        Some(l) if on.is_none() && on_network(&l) => Away { why: Why::Offline, letter: Some(l), elsewhere: None },
        // Another drive has its letter: naming it would point at the wrong one.
        Some(l) => Away { why: Why::Unplugged, letter: on.is_none().then_some(l), elsewhere: None },
        None => Away { why: Why::Offline, letter: None, elsewhere: None },
    }
}

/// Whether to look at the folder this turn.
fn due(away: bool, need: u32, before: u32, now: u32, turns: u32) -> bool {
    if away {
        // Nothing to look at until a drive is plugged in, unless its own is there already.
        now != before || (now & need == need && turns >= LOOKS_APART)
    } else {
        now & need != need
    }
}

/// Keeps `state.away` true to what's plugged in, and tells the window ("drive-away").
pub fn start(app: AppHandle, state: Shared) {
    std::thread::spawn(move || {
        let (mut asked, mut turns, mut before, mut need) = (true, 0, letters(), 0);
        let mut last: Option<PathBuf> = None;
        loop {
            let root = state.root();
            let now = letters();
            let changed = root != last;
            if changed {
                need = root.as_deref().and_then(letter_bit).filter(|_| cfg!(windows)).unwrap_or(0);
                last = root.clone();
            }
            turns += 1;
            if let Some(root) = root.as_deref() {
                if asked || changed || due(state.away.is_away(), need, before, now, turns) {
                    turns = 0;
                    if there(root) {
                        need = needs(root);
                        set(&app, &state, None);
                    } else {
                        // Once more before saying so: a loose cable drops a drive for a moment.
                        std::thread::sleep(EVERY);
                        let gone = !there(root);
                        set(&app, &state, gone.then(|| why(&state, root)));
                    }
                }
            } else {
                set(&app, &state, None);
            }
            before = now;
            asked = state.away.wait();
        }
    });
}

fn set(app: &AppHandle, state: &Shared, next: Option<Away>) {
    let was = std::mem::replace(&mut *state.away.now.write().unwrap(), next.clone());
    if was == next {
        return;
    }
    match (&was, &next) {
        // Its notices end with the drive, and a folder held open keeps it from being ejected.
        (None, Some(_)) => *state.watcher.lock().unwrap() = None,
        (Some(_), None) => {
            // Files held open from before it went are no good anymore.
            state.invalidate_paths();
            crate::watch_library(state);
            // What changed on it meanwhile, once things have settled.
            state.changes.touch();
        }
        _ => {}
    }
    let _ = app.emit("drive-away", next);
}

/// Whether the comics can be reached. `look`: something on the drive just failed, so check now and
/// tell the window if that changes the answer.
#[tauri::command]
pub(crate) fn drive_away(state: tauri::State<Shared>, look: bool) -> Option<Away> {
    if look {
        state.away.look();
    }
    state.away.now()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drive_going_and_coming_back_is_looked_at_once() {
        let h = 1 << 7;
        let c = 1 << 2;
        assert_eq!(letter_bit(Path::new(r"H:\Comics")), Some(h));
        assert_eq!(letter_bit(Path::new(r"\\?\h:\Comics")), Some(h));
        assert_eq!(letter_bit(Path::new(r"\\nas\comics")), None);
        // There: nothing to do until its letter goes.
        assert!(!due(false, h, c | h, c | h, 100));
        assert!(due(false, h, c | h, c, 1));
        // Gone: no looking until something is plugged in.
        assert!(!due(true, h, c, c, 100));
        assert!(due(true, h, c, c | h, 1));
        // Its letter is back but the folder wasn't ready: now and then.
        assert!(!due(true, h, c | h, c | h, 1));
        assert!(due(true, h, c | h, c | h, LOOKS_APART));
        // No letter at all (the network): while it's away, now and then.
        assert!(!due(false, 0, c, c, 100));
        assert!(due(true, 0, c, c, LOOKS_APART));
    }
}
