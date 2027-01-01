//! A versioned ZIP, optionally wrapped in an age passphrase envelope.
//! Never extract arbitrary paths from an archive.
use super::*;
use ring::digest::{Context as Hash, SHA256};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::io::{Read, Write};

const MAX_BYTES: u64 = 32 * 1024 * 1024 * 1024;
const MANIFEST: &str = "manifest.json";

#[derive(Serialize, Deserialize)]
struct Manifest {
    version: u32,
    sha256: BTreeMap<String, String>,
}

fn stream(input: &mut impl Read, output: &mut impl Write, limit: u64) -> Result<(String, u64)> {
    let mut hash = Hash::new(&SHA256);
    let mut buf = vec![0u8; 65536];
    let mut total = 0;
    loop {
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        ensure!(total <= limit, "The backup exceeds the size limit.");
        hash.update(&buf[..n]);
        output.write_all(&buf[..n])?;
    }
    Ok((hash.finish().as_ref().iter().map(|b| format!("{b:02x}")).collect(), total))
}

fn art_name(name: &str) -> bool {
    let s = name.strip_prefix("thumbs/prints/").or_else(|| name.strip_prefix("thumbs/"));
    s.and_then(|v| v.strip_suffix(".jpg")).is_some_and(|id| !id.is_empty() && id.len() <= 19 && id.bytes().all(|b| b.is_ascii_digit()))
}

fn pack(db: &Path, thumbs: Option<&Path>, output: &mut File) -> Result<()> {
    let mut zip = zip::ZipWriter::new(output);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).large_file(true);
    let mut manifest = Manifest { version: 1, sha256: Default::default() };
    let mut left = MAX_BYTES;
    let mut add = |name: String, path: &Path| -> Result<()> {
        zip.start_file(&name, opts)?;
        let (hash, len) = stream(&mut File::open(path)?, &mut zip, left)?;
        left -= len;
        manifest.sha256.insert(name, hash);
        Ok(())
    };
    add("library.db".into(), db)?;
    if let Some(root) = thumbs {
        for sub in ["", "prints/"] {
            for entry in fs::read_dir(root.join(sub)).into_iter().flatten() {
                let entry = entry?;
                let name = format!("thumbs/{sub}{}", entry.file_name().to_string_lossy());
                if art_name(&name) && entry.file_type()?.is_file() {
                    add(name, &entry.path())?;
                }
            }
        }
    }
    let bytes = serde_json::to_vec(&manifest)?;
    ensure!(bytes.len() <= 64 * 1024 * 1024, "Too many images. Export without artwork.");
    zip.start_file(MANIFEST, opts)?;
    zip.write_all(&bytes)?;
    zip.finish()?;
    Ok(())
}

pub fn export_current(conn: &Connection, data: &Path, thumbs: Option<&Path>, dest: &Path, password: String) -> Result<()> {
    ensure!(
        dest.is_absolute() && dest.extension().is_some_and(|s| s.eq_ignore_ascii_case("aionbackup")) && !dest.try_exists()?,
        "Choose a new .aionbackup file."
    );
    let parent = dest.parent().context("Choose a destination folder.")?;
    ensure!(!parent.canonicalize()?.starts_with(data.canonicalize()?), "Choose a folder outside AionComics data.");
    let temp = tempfile::tempdir_in(data)?;
    let db = temp.path().join("library.db");
    conn.execute("VACUUM INTO ?1", [db.to_string_lossy()])?;
    let clean = Connection::open(&db)?;
    clean.execute_batch(
        "PRAGMA secure_delete=ON;
        DELETE FROM settings WHERE key IN ('remote_keys','remote_on','remote_code','remote_awake','remote_devices','remote_on_address','pc_address','pc_fingerprint','pc_key','pc_kept','close_note_shown','cv_api_key','yac_write_back','library_drive');
        DELETE FROM jobs; DELETE FROM file_log; DELETE FROM yac_outbox; UPDATE cv_queue SET last_error=NULL;",
    )?;
    drop(clean);
    verify(&db)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    if password.is_empty() {
        pack(&db, thumbs, file.as_file_mut())?;
    } else {
        let mut zip = tempfile::tempfile_in(data)?;
        pack(&db, thumbs, &mut zip)?;
        std::io::Seek::rewind(&mut zip)?;
        let mut enc = age::Encryptor::with_user_passphrase(password.into()).wrap_output(&mut file)?;
        std::io::copy(&mut zip, &mut enc)?;
        enc.finish()?;
    }
    file.as_file().sync_all()?;
    file.persist_noclobber(dest)?;
    Ok(())
}

