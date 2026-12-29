//! PDF pages, from the reader built into Windows or macOS, so nothing extra ships with the app. A page comes
//! out as a picture, like any other comic page.

use std::path::Path;

use anyhow::Result;

/// How long a page's long side is drawn, in pixels. A PDF has no pixel size of its own.
const LONG_SIDE: f64 = 2400.0;

/// A page's full size in pixels, from its own size in points.
#[cfg(any(windows, target_os = "macos"))]
fn full_size((w, h): (f64, f64)) -> (u32, u32) {
    let (w, h) = (w.max(1.0), h.max(1.0));
    let scale = LONG_SIDE / w.max(h);
    ((w * scale).round().max(1.0) as u32, (h * scale).round().max(1.0) as u32)
}

/// Windows' own reader.
#[cfg(windows)]
mod native {
    use std::path::Path;

    use anyhow::{Result, anyhow, bail};
    use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
    use windows::Graphics::Imaging::BitmapEncoder;
    use windows::Storage::StorageFile;
    use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
    use windows::Win32::System::Com::CoIncrementMTAUsage;
    use windows::core::HSTRING;

    pub struct Doc(PdfDocument);

    impl Doc {
        pub fn open(path: &Path) -> Result<Self> {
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
            Ok(Self(doc))
        }

        pub fn count(&self) -> Result<usize> {
            Ok(self.0.PageCount()? as usize)
        }

        /// A page's size, in points.
        pub fn size(&self, index: usize) -> Result<(f64, f64)> {
            let page = self.0.GetPage(index as u32)?;
            let size = page.Size()?;
            page.Close()?;
            Ok((f64::from(size.Width), f64::from(size.Height)))
        }

        /// A page drawn as big as `fit` says for its size: the picture, its kind, and the page's size.
        pub fn draw(&self, index: usize, fit: impl Fn((f64, f64)) -> (u32, u32), jpeg: bool) -> Result<(Vec<u8>, &'static str, (f64, f64))> {
            let page = self.0.GetPage(index as u32)?;
            let size = page.Size()?;
            let size = (f64::from(size.Width), f64::from(size.Height));
            let (w, h) = fit(size);
            let options = PdfPageRenderOptions::new()?;
            options.SetDestinationWidth(w)?;
            options.SetDestinationHeight(h)?;
            let mime = if jpeg && BitmapEncoder::JpegEncoderId().and_then(|id| options.SetBitmapEncoderId(id)).is_ok() { "image/jpeg" } else { "image/png" };
            let stream = InMemoryRandomAccessStream::new()?;
            page.RenderWithOptionsToStreamAsync(&stream, &options)?.join()?;
            page.Close()?;
            let len = stream.Size()? as u32;
            let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
            reader.LoadAsync(len)?.join()?;
            let mut bytes = vec![0u8; len as usize];
            reader.ReadBytes(&mut bytes)?;
            Ok((bytes, mime, size))
        }
    }
}

/// macOS' own reader, the one Preview uses.
#[cfg(target_os = "macos")]
mod native {
    use std::path::Path;

    use anyhow::{Context, Result, bail, ensure};
    use objc2::rc::autoreleasepool;
    use objc2_core_foundation::{CFRetained, CFURL, CGPoint, CGRect, CGSize};
    use objc2_core_graphics::{CGBitmapContextCreate, CGColorSpace, CGContext, CGImageAlphaInfo, CGPDFBox, CGPDFDocument, CGPDFPage, kCGColorSpaceSRGB};

    pub struct Doc(CFRetained<CGPDFDocument>);
    // Used by one thread at a time (it's kept in a Mutex), which is all the reader asks for.
    unsafe impl Send for Doc {}

    impl Doc {
        pub fn open(path: &Path) -> Result<Self> {
            let url = CFURL::from_file_path(std::path::absolute(path)?).context("The PDF's name can't be read")?;
            let doc = CGPDFDocument::with_url(Some(&url)).context("macOS couldn't read this PDF")?;
            if !CGPDFDocument::is_unlocked(Some(&doc)) {
                bail!("This PDF has a password");
            }
            Ok(Self(doc))
        }

        pub fn count(&self) -> Result<usize> {
            Ok(CGPDFDocument::number_of_pages(Some(&self.0)))
        }

        /// A page (they count from 1 here) and its size in points, the way up it's shown.
        fn page(&self, index: usize) -> Result<(CFRetained<CGPDFPage>, (f64, f64))> {
            let page = CGPDFDocument::page(Some(&self.0), index + 1).context("no such page in this PDF")?;
            let size = CGPDFPage::box_rect(Some(&page), CGPDFBox::CropBox).size;
            let turned = CGPDFPage::rotation_angle(Some(&page)).rem_euclid(180) != 0;
            Ok((page, if turned { (size.height, size.width) } else { (size.width, size.height) }))
        }

        pub fn size(&self, index: usize) -> Result<(f64, f64)> {
            Ok(self.page(index)?.1)
        }

