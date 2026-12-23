//! Isolated panel detection worker for AionComics.
//!
//! Runs Kilo 89 via dynamically loaded ONNX Runtime (DirectML GPU on Windows, CPU fallback).
//! Communicates over binary length-prefixed stdin (u32 LE byte length + encoded image bytes;
//! length 0 = clean shutdown) and newline-delimited JSON on stdout. "Ready" is only said once a
//! made-up page has been read correctly, so a graphics driver that gives wrong answers is never used,
//! and the first real page doesn't pay for setting the graphics card up.
//!
//! Running in a separate process isolates GPU driver crashes or OOM from the reader app and
//! releases 100% of VRAM and RAM immediately when idle.

use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use fast_image_resize as fir;
use image::RgbImage;
use ort::ep;
use ort::session::{Session, builder::GraphOptimizationLevel};
use ort::value::Tensor;
use serde::Serialize;

const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const STD: [f32; 3] = [0.229, 0.224, 0.225];
const SCORE_CUT: f32 = 0.5;
const MIN_AREA: f32 = 0.004;
const MIN_SIDE: f32 = 0.01;
const NMS_IOU: f32 = 0.5;
const SPLASH_AREA: f32 = 0.6;
const GPU_SIZE: usize = 1536;
const CPU_SIZE: usize = 1280;

#[derive(Serialize)]
struct ReadyMsg {
    ready: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    provider: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<usize>,
    /// How long the made-up page took, once set up.
    #[serde(skip_serializing_if = "Option::is_none")]
    ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Serialize)]
struct PageReply {
    ok: bool,
    /// The picture itself couldn't be read: nothing is wrong with the worker.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    unreadable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    boxes: Option<Vec<[f32; 4]>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

struct Args {
    model: PathBuf,
    ort_dll: PathBuf,
    force_cpu: bool,
    size_override: Option<usize>,
}

fn parse_args() -> Result<Args> {
    let mut args = std::env::args().skip(1);
    let mut model = None;
    let mut ort_dll = None;
    let mut force_cpu = false;
    let mut size_override = None;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--model" => model = args.next().map(PathBuf::from),
            "--ort" => ort_dll = args.next().map(PathBuf::from),
            "--cpu" => force_cpu = true,
            "--size" => {
                size_override = args.next().and_then(|s| s.parse::<usize>().ok());
            }
            other => bail!("unknown argument: {other}"),
        }
    }
    Ok(Args {
        model: model.context("missing --model")?,
        ort_dll: ort_dll.context("missing --ort")?,
        force_cpu,
        size_override,
    })
}

/// Ensure Windows resolves sibling DLLs (like DirectML.dll) from the runtime folder.
#[cfg(windows)]
fn set_dll_search_dir(dir: &Path) {
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    unsafe {
        windows_sys::Win32::System::LibraryLoader::SetDllDirectoryW(wide.as_ptr());
    }
}

#[cfg(not(windows))]
fn set_dll_search_dir(_dir: &Path) {}

fn ort_err(e: impl std::fmt::Display) -> anyhow::Error {
    anyhow::anyhow!("{e}")
}

