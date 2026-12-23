//! Optional local neural panel detector (Kilo 89) managed in an isolated worker process.
//!
//! Spawns `aion-panels.exe` lazily when Guided View or background warming needs it, communicating
//! over a length-prefixed binary pipe on stdin/stdout. Running out-of-process keeps GPU driver
//! issues isolated from the reader and returns all VRAM/RAM to Windows after 60 seconds idle.

use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use ring::digest::{Context as Sha256Ctx, SHA256};
use serde::{Deserialize, Serialize};

use crate::panels::{self, Panel};

/// SQLite `panels.version` for Kilo 89 predictions (distinct from built-in rule `PANELS_VERSION`).
pub const ML_PANELS_VERSION: i64 = 1001;
/// Setting key in `settings` table ("1" = on, "0" = off).
pub const SETTING: &str = "enhanced_panels";

const MODEL_FILE: &str = "kilo89.onnx";
const ORT_DLL: &str = "onnxruntime.dll";
const DML_DLL: &str = "DirectML.dll";
/// SHA-256 of the compressed 29.45 MB Kilo 89 ONNX model (`kilo89_opt_n4m_c8_b32.onnx`).
pub const MODEL_SHA256: &str = "4220783d78a748bcfb60dee0b623c7f0a21b7c98d4a1511e5b503dc5faf6fac6";
/// Default non-latest GitHub release pack URL (never uses `releases/latest` so the app updater is unaffected).
const DEFAULT_PACK_URL: &str =
    "https://github.com/TheGreatAion/AionComics/releases/download/panel-model-v1/aion-panels-kilo89-win-x64.zip";

/// Shut down the worker process after this long without a page request to free VRAM and RAM.
const IDLE_UNLOAD: Duration = Duration::from_secs(60);
/// Backoff after a fatal worker startup error before retrying.
const ERROR_BACKOFF: Duration = Duration::from_secs(30);

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PanelModelStatus {
    pub enabled: bool,
    pub installed: bool,
    pub worker_present: bool,
    /// Active provider once started: "directml", "cpu", or null if idle/unstarted.
    pub provider: Option<String>,
    pub size_bytes: u64,
    pub downloading: bool,
    pub progress: f32,
    pub error: Option<String>,
    pub model_dir: String,
}

#[derive(Deserialize)]
struct ReadyMsg {
    ready: bool,
    provider: Option<String>,
    size: Option<usize>,
    error: Option<String>,
}

#[derive(Deserialize)]
struct PageReply {
    ok: bool,
    boxes: Option<Vec<[f32; 4]>>,
    error: Option<String>,
}

struct RunningWorker {
    child: Child,
    stdin: BufWriter<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    provider: String,
    #[allow(dead_code)]
    size: usize,
    last_used: Instant,
}

impl RunningWorker {
    fn stop(mut self) {
        let _ = self.stdin.write_all(&0u32.to_le_bytes());
        let _ = self.stdin.flush();
        drop(self.stdin);
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            match self.child.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(25)),
                _ => {
                    let _ = self.child.kill();
                    let _ = self.child.wait();
                    return;
                }
            }
        }
    }
}

struct Inner {
    worker: Option<RunningWorker>,
    last_provider: Option<String>,
    force_cpu: bool,
    cpu_only: bool,
    dead_until: Option<Instant>,
    downloading: bool,
    progress: f32,
    error: Option<String>,
}

pub struct PanelModel {
    dir: PathBuf,
    enabled: AtomicBool,
    cancel_dl: AtomicBool,
    inner: Mutex<Inner>,
}

