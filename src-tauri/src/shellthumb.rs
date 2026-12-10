//! Keeps Windows File Explorer cover thumbnails registered for `.cbz`, `.cbr`, and `.cb7`.
//! The NSIS installer registers `aion_thumb.dll` on install and removes it on uninstall; this
//! startup check ensures portable/dev builds and upgrades stay registered automatically.

#[cfg(windows)]
pub fn ensure_registered() {
    if std::env::var_os("AION_TEST_HOME").is_some() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let Some(dir) = exe.parent() else { return };
    let dll = dir.join("aion_thumb.dll");
    if !dll.is_file() {
        return;
    }
    let installed = dir.join("uninstall.exe").exists();
    if let Err(e) = register_if_needed(&dll, installed) {
        eprintln!("couldn't register Explorer thumbnails: {e}");
    }
}

#[cfg(not(windows))]
pub fn ensure_registered() {}

#[cfg(windows)]
const CLSID: &str = "{7A4C9E2B-5F81-4D63-A914-C2E8B6F103D5}";
#[cfg(windows)]
const THUMB_IID: &str = "{E357FCCD-A995-4576-B01F-234630154E96}";
#[cfg(windows)]
const FRIENDLY_NAME: &str = "AionComics Thumbnail Provider";
#[cfg(windows)]
const EXTENSIONS: [&str; 3] = [".cbz", ".cbr", ".cb7"];

#[cfg(windows)]
fn read_registered(root: winreg::HKEY) -> (Option<String>, bool) {
    use winreg::RegKey;
    let hive = RegKey::predef(root);
    let inproc = format!(r"Software\Classes\CLSID\{CLSID}\InprocServer32");
    let dll_path = hive.open_subkey(&inproc).and_then(|k| k.get_value::<String, _>("")).ok();
    let exts_ok = EXTENSIONS.iter().all(|ext| {
        let p = format!(r"Software\Classes\{ext}\ShellEx\{THUMB_IID}");
        hive.open_subkey(&p)
            .and_then(|k| k.get_value::<String, _>(""))
            .is_ok_and(|v| v.eq_ignore_ascii_case(CLSID))
    });
    (dll_path, exts_ok)
}

#[cfg(windows)]
fn register_if_needed(dll: &std::path::Path, installed: bool) -> std::io::Result<()> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;

    let want = dll.to_string_lossy().into_owned();
    let (cu_path, cu_exts) = read_registered(HKEY_CURRENT_USER);
    let (lm_path, lm_exts) = read_registered(HKEY_LOCAL_MACHINE);

    // Already registered to this exact DLL (either per-user or per-machine).
    if (cu_path.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(&want)) && cu_exts)
        || (lm_path.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(&want)) && lm_exts)
    {
        return Ok(());
    }

    // For a portable/dev copy, don't override a working registration that already exists on disk.
    if !installed {
        let cu_live = cu_exts && cu_path.as_deref().is_some_and(|p| std::path::Path::new(p).is_file());
        let lm_live = lm_exts && lm_path.as_deref().is_some_and(|p| std::path::Path::new(p).is_file());
        if cu_live || lm_live {
            return Ok(());
        }
    }

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (clsid_key, _) = hkcu.create_subkey(format!(r"Software\Classes\CLSID\{CLSID}"))?;
    clsid_key.set_value("", &FRIENDLY_NAME)?;

    let (inproc, _) = clsid_key.create_subkey("InprocServer32")?;
    inproc.set_value("", &want)?;
    inproc.set_value("ThreadingModel", &"Both")?;

    for ext in EXTENSIONS {
        let (key, _) = hkcu.create_subkey(format!(r"Software\Classes\{ext}\ShellEx\{THUMB_IID}"))?;
        key.set_value("", &CLSID)?;
    }

    use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
    Ok(())
}
