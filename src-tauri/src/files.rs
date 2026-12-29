//! The one way AionComics changes anything in the comics folder. Everything that adds, moves or
//! throws away a file goes through here, so the rules live in one place:
//!
//! - nothing outside the comics folder is touched, except an original you asked to have put in the
//!   Recycle Bin after it was copied in;
//! - nothing is ever overwritten: a new file is written under a temporary name, made sure of on the
//!   drive, checked that it opens, and only then given its name, and only if that name is free;
//! - nothing is deleted for good: files go to the Recycle Bin, and only when it has room for them
//!   without pushing out what's already in it (a full Recycle Bin quietly deletes its oldest things).
//!   On a Mac that's the Trash, which has no such limit.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::Serialize;

use crate::system::BIN;

/// A path written the one way Windows writes it ("H:\\DC\\Saga"), so the same place always reads the
/// same: a folder joined with a place kept with forward slashes otherwise comes out mixed.
pub fn plain_path(p: &Path) -> PathBuf {
    if cfg!(windows) { PathBuf::from(p.to_string_lossy().replace('/', "\\")) } else { p.to_path_buf() }
}

/// The temporary name a file is written under until it's checked. Never seen as a comic by a scan.
pub fn part_path(dest: &Path) -> PathBuf {
    let name = dest.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    dest.with_file_name(format!("{name}.aion-part"))
}

/// `path` resolved, refusing anything that isn't strictly inside `root`. For a path that doesn't
/// exist yet, its nearest existing folder is what's checked.
pub fn inside(root: &Path, path: &Path) -> Result<PathBuf> {
    let root_real = std::fs::canonicalize(root).with_context(|| format!("The comics folder ({}) isn't available", root.display()))?;
    let mut probe = path.to_path_buf();
    while !probe.exists() {
        match probe.parent() {
            Some(p) => probe = p.to_path_buf(),
            None => bail!("Refusing an odd place: {}", path.display()),
        }
    }
    let real = std::fs::canonicalize(&probe)?;
    if !real.starts_with(&root_real) || (real == root_real && probe == path) {
        bail!("Refusing to change anything but what's inside the comics folder");
    }
    Ok(path.to_path_buf())
}

/// A relative place inside the comics folder ("DC/Batman/Batman 001.cbz"), refusing `..` and the like.
pub fn rel_ok(rel: &str) -> Result<()> {
    if rel.is_empty() || rel.split('/').any(|p| p.is_empty() || p == "." || p == "..") || rel.contains('\\') || (cfg!(windows) && rel.contains(':')) {
        bail!("Refusing an odd place: {rel}");
    }
    Ok(())
}

const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3",
    "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// A name Windows keeps for itself ("CON", "nul.txt"): no file or folder can have it.
pub fn reserved(name: &str) -> bool {
    let first = name.split(['.', ' ']).next().unwrap_or("").to_ascii_uppercase();
    RESERVED.contains(&first.as_str())
}

/// Longest whole path Explorer and most programs cope with.
#[cfg(not(target_os = "macos"))]
pub const LONGEST_PATH: usize = 259;
/// Longest whole path macOS takes, less the few letters a name has while it's being written.
#[cfg(target_os = "macos")]
pub const LONGEST_PATH: usize = 1000;