impl PanelModel {
    pub fn new(data_dir: &Path, enabled: bool) -> Arc<Self> {
        let dir = std::env::var_os("AION_PANEL_MODEL_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| data_dir.join("panel-model"));
        let me = Arc::new(Self {
            dir,
            enabled: AtomicBool::new(enabled),
            cancel_dl: AtomicBool::new(false),
            inner: Mutex::new(Inner {
                worker: None,
                last_provider: None,
                force_cpu: false,
                cpu_only: false,
                dead_until: None,
                downloading: false,
                progress: 0.0,
                error: None,
            }),
        });
        // Watchdog thread: releases VRAM and RAM cleanly after IDLE_UNLOAD with no requests.
        let weak = Arc::downgrade(&me);
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(15));
            let Some(m) = weak.upgrade() else { break };
            m.unload_if_idle();
        });
        me
    }

    #[cfg(test)]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }

    pub fn is_installed(&self) -> bool {
        self.dir.join(MODEL_FILE).is_file() && self.dir.join(ORT_DLL).is_file()
    }

    /// True when enhanced panel detection is turned on and both the model and helper binary exist.
    pub fn active(&self) -> bool {
        self.is_enabled() && self.is_installed() && find_worker_exe().is_some()
    }

    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::Release);
        if !on {
            self.shutdown();
        } else {
            let mut g = self.inner.lock().unwrap();
            g.dead_until = None;
            g.error = None;
        }
    }

    pub fn status(&self) -> PanelModelStatus {
        let installed = self.is_installed();
        let worker_present = find_worker_exe().is_some();
        let size_bytes = if installed { dir_size(&self.dir) } else { 0 };
        let g = self.inner.lock().unwrap();
        let provider = g
            .worker
            .as_ref()
            .map(|w| w.provider.clone())
            .or_else(|| g.last_provider.clone());
        PanelModelStatus {
            enabled: self.is_enabled(),
            installed,
            worker_present,
            provider,
            size_bytes,
            downloading: g.downloading,
            progress: g.progress,
            error: g.error.clone(),
            model_dir: self.dir.display().to_string(),
        }
    }

    pub fn shutdown(&self) {
        let old = self.inner.lock().unwrap().worker.take();
        if let Some(w) = old {
            w.stop();
        }
    }

    fn unload_if_idle(&self) {
        let old = {
            let mut g = self.inner.lock().unwrap();
            if g.worker.as_ref().is_some_and(|w| w.last_used.elapsed() >= IDLE_UNLOAD) {
                g.worker.take()
            } else {
                None
            }
        };
        if let Some(w) = old {
            w.stop();
        }
    }

    /// Detect panels for an interactive reader page request.
    /// Runs on GPU (fast); on CPU-only PCs returns `None` immediately so the reader answers
    /// right away with the built-in rules while the background pass prepares upcoming pages.
    pub fn detect_for_reader(&self, bytes: &[u8]) -> Option<Vec<Panel>> {
        if !self.active() {
            return None;
        }
        {
            let g = self.inner.lock().unwrap();
            if g.cpu_only {
                return None;
            }
        }
        self.detect_internal(bytes, true)
    }

    /// Detect panels in the background warmer (runs on both GPU and CPU).
    pub fn detect_for_warm(&self, bytes: &[u8]) -> Option<Vec<Panel>> {
        if !self.active() {
            return None;
        }
        self.detect_internal(bytes, false)
    }

    fn detect_internal(&self, bytes: &[u8], skip_if_cpu: bool) -> Option<Vec<Panel>> {
        let mut g = self.inner.lock().unwrap();
        if !self.active() {
            return None;
        }
        if let Some(until) = g.dead_until {
            if Instant::now() < until {
                return None;
            }
            g.dead_until = None;
        }

        for attempt in 0..2 {
            if g.worker.is_none() {
                let cpu = g.force_cpu;
                match spawn_worker(&self.dir, cpu) {
                    Ok(w) => {
                        let is_cpu = w.provider == "cpu";
                        g.last_provider = Some(w.provider.clone());
                        g.cpu_only = is_cpu;
                        g.error = None;
                        g.worker = Some(w);
                        if skip_if_cpu && is_cpu {
                            return None;
                        }
                    }
                    Err(e) => {
                        eprintln!("panel model start failed (cpu={cpu}): {e:#}");
                        if !cpu {
                            g.force_cpu = true;
                            g.cpu_only = true;
                            if skip_if_cpu {
                                return None;
                            }
                            continue;
                        }
                        g.error = Some(e.to_string());
                        g.dead_until = Some(Instant::now() + ERROR_BACKOFF);
                        return None;
                    }
                }
            }

            let w = g.worker.as_mut().unwrap();
            if skip_if_cpu && w.provider == "cpu" {
                return None;
            }
            match run_request(w, bytes) {
                Ok(boxes) => {
                    w.last_used = Instant::now();
                    let found: Vec<Panel> = boxes
                        .into_iter()
                        .map(|[x, y, bw, bh]| Panel { x, y, w: bw, h: bh, poly: None })
                        .collect();
                    // Important: Kilo 89 boxes must only run reading-order (`reorder`), NOT `ordered`
                    // (sliver folding & jumble rules degrade Kilo 89 from 406 to 393).
                    return Some(panels::reorder(found, false));
                }
                Err(e) => {
                    eprintln!("panel model worker error (attempt {attempt}): {e:#}");
                    let was_gpu = g.worker.as_ref().is_some_and(|w| w.provider != "cpu");
                    if let Some(old) = g.worker.take() {
                        old.stop();
                    }
                    if was_gpu && attempt == 0 {
                        // GPU driver crash or TDR: automatically fall back to CPU mode.
                        g.force_cpu = true;
                        g.cpu_only = true;
                        if skip_if_cpu {
                            return None;
                        }
                        continue;
                    }
                    g.dead_until = Some(Instant::now() + ERROR_BACKOFF);
                    return None;
                }
            }
        }
        None
    }

    /// Install from a local `.zip` bundle (model + DLLs) or standalone `.onnx` model file.
    pub fn install_from_file(&self, src: &Path) -> Result<()> {
        anyhow::ensure!(src.is_file(), "Selected file does not exist.");
        self.shutdown();
        let ext = src
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();

        std::fs::create_dir_all(&self.dir)?;
        if ext == "onnx" {
            let tmp = self.dir.join(format!("{MODEL_FILE}.part"));
            std::fs::copy(src, &tmp)?;
            std::fs::rename(&tmp, self.dir.join(MODEL_FILE))?;
            anyhow::ensure!(
                self.dir.join(ORT_DLL).is_file(),
                "Model copied, but onnxruntime.dll is missing from {}. Install a full .zip pack first.",
                self.dir.display()
            );
        } else if ext == "zip" {
            extract_pack_zip(src, &self.dir)?;
        } else {
            bail!("Choose a panel model .zip pack or .onnx file.");
        }

        let mut g = self.inner.lock().unwrap();
        g.force_cpu = false;
        g.cpu_only = false;
        g.dead_until = None;
        g.last_provider = None;
        g.error = None;
        self.enabled.store(true, Ordering::Release);
        Ok(())
    }

    /// Download and install the optional panel model pack from HTTPS with progress reporting.
    pub fn download_pack(&self, on_progress: impl Fn(PanelModelStatus)) -> Result<()> {
        {
            let mut g = self.inner.lock().unwrap();
            if g.downloading {
                return Ok(());
            }
            g.downloading = true;
            g.progress = 0.0;
            g.error = None;
        }
        self.cancel_dl.store(false, Ordering::Release);
        on_progress(self.status());

        let url = std::env::var("AION_PANEL_MODEL_URL").unwrap_or_else(|_| DEFAULT_PACK_URL.to_string());
        let res = self.download_pack_inner(&url, &on_progress);

        {
            let mut g = self.inner.lock().unwrap();
            g.downloading = false;
            match &res {
                Ok(()) => {
                    g.progress = 1.0;
                    g.error = None;
                    g.force_cpu = false;
                    g.cpu_only = false;
                    g.dead_until = None;
                    g.last_provider = None;
                }
                Err(e) => {
                    g.progress = 0.0;
                    g.error = if self.cancel_dl.load(Ordering::Acquire) {
                        None
                    } else {
                        Some(e.to_string())
                    };
                }
            }
        }
        if res.is_ok() {
            self.enabled.store(true, Ordering::Release);
        }
        on_progress(self.status());
        res
    }

    fn download_pack_inner(&self, url: &str, on_progress: &impl Fn(PanelModelStatus)) -> Result<()> {
        self.shutdown();
        std::fs::create_dir_all(&self.dir)?;
        let tmp_zip = self.dir.join("download.zip.part");
        let _ = std::fs::remove_file(&tmp_zip);

        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        let dl_res: Result<()> = rt.block_on(async {
            let client = reqwest::Client::builder()
                .user_agent("AionComics")
                .timeout(Duration::from_secs(600))
                .build()?;
            let mut resp = client.get(url).send().await.context("Couldn't reach the download server.")?;
            if !resp.status().is_success() {
                bail!("Download isn't available yet (HTTP {}). You can also install from a local file.", resp.status().as_u16());
            }
            let total = resp.content_length().unwrap_or(0);
            let mut out = std::fs::File::create(&tmp_zip)?;
            let mut got: u64 = 0;
            let mut last_emit = Instant::now();
            while let Some(chunk) = resp.chunk().await? {
                if self.cancel_dl.load(Ordering::Acquire) {
                    bail!("Download canceled.");
                }
                out.write_all(&chunk)?;
                got += chunk.len() as u64;
                if total > 0 && last_emit.elapsed() >= Duration::from_millis(120) {
                    last_emit = Instant::now();
                    self.inner.lock().unwrap().progress = (got as f32 / total as f32).clamp(0.0, 0.98);
                    on_progress(self.status());
                }
            }
            out.flush()?;
            Ok(())
        });

        if let Err(e) = dl_res {
            let _ = std::fs::remove_file(&tmp_zip);
            return Err(e);
        }

        let ex_res = extract_pack_zip(&tmp_zip, &self.dir);
        let _ = std::fs::remove_file(&tmp_zip);
        ex_res
    }

    pub fn cancel_download(&self) {
        self.cancel_dl.store(true, Ordering::Release);
    }

    pub fn remove(&self) -> Result<()> {
        self.cancel_dl.store(true, Ordering::Release);
        self.enabled.store(false, Ordering::Release);
        self.shutdown();
        if self.dir.exists() {
            std::fs::remove_dir_all(&self.dir)?;
        }
        let mut g = self.inner.lock().unwrap();
        g.last_provider = None;
        g.force_cpu = false;
        g.cpu_only = false;
        g.dead_until = None;
        g.error = None;
        Ok(())
    }
}