type Started = (ort::environment::Environment, Session, &'static str, usize, u64);

fn init_session(args: &Args, pre: &mut Preproc) -> Result<Started> {
    if let Some(parent) = args.ort_dll.parent() {
        set_dll_search_dir(parent);
    }
    let env = ort::init_from(&args.ort_dll)
        .map_err(ort_err)
        .context("failed to load ONNX Runtime library")?
        .with_telemetry(false)
        .build()
        .map_err(ort_err)?;
    env.set_log_level(ort::logging::LogLevel::Error);

    if !args.force_cpu {
        let size = args.size_override.unwrap_or(GPU_SIZE);
        // The faster card first on a PC with two (a laptop's built-in one is usually listed first).
        let fast = ep::DirectML::default().with_performance_preference(ep::directml::PerformancePreference::HighPerformance);
        for card in [fast, ep::DirectML::default().with_device_id(0)] {
            let started = gpu_session(&env, args, card).and_then(|mut sess| {
                check(&mut sess, pre, size)?;
                let t = std::time::Instant::now();
                check(&mut sess, pre, size)?;
                Ok((sess, t.elapsed().as_millis() as u64))
            });
            match started {
                Ok((sess, ms)) => return Ok((env, sess, "directml", size, ms)),
                Err(e) => eprintln!("aion-panels: graphics card not used: {e:#}"),
            }
        }
    }

    // Slow work done ahead of the reader: leave the PC to whatever else is going on.
    lower_priority();
    let threads = std::thread::available_parallelism().map(|n| (n.get() / 2).clamp(1, 8)).unwrap_or(2);
    let mut sess = Session::builder(&env)
        .map_err(ort_err)?
        .with_optimization_level(GraphOptimizationLevel::Level3)
        .map_err(ort_err)?
        .with_intra_threads(threads)
        .map_err(ort_err)?
        .with_inter_threads(1)
        .map_err(ort_err)?
        .commit_from_file(&args.model)
        .map_err(ort_err)
        .context("failed to load ONNX model on CPU")?;
    let size = args.size_override.unwrap_or(CPU_SIZE);
    let t = std::time::Instant::now();
    check(&mut sess, pre, size)?;
    Ok((env, sess, "cpu", size, t.elapsed().as_millis() as u64))
}

fn gpu_session(env: &ort::environment::Environment, args: &Args, card: ep::DirectML) -> Result<Session> {
    Session::builder(env)
        .map_err(ort_err)?
        .with_optimization_level(GraphOptimizationLevel::Level3)
        .map_err(ort_err)?
        .with_memory_pattern(false)
        .map_err(ort_err)?
        .with_parallel_execution(false)
        .map_err(ort_err)?
        .with_execution_providers([card.build().error_on_failure()])
        .map_err(ort_err)?
        .commit_from_file(&args.model)
        .map_err(ort_err)
}

#[cfg(windows)]
fn lower_priority() {
    use windows_sys::Win32::System::Threading::{BELOW_NORMAL_PRIORITY_CLASS, GetCurrentProcess, SetPriorityClass};
    unsafe {
        SetPriorityClass(GetCurrentProcess(), BELOW_NORMAL_PRIORITY_CLASS);
    }
}

#[cfg(not(windows))]
fn lower_priority() {}

/// The made-up page's panels: two rows of two, the split in a different place in each.
const CHECK_PANELS: [[f32; 4]; 4] = [[0.06, 0.05, 0.50, 0.42], [0.60, 0.05, 0.34, 0.42], [0.06, 0.51, 0.34, 0.44], [0.44, 0.51, 0.50, 0.44]];

/// Read a made-up page and make sure its four panels are found where they are.
fn check(sess: &mut Session, pre: &mut Preproc, size: usize) -> Result<()> {
    let (w, h) = (768u32, 1152u32);
    let page = RgbImage::from_fn(w, h, |x, y| {
        let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
        for (i, [px, py, pw, ph]) in CHECK_PANELS.iter().enumerate() {
            let (a, b) = ((u - px) * w as f32, (v - py) * h as f32);
            let (c, d) = (pw * w as f32 - a, ph * h as f32 - b);
            let edge = a.min(b).min(c).min(d);
            if edge >= 0.0 {
                let tone = 90 + 35 * i as u8;
                return image::Rgb(if edge < 4.0 { [0, 0, 0] } else { [tone, 255 - tone, 150] });
            }
        }
        image::Rgb([255, 255, 255])
    });
    let found = infer_page(sess, pre, &page, size)?;
    let right = found.len() == CHECK_PANELS.len() && CHECK_PANELS.iter().all(|p| found.iter().any(|f| iou(p, f) > 0.8));
    anyhow::ensure!(right, "wrong answer on the check page: {found:?}");
    Ok(())
}

/// Fast RGB8 image decoding: uses SIMD zune-jpeg for JPEGs, falling back to `image` for PNG/WebP/GIF.
fn decode_rgb8(bytes: &[u8]) -> Result<RgbImage> {
    if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        let mut dec = zune_jpeg::JpegDecoder::new(io::Cursor::new(bytes));
        dec.set_options(
            zune_core::options::DecoderOptions::default()
                .jpeg_set_out_colorspace(zune_core::colorspace::ColorSpace::RGB),
        );
        if let Ok(pixels) = dec.decode()
            && let Some(info) = dec.info()
            && let Some(img) = RgbImage::from_raw(info.width as u32, info.height as u32, pixels)
        {
            return Ok(img);
        }
    }
    Ok(image::load_from_memory(bytes)?.to_rgb8())
}

