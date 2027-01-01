//! User-bound secrets stay outside library snapshots.
use anyhow::Result;
use std::path::Path;

#[cfg(windows)]
fn transform(bytes: &[u8], protect: bool) -> Result<Vec<u8>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len().try_into()?,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // DPAPI borrows the input for this call and returns a LocalAlloc buffer.
    unsafe {
        let ok = if protect {
            CryptProtectData(&input, null(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut output)
        } else {
            CryptUnprotectData(&input, null_mut(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut output)
        };
        if ok == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        let out = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(out)
    }
}

#[cfg(not(windows))]
fn transform(_: &[u8], _: bool) -> Result<Vec<u8>> {
    anyhow::bail!("Protected storage requires Windows.")
}

pub fn seal(bytes: &[u8]) -> Result<Vec<u8>> {
    transform(bytes, true)
}
pub fn open(bytes: &[u8]) -> Result<Vec<u8>> {
    transform(bytes, false)
}

pub fn save(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, seal(bytes)?)?;
    std::fs::rename(tmp, path)?;
    Ok(())
}

/// Where each site's key is kept, in the app's data folder.
pub const COMIC_VINE: &str = "comicvine.dpapi";
pub const METRON: &str = "metron.dpapi";

/// A kept key, if there is one this Windows account can open.
pub fn key(dir: &Path, file: &str) -> Option<String> {
    String::from_utf8(open(&std::fs::read(dir.join(file)).ok()?).ok()?).ok()
}

pub fn set_key(dir: &Path, file: &str, key: &str) -> Result<()> {
    let path = dir.join(file);
    if key.is_empty() {
        if path.try_exists()? {
            std::fs::remove_file(path)?;
        }
        return Ok(());
    }
    save(&path, key.as_bytes())
}

pub fn migrate(conn: &rusqlite::Connection, dir: &Path, restored: bool) -> Result<Option<String>> {
    let path = dir.join(COMIC_VINE);
    let already_migrated = !restored
        && crate::db::get_setting(conn, "secrets_migrated")?.as_deref() == Some("1");
    if !already_migrated {
        if !restored
            && !path.try_exists()?
            && let Some(key) = crate::db::get_setting(conn, "cv_api_key")?
        {
            set_key(dir, COMIC_VINE, &key)?;
        }
        conn.execute(
            "DELETE FROM settings WHERE key IN ('cv_api_key','remote_on','remote_keys','remote_code')",
            [],
        )?;
        if restored {
            // Devices paired with this PC, or the PC a phone was paired with: each pairs again.
            conn.execute(
                "DELETE FROM settings WHERE key IN ('remote_devices','remote_on_address','pc_address','pc_fingerprint','pc_key','pc_kept')",
                [],
            )?;
        }
        // Older versions stored raw HTTP errors in the queue.
        conn.execute(
            "UPDATE cv_queue SET last_error=NULL WHERE last_error IS NOT NULL AND
            (instr(lower(last_error),'api_key')>0 OR instr(last_error,'://')>0)",
            [],
        )?;
        crate::db::set_setting(conn, "secrets_migrated", "1")?;
    }
    // A different Windows account can restore the library without inheriting this account's key.
    Ok(key(dir, COMIC_VINE))
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    #[test]
    fn backups_cannot_restore_access() {
        let dir = std::env::temp_dir().join(format!("aion-private-{}", std::process::id()));
        // An earlier run may have had the same process id.
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("test.db")).unwrap();
        set_key(&dir, COMIC_VINE, "").unwrap();
        crate::db::set_setting(&conn, "cv_api_key", "private-marker").unwrap();
        assert_eq!(migrate(&conn, &dir, false).unwrap().as_deref(), Some("private-marker"));
        assert!(crate::db::get_setting(&conn, "cv_api_key").unwrap().is_none());
        set_key(&dir, COMIC_VINE, "").unwrap();
        for k in ["cv_api_key", "remote_keys", "remote_on", "remote_code", "remote_devices", "pc_key"] {
            crate::db::set_setting(&conn, k, "old").unwrap();
        }
        assert!(migrate(&conn, &dir, true).unwrap().is_none());
        for k in ["cv_api_key", "remote_keys", "remote_on", "remote_code", "remote_devices", "pc_key"] {
            assert!(crate::db::get_setting(&conn, k).unwrap().is_none());
        }
        drop(conn);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