/// What's wrong with a file name for Windows, and a name the copy could be given instead (the
/// original keeps its own). `room` is how many characters the name can take before the whole path
/// is too long.
#[cfg(not(target_os = "macos"))]
pub fn bad_name(name: &str, room: usize) -> Option<(&'static str, String)> {
    let path = Path::new(name);
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let clean: String = stem.chars().map(|c| if c < ' ' || "<>:\"/\\|?*".contains(c) { ' ' } else { c }).collect();
    let mut fixed = clean.trim_end_matches(['.', ' ']).trim_start().to_string();
    let first = fixed.split(['.', ' ']).next().unwrap_or("").to_ascii_uppercase();
    let mut why = None;
    if clean != stem {
        why = Some("has characters Windows doesn't allow");
    }
    if fixed.len() != clean.len() {
        why = why.or(Some("ends with a dot or a space"));
    }
    if RESERVED.contains(&first.as_str()) {
        why = why.or(Some("is one Windows keeps for itself"));
        fixed = format!("{fixed} (book)");
    }
    if fixed.is_empty() {
        fixed = "Book".into();
    }
    if fixed.chars().count() + ext.chars().count() > room {
        why = why.or(Some("makes the whole path too long for Windows"));
        let keep = room.saturating_sub(ext.chars().count()).max(8);
        fixed = fixed.chars().take(keep).collect::<String>().trim_end_matches(['.', ' ']).to_string();
    }
    why.map(|w| (w, format!("{fixed}{ext}")))
}

/// What's wrong with a file name for macOS, and a name the copy could be given instead. Almost
/// anything goes there; lengths are counted in bytes, so an accented letter takes two or more.
#[cfg(target_os = "macos")]
pub fn bad_name(name: &str, room: usize) -> Option<(&'static str, String)> {
    // A name has 255, and needs ten while the book is being written (`part_path`).
    let room = room.min(245);
    let path = Path::new(name);
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let mut fixed: String = stem.chars().map(|c| if c < ' ' || "\\:".contains(c) { ' ' } else { c }).collect();
    let mut why = (fixed != stem).then_some("has characters that can't be used");
    if fixed.len() + ext.len() > room {
        why = why.or(Some("is too long"));
        let keep = room.saturating_sub(ext.len()).max(8);
        while fixed.len() > keep {
            fixed.pop();
        }
    }
    let fixed = fixed.trim();
    why.map(|w| (w, format!("{}{ext}", if fixed.is_empty() { "Book" } else { fixed })))
}

/// Write a new file at `dest` with `write` (which fills the path it's given), then make sure of it
/// on the drive, check it opens as a comic, and give it its name, only if nothing has that name.
/// `noted` hears the temporary name first, so an unfinished one can be cleaned up after a crash.
pub fn write_new(dest: &Path, noted: &mut dyn FnMut(&Path), write: &mut dyn FnMut(&Path) -> Result<()>) -> Result<()> {
    if dest.exists() {
        bail!("Something is already called that there");
    }
    // A folder made for it (a new series) goes again if the book doesn't make it in.
    let made = dest.parent().filter(|d| !d.exists()).map(Path::to_path_buf);
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(crate::intake::as_folder(dir))?;
    }
    let part = part_path(dest);
    noted(&part);
    let done = (|| -> Result<()> {
        write(&part)?;
        std::fs::File::options().write(true).open(&part)?.sync_all()?;
        check_opens(&part)?;
        rename_new(&part, dest)
    })();
    if done.is_err() {
        // Only ever our own unfinished file, and the folder made for it if it's left empty.
        let _ = std::fs::remove_file(&part);
        if let Some(dir) = made {
            remove_if_empty(&dir);
        }
    }
    done
}

/// A comic file that can be read: its pages can be listed.
pub fn check_opens(path: &Path) -> Result<()> {
    let listing = crate::archive::list(path).context("The copy couldn't be read")?;
    if listing.pages.is_empty() {
        bail!("The copy has no pages");
    }
    Ok(())
}