/// Exact match to `qnet.bucket_hw(h, w, base_size)`.
fn bucket_hw(h: usize, w: usize, base_size: usize) -> (usize, usize) {
    let l = base_size.div_ceil(32) * 32;
    let half = ((l as f32 * 0.5) as usize).div_ceil(32) * 32;
    let three_q = ((l as f32 * 0.75) as usize).div_ceil(32) * 32;
    if h >= w {
        let w_pad = if w <= half {
            half
        } else if w <= three_q {
            three_q
        } else {
            l
        };
        (l, w_pad)
    } else {
        let h_pad = if h <= half {
            half
        } else if h <= three_q {
            three_q
        } else {
            l
        };
        (h_pad, l)
    }
}

/// Which source pixels make up each output pixel, and how much of each.
fn area_weights(src: usize, dst: usize) -> Vec<(usize, Vec<f32>)> {
    let scale = src as f64 / dst as f64;
    (0..dst)
        .map(|d| {
            let (from, to) = (d as f64 * scale, ((d + 1) as f64 * scale).min(src as f64));
            let first = (from + 1e-3) as usize;
            let last = ((to - 1e-3).ceil() as usize).clamp(first + 1, src);
            let part = |s: usize| ((to.min((s + 1) as f64) - from.max(s as f64)) / (to - from)) as f32;
            (first, (first..last).map(part).collect())
        })
        .collect()
}

/// Shrink by averaging the exact area each output pixel covers, as the model's training pages were
/// (OpenCV's INTER_AREA). The resizer's box filter picks whole pixels instead, which costs panels.
fn shrink(img: &RgbImage, dst_w: usize, dst_h: usize) -> Vec<u8> {
    let (src_w, src) = (img.width() as usize, img.as_raw());
    let (across, down) = (area_weights(src_w, dst_w), area_weights(img.height() as usize, dst_h));
    let mut out = vec![0u8; dst_w * dst_h * 3];
    let rows = dst_h.div_ceil(4);
    std::thread::scope(|s| {
        for (out, down) in out.chunks_mut(rows * dst_w * 3).zip(down.chunks(rows)) {
            let across = &across;
            s.spawn(move || {
                let mut sum = vec![0f32; src_w * 3];
                for (out, (y0, ys)) in out.chunks_exact_mut(dst_w * 3).zip(down) {
                    sum.fill(0.0);
                    for (i, wy) in ys.iter().enumerate() {
                        let row = &src[(y0 + i) * src_w * 3..][..src_w * 3];
                        for (s, &p) in sum.iter_mut().zip(row) {
                            *s += p as f32 * wy;
                        }
                    }
                    for (px, (x0, xs)) in out.chunks_exact_mut(3).zip(across) {
                        let mut v = [0f32; 3];
                        for (p, wx) in sum[x0 * 3..].chunks_exact(3).zip(xs) {
                            v[0] += p[0] * wx;
                            v[1] += p[1] * wx;
                            v[2] += p[2] * wx;
                        }
                        for c in 0..3 {
                            px[c] = v[c].round_ties_even() as u8;
                        }
                    }
                }
            });
        }
    });
    out
}

struct Preproc {
    lut_r: [f32; 256],
    lut_g: [f32; 256],
    lut_b: [f32; 256],
    resizer: fir::Resizer,
}

impl Preproc {
    fn new() -> Self {
        let make = |m: f32, s: f32| {
            let mut lut = [0.0f32; 256];
            for i in 0..256 {
                lut[i] = (i as f32 / 255.0 - m) / s;
            }
            lut
        };
        Self {
            lut_r: make(MEAN[0], STD[0]),
            lut_g: make(MEAN[1], STD[1]),
            lut_b: make(MEAN[2], STD[2]),
            resizer: fir::Resizer::new(),
        }
    }

