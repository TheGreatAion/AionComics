//! Cover extraction and rendering from comic archives (.cbz, .cbr, .cb7) over any `Read + Seek` stream.
//! Everything runs strictly in memory with bounded allocations so it works safely inside Windows'
//! sandboxed `dllhost.exe` thumbnail host.

use std::io::{BufReader, Cursor, Read, Seek, SeekFrom};

use image::imageops::FilterType;

/// Maximum bytes accepted for a single cover image entry.
const MAX_IMAGE_BYTES: u64 = 64 * 1024 * 1024;
/// Maximum archive size read into memory for the solid RAR4 fallback.
const MAX_SOLID_RAR4_BYTES: u64 = 128 * 1024 * 1024;
/// Maximum decoded image dimension on either axis (guards against decompression bombs).
const MAX_DECODE_DIM: u32 = 25_000;
/// Maximum cover candidates tried in reading order if an earlier image fails to decode.
const MAX_CANDIDATES: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ArchiveKind {
    Zip,
    Rar,
    SevenZ,
}

/// A rendered thumbnail ready to copy into a top-down 32-bit BGRA DIB section.
#[derive(Debug)]
pub struct RenderedCover {
    pub width: u32,
    pub height: u32,
    /// Top-down 32-bit pixels in `[B, G, R, A]` byte order (`width * height * 4` bytes).
    pub bgra: Vec<u8>,
    /// True if any pixel has alpha < 255.
    pub has_alpha: bool,
}

/// Whether an archive entry name is a supported comic page image (matching AionComics' own rules).
pub fn is_image(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let file = lower.rsplit(['/', '\\']).next().unwrap_or("");
    let ext_ok = [".jpg", ".jpeg", ".png", ".webp", ".gif"]
        .iter()
        .any(|ext| lower.ends_with(ext));
    ext_ok && !lower.contains("__macosx") && !file.starts_with('.')
}

/// Sniff the actual archive format from its magic bytes (ignoring file extension, since many
/// `.cbz` files are RARs and vice versa).
fn detect_kind<R: Read + Seek>(reader: &mut R) -> Option<ArchiveKind> {
    reader.seek(SeekFrom::Start(0)).ok()?;
    let mut header = [0u8; 8];
    let n = read_up_to(reader, &mut header)?;
    reader.seek(SeekFrom::Start(0)).ok()?;
    if n >= 4 && &header[..2] == b"PK" {
        Some(ArchiveKind::Zip)
    } else if n >= 4 && &header[..4] == b"Rar!" {
        Some(ArchiveKind::Rar)
    } else if n >= 6 && header[..6] == [b'7', b'z', 0xBC, 0xAF, 0x27, 0x1C] {
        Some(ArchiveKind::SevenZ)
    } else {
        None
    }
}

fn read_up_to<R: Read>(reader: &mut R, buf: &mut [u8]) -> Option<usize> {
    let mut total = 0;
    while total < buf.len() {
        match reader.read(&mut buf[total..]) {
            Ok(0) => break,
            Ok(n) => total += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return None,
        }
    }
    Some(total)
}

/// Extract and render the cover image from a comic archive stream, fitted inside `max_extent x max_extent`.
pub fn render_cover<R: Read + Seek>(reader: R, max_extent: u32) -> Option<RenderedCover> {
    if max_extent == 0 {
        return None;
    }
    let max_extent = max_extent.min(2048);
    let mut buf = BufReader::new(reader);
    match detect_kind(&mut buf)? {
        ArchiveKind::Zip => render_zip(&mut buf, max_extent),
        ArchiveKind::Rar => render_rar(&mut buf, max_extent),
        ArchiveKind::SevenZ => render_7z(&mut buf, max_extent),
    }
}

fn render_zip<R: Read + Seek>(reader: &mut R, max_extent: u32) -> Option<RenderedCover> {
    let known = zip::read::Config { archive_offset: zip::read::ArchiveOffset::Known(0) };
    let mut archive = match zip::ZipArchive::with_config(known, &mut *reader) {
        Ok(z) => z,
        Err(_) => {
            reader.seek(SeekFrom::Start(0)).ok()?;
            zip::ZipArchive::new(&mut *reader).ok()?
        }
    };

    let mut candidates: Vec<(usize, String)> = archive
        .file_names()
        .enumerate()
        .filter_map(|(idx, name)| {
            let name = name.ok()?;
            is_image(&name).then(|| (idx, name.into_owned()))
        })
        .collect();
    candidates.sort_by(|a, b| natord::compare_ignore_case(&a.1, &b.1));

    for (idx, _) in candidates.into_iter().take(MAX_CANDIDATES) {
        let Ok(entry) = archive.by_index(idx) else { continue };
        if entry.is_dir() || entry.size() == 0 || entry.size() > MAX_IMAGE_BYTES {
            continue;
        }
        let mut bytes = Vec::with_capacity((entry.size() as usize).min(4 * 1024 * 1024));
        if entry.take(MAX_IMAGE_BYTES + 1).read_to_end(&mut bytes).is_err() {
            continue;
        }
        if bytes.is_empty() || bytes.len() as u64 > MAX_IMAGE_BYTES {
            continue;
        }
        if let Some(rendered) = decode_and_fit(&bytes, max_extent) {
            return Some(rendered);
        }
    }
    None
}

