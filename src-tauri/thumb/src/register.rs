//! Windows registry registration for the AionComics Explorer thumbnail provider.

pub const CLSID_STR: &str = "{7A4C9E2B-5F81-4D63-A914-C2E8B6F103D5}";
pub const THUMBNAIL_PROVIDER_IID_STR: &str = "{E357FCCD-A995-4576-B01F-234630154E96}";
pub const FRIENDLY_NAME: &str = "AionComics Thumbnail Provider";
pub const EXTENSIONS: [&str; 3] = [".cbz", ".cbr", ".cb7"];

#[cfg(windows)]
pub const CLSID_GUID: windows_core::GUID =
    windows_core::GUID::from_u128(0x7a4c_9e2b_5f81_4d63_a914_c2e8_b6f1_03d5);

#[cfg(windows)]
pub fn register_current_user(dll_path: &std::path::Path) -> std::io::Result<()> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let clsid_key_path = format!(r"Software\Classes\CLSID\{CLSID_STR}");
    let (clsid_key, _) = hkcu.create_subkey(&clsid_key_path)?;
    clsid_key.set_value("", &FRIENDLY_NAME)?;

    let (inproc, _) = clsid_key.create_subkey("InprocServer32")?;
    inproc.set_value("", &dll_path.to_string_lossy().into_owned())?;
    inproc.set_value("ThreadingModel", &"Both")?;

    for ext in EXTENSIONS {
        let shellex_path = format!(r"Software\Classes\{ext}\ShellEx\{THUMBNAIL_PROVIDER_IID_STR}");
        let (key, _) = hkcu.create_subkey(&shellex_path)?;
        key.set_value("", &CLSID_STR)?;
    }

    notify_shell();
    Ok(())
}

#[cfg(windows)]
pub fn unregister_current_user() -> std::io::Result<()> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    for ext in EXTENSIONS {
        let shellex_path = format!(r"Software\Classes\{ext}\ShellEx\{THUMBNAIL_PROVIDER_IID_STR}");
        let matches = hkcu
            .open_subkey(&shellex_path)
            .and_then(|k| k.get_value::<String, _>(""))
            .is_ok_and(|v| v.eq_ignore_ascii_case(CLSID_STR));
        if matches {
            let _ = hkcu.delete_subkey_all(&shellex_path);
        }
    }

    let clsid_key_path = format!(r"Software\Classes\CLSID\{CLSID_STR}");
    let _ = hkcu.delete_subkey_all(&clsid_key_path);

    notify_shell();
    Ok(())
}

#[cfg(windows)]
pub fn notify_shell() {
    use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
}