pub fn unpack(path: &Path, dir: &Path, password: String) -> Result<usize> {
    let mut input = File::open(path)?;
    let mut prefix = [0; 4];
    input.read_exact(&mut prefix)?;
    std::io::Seek::rewind(&mut input)?;
    let file = if &prefix == b"age-" {
        ensure!(!password.is_empty(), "Enter the password for this backup.");
        let id = age::scrypt::Identity::new(password.into());
        let decrypt = age::Decryptor::new(input)?;
        let mut reader = decrypt.decrypt(std::iter::once(&id as &dyn age::Identity)).context("Wrong password or damaged backup.")?;
        let mut zip = tempfile::tempfile_in(dir)?;
        let n = std::io::copy(&mut reader.by_ref().take(MAX_BYTES + 1024 * 1024 * 1024 + 1), &mut zip)?;
        ensure!(n <= MAX_BYTES + 1024 * 1024 * 1024, "Backup too large.");
        std::io::Seek::rewind(&mut zip)?;
        zip
    } else {
        input
    };
    let mut zip = zip::ZipArchive::new(file)?;
    let manifest: Manifest = serde_json::from_reader(zip.by_name(MANIFEST)?.take(64 * 1024 * 1024))?;
    ensure!(
        manifest.version == 1 && manifest.sha256.contains_key("library.db") && zip.len() == manifest.sha256.len() + 1,
        "Unsupported or incomplete backup."
    );
    let mut left = MAX_BYTES;
    for (name, expected) in &manifest.sha256 {
        ensure!(name == "library.db" || art_name(name), "Unexpected file in backup.");
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap())?;
        let (actual, len) = stream(&mut zip.by_name(name)?, &mut File::create_new(path)?, left)?;
        ensure!(actual == *expected, "Checksum failed for {name}.");
        left -= len;
    }
    Ok(manifest.sha256.len() - 1)
}

#[test]
fn checksum_mismatch_is_rejected() -> Result<()> {
    let home = tempfile::tempdir()?;
    let path = home.path().join("modified.aionbackup");
    let mut zip = zip::ZipWriter::new(File::create(&path)?);
    let opts = zip::write::SimpleFileOptions::default();
    zip.start_file("library.db", opts)?;
    std::io::Write::write_all(&mut zip, b"changed")?;
    zip.start_file(MANIFEST, opts)?;
    std::io::Write::write_all(&mut zip, br#"{"version":1,"sha256":{"library.db":"incorrect"}}"#)?;
    zip.finish()?;
    let scratch = tempfile::tempdir()?;
    assert!(unpack(&path, scratch.path(), String::new()).unwrap_err().to_string().contains("Checksum"));
    Ok(())
}

#[test]
fn portable_round_trip() -> Result<()> {
    let home = tempfile::tempdir()?;
    let dest = tempfile::tempdir()?;
    let c = db::open(&home.path().join("library.db"))?;
    db::set_setting(&c, "reader_preferences", "{}")?;
    db::set_setting(&c, "cv_api_key", "private")?;
    db::set_setting(&c, "pc_key", "private")?;
    db::set_setting(&c, "remote_devices", "private")?;
    fs::write(home.path().join("12.jpg"), b"cover")?;
    for password in ["", "testing export"] {
        let path = dest.path().join(format!("set{}.aionbackup", password.len()));
        export_current(&c, home.path(), Some(home.path()), &path, password.into())?;
        let scratch = tempfile::tempdir()?;
        if !password.is_empty() {
            assert!(unpack(&path, scratch.path(), "incorrect".into()).is_err());
        }
        assert_eq!(unpack(&path, scratch.path(), password.into())?, 1);
        let db = db::open_readonly(&scratch.path().join("library.db"))?;
        assert_eq!(db::get_setting(&db, "reader_preferences")?.as_deref(), Some("{}"));
        for k in ["cv_api_key", "pc_key", "remote_devices"] {
            assert!(db::get_setting(&db, k)?.is_none());
        }
        assert_eq!(fs::read(scratch.path().join("thumbs/12.jpg"))?, b"cover");
    }
    assert!(!art_name("thumbs/../12.jpg"));
    Ok(())
}