/// Give a file or folder a new name or place on the same drive, failing (never replacing) if
/// something is already there.
pub fn rename_new(from: &Path, to: &Path) -> Result<()> {
    if to.exists() {
        bail!("Something is already called that there");
    }
    #[cfg(windows)]
    {
        use windows::core::HSTRING;
        use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVE_FILE_FLAGS};
        // No MOVEFILE_REPLACE_EXISTING: Windows itself refuses if the name is taken.
        unsafe { MoveFileExW(&HSTRING::from(from.as_os_str()), &HSTRING::from(to.as_os_str()), MOVE_FILE_FLAGS(0)) }
            .with_context(|| format!("Couldn't move {}", from.display()))?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::ffi::OsStrExt;
        let c = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes());
        // RENAME_EXCL: macOS itself refuses if the name is taken.
        if unsafe { libc::renamex_np(c(from)?.as_ptr(), c(to)?.as_ptr(), libc::RENAME_EXCL) } == 0 {
            return Ok(());
        }
        let e = std::io::Error::last_os_error();
        // Some drives (exFAT, network ones) don't know how; the look above has to do there.
        if !matches!(e.raw_os_error(), Some(libc::ENOTSUP | libc::EINVAL)) {
            return Err(e).with_context(|| format!("Couldn't move {}", from.display()));
        }
    }
    #[cfg(not(windows))]
    {
        std::fs::rename(from, to)?;
        Ok(())
    }
}

/// Remove a folder, only when it has nothing in it.
pub fn remove_if_empty(dir: &Path) -> bool {
    std::fs::remove_dir(crate::intake::as_folder(dir)).is_ok()
}

// ---------- the drive ----------

/// The drive a path is on, as the system knows it.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Drive {
    /// "H:", or its name on a Mac: "Samsung_T5".
    pub letter: String,
    /// "Samsung_T5" (nothing on a Mac)
    pub label: String,
    /// A number for the drive, the same whatever letter or place it gets.
    pub serial: u32,
    pub free: u64,
}

/// Where a path really is, past any link on the way: the nearest folder of it that's there resolved
/// and the rest put back (the file, even its folder, may be gone), written plainly with no `\\?\`.
pub fn real(p: &Path) -> PathBuf {
    let p = plain_path(p);
    let mut base = p.parent();
    let mut rest: Vec<&std::ffi::OsStr> = p.file_name().into_iter().collect();
    let mut resolved = None;
    while let Some(dir) = base {
        if let Ok(d) = std::fs::canonicalize(dir) {
            resolved = Some(rest.iter().rev().fold(d, |acc, part| acc.join(part)));
            break;
        }
        rest.extend(dir.file_name());
        base = dir.parent();
    }
    let r = resolved.unwrap_or(p);
    let s = r.to_string_lossy();
    PathBuf::from(s.strip_prefix(r"\\?\").unwrap_or(&s))
}

/// The drive a path is really on ("H:\"), past any link on the way there.
#[cfg(windows)]
fn drive_root(path: &Path) -> Option<String> {
    let path = real(path);
    let s = path.to_string_lossy();
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
    let b = s.as_bytes();
    (b.len() >= 2 && b[1] == b':').then(|| format!("{}:\\", s[..1].to_ascii_uppercase()))
}

#[cfg(windows)]
pub fn drive(path: &Path) -> Option<Drive> {
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetVolumeInformationW};
    let root = drive_root(path)?;
    let mut label = [0u16; 261];
    let mut serial = 0u32;
    unsafe { GetVolumeInformationW(&HSTRING::from(&root), Some(&mut label), Some(&mut serial), None, None, None) }.ok()?;
    let mut free = 0u64;
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(&root), Some(&mut free), None, None) }.ok()?;
    let end = label.iter().position(|c| *c == 0).unwrap_or(label.len());
    Some(Drive { letter: root[..2].to_string(), label: String::from_utf16_lossy(&label[..end]), serial, free })
}

/// What macOS says about the drive a path is on. None for a drive that isn't there: its place under
/// /Volumes goes with it, and what's left of the path is on the Mac's own drive.
#[cfg(target_os = "macos")]
fn mounted(path: &Path) -> Option<(libc::statfs, String)> {
    use std::os::unix::ffi::OsStrExt;
    // The Mac's own drive is listed under /Volumes too, as a link to /.
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| real(path));
    let there = path.ancestors().find(|p| p.exists())?;
    let name = std::ffi::CString::new(there.as_os_str().as_bytes()).ok()?;
    let mut s: libc::statfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statfs(name.as_ptr(), &mut s) } != 0 {
        return None;
    }
    let at = unsafe { std::ffi::CStr::from_ptr(s.f_mntonname.as_ptr()) }.to_string_lossy().into_owned();
    (at.starts_with("/Volumes/") || !path.starts_with("/Volumes")).then_some((s, at))
}

