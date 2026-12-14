//! PDF pages, from the reader built into Windows, so nothing extra ships with the app. A page comes
//! out as a picture, like any other comic page.

use std::path::Path;

use anyhow::Result;

/// How long a page's long side is drawn, in pixels. A PDF has no pixel size of its own.
const LONG_SIDE: f64 = 2400.0;

#[cfg(windows)]
mod windows_pdf {
    use super::*;
    use std::collections::VecDeque;
    use std::path::PathBuf;
    use std::sync::{Arc, LazyLock, Mutex};
    use std::time::UNIX_EPOCH;

    use anyhow::{anyhow, bail};
    use windows::core::HSTRING;
    use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
    use windows::Graphics::Imaging::BitmapEncoder;
    use windows::Storage::StorageFile;
    use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
    use windows::Win32::System::Com::CoIncrementMTAUsage;

    const PDF_CACHE_CAP: usize = 4;

    struct CachedPdf {
        book_id: Option<i64>,
        path: PathBuf,
        stamp: (u64, i64),
        doc: Arc<Mutex<PdfDocument>>,
    }

    static DOCS: LazyLock<Mutex<VecDeque<CachedPdf>>> = LazyLock::new(|| Mutex::new(VecDeque::with_capacity(PDF_CACHE_CAP)));

    fn file_stamp(path: &Path) -> Option<(u64, i64)> {
        let m = std::fs::metadata(path).ok()?;
        let t = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs() as i64;
        Some((m.len(), t))
    }