fn render_rar<R: Read + Seek>(reader: &mut R, max_extent: u32) -> Option<RenderedCover> {
    let mut limits = rar_reader::Limits::default();
    limits.max_memory = 128 << 20;
    limits.max_entry_size = MAX_IMAGE_BYTES;
    limits.max_total_size = MAX_IMAGE_BYTES * (MAX_CANDIDATES as u64);
    limits.max_entries = 50_000;
    limits.max_volumes = 1;
    limits.sfx_search = 0;

    let mut hit_rar4_solid = false;

    if let Ok(mut archive) = rar_reader::Archive::with_limits(&mut *reader, limits) {
        let mut candidates: Vec<(usize, String, u64)> = archive
            .entries()
            .iter()
            .enumerate()
            .filter(|(_, e)| e.is_file() && e.size > 0 && e.size <= MAX_IMAGE_BYTES && is_image(&e.name))
            .map(|(i, e)| (i, e.name.clone(), e.size))
            .collect();
        candidates.sort_by(|a, b| natord::compare_ignore_case(&a.1, &b.1));

        for (idx, _, size) in candidates.into_iter().take(MAX_CANDIDATES) {
            let mut bytes = Vec::with_capacity((size as usize).min(4 * 1024 * 1024));
            match archive.extract(idx, &mut bytes) {
                Ok(_) if !bytes.is_empty() => {
                    if let Some(rendered) = decode_and_fit(&bytes, max_extent) {
                        return Some(rendered);
                    }
                }
                Err(rar_reader::Error::Unsupported(rar_reader::Unsupported::Rar4Solid)) => {
                    hit_rar4_solid = true;
                    break;
                }
                _ => {}
            }
        }
    } else {
        // If header scan failed for an unusual RAR4 archive, allow the bounded fallback below.
        hit_rar4_solid = true;
    }

    if !hit_rar4_solid {
        return None;
    }

    render_rar_fallback(reader, max_extent)
}

/// Fallback for solid RAR4 archives whose cover is not the first entry. Bounded by `MAX_SOLID_RAR4_BYTES`.
fn render_rar_fallback<R: Read + Seek>(reader: &mut R, max_extent: u32) -> Option<RenderedCover> {
    let len = reader.seek(SeekFrom::End(0)).ok()?;
    if len == 0 || len > MAX_SOLID_RAR4_BYTES {
        return None;
    }
    reader.seek(SeekFrom::Start(0)).ok()?;
    let mut raw = Vec::with_capacity(len as usize);
    reader.take(MAX_SOLID_RAR4_BYTES + 1).read_to_end(&mut raw).ok()?;
    if raw.len() as u64 > MAX_SOLID_RAR4_BYTES {
        return None;
    }

    let archive = rar_codec::Archive::open(&raw).ok()?;
    let mut candidates: Vec<(usize, &str)> = archive
        .entries()
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            e.kind == rar_codec::EntryKind::File
                && e.unpacked_size > 0
                && e.unpacked_size <= MAX_IMAGE_BYTES
                && is_image(&e.name)
        })
        .map(|(i, e)| (i, e.name.as_ref()))
        .collect();
    candidates.sort_by(|a, b| natord::compare_ignore_case(a.1, b.1));

    for (idx, _) in candidates.into_iter().take(MAX_CANDIDATES) {
        let entry = &archive.entries()[idx];
        if let Ok(bytes) = archive.extract(entry)
            && !bytes.is_empty()
            && bytes.len() as u64 <= MAX_IMAGE_BYTES
            && let Some(rendered) = decode_and_fit(&bytes, max_extent)
        {
            return Some(rendered);
        }
    }
    None
}

fn render_7z<R: Read + Seek>(reader: &mut R, max_extent: u32) -> Option<RenderedCover> {
    let mut archive = sevenz_rust2::ArchiveReader::new(reader, sevenz_rust2::Password::empty()).ok()?;
    let mut candidates: Vec<String> = archive
        .archive()
        .files
        .iter()
        .filter(|f| !f.is_directory() && f.size() > 0 && f.size() <= MAX_IMAGE_BYTES && is_image(f.name()))
        .map(|f| f.name().to_string())
        .collect();
    candidates.sort_by(|a, b| natord::compare_ignore_case(a, b));

    for name in candidates.into_iter().take(MAX_CANDIDATES) {
        let Ok(bytes) = archive.read_file(&name) else { continue };
        if bytes.is_empty() || bytes.len() as u64 > MAX_IMAGE_BYTES {
            continue;
        }
        if let Some(rendered) = decode_and_fit(&bytes, max_extent) {
            return Some(rendered);
        }
    }
    None
}

