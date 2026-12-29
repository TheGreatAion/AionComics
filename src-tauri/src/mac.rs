//! The parts of macOS the app talks to directly: the Trash, drives, the Keychain, staying awake and
//! a picture of the window.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result, anyhow, bail};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2_foundation::{
    NSActivityOptions, NSFileManager, NSProcessInfo, NSString, NSURL, NSURLResourceKey,
    NSURLVolumeNameKey, NSURLVolumeUUIDStringKey,
};

fn url(path: &Path) -> Result<Retained<NSURL>> {
    // A comic can be a folder of pages, so what it is gets looked up rather than guessed.
    Ok(NSURL::fileURLWithPath_isDirectory(&NSString::from_str(path.to_str().context("Its name can't be read")?), path.is_dir()))
}

// ---------- the Trash ----------

/// Puts a file or folder in the Trash. Returns where in it: the name changes if it's taken there.
pub fn trash(path: &Path) -> Result<PathBuf> {
    autoreleasepool(|_| {
        let mut landed = None;
        NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&*url(path)?, Some(&mut landed))
            .map_err(|e| anyhow!("{}", e.localizedDescription()))?;
        let at = landed.and_then(|u| u.path()).context("The Trash didn't say where it went")?;
        Ok(PathBuf::from(at.to_string()))
    })
}

// ---------- drives ----------

fn volume_text(url: &NSURL, key: &NSURLResourceKey) -> Option<String> {
    let mut value: Option<Retained<AnyObject>> = None;
    unsafe { url.getResourceValue_forKey_error(&mut value, key) }.ok()?;
    value?.downcast::<NSString>().ok().map(|s| s.to_string())
}

pub struct Volume {
    /// "Samsung_T5"
    pub name: String,
    /// The drive's own id, the same wherever it's plugged in. A network drive has none.
    pub uuid: Option<String>,
}

pub fn volume(path: &Path) -> Option<Volume> {
    autoreleasepool(|_| {
        let u = url(path).ok()?;
        unsafe { Some(Volume { name: volume_text(&u, NSURLVolumeNameKey)?, uuid: volume_text(&u, NSURLVolumeUUIDStringKey) }) }
    })
}

// ---------- the Keychain ----------

const SERVICE: &str = "AionComics";
const ACCOUNT: &str = "Saved keys";
static KEY: Mutex<Option<[u8; 32]>> = Mutex::new(None);

/// The key that locks what `secrets` keeps, from your login Keychain. Made the first time it's
/// wanted. Only "there is none" makes a new one: a Keychain that's locked, or that you said no to,
/// is an error, or what's already saved could never be opened again.
pub fn keychain_key() -> Result<[u8; 32]> {
    // Keychain's own code for an item that isn't there.
    const NOT_FOUND: i32 = -25300;
    let mut kept = KEY.lock().unwrap();
    if let Some(key) = *kept {
        return Ok(key);
    }
    let key = match security_framework::passwords::get_generic_password(SERVICE, ACCOUNT) {
        Ok(k) => k.try_into().map_err(|_| anyhow!("AionComics' key in the Keychain is damaged"))?,
        Err(e) if e.code() == NOT_FOUND => {
            let mut new = [0u8; 32];
            getrandom::getrandom(&mut new).map_err(|e| anyhow!("{e}"))?;
            security_framework::passwords::set_generic_password(SERVICE, ACCOUNT, &new)?;
            new
        }
        Err(e) => bail!("The Keychain didn't open: {e}"),
    };
    *kept = Some(key);
    Ok(key)
}

// ---------- staying awake ----------

/// Keeps the Mac from going to sleep, and from slowing AionComics down with its window closed,
/// until it's dropped. The screen can still turn off.
pub struct Activity(Retained<ProtocolObject<dyn NSObjectProtocol>>);

impl Activity {
    pub fn begin(why: &str) -> Self {
        let options = NSActivityOptions::UserInitiated;
        Self(NSProcessInfo::processInfo().beginActivityWithOptions_reason(options, &NSString::from_str(why)))
    }
}

impl Drop for Activity {
    fn drop(&mut self) {
        unsafe { NSProcessInfo::processInfo().endActivity(&self.0) }
    }
}

// ---------- about this Mac ----------

/// "macOS 15.2 (build 24C101)"
pub fn system_name() -> String {
    let s = NSProcessInfo::processInfo().operatingSystemVersionString().to_string();
    format!("macOS {}", s.trim_start_matches("Version ").replace("(Build", "(build"))
}

pub fn memory_bytes() -> u64 {
    NSProcessInfo::processInfo().physicalMemory()
}

/// Whether a MacBook is running on its battery.
pub fn on_battery() -> bool {
    std::process::Command::new("/usr/bin/pmset").args(["-g", "batt"]).output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("'Battery Power'"))
}

// ---------- a picture of the window ----------

/// The page as a PNG, whatever is in front of it. `done` hears it on the main thread.
///
/// # Safety
/// `view` is the window's live WKWebView, and this is the main thread.
pub unsafe fn snapshot(view: *mut std::ffi::c_void, done: impl Fn(Result<Vec<u8>, String>) + 'static) {
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSImage};
    use objc2_foundation::{NSDictionary, NSError};
    let taken = block2::RcBlock::new(move |image: *mut NSImage, error: *mut NSError| {
        let png = unsafe { image.as_ref() }
            .and_then(|i| i.TIFFRepresentation())
            .and_then(|tiff| NSBitmapImageRep::imageRepWithData(&tiff))
            .and_then(|rep| unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) });
        done(match png {
            Some(png) => Ok(png.to_vec()),
            None => Err(unsafe { error.as_ref() }.map(|e| e.localizedDescription().to_string()).unwrap_or_else(|| "Couldn't capture the app window.".into())),
        });
    });
    unsafe {
        let view = &*(view as *const objc2_web_kit::WKWebView);
        view.takeSnapshotWithConfiguration_completionHandler(None, &taken);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_mac_is_described() {
        assert!(system_name().starts_with("macOS 1") || system_name().starts_with("macOS 2"), "{}", system_name());
        assert!(memory_bytes() > 1 << 30);
        assert!(!volume(Path::new("/")).unwrap().name.is_empty());
    }

    /// Writes to the login Keychain, so only when asked: `cargo test --lib keychain -- --ignored`
    #[test]
    #[ignore]
    fn the_keychain_keeps_the_key() {
        let first = keychain_key().unwrap();
        *KEY.lock().unwrap() = None;
        assert_eq!(first, keychain_key().unwrap());
    }
}
