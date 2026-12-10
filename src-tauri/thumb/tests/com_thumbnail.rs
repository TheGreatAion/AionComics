//! End-to-end Windows COM tests exercising `DllGetClassObject`, `IClassFactory`,
//! `IInitializeWithStream`, `IThumbnailProvider::GetThumbnail`, and `DllCanUnloadNow`.

#![cfg(windows)]

use std::ffi::c_void;
use std::io::{Cursor, Write};
use std::mem::size_of;
use std::ptr;

use aion_thumb::com::{DllCanUnloadNow, DllGetClassObject};
use aion_thumb::register::CLSID_GUID;
use windows::Win32::Foundation::{ERROR_ALREADY_INITIALIZED, S_FALSE, S_OK};
use windows::Win32::Graphics::Gdi::{DeleteObject, GetObjectW, BITMAP, HBITMAP};
use windows::Win32::System::Com::{
    CoInitializeEx, CoUninitialize, IClassFactory, COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Shell::PropertiesSystem::IInitializeWithStream;
use windows::Win32::UI::Shell::{
    IThumbnailProvider, SHCreateMemStream, WTSAT_ARGB, WTSAT_RGB, WTSAT_UNKNOWN,
};
use windows_core::{HRESULT, Interface};

fn png_bytes(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
    let img = image::RgbaImage::from_fn(w, h, |_, _| image::Rgba(rgba));
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn make_cbz(cover: &[u8]) -> Vec<u8> {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut cursor);
        z.start_file("001.png", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(cover).unwrap();
        z.finish().unwrap();
    }
    cursor.into_inner()
}

fn make_cbr(cover: &[u8]) -> Vec<u8> {
    let mut b = rar_codec::ArchiveBuilder::new();
    b.add_stored("001.png", cover).unwrap();
    b.finish()
}

fn make_cb7(cover: &[u8]) -> Vec<u8> {
    let mut cursor = Cursor::new(Vec::new());
    let mut w = sevenz_rust2::ArchiveWriter::new(&mut cursor).unwrap();
    w.push_archive_entry(
        sevenz_rust2::ArchiveEntry::new_file("001.png"),
        Some(Cursor::new(cover.to_vec())),
    )
    .unwrap();
    w.finish().unwrap();
    cursor.into_inner()
}

fn run_provider(archive_bytes: &[u8], cx: u32) -> (i32, i32, u16, windows::Win32::UI::Shell::WTS_ALPHATYPE) {
    let mut raw_factory: *mut c_void = ptr::null_mut();
    let hr = unsafe { DllGetClassObject(&CLSID_GUID, &IClassFactory::IID, &mut raw_factory) };
    assert_eq!(hr, S_OK);
    assert!(!raw_factory.is_null());
    let factory = unsafe { IClassFactory::from_raw(raw_factory) };

    let init: IInitializeWithStream = unsafe { factory.CreateInstance(None) }.unwrap();
    let stream = unsafe { SHCreateMemStream(Some(archive_bytes)) }.expect("SHCreateMemStream");

    unsafe { init.Initialize(&stream, 0) }.unwrap();
    // Calling Initialize a second time must report ERROR_ALREADY_INITIALIZED.
    let second = unsafe { init.Initialize(&stream, 0) }.unwrap_err();
    assert_eq!(second.code(), HRESULT::from_win32(ERROR_ALREADY_INITIALIZED.0));

    let provider: IThumbnailProvider = init.cast().unwrap();
    let mut hbmp = HBITMAP::default();
    let mut alpha = WTSAT_UNKNOWN;
    unsafe { provider.GetThumbnail(cx, &mut hbmp, &mut alpha) }.unwrap();
    assert!(!hbmp.is_invalid());

    let mut bm = BITMAP::default();
    let got = unsafe {
        GetObjectW(
            hbmp.into(),
            size_of::<BITMAP>() as i32,
            Some(&mut bm as *mut BITMAP as *mut c_void),
        )
    };
    assert_eq!(got as usize, size_of::<BITMAP>());

    unsafe {
        let _ = DeleteObject(hbmp.into());
    }
    (bm.bmWidth, bm.bmHeight, bm.bmBitsPixel, alpha)
}

#[test]
fn com_thumbnail_provider_end_to_end() {
    let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    assert!(hr.is_ok(), "CoInitializeEx failed: {hr:?}");

    let opaque = png_bytes(400, 600, [210, 50, 30, 255]);
    let alpha_cover = png_bytes(300, 300, [30, 120, 220, 180]);

    for (label, bytes) in [
        ("cbz", make_cbz(&opaque)),
        ("cbr", make_cbr(&opaque)),
        ("cb7", make_cb7(&opaque)),
    ] {
        let (w, h, bpp, alpha) = run_provider(&bytes, 128);
        assert_eq!((w, h, bpp), (85, 128, 32), "{label} bitmap dimensions");
        assert_eq!(alpha, WTSAT_RGB, "{label} alpha type");
    }

    let (w, h, bpp, alpha) = run_provider(&make_cbz(&alpha_cover), 96);
    assert_eq!((w, h, bpp), (96, 96, 32));
    assert_eq!(alpha, WTSAT_ARGB);

    // While no objects or locks are alive, COM may unload the DLL.
    assert_eq!(unsafe { DllCanUnloadNow() }, S_OK);

    // LockServer must hold DllCanUnloadNow at S_FALSE until unlocked.
    let mut raw_factory: *mut c_void = ptr::null_mut();
    assert_eq!(unsafe { DllGetClassObject(&CLSID_GUID, &IClassFactory::IID, &mut raw_factory) }, S_OK);
    let factory = unsafe { IClassFactory::from_raw(raw_factory) };
    assert_eq!(unsafe { DllCanUnloadNow() }, S_FALSE);
    unsafe { factory.LockServer(true) }.unwrap();
    drop(factory);
    assert_eq!(unsafe { DllCanUnloadNow() }, S_FALSE);

    let mut raw_factory2: *mut c_void = ptr::null_mut();
    assert_eq!(unsafe { DllGetClassObject(&CLSID_GUID, &IClassFactory::IID, &mut raw_factory2) }, S_OK);
    let factory2 = unsafe { IClassFactory::from_raw(raw_factory2) };
    unsafe { factory2.LockServer(false) }.unwrap();
    drop(factory2);
    assert_eq!(unsafe { DllCanUnloadNow() }, S_OK);

    unsafe { CoUninitialize() };
}
