//! Windows Shell `IThumbnailProvider` and `IInitializeWithStream` COM in-process server.

use std::ffi::{c_void, OsString};
use std::io::{self, Read, Seek, SeekFrom};
use std::mem::size_of;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::ptr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_INVALIDARG, E_POINTER, E_UNEXPECTED,
    ERROR_ALREADY_INITIALIZED, HMODULE, S_FALSE, S_OK,
};
use windows::Win32::Graphics::Gdi::{
    CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::System::Com::{
    IClassFactory, IClassFactory_Impl, IStream, STREAM_SEEK_CUR, STREAM_SEEK_END, STREAM_SEEK_SET,
};
use windows::Win32::System::LibraryLoader::{DisableThreadLibraryCalls, GetModuleFileNameW};
use windows::Win32::System::SystemServices::DLL_PROCESS_ATTACH;
use windows::Win32::UI::Shell::PropertiesSystem::{
    IInitializeWithStream, IInitializeWithStream_Impl,
};
use windows::Win32::UI::Shell::{
    IThumbnailProvider, IThumbnailProvider_Impl, WTSAT_ARGB, WTSAT_RGB, WTSAT_UNKNOWN,
    WTS_ALPHATYPE,
};
use windows_core::{implement, AgileReference, BOOL, Error, GUID, HRESULT, Interface, Ref, Result};

use crate::cover::{render_cover, RenderedCover};
use crate::register::{self, CLSID_GUID};

/// Number of live COM objects plus active `IClassFactory::LockServer` locks.
static LIVE_OBJECTS: AtomicUsize = AtomicUsize::new(0);
/// Handle of this DLL instance, saved during `DLL_PROCESS_ATTACH` for `DllRegisterServer`.
static MODULE_HANDLE: AtomicUsize = AtomicUsize::new(0);

/// Adapts a COM `IStream` to standard Rust `Read + Seek`.
struct ComStream {
    stream: IStream,
}

impl ComStream {
    fn new(stream: IStream) -> Self {
        Self { stream }
    }
}

impl Read for ComStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let want = buf.len().min(u32::MAX as usize) as u32;
        let mut read = 0u32;
        let hr = unsafe { self.stream.Read(buf.as_mut_ptr() as *mut c_void, want, Some(&mut read)) };
        if hr.is_err() {
            return Err(io::Error::from_raw_os_error(hr.0));
        }
        Ok(read as usize)
    }
}

impl Seek for ComStream {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let (offset, origin) = match pos {
            SeekFrom::Start(n) => {
                let n = i64::try_from(n).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "seek overflow"))?;
                (n, STREAM_SEEK_SET)
            }
            SeekFrom::Current(n) => (n, STREAM_SEEK_CUR),
            SeekFrom::End(n) => (n, STREAM_SEEK_END),
        };
        let mut new_pos = 0u64;
        unsafe { self.stream.Seek(offset, origin, Some(&mut new_pos)) }
            .map_err(|e| io::Error::from_raw_os_error(e.code().0))?;
        Ok(new_pos)
    }
}

/// Converts a rendered top-down BGRA image into a 32-bit GDI DIB section (`HBITMAP`).
fn make_dib(cover: &RenderedCover) -> Result<(HBITMAP, WTS_ALPHATYPE)> {
    let width = i32::try_from(cover.width).map_err(|_| Error::from(E_FAIL))?;
    let height = i32::try_from(cover.height).map_err(|_| Error::from(E_FAIL))?;
    if width <= 0 || height <= 0 {
        return Err(Error::from(E_FAIL));
    }
    let expected = (cover.width as usize)
        .checked_mul(cover.height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| Error::from(E_FAIL))?;
    if cover.bgra.len() != expected {
        return Err(Error::from(E_FAIL));
    }

    let mut bmi = BITMAPINFO::default();
    bmi.bmiHeader = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width,
        // Negative height requests a top-down DIB so row 0 matches the top of the cover.
        biHeight: -height,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        ..Default::default()
    };

    let mut bits: *mut c_void = ptr::null_mut();
    let hbmp = unsafe { CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) }?;
    if bits.is_null() {
        unsafe {
            let _ = DeleteObject(hbmp.into());
        }
        return Err(Error::from(E_FAIL));
    }

    unsafe {
        ptr::copy_nonoverlapping(cover.bgra.as_ptr(), bits as *mut u8, expected);
    }

    let alpha = if cover.has_alpha { WTSAT_ARGB } else { WTSAT_RGB };
    Ok((hbmp, alpha))
}

#[implement(IInitializeWithStream, IThumbnailProvider)]
struct ThumbnailProvider {
    stream: Mutex<Option<AgileReference<IStream>>>,
}

impl ThumbnailProvider {
    fn new() -> Self {
        LIVE_OBJECTS.fetch_add(1, Ordering::AcqRel);
        Self { stream: Mutex::new(None) }
    }
}

impl Drop for ThumbnailProvider {
    fn drop(&mut self) {
        LIVE_OBJECTS.fetch_sub(1, Ordering::AcqRel);
    }
}