impl Drop for PanelModel {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn run_request(w: &mut RunningWorker, bytes: &[u8]) -> Result<Vec<[f32; 4]>> {
    let len = u32::try_from(bytes.len()).context("page exceeds 4 GB")?;
    w.stdin.write_all(&len.to_le_bytes())?;
    w.stdin.write_all(bytes)?;
    w.stdin.flush()?;
    let mut line = String::new();
    let n = w.stdout.read_line(&mut line)?;
    if n == 0 {
        bail!("worker exited unexpectedly");
    }
    let reply: PageReply = serde_json::from_str(line.trim()).context("invalid worker reply")?;
    if !reply.ok {
        bail!("{}", reply.error.unwrap_or_else(|| "detection failed".into()));
    }
    Ok(reply.boxes.unwrap_or_default())
}

fn spawn_worker(model_dir: &Path, force_cpu: bool) -> Result<RunningWorker> {
    let exe = find_worker_exe().context("panel helper binary (aion-panels.exe) not found")?;
    let model = model_dir.join(MODEL_FILE);
    let ort_dll = model_dir.join(ORT_DLL);
    anyhow::ensure!(model.is_file(), "model file missing: {}", model.display());
    anyhow::ensure!(ort_dll.is_file(), "runtime library missing: {}", ort_dll.display());

    let mut cmd = Command::new(&exe);
    cmd.arg("--model")
        .arg(&model)
        .arg("--ort")
        .arg(&ort_dll)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if force_cpu {
        cmd.arg("--cpu");
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd.spawn().with_context(|| format!("failed to launch {}", exe.display()))?;
    let stdin = BufWriter::new(child.stdin.take().context("no worker stdin")?);
    let mut stdout = BufReader::new(child.stdout.take().context("no worker stdout")?);

    let mut line = String::new();
    let n = stdout.read_line(&mut line)?;
    if n == 0 {
        let _ = child.kill();
        let _ = child.wait();
        bail!("panel worker exited before ready");
    }
    let msg: ReadyMsg = serde_json::from_str(line.trim()).context("invalid worker handshake")?;
    if !msg.ready {
        let _ = child.kill();
        let _ = child.wait();
        bail!("{}", msg.error.unwrap_or_else(|| "worker init failed".into()));
    }
    Ok(RunningWorker {
        child,
        stdin,
        stdout,
        provider: msg.provider.unwrap_or_else(|| "cpu".into()),
        size: msg.size.unwrap_or(1536),
        last_used: Instant::now(),
    })
}

/// Locate `aion-panels.exe` beside the running executable (installed app) or in Cargo's target/gen
/// folders (during `cargo tauri dev` and unit tests).
pub fn find_worker_exe() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("AION_PANELS_WORKER_EXE").map(PathBuf::from)
        && p.is_file()
    {
        return Some(p);
    }
    let exe_name = if cfg!(windows) { "aion-panels.exe" } else { "aion-panels" };
    if let Ok(cur) = std::env::current_exe()
        && let Some(dir) = cur.parent()
    {
        let candidates = [
            dir.join(exe_name),
            dir.join("panels").join(exe_name),
            // In `target/debug/deps/<test>.exe` -> `target/debug/aion-panels.exe` or `target/release/aion-panels.exe`
            dir.parent().map(|p| p.join(exe_name)).unwrap_or_default(),
            dir.parent().and_then(|p| p.parent()).map(|p| p.join("release").join(exe_name)).unwrap_or_default(),
            dir.parent().and_then(|p| p.parent()).map(|p| p.join("debug").join(exe_name)).unwrap_or_default(),
        ];
        for c in candidates {
            if c.is_file() {
                return Some(c);
            }
        }
    }
    let manifest_gen = Path::new(env!("CARGO_MANIFEST_DIR")).join("gen").join("panels").join(exe_name);
    if manifest_gen.is_file() {
        return Some(manifest_gen);
    }
    None
}

fn extract_pack_zip(zip_path: &Path, dst_dir: &Path) -> Result<()> {
    let file = std::fs::File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file).context("Not a valid .zip archive.")?;
    let mut got_model = false;
    let mut got_ort = false;
    let mut model_sha = String::new();

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let entry_name = entry.name().map_err(|e| anyhow::anyhow!("{e}"))?.into_owned();
        let Some(fname) = Path::new(&entry_name).file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !matches!(fname, MODEL_FILE | ORT_DLL | DML_DLL) {
            continue;
        }
        let tmp = dst_dir.join(format!("{fname}.part"));
        let mut out = std::fs::File::create(&tmp)?;
        let mut sha = Sha256Ctx::new(&SHA256);
        let mut buf = [0u8; 65536];
        loop {
            let n = entry.read(&mut buf)?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n])?;
            if fname == MODEL_FILE {
                sha.update(&buf[..n]);
            }
        }
        out.flush()?;
        drop(out);
        if fname == MODEL_FILE {
            model_sha = sha.finish().as_ref().iter().map(|b| format!("{b:02x}")).collect();
            got_model = true;
        } else if fname == ORT_DLL {
            got_ort = true;
        }
        std::fs::rename(&tmp, dst_dir.join(fname))?;
    }

    if !got_model || !got_ort {
        bail!("The archive is missing required model files ({MODEL_FILE} and {ORT_DLL}).");
    }
    if std::env::var_os("AION_PANEL_SKIP_SHA").is_none() && model_sha != MODEL_SHA256 {
        let _ = std::fs::remove_file(dst_dir.join(MODEL_FILE));
        bail!("The downloaded model didn't match the expected checksum.");
    }
    Ok(())
}