/// What a drive is called: its folder under /Volumes, which no two share ("Untitled 1"), or the
/// name of the Mac's own ("Macintosh HD").
#[cfg(target_os = "macos")]
fn drive_name(at: &str) -> String {
    let at = Path::new(at);
    match at.file_name() {
        Some(name) if at.starts_with("/Volumes") => name.to_string_lossy().into_owned(),
        _ => crate::mac::volume(Path::new("/")).map_or_else(|| "This Mac".into(), |v| v.name),
    }
}

#[cfg(target_os = "macos")]
pub fn drive(path: &Path) -> Option<Drive> {
    let (s, at) = mounted(path)?;
    let v = crate::mac::volume(Path::new(&at));
    // A network drive has no id of its own: its address does as well.
    let id = v.as_ref().and_then(|v| v.uuid.clone()).unwrap_or_else(|| unsafe { std::ffi::CStr::from_ptr(s.f_mntfromname.as_ptr()) }.to_string_lossy().into_owned());
    Some(Drive { letter: drive_name(&at), label: String::new(), serial: crc32fast::hash(id.as_bytes()), free: s.f_bavail * u64::from(s.f_bsize) })
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn drive(_: &Path) -> Option<Drive> {
    None
}

/// The drive with this number, if it's plugged in under any name.
#[cfg(target_os = "macos")]
pub fn find_drive(serial: u32) -> Option<Drive> {
    std::fs::read_dir("/Volumes").ok()?.flatten().filter_map(|e| drive(&e.path())).find(|d| d.serial == serial)
}

/// The drive with this number, if it's plugged in under any letter.
#[cfg(not(target_os = "macos"))]
pub fn find_drive(serial: u32) -> Option<Drive> {
    ('C'..='Z').filter_map(|l| drive(Path::new(&format!("{l}:\\")))).find(|d| d.serial == serial)
}

/// Whether the comics folder answers within a few seconds. A sleeping or failing drive can hang
/// any look at it, so the look happens on its own thread.
pub fn answers(root: &Path) -> bool {
    let (tx, rx) = std::sync::mpsc::channel();
    let root = root.to_path_buf();
    std::thread::spawn(move || {
        let _ = tx.send(root.is_dir() && std::fs::read_dir(&root).is_ok());
    });
    rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap_or(false)
}

/// Room always left spare on a drive after copying.
pub const SPARE: u64 = 2 << 30;

// ---------- the Recycle Bin ----------

/// A drive's Recycle Bin.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Bin {
    pub letter: String,
    /// How much it holds, when that could be found.
    pub capacity: Option<u64>,
    /// How much is in it now.
    pub used: u64,
    /// Why it can't take anything at all ("off", "none" for a drive without one).
    pub missing: Option<&'static str>,
    /// It takes whatever the drive holds, as a Mac's Trash does.
    pub endless: bool,
}

impl Bin {
    /// Whether `bytes` more fit without pushing anything out. An unknown size is taken as the
    /// smallest Windows would give it.
    pub fn fits(&self, bytes: u64) -> bool {
        self.missing.is_none() && (self.endless || self.used + bytes <= self.capacity.unwrap_or(0))
    }
}