/// Dimensions fitted inside `max_w x max_h` preserving aspect ratio, without upscaling.
pub fn fit_dims(w: u32, h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    let (w, h) = (w.max(1), h.max(1));
    let ratio = (max_w as f64 / w as f64).min(max_h as f64 / h as f64);
    if ratio >= 1.0 {
        return (w, h);
    }
    (((w as f64 * ratio).round() as u32).max(1), ((h as f64 * ratio).round() as u32).max(1))
}

/// Fast JPEG IDCT-scaled decode when requesting a smaller thumbnail than the source image.
fn decode_jpeg_scaled(bytes: &[u8], long_side: u32) -> Option<image::DynamicImage> {
    use jpeg_decoder::PixelFormat;
    let mut d = jpeg_decoder::Decoder::new(bytes);
    d.read_info().ok()?;
    let info = d.info()?;
    let (w, h) = (info.width as u32, info.height as u32);
    if w == 0 || h == 0 || w > MAX_DECODE_DIM || h > MAX_DECODE_DIM {
        return None;
    }
    let scale = (long_side as f64 / w.max(h) as f64).min(1.0);
    let want = |v: u32| ((v as f64 * scale).ceil() as u16).max(1);
    let (sw, sh) = d.scale(want(w), want(h)).ok()?;
    let (sw, sh) = (sw as u32, sh as u32);
    let px = d.decode().ok()?;
    match d.info()?.pixel_format {
        PixelFormat::RGB24 => image::RgbImage::from_raw(sw, sh, px).map(image::DynamicImage::ImageRgb8),
        PixelFormat::L8 => image::GrayImage::from_raw(sw, sh, px).map(image::DynamicImage::ImageLuma8),
        _ => None,
    }
}

fn decode_image(bytes: &[u8], max_extent: u32) -> Option<image::DynamicImage> {
    if bytes.starts_with(&[0xFF, 0xD8])
        && let Some(img) = decode_jpeg_scaled(bytes, max_extent)
    {
        return Some(img);
    }
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_DECODE_DIM);
    limits.max_image_height = Some(MAX_DECODE_DIM);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    reader.decode().ok()
}