fn dir_size(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_when_not_installed() {
        let tmp = tempfile::tempdir().unwrap();
        let pm = PanelModel::new(tmp.path(), false);
        let st = pm.status();
        assert!(!st.enabled);
        assert!(!st.installed);
        assert_eq!(st.size_bytes, 0);
        assert!(pm.detect_for_reader(&[]).is_none());
    }

    #[test]
    fn zip_install_rejects_bad_checksum_and_missing_files() {
        let tmp = tempfile::tempdir().unwrap();
        let pm = PanelModel::new(tmp.path(), false);
        let zip_path = tmp.path().join("bad.zip");
        {
            let f = std::fs::File::create(&zip_path).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("kilo89.onnx", opts).unwrap();
            zw.write_all(b"not-a-real-model").unwrap();
            zw.start_file("onnxruntime.dll", opts).unwrap();
            zw.write_all(b"stub-dll").unwrap();
            zw.finish().unwrap();
        }
        let err = pm.install_from_file(&zip_path).unwrap_err().to_string();
        assert!(err.contains("checksum"), "unexpected error: {err}");
        assert!(!pm.is_installed());
    }

    #[test]
    #[ignore]
    fn live_worker_end_to_end() {
        let model_dir = std::env::var("AION_PANEL_MODEL_DIR").expect("set AION_PANEL_MODEL_DIR");
        let sample = std::env::var("AION_PANEL_TEST_PAGE").expect("set AION_PANEL_TEST_PAGE");
        let tmp = tempfile::tempdir().unwrap();
        let pm = PanelModel::new(tmp.path(), true);
        assert_eq!(pm.dir(), Path::new(&model_dir));
        assert!(pm.active(), "model or worker missing: {:?}", pm.status());
        let bytes = std::fs::read(&sample).unwrap();
        let found = pm.detect_for_reader(&bytes).expect("expected ML panels");
        assert!(!found.is_empty(), "expected non-empty panels on {sample}");
        let st = pm.status();
        assert!(st.provider.is_some(), "provider not reported: {st:?}");
        println!("live_worker_end_to_end: provider={:?} panels={}", st.provider, found.len());
        pm.shutdown();
    }
}