#[cfg(windows)]
pub fn bin(path: &Path) -> Bin {
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetVolumeNameForVolumeMountPointW};
    use windows::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};
    let root = drive_root(path).unwrap_or_default();
    let mut out = Bin { letter: root.get(..2).unwrap_or("").to_string(), capacity: None, used: 0, missing: None, endless: false };
    let h = HSTRING::from(&root);
    // Fixed drives have one; removable sticks, network drives and the like don't.
    const DRIVE_FIXED: u32 = 3;
    if unsafe { GetDriveTypeW(&h) } != DRIVE_FIXED {
        out.missing = Some("none");
        return out;
    }
    let mut info = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    if unsafe { SHQueryRecycleBinW(&h, &mut info) }.is_ok() {
        out.used = info.i64Size.max(0) as u64;
    }
    // Its size is kept per drive, under the drive's own name.
    let mut name = [0u16; 64];
    if unsafe { GetVolumeNameForVolumeMountPointW(&h, &mut name) }.is_ok() {
        let s = String::from_utf16_lossy(&name[..name.iter().position(|c| *c == 0).unwrap_or(0)]);
        if let (Some(a), Some(b)) = (s.find('{'), s.rfind('}')) {
            let key = format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume\{}", &s[a..=b]);
            if let Ok(k) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey(key) {
                if k.get_value::<u32, _>("NukeOnDelete").unwrap_or(0) != 0 {
                    out.missing = Some("off");
                }
                if let Ok(mb) = k.get_value::<u32, _>("MaxCapacity") {
                    out.capacity = Some(u64::from(mb) << 20);
                }
            }
        }
    }
    if out.capacity.is_none() {
        // Windows' own starting size: about a twentieth of the drive.
        let mut total = 0u64;
        if unsafe { GetDiskFreeSpaceExW(&h, None, Some(&mut total), None) }.is_ok() {
            out.capacity = Some(total / 20);
        }
    }
    out
}