        /// A page drawn as big as `fit` says for its size: the picture, its kind, and the page's size.
        pub fn draw(&self, index: usize, fit: impl Fn((f64, f64)) -> (u32, u32), jpeg: bool) -> Result<(Vec<u8>, &'static str, (f64, f64))> {
            let (page, size) = self.page(index)?;
            let (w, h) = fit(size);
            // White paper, four bytes a pixel: red, green, blue and one that isn't used.
            let mut dots = vec![255u8; w as usize * h as usize * 4];
            autoreleasepool(|_| -> Result<()> {
                let colors = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }));
                let ctx = unsafe {
                    CGBitmapContextCreate(dots.as_mut_ptr().cast(), w as usize, h as usize, 8, w as usize * 4, colors.as_deref(), CGImageAlphaInfo::NoneSkipLast.0)
                }
                .context("No room to draw this PDF page")?;
                let ctx = Some(&*ctx);
                // Turned the right way up at its own size, then scaled: asked to, it only ever shrinks a page.
                CGContext::scale_ctm(ctx, f64::from(w) / size.0.max(1.0), f64::from(h) / size.1.max(1.0));
                let whole = CGRect { origin: CGPoint { x: 0.0, y: 0.0 }, size: CGSize { width: size.0, height: size.1 } };
                CGContext::concat_ctm(ctx, CGPDFPage::drawing_transform(Some(&page), CGPDFBox::CropBox, whole, 0, true));
                CGContext::draw_pdf_page(ctx, Some(&page));
                CGContext::flush(ctx);
                Ok(())
            })?;
            let rgb: Vec<u8> = dots.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
            if jpeg {
                return Ok((crate::archive::encode_jpeg_simd(&rgb, w, h, 92)?, "image/jpeg", size));
            }
            let picture = image::RgbImage::from_raw(w, h, rgb);
            ensure!(picture.is_some(), "a PDF page of an odd size");
            let mut png = std::io::Cursor::new(Vec::new());
            picture.unwrap().write_to(&mut png, image::ImageFormat::Png)?;
            Ok((png.into_inner(), "image/png", size))
        }
    }
}

#[cfg(any(windows, target_os = "macos"))]
mod open {
    use super::native::Doc;
    use super::*;
    use std::collections::VecDeque;
    use std::path::PathBuf;
    use std::sync::{Arc, LazyLock, Mutex};
    use std::time::UNIX_EPOCH;

    const PDF_CACHE_CAP: usize = 4;

    struct CachedPdf {
        book_id: Option<i64>,
        path: PathBuf,
        stamp: (u64, i64),
        doc: Arc<Mutex<Doc>>,
    }

    static DOCS: LazyLock<Mutex<VecDeque<CachedPdf>>> = LazyLock::new(|| Mutex::new(VecDeque::with_capacity(PDF_CACHE_CAP)));

    fn file_stamp(path: &Path) -> Option<(u64, i64)> {
        let m = std::fs::metadata(path).ok()?;
        let t = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs() as i64;
        Some((m.len(), t))
    }

    fn open_cached(book_id: Option<i64>, path: &Path) -> Result<Arc<Mutex<Doc>>> {
        let Some(stamp) = file_stamp(path) else {
            return Ok(Arc::new(Mutex::new(Doc::open(path)?)));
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
        let doc = Arc::new(Mutex::new(Doc::open(path)?));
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
        let count = doc.lock().unwrap().count()?;
        Ok(count)
    }

    /// One page rendered at full resolution as a PNG.
    pub fn page_png_for(id: i64, path: &Path, index: usize) -> Result<Vec<u8>> {
        let doc = open_cached(Some(id), path)?;
        let doc = doc.lock().unwrap();
        Ok(doc.draw(index, full_size, false)?.0)
    }

    /// One page rendered directly at screen height as a JPEG (falling back to PNG if unavailable),
    /// with the size it has at full resolution, so its shape and fit="full" stay the same.
    pub fn page_screen_for(id: i64, path: &Path, index: usize, height: u32) -> Result<(Vec<u8>, &'static str, (u32, u32))> {
        let doc = open_cached(Some(id), path)?;
        let doc = doc.lock().unwrap();
        let fit = |size: (f64, f64)| {
            let full = full_size(size);
            if height == 0 || height >= full.1 {
                return full;
            }
            let scale = f64::from(height) / size.1.max(1.0);
            (((size.0.max(1.0) * scale).round() as u32).max(1), height)
        };
        let (bytes, mime, size) = doc.draw(index, fit, true)?;
        Ok((bytes, mime, full_size(size)))
    }

    /// One page's full-resolution dimensions without rasterizing it.
    pub fn page_dims_for(id: i64, path: &Path, index: usize) -> Result<(u32, u32)> {
        let doc = open_cached(Some(id), path)?;
        let doc = doc.lock().unwrap();
        Ok(full_size(doc.size(index)?))
    }
}

#[cfg(any(windows, target_os = "macos"))]
pub use open::{page_count, page_dims_for, page_png_for, page_screen_for, release, release_all};

#[cfg(not(any(windows, target_os = "macos")))]
pub fn page_count(_: &Path) -> Result<usize> {
    anyhow::bail!("PDFs can't be read on this system")
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn page_png_for(_: i64, _: &Path, _: usize) -> Result<Vec<u8>> {
    anyhow::bail!("PDFs can't be read on this system")
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn page_screen_for(_: i64, _: &Path, _: usize, _: u32) -> Result<(Vec<u8>, &'static str, (u32, u32))> {
    anyhow::bail!("PDFs can't be read on this system")
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn page_dims_for(_: i64, _: &Path, _: usize) -> Result<(u32, u32)> {
    anyhow::bail!("PDFs can't be read on this system")
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn release(_: i64) {}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn release_all() {}