    fn open_fresh(path: &Path) -> Result<PdfDocument> {
        static READY: std::sync::Once = std::sync::Once::new();
        // Lets any thread wait on Windows' reader, however that thread was started.
        READY.call_once(|| unsafe {
            let _ = CoIncrementMTAUsage();
        });
        let full = std::path::absolute(path)?.to_string_lossy().replace('/', "\\");
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(full))?.join()?;
        let doc = PdfDocument::LoadFromFileAsync(&file)?.join().map_err(|_| anyhow!("Windows couldn't read this PDF"))?;
        if doc.IsPasswordProtected()? {
            bail!("This PDF has a password");
        }
        Ok(doc)
    }

    fn open_cached(book_id: Option<i64>, path: &Path) -> Result<Arc<Mutex<PdfDocument>>> {
        let Some(stamp) = file_stamp(path) else {
            return Ok(Arc::new(Mutex::new(open_fresh(path)?)));
        };
        {
            let mut cache = DOCS.lock().unwrap();
            if let Some(pos) = cache.iter().position(|e| e.path == path && e.stamp == stamp) {
                let mut entry = cache.remove(pos).unwrap();
                if entry.book_id.is_none() && book_id.is_some() {
                    entry.book_id = book_id;
                }
                let doc = entry.doc.clone();
                cache.push_front(entry);
                return Ok(doc);
            }
        }
        let doc = Arc::new(Mutex::new(open_fresh(path)?));
        let mut cache = DOCS.lock().unwrap();
        cache.retain(|e| e.path != path);
        cache.push_front(CachedPdf { book_id, path: path.to_path_buf(), stamp, doc: doc.clone() });
        while cache.len() > PDF_CACHE_CAP {
            cache.pop_back();
        }
        Ok(doc)
    }

    pub fn release(id: i64) {
        let mut cache = DOCS.lock().unwrap();
        cache.retain(|e| e.book_id != Some(id) && e.book_id.is_some());
    }

    pub fn release_all() {
        DOCS.lock().unwrap().clear();
    }

    pub fn page_count(path: &Path) -> Result<usize> {
        let doc = open_cached(None, path)?;
        let count = doc.lock().unwrap().PageCount()? as usize;
        Ok(count)
    }

    fn render_page(id: i64, path: &Path, index: usize, target_h: Option<u32>, jpeg: bool) -> Result<(Vec<u8>, &'static str, (u32, u32))> {
        let doc = open_cached(Some(id), path)?;
        let doc = doc.lock().unwrap();
        let page = doc.GetPage(index as u32)?;
        let size = page.Size()?;
        let (pw, ph) = (f64::from(size.Width).max(1.0), f64::from(size.Height).max(1.0));
        // Full-res canonical dimensions (at LONG_SIDE) so intrinsic aspect & fit="full" stay consistent.
        let full_scale = LONG_SIDE / pw.max(ph);
        let full_w = (pw * full_scale).round().max(1.0) as u32;
        let full_h = (ph * full_scale).round().max(1.0) as u32;
        let (dest_w, dest_h) = match target_h {
            Some(h) if h > 0 && h < full_h => {
                let s = f64::from(h) / ph;
                (((pw * s).round() as u32).max(1), h)
            }
            _ => (full_w, full_h),
        };
        let options = PdfPageRenderOptions::new()?;
        options.SetDestinationWidth(dest_w)?;
        options.SetDestinationHeight(dest_h)?;
        let mime = if jpeg {
            if let Ok(jpeg_id) = BitmapEncoder::JpegEncoderId()
                && options.SetBitmapEncoderId(jpeg_id).is_ok()
            {
                "image/jpeg"
            } else {
                "image/png"
            }
        } else {
            "image/png"
        };
        let stream = InMemoryRandomAccessStream::new()?;
        page.RenderWithOptionsToStreamAsync(&stream, &options)?.join()?;
        page.Close()?;
        let len = stream.Size()? as u32;
        let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
        reader.LoadAsync(len)?.join()?;
        let mut bytes = vec![0u8; len as usize];
        reader.ReadBytes(&mut bytes)?;
        Ok((bytes, mime, (full_w, full_h)))
    }

    /// One page rendered at full resolution as a PNG.
    pub fn page_png_for(id: i64, path: &Path, index: usize) -> Result<Vec<u8>> {
        Ok(render_page(id, path, index, None, false)?.0)
    }

    /// One page rendered directly at screen height as a JPEG (falling back to PNG if unavailable).
    pub fn page_screen_for(id: i64, path: &Path, index: usize, height: u32) -> Result<(Vec<u8>, &'static str, (u32, u32))> {
        render_page(id, path, index, Some(height), true)
    }

    /// One page's full-resolution dimensions without rasterizing it.
    pub fn page_dims_for(id: i64, path: &Path, index: usize) -> Result<(u32, u32)> {
        let doc = open_cached(Some(id), path)?;
        let doc = doc.lock().unwrap();
        let page = doc.GetPage(index as u32)?;
        let size = page.Size()?;
        page.Close()?;
        let (pw, ph) = (f64::from(size.Width).max(1.0), f64::from(size.Height).max(1.0));
        let scale = LONG_SIDE / pw.max(ph);
        Ok(((pw * scale).round().max(1.0) as u32, (ph * scale).round().max(1.0) as u32))
    }
}

#[cfg(windows)]
pub use windows_pdf::{page_count, page_dims_for, page_png_for, page_screen_for, release, release_all};

#[cfg(not(windows))]
pub fn page_count(_: &Path) -> Result<usize> {
    anyhow::bail!("PDFs can only be read on Windows for now")
}

#[cfg(not(windows))]
pub fn page_png_for(_: i64, _: &Path, _: usize) -> Result<Vec<u8>> {
    anyhow::bail!("PDFs can only be read on Windows for now")
}

#[cfg(not(windows))]
pub fn page_screen_for(_: i64, _: &Path, _: usize, _: u32) -> Result<(Vec<u8>, &'static str, (u32, u32))> {
    anyhow::bail!("PDFs can only be read on Windows for now")
}

#[cfg(not(windows))]
pub fn page_dims_for(_: i64, _: &Path, _: usize) -> Result<(u32, u32)> {
    anyhow::bail!("PDFs can only be read on Windows for now")
}

#[cfg(not(windows))]
pub fn release(_: i64) {}

#[cfg(not(windows))]
pub fn release_all() {}