impl IInitializeWithStream_Impl for ThumbnailProvider_Impl {
    fn Initialize(&self, pstream: Ref<IStream>, _grfmode: u32) -> Result<()> {
        let Some(stream) = pstream.as_ref() else {
            return Err(Error::from(E_INVALIDARG));
        };
        let mut slot = self.stream.lock().map_err(|_| Error::from(E_FAIL))?;
        if slot.is_some() {
            return Err(Error::from(HRESULT::from_win32(ERROR_ALREADY_INITIALIZED.0)));
        }
        let agile = AgileReference::new(stream)?;
        *slot = Some(agile);
        Ok(())
    }
}

impl IThumbnailProvider_Impl for ThumbnailProvider_Impl {
    fn GetThumbnail(&self, cx: u32, phbmp: *mut HBITMAP, pdwalpha: *mut WTS_ALPHATYPE) -> Result<()> {
        if phbmp.is_null() || pdwalpha.is_null() {
            return Err(Error::from(E_POINTER));
        }
        unsafe {
            *phbmp = HBITMAP::default();
            *pdwalpha = WTSAT_UNKNOWN;
        }
        if cx == 0 {
            return Err(Error::from(E_INVALIDARG));
        }

        let stream = {
            let slot = self.stream.lock().map_err(|_| Error::from(E_FAIL))?;
            let Some(agile) = slot.as_ref() else {
                return Err(Error::from(E_UNEXPECTED));
            };
            agile.resolve()?
        };

        let mut com_stream = ComStream::new(stream);
        com_stream.seek(SeekFrom::Start(0)).map_err(|_| Error::from(E_FAIL))?;

        let rendered = render_cover(com_stream, cx).ok_or_else(|| Error::from(E_FAIL))?;
        let (hbmp, alpha) = make_dib(&rendered)?;

        unsafe {
            *phbmp = hbmp;
            *pdwalpha = alpha;
        }
        Ok(())
    }
}

#[implement(IClassFactory)]
struct ClassFactory;

impl ClassFactory {
    fn new() -> Self {
        LIVE_OBJECTS.fetch_add(1, Ordering::AcqRel);
        Self
    }
}

impl Drop for ClassFactory {
    fn drop(&mut self) {
        LIVE_OBJECTS.fetch_sub(1, Ordering::AcqRel);
    }
}

impl IClassFactory_Impl for ClassFactory_Impl {
    fn CreateInstance(
        &self,
        punkouter: Ref<windows_core::IUnknown>,
        riid: *const GUID,
        ppvobject: *mut *mut c_void,
    ) -> Result<()> {
        if ppvobject.is_null() {
            return Err(Error::from(E_POINTER));
        }
        unsafe {
            *ppvobject = ptr::null_mut();
        }
        if riid.is_null() {
            return Err(Error::from(E_INVALIDARG));
        }
        if punkouter.is_some() {
            return Err(Error::from(CLASS_E_NOAGGREGATION));
        }
        let provider: IThumbnailProvider = ThumbnailProvider::new().into();
        let hr = unsafe { provider.query(&*riid, ppvobject) };
        hr.ok()
    }

    fn LockServer(&self, flock: BOOL) -> Result<()> {
        if flock.as_bool() {
            LIVE_OBJECTS.fetch_add(1, Ordering::AcqRel);
        } else {
            LIVE_OBJECTS.fetch_sub(1, Ordering::AcqRel);
        }
        Ok(())
    }
}

fn current_module_path() -> Option<PathBuf> {
    let raw = MODULE_HANDLE.load(Ordering::Acquire);
    let hmodule = if raw == 0 { None } else { Some(HMODULE(raw as *mut c_void)) };
    let mut buf = vec![0u16; 32768];
    let len = unsafe { GetModuleFileNameW(hmodule, &mut buf) } as usize;
    if len == 0 || len >= buf.len() {
        return None;
    }
    Some(PathBuf::from(OsString::from_wide(&buf[..len])))
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllMain(hinst: HMODULE, reason: u32, _reserved: *mut c_void) -> BOOL {
    if reason == DLL_PROCESS_ATTACH {
        MODULE_HANDLE.store(hinst.0 as usize, Ordering::Release);
        unsafe {
            let _ = DisableThreadLibraryCalls(hinst);
        }
    }
    BOOL(1)
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(
    rclsid: *const GUID,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() {
        return E_POINTER;
    }
    unsafe {
        *ppv = ptr::null_mut();
    }
    if rclsid.is_null() || riid.is_null() {
        return E_INVALIDARG;
    }
    if unsafe { *rclsid } != CLSID_GUID {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    let factory: IClassFactory = ClassFactory::new().into();
    unsafe { factory.query(&*riid, ppv) }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllCanUnloadNow() -> HRESULT {
    if LIVE_OBJECTS.load(Ordering::Acquire) == 0 {
        S_OK
    } else {
        S_FALSE
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllRegisterServer() -> HRESULT {
    let Some(path) = current_module_path() else {
        return E_FAIL;
    };
    match register::register_current_user(&path) {
        Ok(()) => S_OK,
        Err(_) => E_FAIL,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllUnregisterServer() -> HRESULT {
    match register::unregister_current_user() {
        Ok(()) => S_OK,
        Err(_) => E_FAIL,
    }
}