/// Files on a Mac stay on their own drive in the Trash, so there's always room. Network drives are
/// taken to have none.
#[cfg(target_os = "macos")]
pub fn bin(path: &Path) -> Bin {
    let on = mounted(path);
    let local = on.as_ref().is_some_and(|(s, _)| s.f_flags & libc::MNT_LOCAL as u32 != 0);
    Bin { letter: on.map(|(_, at)| drive_name(&at)).unwrap_or_default(), capacity: None, used: 0, missing: (!local).then_some("none"), endless: true }
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn bin(_: &Path) -> Bin {
    Bin { letter: String::new(), capacity: None, used: 0, missing: Some("none"), endless: false }
}

/// Put one file or folder in the Recycle Bin, trying again a few times while another program
/// has it open. The room was checked beforehand, for everything going at once.
pub fn recycle(path: &Path) -> Result<()> {
    let mut last = None;
    for wait in [0u64, 400, 1200, 2500] {
        std::thread::sleep(std::time::Duration::from_millis(wait));
        #[cfg(target_os = "macos")]
        let done = put_in_trash(path);
        #[cfg(not(target_os = "macos"))]
        let done = trash::delete(path);
        match done {
            Ok(()) => return Ok(()),
            Err(e) => last = Some(e),
        }
        if !path.exists() {
            return Ok(());
        }
    }
    bail!("Couldn't put {} in the {BIN} ({}). Another program may have it open.", path.display(), last.map(|e| e.to_string()).unwrap_or_default())
}

/// Bring files back from the Recycle Bin to where they were. Returns how many came back.
#[cfg(windows)]
pub fn unrecycle(paths: &[PathBuf]) -> Result<usize> {
    // Windows notes the real folder a file was in, past any link (a junction, a mapped folder),
    // so both sides are compared as their real folders.
    let key = |p: &Path| real(p).to_string_lossy().to_lowercase();
    let wanted: std::collections::HashSet<String> = paths.iter().map(|p| key(p)).collect();
    let mut items: Vec<trash::TrashItem> = trash::os_limited::list()?.into_iter().filter(|i| wanted.contains(&key(&i.original_path()))).collect();
    // The newest of each, if the same place was thrown away more than once.
    items.sort_by_key(|i| std::cmp::Reverse(i.time_deleted));
    let mut seen = std::collections::HashSet::new();
    items.retain(|i| seen.insert(key(&i.original_path())));
    // Something new at the old place stays: nothing is overwritten.
    items.retain(|i| !i.original_path().exists());
    let n = items.len();
    // Windows puts a file back only into a folder that's there: a series folder that went once it
    // was empty is made again first, as Explorer's own Restore does.
    for i in &items {
        std::fs::create_dir_all(crate::intake::as_folder(&i.original_parent))?;
    }
    if n > 0 {
        trash::os_limited::restore_all(items)?;
    }
    Ok(n)
}

/// Where what AionComics put in the Trash went, a line each: macOS keeps no list a program can read.
#[cfg(target_os = "macos")]
pub static TRASHED: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

#[cfg(target_os = "macos")]
#[derive(Serialize, serde::Deserialize)]
struct Trashed {
    from: PathBuf,
    to: PathBuf,
    /// How to know it's still the same thing there.
    size: u64,
    changed: i64,
}

#[cfg(target_os = "macos")]
fn trashed_list() -> PathBuf {
    TRASHED.get().cloned().unwrap_or_else(|| std::env::temp_dir().join(format!("aion-trashed-{}.json", std::process::id())))
}

#[cfg(target_os = "macos")]
fn size_and_time(p: &Path) -> std::io::Result<(u64, i64)> {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(p).map(|m| (m.len(), m.mtime()))
}

#[cfg(target_os = "macos")]
fn put_in_trash(path: &Path) -> Result<()> {
    use std::io::Write;
    static WRITING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let (size, changed) = size_and_time(path)?;
    let from = real(path);
    let to = crate::mac::trash(path)?;
    // It's in the Trash whether or not this can be written down; only putting it back needs it.
    let _one = WRITING.lock().unwrap();
    let list = trashed_list();
    if std::fs::metadata(&list).is_ok_and(|m| m.len() > 4 << 20) {
        let old = std::fs::read_to_string(&list).unwrap_or_default();
        let lines: Vec<&str> = old.lines().collect();
        let _ = std::fs::write(&list, lines[lines.len() / 2..].join("\n") + "\n");
    }
    if let Ok(line) = serde_json::to_string(&Trashed { from, to, size, changed })
        && let Ok(mut f) = std::fs::File::options().create(true).append(true).open(&list)
    {
        let _ = writeln!(f, "{line}");
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn unrecycle(paths: &[PathBuf]) -> Result<usize> {
    let list = std::fs::read_to_string(trashed_list()).unwrap_or_default();
    let list: Vec<Trashed> = list.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    let mut n = 0;
    for path in paths {
        // Something new at the old place stays: nothing is overwritten.
        if path.exists() {
            continue;
        }
        let from = real(path);
        // The newest, if the same place was thrown away more than once.
        for t in list.iter().rev().filter(|t| t.from == from) {
            match size_and_time(&t.to) {
                Ok(now) if now == (t.size, t.changed) => {}
                Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => bail!("macOS didn't let AionComics into the Trash. Drag it back out yourself and the book returns"),
                _ => continue,
            }
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            rename_new(&t.to, path)?;
            n += 1;
            break;
        }
    }
    Ok(n)
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn unrecycle(_: &[PathBuf]) -> Result<usize> {
    bail!("Not on this system")
}

// ---------- staying awake ----------

/// Keeps the PC from sleeping while it's held (a sleeping PC drops a USB drive mid-copy).
pub struct Awake {
    #[cfg(target_os = "macos")]
    _activity: crate::mac::Activity,
}

impl Awake {
    pub fn hold() -> Awake {
        #[cfg(windows)]
        unsafe {
            use windows::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED};
            SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED);
        }
        Awake {
            #[cfg(target_os = "macos")]
            _activity: crate::mac::Activity::begin("Working on comics"),
        }
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            use windows::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS};
            SetThreadExecutionState(ES_CONTINUOUS);
        }
    }
}

