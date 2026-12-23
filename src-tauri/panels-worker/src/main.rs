//! Isolated panel detection worker for AionComics.
//!
//! Runs Kilo 89 via dynamically loaded ONNX Runtime (DirectML GPU on Windows, CPU fallback).
//! Communicates over binary length-prefixed stdin (u32 LE byte length + encoded image bytes;
//! length 0 = clean shutdown) and newline-delimited JSON on stdout.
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
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Serialize)]
struct PageReply {
    ok: bool,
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

fn init_session(args: &Args) -> Result<(ort::environment::Environment, Session, &'static str, usize)> {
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
        let dml_res: Result<Session> = (|| {
            let mut builder = Session::builder(&env)
                .map_err(ort_err)?
                .with_optimization_level(GraphOptimizationLevel::Level3)
                .map_err(ort_err)?
                .with_memory_pattern(false)
                .map_err(ort_err)?
                .with_parallel_execution(false)
                .map_err(ort_err)?
                .with_execution_providers([
                    ep::DirectML::default().with_device_id(0).build().error_on_failure(),
                ])
                .map_err(ort_err)?;
            builder.commit_from_file(&args.model).map_err(ort_err)
        })();
        match dml_res {
            Ok(sess) => {
                let size = args.size_override.unwrap_or(GPU_SIZE);
                return Ok((env, sess, "directml", size));
            }
            Err(e) => {
                eprintln!("aion-panels: DirectML init failed, falling back to CPU: {e}");
            }
        }
    }

    let threads = std::thread::available_parallelism()
        .map(|n| n.get().clamp(2, 8))
        .unwrap_or(4);
    let sess = Session::builder(&env)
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
    Ok((env, sess, "cpu", size))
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
        } else {
            let src_view = fir::images::ImageRef::new(
                src_w as u32,
                src_h as u32,
                img.as_raw(),
                fir::PixelType::U8x3,
            )?;
            let mut dst_img = fir::images::Image::new(dst_w as u32, dst_h as u32, fir::PixelType::U8x3);
            let alg = if scale < 1.0 {
                fir::ResizeAlg::Convolution(fir::FilterType::Box)
            } else {
                fir::ResizeAlg::Convolution(fir::FilterType::Bilinear)
            };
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

fn infer_page(sess: &mut Session, pre: &mut Preproc, bytes: &[u8], target_size: usize) -> Result<Vec<[f32; 4]>> {
    let img = decode_rgb8(bytes)?;
    let (chw, h_pad, w_pad, vh, vw) = pre.fit_page(&img, target_size)?;
    let img_tensor = Tensor::from_array(([1usize, 3, h_pad, w_pad], chw))?;
    let vhw_tensor = Tensor::from_array(([2usize], vec![vh, vw]))?;
    let outputs = sess.run(ort::inputs!["image" => img_tensor, "valid_hw" => vhw_tensor])?;
    let (_, scores) = outputs["scores"].try_extract_tensor::<f32>()?;
    let (_, boxes) = outputs["boxes"].try_extract_tensor::<f32>()?;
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
                &ReadyMsg { ready: false, provider: None, size: None, error: Some(e.to_string()) },
            );
            std::process::exit(2);
        }
    };

    let (_env, mut sess, provider, target_size) = match init_session(&args) {
        Ok(v) => v,
        Err(e) => {
            let _ = write_json_line(
                &mut stdout,
                &ReadyMsg { ready: false, provider: None, size: None, error: Some(format!("{e:#}")) },
            );
            std::process::exit(1);
        }
    };

    if write_json_line(
        &mut stdout,
        &ReadyMsg { ready: true, provider: Some(provider), size: Some(target_size), error: None },
    )
    .is_err()
    {
        return;
    }

    let mut stdin = BufReader::new(io::stdin().lock());
    let mut pre = Preproc::new();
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
        if len > 128 * 1024 * 1024 {
            let _ = write_json_line(
                &mut stdout,
                &PageReply { ok: false, boxes: None, error: Some("page too large".into()) },
            );
            break;
        }
        img_buf.resize(len, 0);
        if stdin.read_exact(&mut img_buf).is_err() {
            break;
        }
        let reply = match infer_page(&mut sess, &mut pre, &img_buf, target_size) {
            Ok(boxes) => PageReply { ok: true, boxes: Some(boxes), error: None },
            Err(e) => PageReply { ok: false, boxes: None, error: Some(format!("{e:#}")) },
        };
        if write_json_line(&mut stdout, &reply).is_err() {
            break;
        }
    }
}