    /// Exact match to `qnet.fit_page(img, target_size)` returning CHW f32 tensor, (H_pad, W_pad), and (vh, vw).
    fn fit_page(&mut self, img: &RgbImage, target_size: usize) -> Result<(Vec<f32>, usize, usize, f32, f32)> {
        let src_w = img.width() as usize;
        let src_h = img.height() as usize;
        anyhow::ensure!(src_w > 0 && src_h > 0, "empty image");
        let scale = target_size as f64 / (src_w.max(src_h) as f64);
        let dst_w = ((src_w as f64 * scale).round() as usize).max(32);
        let dst_h = ((src_h as f64 * scale).round() as usize).max(32);

        let resized_buf = if dst_w == src_w && dst_h == src_h {
            img.as_raw().clone()
        } else if scale < 1.0 {
            shrink(img, dst_w, dst_h)
        } else {
            let src_view = fir::images::ImageRef::new(
                src_w as u32,
                src_h as u32,
                img.as_raw(),
                fir::PixelType::U8x3,
            )?;
            let mut dst_img = fir::images::Image::new(dst_w as u32, dst_h as u32, fir::PixelType::U8x3);
            let alg = fir::ResizeAlg::Convolution(fir::FilterType::Bilinear);
            self.resizer.resize(&src_view, &mut dst_img, &fir::ResizeOptions::new().resize_alg(alg))?;
            dst_img.into_vec()
        };

        let (h_pad, w_pad) = bucket_hw(dst_h, dst_w, target_size);
        let plane = h_pad * w_pad;
        let pad_r = self.lut_r[128];
        let pad_g = self.lut_g[128];
        let pad_b = self.lut_b[128];

        let mut out = vec![0.0f32; 3 * plane];
        let (r_plane, rest) = out.split_at_mut(plane);
        let (g_plane, b_plane) = rest.split_at_mut(plane);
        r_plane.fill(pad_r);
        g_plane.fill(pad_g);
        b_plane.fill(pad_b);

        for y in 0..dst_h {
            let src_row = &resized_buf[y * dst_w * 3..(y + 1) * dst_w * 3];
            let dst_off = y * w_pad;
            let rr = &mut r_plane[dst_off..dst_off + dst_w];
            let gg = &mut g_plane[dst_off..dst_off + dst_w];
            let bb = &mut b_plane[dst_off..dst_off + dst_w];
            for x in 0..dst_w {
                let p = x * 3;
                rr[x] = self.lut_r[src_row[p] as usize];
                gg[x] = self.lut_g[src_row[p + 1] as usize];
                bb[x] = self.lut_b[src_row[p + 2] as usize];
            }
        }
        Ok((out, h_pad, w_pad, dst_h as f32, dst_w as f32))
    }
}

fn iou(a: &[f32; 4], b: &[f32; 4]) -> f32 {
    let x0 = a[0].max(b[0]);
    let y0 = a[1].max(b[1]);
    let x1 = (a[0] + a[2]).min(b[0] + b[2]);
    let y1 = (a[1] + a[3]).min(b[1] + b[3]);
    let iw = (x1 - x0).max(0.0);
    let ih = (y1 - y0).max(0.0);
    let inter = iw * ih;
    if inter <= 0.0 {
        return 0.0;
    }
    let ua = a[2] * a[3] + b[2] * b[3] - inter;
    if ua <= 0.0 { 0.0 } else { inter / ua }
}

/// Exact match to `kilo89_score.py`: cut 0.5, area >= 0.004, side >= 0.01, NMS 0.5,
/// single box covering >= 60% = whole page (empty vec).
fn postprocess(scores: &[f32], boxes: &[f32]) -> Vec<[f32; 4]> {
    let n = scores.len().min(boxes.len() / 4);
    let mut cands: Vec<([f32; 4], f32)> = Vec::with_capacity(n);
    for i in 0..n {
        let sc = scores[i];
        if sc < SCORE_CUT || !sc.is_finite() {
            continue;
        }
        let cx = boxes[i * 4];
        let cy = boxes[i * 4 + 1];
        let bw = boxes[i * 4 + 2];
        let bh = boxes[i * 4 + 3];
        let x0 = (cx - 0.5 * bw).clamp(0.0, 1.0);
        let y0 = (cy - 0.5 * bh).clamp(0.0, 1.0);
        let x1 = (cx + 0.5 * bw).clamp(0.0, 1.0);
        let y1 = (cy + 0.5 * bh).clamp(0.0, 1.0);
        let w = x1 - x0;
        let h = y1 - y0;
        if w >= MIN_SIDE && h >= MIN_SIDE && w * h >= MIN_AREA {
            cands.push(([x0, y0, w, h], sc));
        }
    }
    cands.sort_by(|a, b| b.1.total_cmp(&a.1));

    let mut kept: Vec<[f32; 4]> = Vec::with_capacity(cands.len());
    for (b, _) in cands {
        if !kept.iter().any(|k| iou(k, &b) > NMS_IOU) {
            kept.push(b);
        }
    }
    if kept.len() == 1 && kept[0][2] * kept[0][3] >= SPLASH_AREA {
        return Vec::new();
    }
    kept
}