/// A library book can be a directory of pages. Never recycle or move a
/// directory as a single book if it would take other files along with it.
pub fn check_page_folder(path: &Path) -> Result<u64> {
    let mut bytes = 0;
    let mut any = false;
    for item in std::fs::read_dir(path)? {
        let item = item?;
        if !item.file_type()?.is_file() || !crate::archive::is_image(&item.file_name().to_string_lossy()) {
            bail!("{} also contains other files or folders. Move those out first.", path.display());
        }
        any = true;
        bytes += item.metadata()?.len();
    }
    anyhow::ensure!(any, "This page folder is empty.");
    Ok(bytes)
}

// ---------- telling books apart ----------

/// A quick fingerprint of a file: its size and a checksum of its first and last 16 KB. Enough to
/// know a book again after it was moved or renamed, without reading it all.
pub fn fingerprint(path: &Path) -> Result<String> {
    use std::io::{Read, Seek, SeekFrom};
    const SPAN: u64 = 16 << 10;
    let mut f = std::fs::File::open(path)?;
    let size = f.metadata()?.len();
    let mut h = crc32fast::Hasher::new();
    let mut buf = vec![0u8; SPAN as usize];
    let n = f.read(&mut buf)?;
    h.update(&buf[..n]);
    if size > SPAN * 2 {
        f.seek(SeekFrom::Start(size - SPAN))?;
        let n = f.read(&mut buf)?;
        h.update(&buf[..n]);
    }
    Ok(format!("{size}-{:08x}", h.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn names_macos_wont_take() {
        assert!(bad_name("What? CON.cbz", 900).is_none());
        assert_eq!(bad_name("Batman: Year One.cbz", 900).unwrap().1, "Batman  Year One.cbz");
        let (why, fixed) = bad_name(&format!("{}.cbz", "é".repeat(200)), 900).unwrap();
        assert_eq!(why, "is too long");
        assert!(fixed.len() <= 245 && fixed.ends_with("é.cbz"), "{fixed}");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn trash_and_back() {
        // Beside the project: the Trash is per drive, and temporary folders are cleaned up around it.
        let base = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let book = base.path().join("Saga/Saga 001.cbz");
        std::fs::create_dir_all(book.parent().unwrap()).unwrap();
        std::fs::write(&book, "pages").unwrap();
        assert!(bin(&book).fits(u64::MAX / 2));
        recycle(&book).unwrap();
        assert!(!book.exists());
        std::fs::remove_dir(book.parent().unwrap()).unwrap();
        assert_eq!(unrecycle(std::slice::from_ref(&book)).unwrap(), 1);
        assert_eq!(std::fs::read(&book).unwrap(), b"pages");
        assert_eq!(unrecycle(std::slice::from_ref(&book)).unwrap(), 0);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_drive_that_is_gone_is_not_the_macs_own() {
        assert!(drive(Path::new("/Volumes/Not plugged in/Comics")).is_none());
        let own = drive(Path::new("/")).unwrap();
        assert!(own.free > 0 && find_drive(own.serial).is_some_and(|d| d.letter == own.letter));
    }

    #[test]
    fn nothing_is_renamed_over() {
        let base = tempfile::tempdir().unwrap();
        let (a, b, c) = (base.path().join("a"), base.path().join("b"), base.path().join("c"));
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        assert!(rename_new(&a, &b).is_err());
        assert_eq!(std::fs::read(&b).unwrap(), b"b");
        rename_new(&a, &c).unwrap();
        assert!(!a.exists() && c.exists());
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn names_windows_wont_take() {
        assert!(bad_name("Saga 001.cbz", 200).is_none());
        let (why, fixed) = bad_name("CON v01.cbz", 200).unwrap();
        assert_eq!((why, fixed.as_str()), ("is one Windows keeps for itself", "CON v01 (book).cbz"));
        assert_eq!(bad_name("What?.cbz", 200).unwrap().1, "What.cbz");
        assert_eq!(bad_name("Trailing. .cbz", 200).unwrap().1, "Trailing.cbz");
        assert_eq!(crate::intake::safe_folder("Con"), "Con (series)");
        assert_eq!(crate::intake::safe_folder("Conan"), "Conan");
        let (why, fixed) = bad_name("A very long name indeed.cbz", 15).unwrap();
        assert_eq!(why, "makes the whole path too long for Windows");
        assert!(fixed.ends_with(".cbz") && fixed.chars().count() <= 15, "{fixed}");
    }

    #[test]
    fn never_overwrites_or_leaves_parts() {
        let base = std::env::temp_dir().join(format!("aion-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let dest = base.join("Saga 001.cbz");
        std::fs::write(&dest, b"mine").unwrap();
        let mut noted = |_: &Path| {};
        assert!(write_new(&dest, &mut noted, &mut |p| Ok(std::fs::write(p, b"theirs")?)).is_err());
        assert_eq!(std::fs::read(&dest).unwrap(), b"mine", "never overwrites");
        // Something that isn't a comic is caught before it gets its name, and cleaned up.
        let other = base.join("Saga 002.cbz");
        assert!(write_new(&other, &mut noted, &mut |p| Ok(std::fs::write(p, b"not a comic")?)).is_err());
        assert!(!other.exists() && !part_path(&other).exists());
        // A real one goes in.
        let good = base.join("Saga 003.cbz");
        write_new(&good, &mut noted, &mut |p| {
            let mut z = zip::ZipWriter::new(std::fs::File::create(p)?);
            z.start_file("001.jpg", zip::write::SimpleFileOptions::default())?;
            std::io::Write::write_all(&mut z, b"jpeg")?;
            z.finish()?;
            Ok(())
        })
        .unwrap();
        assert!(good.exists() && !part_path(&good).exists());
        // Moving onto a taken name fails and leaves both.
        assert!(rename_new(&good, &dest).is_err());
        assert!(good.exists() && std::fs::read(&dest).unwrap() == b"mine");
        assert!(inside(&base, &base).is_err(), "the comics folder itself is off limits");
        if cfg!(windows) {
            assert_eq!(plain_path(Path::new(r"C:\Comics/DC/Saga 001.cbz")), PathBuf::from(r"C:\Comics\DC\Saga 001.cbz"));
        }
        assert!(inside(&base, &base.join("x/y.cbz")).is_ok());
        assert!(inside(&base.join("x"), &base.join("y.cbz")).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[cfg(windows)]
    #[test]
    fn links_are_followed_to_the_real_folder() {
        let base = std::env::temp_dir().join(format!("aion-link-{}", std::process::id()));
        let _ = std::process::Command::new("cmd").args(["/c", "rmdir"]).arg(base.join("link")).output();
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("real/DC")).unwrap();
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(base.join("link")).arg(base.join("real")).output().unwrap();
        assert!(made.status.success());
        let through = real(&base.join("link").join("DC").join("Gone.cbz"));
        let direct = real(&base.join("real").join("DC").join("Gone.cbz"));
        assert_eq!(through, direct, "a file that's gone, through the link, is the same place");
        // Its folder gone too.
        let deeper = real(&base.join("link").join("DC").join("Gone").join("Gone 001.cbz"));
        assert_eq!(deeper, real(&base.join("real").join("DC").join("Gone").join("Gone 001.cbz")));
        assert!(deeper.to_string_lossy().contains("real"), "{}", deeper.display());
        assert!(!through.to_string_lossy().starts_with(r"\\?\"));
        let _ = std::process::Command::new("cmd").args(["/c", "rmdir"]).arg(base.join("link")).output();
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn fingerprints_tell_files_apart() {
        let base = std::env::temp_dir().join(format!("aion-fp-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        let (a, b) = (base.join("a"), base.join("b"));
        std::fs::write(&a, vec![1u8; 100_000]).unwrap();
        std::fs::write(&b, vec![2u8; 100_000]).unwrap();
        assert_ne!(fingerprint(&a).unwrap(), fingerprint(&b).unwrap());
        std::fs::copy(&a, &b).unwrap();
        assert_eq!(fingerprint(&a).unwrap(), fingerprint(&b).unwrap());
        let _ = std::fs::remove_dir_all(&base);
    }
}