/// Decode raw image bytes, fit within `max_extent x max_extent`, and convert to top-down 32-bit BGRA.
pub fn decode_and_fit(bytes: &[u8], max_extent: u32) -> Option<RenderedCover> {
    if max_extent == 0 {
        return None;
    }
    let img = decode_image(bytes, max_extent)?;
    let (w, h) = (img.width(), img.height());
    if w == 0 || h == 0 {
        return None;
    }
    let (tw, th) = fit_dims(w, h, max_extent, max_extent);
    let rgba = if (tw, th) == (w, h) {
        img.to_rgba8()
    } else {
        let src = img.to_rgba8();
        image::imageops::resize(&src, tw, th, FilterType::CatmullRom)
    };

    let pixel_count = (tw as usize).checked_mul(th as usize)?;
    let byte_len = pixel_count.checked_mul(4)?;
    let mut bgra = Vec::with_capacity(byte_len);
    let mut has_alpha = false;
    for chunk in rgba.as_raw().chunks_exact(4) {
        let [r, g, b, a] = [chunk[0], chunk[1], chunk[2], chunk[3]];
        if a < 255 {
            has_alpha = true;
        }
        bgra.extend_from_slice(&[b, g, r, a]);
    }

    Some(RenderedCover { width: tw, height: th, bgra, has_alpha })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn solid_jpeg(w: u32, h: u32, rgb: [u8; 3]) -> Vec<u8> {
        let img = image::RgbImage::from_fn(w, h, |_, _| image::Rgb(rgb));
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 95)
            .encode_image(&img)
            .unwrap();
        out
    }

    fn solid_png_rgba(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
        let img = image::RgbaImage::from_fn(w, h, |_, _| image::Rgba(rgba));
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn make_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut cursor);
            let opts = zip::write::SimpleFileOptions::default();
            for (name, data) in entries {
                z.start_file(*name, opts).unwrap();
                z.write_all(data).unwrap();
            }
            z.finish().unwrap();
        }
        cursor.into_inner()
    }

    fn make_rar5(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut b = rar_codec::ArchiveBuilder::new();
        for (name, data) in entries {
            b.add_stored(name, data).unwrap();
        }
        b.finish()
    }

    fn make_7z(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut cursor = Cursor::new(Vec::new());
        let mut w = sevenz_rust2::ArchiveWriter::new(&mut cursor).unwrap();
        for (name, data) in entries {
            w.push_archive_entry(
                sevenz_rust2::ArchiveEntry::new_file(name),
                Some(Cursor::new(data.to_vec())),
            )
            .unwrap();
        }
        w.finish().unwrap();
        cursor.into_inner()
    }

    #[test]
    fn cbz_picks_natural_first_image_and_preserves_aspect() {
        let red_cover = solid_jpeg(400, 600, [220, 30, 40]);
        let blue_page = solid_jpeg(400, 600, [20, 40, 220]);
        let zip_bytes = make_zip(&[
            ("ComicInfo.xml", b"<ComicInfo/>"),
            ("__MACOSX/._000.jpg", &blue_page),
            (".hidden.jpg", &blue_page),
            ("pages/10.jpg", &blue_page),
            ("pages/2.jpg", &blue_page),
            ("pages/1.jpg", &red_cover),
        ]);

        let rendered = render_cover(Cursor::new(zip_bytes), 256).expect("should render CBZ cover");
        assert_eq!((rendered.width, rendered.height), (171, 256));
        assert!(!rendered.has_alpha);
        // Center pixel in BGRA order: red_cover has high R, low G/B, full A.
        let center = ((rendered.height / 2 * rendered.width + rendered.width / 2) * 4) as usize;
        let [b, g, r, a] = rendered.bgra[center..center + 4] else { unreachable!() };
        assert!(r > 190 && g < 60 && b < 70 && a == 255, "got BGRA [{b},{g},{r},{a}]");
    }

    #[test]
    fn cbz_falls_back_past_corrupt_first_image() {
        let green = solid_png_rgba(120, 180, [30, 210, 50, 255]);
        let zip_bytes = make_zip(&[("001.jpg", b"not a valid jpeg"), ("002.png", &green)]);

        let rendered = render_cover(Cursor::new(zip_bytes), 256).expect("should fall back to 002.png");
        // Smaller than 256: must not upscale.
        assert_eq!((rendered.width, rendered.height), (120, 180));
        assert!(!rendered.has_alpha);
        assert_eq!(&rendered.bgra[..4], &[50, 210, 30, 255]);
    }

    #[test]
    fn cbz_preserves_png_alpha() {
        let translucent = solid_png_rgba(100, 100, [10, 20, 200, 128]);
        let zip_bytes = make_zip(&[("cover.png", &translucent)]);

        let rendered = render_cover(Cursor::new(zip_bytes), 64).expect("should render translucent PNG");
        assert_eq!((rendered.width, rendered.height), (64, 64));
        assert!(rendered.has_alpha);
        let [b, g, r, a] = rendered.bgra[..4] else { unreachable!() };
        assert!(b > 180 && g < 40 && r < 30 && (120..=136).contains(&a), "got BGRA [{b},{g},{r},{a}]");
    }

    #[test]
    fn cbr_rar5_renders_first_page() {
        let cover = solid_jpeg(300, 450, [20, 180, 220]);
        let page2 = solid_jpeg(300, 450, [220, 20, 20]);
        let rar_bytes = make_rar5(&[
            ("10.jpg", &page2),
            ("2.jpg", &page2),
            ("1.jpg", &cover),
        ]);

        let rendered = render_cover(Cursor::new(rar_bytes), 150).expect("should render CBR cover");
        assert_eq!((rendered.width, rendered.height), (100, 150));
        assert!(!rendered.has_alpha);
        let center = ((rendered.height / 2 * rendered.width + rendered.width / 2) * 4) as usize;
        let [b, g, r, a] = rendered.bgra[center..center + 4] else { unreachable!() };
        assert!(b > 190 && g > 150 && r < 50 && a == 255, "got BGRA [{b},{g},{r},{a}]");
    }

    #[test]
    fn cb7_renders_first_page() {
        let cover = solid_png_rgba(200, 400, [240, 200, 20, 255]);
        let other = solid_png_rgba(200, 400, [10, 10, 10, 255]);
        let sevenz_bytes = make_7z(&[
            ("notes.txt", b"hello"),
            ("pages/10.png", &other),
            ("pages/2.png", &other),
            ("pages/1.png", &cover),
        ]);

        let rendered = render_cover(Cursor::new(sevenz_bytes), 200).expect("should render CB7 cover");
        assert_eq!((rendered.width, rendered.height), (100, 200));
        assert!(!rendered.has_alpha);
        let center = ((rendered.height / 2 * rendered.width + rendered.width / 2) * 4) as usize;
        let [b, g, r, a] = rendered.bgra[center..center + 4] else { unreachable!() };
        assert!(r > 220 && g > 180 && b < 40 && a == 255, "got BGRA [{b},{g},{r},{a}]");
    }

    #[test]
    fn non_archive_returns_none() {
        assert!(render_cover(Cursor::new(b"plain text not an archive".to_vec()), 256).is_none());
    }
}