fn infer_page(sess: &mut Session, pre: &mut Preproc, img: &RgbImage, target_size: usize) -> Result<Vec<[f32; 4]>> {
    let (chw, h_pad, w_pad, vh, vw) = pre.fit_page(img, target_size)?;
    let img_tensor = Tensor::from_array(([1usize, 3, h_pad, w_pad], chw))?;
    let vhw_tensor = Tensor::from_array(([2usize], vec![vh, vw]))?;
    let outputs = sess.run(ort::inputs!["image" => img_tensor, "valid_hw" => vhw_tensor])?;
    let (_, scores) = outputs["scores"].try_extract_tensor::<f32>()?;
    let (_, boxes) = outputs["boxes"].try_extract_tensor::<f32>()?;
    // Broken numbers would read as "no panels", which means a whole-page picture.
    anyhow::ensure!(scores.iter().chain(boxes).all(|v| v.is_finite()), "the model gave broken numbers");
    Ok(postprocess(scores, boxes))
}

fn write_json_line<T: Serialize>(out: &mut impl Write, val: &T) -> Result<()> {
    serde_json::to_writer(&mut *out, val)?;
    out.write_all(b"\n")?;
    out.flush()?;
    Ok(())
}

fn main() {
    let mut stdout = BufWriter::new(io::stdout().lock());
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            let _ = write_json_line(
                &mut stdout,
                &ReadyMsg { ready: false, provider: None, size: None, ms: None, error: Some(e.to_string()) },
            );
            std::process::exit(2);
        }
    };

    let mut pre = Preproc::new();
    let (_env, mut sess, provider, target_size, ms) = match init_session(&args, &mut pre) {
        Ok(v) => v,
        Err(e) => {
            let _ = write_json_line(
                &mut stdout,
                &ReadyMsg { ready: false, provider: None, size: None, ms: None, error: Some(format!("{e:#}")) },
            );
            std::process::exit(1);
        }
    };

    if write_json_line(
        &mut stdout,
        &ReadyMsg { ready: true, provider: Some(provider), size: Some(target_size), ms: Some(ms), error: None },
    )
    .is_err()
    {
        return;
    }

    let mut stdin = BufReader::new(io::stdin().lock());
    let mut len_buf = [0u8; 4];
    let mut img_buf = Vec::new();

    loop {
        if stdin.read_exact(&mut len_buf).is_err() {
            break;
        }
        let len = u32::from_le_bytes(len_buf) as usize;
        if len == 0 {
            break;
        }
        img_buf.resize(len, 0);
        if stdin.read_exact(&mut img_buf).is_err() {
            break;
        }
        let failed = |unreadable, e: anyhow::Error| PageReply { ok: false, unreadable, boxes: None, error: Some(format!("{e:#}")) };
        let reply = match decode_rgb8(&img_buf) {
            Err(e) => failed(true, e),
            Ok(img) => match infer_page(&mut sess, &mut pre, &img, target_size) {
                Ok(boxes) => PageReply { ok: true, unreadable: false, boxes: Some(boxes), error: None },
                Err(e) => failed(false, e),
            },
        };
        if write_json_line(&mut stdout, &reply).is_err() {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrinking_averages_the_exact_area() {
        // 5 pixels into 2: each takes two and a half.
        let img = RgbImage::from_fn(5, 5, |x, _| image::Rgb([(x * 10) as u8, 0, 200]));
        let out = shrink(&img, 2, 2);
        // (0 + 10 + 20/2) / 2.5 = 8 and (20/2 + 30 + 40) / 2.5 = 32
        assert_eq!(out, [8, 0, 200, 32, 0, 200, 8, 0, 200, 32, 0, 200]);
        for (src, dst) in [(3000, 1536), (1537, 1536), (11800, 1536), (1536, 512)] {
            for (first, w) in area_weights(src, dst) {
                assert!(first + w.len() <= src && (w.iter().sum::<f32>() - 1.0).abs() < 1e-3, "{src} to {dst}");
            }
        }
    }

    #[test]
    fn a_single_box_over_most_of_the_page_means_no_panels() {
        assert!(postprocess(&[0.9], &[0.5, 0.5, 0.9, 0.9]).is_empty());
        assert_eq!(postprocess(&[0.9, 0.8, 0.2], &[0.25, 0.5, 0.4, 0.9, 0.75, 0.5, 0.4, 0.9, 0.5, 0.5, 0.3, 0.3]).len(), 2);
    }
}
