//! Optional local neural panel detector (Kilo 89), run in a helper process of its own.
//!
//! `aion-panels.exe` is started the first time Guided View or background work wants it, and spoken to
//! over its stdin and stdout. On its own, a graphics driver that crashes takes the helper with it and
//! not the reader, and Windows gets all the memory back once it has been idle for a minute.
//!
//! The reader never waits for the helper to start, nor for a PC that is slow at this: such a page is
//! answered by the built-in detection (a stand-in), and the background pass looks at it again.

use std::collections::HashSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, TryLockError};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use ring::digest::{Context as Sha256Ctx, SHA256};
use serde::{Deserialize, Serialize};

use crate::panels::{self, Panel};

/// The version kept with the model's panels: raised when the same page could get other panels.
pub const ML_PANELS_VERSION: i64 = 1002;
/// Setting key in `settings` table ("1" = on, "0" = off).
pub const SETTING: &str = "enhanced_panels";

const MODEL_FILE: &str = "kilo89.onnx";
const ORT_DLL: &str = "onnxruntime.dll";
const DML_DLL: &str = "DirectML.dll";
/// What the pack holds, with the SHA-256 of each: two of these are programs AionComics runs, so
/// nothing else is let in.
const PACK: [(&str, &str); 4] = [
    (MODEL_FILE, "4220783d78a748bcfb60dee0b623c7f0a21b7c98d4a1511e5b503dc5faf6fac6"),
    (ORT_DLL, "e7eedec6a6f26dc39dc948276a75ef6d2bee3fff944d874ceed0bbd3b97bff40"),
    (DML_DLL, "9c9e6d822561c6c41b90e6994b3e8857cf1d66dbfb1e0c4c799c7c89b4e92da1"),
    ("LICENSES.txt", "d0c2f99a0ac8e3cb1b3d08fc011c401b5e4776e218c6a2ccc1ae3e6340f01b52"),
];
/// Default non-latest GitHub release pack URL (never uses `releases/latest` so the app updater is unaffected).
const DEFAULT_PACK_URL: &str =
    "https://github.com/TheGreatAion/AionComics/releases/download/panel-model-v1/aion-panels-kilo89-win-x64.zip";

/// Stop the helper after this long without a page, to give the memory back.
const IDLE_UNLOAD: Duration = Duration::from_secs(60);
/// A helper that takes longer than this is stuck, and is stopped.
const START_LIMIT: Duration = Duration::from_secs(90);
const PAGE_LIMIT_GPU: Duration = Duration::from_secs(15);
const PAGE_LIMIT_CPU: Duration = Duration::from_secs(90);
/// Slower than this a page and the reader uses the built-in detection, with the model working ahead.
const FAST_MS: u64 = 400;
/// The longest the page on screen waits for its turn with the helper.
const READER_WAIT: Duration = Duration::from_millis(600);
/// ...and then for the slanted panels' outlines.
const OUTLINE_WAIT: Duration = Duration::from_millis(120);
/// Crashes put up with on the graphics card before the processor is used, and then before giving up.
const MAX_FAULTS: usize = 2;

/// `Shared::speed`: not known until the helper has started once.
const UNKNOWN: u8 = 0;
const FAST: u8 = 1;
const SLOW: u8 = 2;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PanelModelStatus {
    pub enabled: bool,
    pub installed: bool,
    pub worker_present: bool,
    /// What it ran on when last started: "directml", "cpu", or null if it hasn't been yet.
    pub provider: Option<String>,
    /// Too slow here for the page on screen, so it only works on the pages ahead.
    pub works_ahead: bool,
    pub size_bytes: u64,
    pub downloading: bool,
    pub progress: f32,
    pub error: Option<String>,
}

#[derive(Deserialize)]
struct ReadyMsg {
    ready: bool,
    provider: Option<String>,
    ms: Option<u64>,
    error: Option<String>,
}

#[derive(Deserialize)]
struct PageReply {
    ok: bool,
    #[serde(default)]
    unreadable: bool,
    boxes: Option<Vec<[f32; 4]>>,
    error: Option<String>,
}

/// The helper's two pipes. Its process is kept apart (`PanelModel::process`), so it can be stopped
/// while a page is being waited for.
struct Pipes {
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    page_limit: Duration,
    last_used: Instant,
}

/// Who wants a page's panels.
#[derive(Clone, Copy, PartialEq)]
pub enum For {
    /// The page on screen or next to it: only if the answer comes quickly.
    Reader,
    /// The rest of the book being read.
    Ahead,
    /// Books prepared while AionComics sits idle: not worth a battery or a busy processor.
    Idle,
}

/// What the model found on a page, in left-to-right reading order.
#[derive(Debug, PartialEq)]
pub struct Found {
    pub panels: Vec<Panel>,
    /// False when the slanted outlines weren't ready in time: fine to show, but not to keep.
    pub finished: bool,
}

#[derive(Default)]
struct Notes {
    provider: Option<String>,
    downloading: bool,
    progress: f32,
    error: Option<String>,
}

type Better = Box<dyn Fn(i64, i64) + Send + Sync>;

pub struct PanelModel {
    dir: PathBuf,
    enabled: AtomicBool,
    cancel_dl: AtomicBool,
    /// Held while a page is worked on, and while the helper starts or its files are replaced.
    pipes: Mutex<Option<Pipes>>,
    process: Mutex<Option<Child>>,
    /// When the helper counts as stuck, while it is being waited for.
    limit: Mutex<Option<Instant>>,
    ready: AtomicBool,
    starting: AtomicBool,
    speed: AtomicU8,
    on_cpu: AtomicBool,
    faults: AtomicUsize,
    given_up: AtomicBool,
    readers: AtomicUsize,
    notes: Mutex<Notes>,
    /// Pages the reader was given stand-ins for, and who to tell once the model has done them.
    stand_ins: Mutex<HashSet<(i64, i64)>>,
    better: OnceLock<Better>,
}

impl PanelModel {
    pub fn new(data_dir: &Path, enabled: bool) -> Arc<Self> {
        let dir = std::env::var_os("AION_PANEL_MODEL_DIR").map(PathBuf::from).unwrap_or_else(|| data_dir.join("panel-model"));
        let me = Arc::new(Self {
            dir,
            enabled: AtomicBool::new(enabled),
            cancel_dl: AtomicBool::new(false),
            pipes: Mutex::new(None),
            process: Mutex::new(None),
            limit: Mutex::new(None),
            ready: AtomicBool::new(false),
            starting: AtomicBool::new(false),
            speed: AtomicU8::new(UNKNOWN),
            on_cpu: AtomicBool::new(false),
            faults: AtomicUsize::new(0),
            given_up: AtomicBool::new(false),
            readers: AtomicUsize::new(0),
            notes: Mutex::new(Notes::default()),
            stand_ins: Mutex::new(HashSet::new()),
            better: OnceLock::new(),
        });
        // Stops the helper once it has been idle, or stuck, for long enough.
        let weak = Arc::downgrade(&me);
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(5));
                let Some(m) = weak.upgrade() else { break };
                m.watch();
            }
        });
        me
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }

    pub fn is_installed(&self) -> bool {
        [MODEL_FILE, ORT_DLL, DML_DLL].iter().all(|f| self.dir.join(f).is_file())
    }

    /// Turned on, with everything it needs, and not given up on after crashing.
    pub fn active(&self) -> bool {
        self.is_enabled() && !self.given_up.load(Ordering::Acquire) && self.is_installed() && find_worker_exe().is_some()
    }

    /// `active`, and worth using for books prepared while AionComics sits idle.
    pub fn active_when_idle(&self) -> bool {
        self.active() && self.speed.load(Ordering::Acquire) != SLOW && !on_battery()
    }

    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::Release);
        if on {
            self.start_afresh();
        } else {
            self.stop();
        }
    }

    pub fn status(&self) -> PanelModelStatus {
        let installed = self.is_installed();
        let size_bytes = if installed { dir_size(&self.dir) } else { 0 };
        let n = self.notes.lock().unwrap();
        PanelModelStatus {
            enabled: self.is_enabled(),
            installed,
            worker_present: find_worker_exe().is_some(),
            provider: n.provider.clone(),
            works_ahead: self.speed.load(Ordering::Acquire) == SLOW,
            size_bytes,
            downloading: n.downloading,
            progress: n.progress,
            error: n.error.clone(),
        }
    }

    /// Forget earlier crashes and what the helper ran on.
    fn start_afresh(&self) {
        self.on_cpu.store(false, Ordering::Release);
        self.faults.store(0, Ordering::Release);
        self.given_up.store(false, Ordering::Release);
        self.speed.store(UNKNOWN, Ordering::Release);
        let mut n = self.notes.lock().unwrap();
        n.provider = None;
        n.error = None;
    }

    // ---------- stand-ins ----------

    /// Called with the book and page once the model has done a page the reader had a stand-in for.
    pub fn on_better(&self, f: impl Fn(i64, i64) + Send + Sync + 'static) {
        let _ = self.better.set(Box::new(f));
    }

    pub fn stood_in(&self, id: i64, page: i64) {
        self.stand_ins.lock().unwrap().insert((id, page));
    }

    pub fn page_done(&self, id: i64, page: i64) {
        if self.stand_ins.lock().unwrap().remove(&(id, page))
            && let Some(f) = self.better.get()
        {
            f(id, page);
        }
    }

    // ---------- the helper ----------

    /// Stop the helper at once, even in the middle of a page (it keeps nothing worth saving).
    /// Whether there was one: false means someone else has already stopped it.
    pub fn stop(&self) -> bool {
        self.ready.store(false, Ordering::Release);
        let Some(mut child) = self.process.lock().unwrap().take() else { return false };
        let _ = child.kill();
        let _ = child.wait();
        true
    }

    fn watch(&self) {
        if self.limit.lock().unwrap().is_some_and(|t| Instant::now() > t) {
            // Only killed, not taken: whoever is waiting for it sees it fail, as in a crash.
            if let Some(child) = self.process.lock().unwrap().as_mut() {
                eprintln!("panel helper stuck: stopping it");
                let _ = child.kill();
            }
            return;
        }
        if let Ok(mut pipes) = self.pipes.try_lock()
            && pipes.as_ref().is_some_and(|p| p.last_used.elapsed() >= IDLE_UNLOAD)
        {
            *pipes = None;
            self.stop();
        }
    }

    /// Run `f`, during which the helper counts as stuck after `limit`.
    fn within<T>(&self, limit: Duration, f: impl FnOnce() -> T) -> T {
        *self.limit.lock().unwrap() = Some(Instant::now() + limit);
        let out = f();
        *self.limit.lock().unwrap() = None;
        out
    }

    fn start(&self) -> Result<Pipes> {
        let exe = find_worker_exe().context("aion-panels.exe not found")?;
        let mut cmd = Command::new(&exe);
        cmd.arg("--model").arg(self.dir.join(MODEL_FILE)).arg("--ort").arg(self.dir.join(ORT_DLL));
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        if self.on_cpu.load(Ordering::Acquire) {
            cmd.arg("--cpu");
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = match cmd.spawn() {
            Ok(child) => child,
            // Not a crash, and it won't get better by trying (blocked by an antivirus, say).
            Err(e) => {
                self.give_up("Windows didn't let it start, so pages use standard Guided View. Turn it off and on to try again.");
                return Err(e).with_context(|| format!("couldn't start {}", exe.display()));
            }
        };
        let stdin = child.stdin.take().context("no stdin")?;
        let mut stdout = BufReader::new(child.stdout.take().context("no stdout")?);
        *self.process.lock().unwrap() = Some(child);

        let msg: ReadyMsg = self.within(START_LIMIT, || read_reply(&mut stdout))?;
        ensure!(msg.ready, "{}", msg.error.unwrap_or_else(|| "didn't start".into()));
        let cpu = msg.provider.as_deref() != Some("directml");
        let fast = !cpu && msg.ms.is_some_and(|ms| ms <= FAST_MS);
        self.on_cpu.store(cpu, Ordering::Release);
        self.speed.store(if fast { FAST } else { SLOW }, Ordering::Release);
        self.notes.lock().unwrap().provider = msg.provider;
        self.ready.store(true, Ordering::Release);
        Ok(Pipes { stdin, stdout, page_limit: if cpu { PAGE_LIMIT_CPU } else { PAGE_LIMIT_GPU }, last_used: Instant::now() })
    }

    /// The helper crashed, got stuck or wouldn't start. Whether it is worth starting again.
    fn fault(&self, e: &anyhow::Error) -> bool {
        eprintln!("panel helper: {e:#}");
        if self.faults.fetch_add(1, Ordering::AcqRel) + 1 < MAX_FAULTS {
            return true;
        }
        self.faults.store(0, Ordering::Release);
        if !self.on_cpu.swap(true, Ordering::AcqRel) {
            return true;
        }
        self.give_up("It stopped working, so pages use standard Guided View. Turn it off and on to try again.");
        false
    }

    fn give_up(&self, why: &str) {
        self.given_up.store(true, Ordering::Release);
        self.notes.lock().unwrap().error = Some(why.into());
    }

    /// The helper, when it is this caller's turn. The page on screen goes ahead of background work,
    /// and gives up rather than wait long.
    fn turn(&self, who: For) -> Option<MutexGuard<'_, Option<Pipes>>> {
        if who != For::Reader {
            while self.readers.load(Ordering::Acquire) > 0 {
                std::thread::sleep(Duration::from_millis(10));
            }
            return Some(self.pipes.lock().unwrap());
        }
        self.readers.fetch_add(1, Ordering::AcqRel);
        let until = Instant::now() + READER_WAIT;
        let got = loop {
            match self.pipes.try_lock() {
                Ok(g) => break Some(g),
                Err(TryLockError::WouldBlock) if Instant::now() < until => std::thread::sleep(Duration::from_millis(4)),
                Err(_) => break None,
            }
        };
        self.readers.fetch_sub(1, Ordering::AcqRel);
        got
    }

    /// Start the helper on a thread of its own, unless it is running or on its way.
    fn wake(self: &Arc<Self>) {
        if self.ready.load(Ordering::Acquire) || self.starting.swap(true, Ordering::AcqRel) {
            return;
        }
        let me = self.clone();
        std::thread::spawn(move || {
            {
                let mut pipes = me.pipes.lock().unwrap();
                while pipes.is_none() && me.active() {
                    match me.start() {
                        Ok(p) => *pipes = Some(p),
                        // Stopped on purpose, or crashing for good.
                        Err(e) => {
                            if !me.stop() || !me.fault(&e) {
                                break;
                            }
                        }
                    }
                }
            }
            me.starting.store(false, Ordering::Release);
        });
    }

    /// The page's panels, in left-to-right reading order. None when the model can't say, or not
    /// soon enough for `who`: the built-in detection has to do (never taken to mean "no panels").
    pub fn detect(self: &Arc<Self>, bytes: &[u8], who: For) -> Option<Found> {
        if !self.active() {
            return None;
        }
        if who == For::Reader {
            if self.speed.load(Ordering::Acquire) == SLOW {
                return None;
            }
            if !self.ready.load(Ordering::Acquire) {
                self.wake();
                return None;
            }
        }
        // Slanted panels keep their outline from the built-in detection, which runs alongside.
        let (send, shapes) = std::sync::mpsc::channel();
        let copy = bytes.to_vec();
        std::thread::spawn(move || send.send(panels::detect(&copy, false).unwrap_or_default()));
        let boxes = self.ask(bytes, who)?;
        let found: Vec<Panel> = boxes.into_iter().map(|[x, y, w, h]| Panel { x, y, w, h, poly: None }).collect();
        // It is quick on most pages, but takes seconds on a few.
        let wait = if who == For::Reader { OUTLINE_WAIT } else { PAGE_LIMIT_CPU };
        let (found, finished) = match shapes.recv_timeout(if found.is_empty() { Duration::ZERO } else { wait }) {
            Ok(shapes) => (with_outlines(found, &shapes), true),
            Err(_) => (found.clone(), found.is_empty() || who != For::Reader),
        };
        // Only put in order: the clean-up the built-in detection needs makes the model's panels worse.
        Some(Found { panels: panels::reorder(found, false), finished })
    }

    fn ask(&self, bytes: &[u8], who: For) -> Option<Vec<[f32; 4]>> {
        let mut pipes = self.turn(who)?;
        loop {
            if !self.active() {
                return None;
            }
            let e = match pipes.as_mut() {
                None if who == For::Reader => return None,
                None => match self.start() {
                    Ok(p) => {
                        *pipes = Some(p);
                        if who == For::Idle && !self.active_when_idle() {
                            return None;
                        }
                        continue;
                    }
                    Err(e) => e,
                },
                Some(p) => match self.within(p.page_limit, || p.page(bytes)) {
                    Ok(reply) if reply.ok => {
                        p.last_used = Instant::now();
                        return Some(reply.boxes.unwrap_or_default());
                    }
                    // Nothing wrong with the helper.
                    Ok(reply) if reply.unreadable => return None,
                    Ok(reply) => anyhow::anyhow!("{}", reply.error.unwrap_or_default()),
                    Err(e) => e,
                },
            };
            *pipes = None;
            // Stopped on purpose (turned off, or AionComics closing), or crashing for good.
            if !self.stop() || !self.fault(&e) {
                return None;
            }
        }
    }

    // ---------- the pack ----------

    /// Install from a pack saved on this PC.
    pub fn install_from_file(&self, src: &Path) -> Result<()> {
        ensure!(src.is_file(), "That file isn't there anymore.");
        std::fs::create_dir_all(&self.dir)?;
        self.unpack(src)
    }

    /// Check the pack's files, then put them in place of what is there and turn the model on.
    fn unpack(&self, zip: &Path) -> Result<()> {
        let fresh = tempfile::Builder::new().prefix("new-").tempdir_in(&self.dir)?;
        extract_pack(zip, fresh.path())?;
        self.stop();
        let mut pipes = self.pipes.lock().unwrap();
        *pipes = None;
        // One may have started between the two.
        self.stop();
        for (name, _) in PACK {
            std::fs::rename(fresh.path().join(name), self.dir.join(name))?;
        }
        self.start_afresh();
        self.enabled.store(true, Ordering::Release);
        Ok(())
    }

    /// Download and install the pack, saying how it's going.
    pub fn download_pack(&self, on_progress: impl Fn(PanelModelStatus)) -> Result<()> {
        {
            let mut n = self.notes.lock().unwrap();
            if n.downloading {
                return Ok(());
            }
            n.downloading = true;
            n.progress = 0.0;
            n.error = None;
        }
        self.cancel_dl.store(false, Ordering::Release);
        on_progress(self.status());
        let url = std::env::var("AION_PANEL_MODEL_URL").unwrap_or_else(|_| DEFAULT_PACK_URL.to_string());
        let res = self.fetch(&url, &on_progress);
        {
            let mut n = self.notes.lock().unwrap();
            n.downloading = false;
            n.progress = 0.0;
            if let Err(e) = &res
                && !self.cancel_dl.load(Ordering::Acquire)
            {
                n.error = Some(e.to_string());
            }
        }
        on_progress(self.status());
        res
    }

    fn fetch(&self, url: &str, on_progress: &impl Fn(PanelModelStatus)) -> Result<()> {
        // reqwest is built without one, and panics if none is set.
        if tokio_rustls::rustls::crypto::CryptoProvider::get_default().is_none() {
            let _ = tokio_rustls::rustls::crypto::ring::default_provider().install_default();
        }
        std::fs::create_dir_all(&self.dir)?;
        let mut zip = tempfile::Builder::new().prefix("download-").tempfile_in(&self.dir)?;
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        rt.block_on(async {
            // No limit on the whole: 41 MB takes a slow line a while. Only on hearing nothing.
            let client = reqwest::Client::builder()
                .user_agent("AionComics")
                .connect_timeout(Duration::from_secs(15))
                .read_timeout(Duration::from_secs(30))
                .build()?;
            let offline = "Couldn't download it. Check the internet connection.";
            let mut resp = client.get(url).send().await.context(offline)?;
            if !resp.status().is_success() {
                bail!("The download isn't available right now ({}).", resp.status().as_u16());
            }
            let total = resp.content_length().unwrap_or(0);
            let (mut got, mut last) = (0u64, Instant::now());
            while let Some(chunk) = resp.chunk().await.context(offline)? {
                ensure!(!self.cancel_dl.load(Ordering::Acquire), "Download canceled.");
                zip.write_all(&chunk)?;
                got += chunk.len() as u64;
                if total > 0 && last.elapsed() >= Duration::from_millis(120) {
                    last = Instant::now();
                    self.notes.lock().unwrap().progress = (got as f32 / total as f32).min(0.99);
                    on_progress(self.status());
                }
            }
            Ok(())
        })?;
        zip.flush()?;
        self.unpack(zip.path())
    }

    pub fn cancel_download(&self) {
        self.cancel_dl.store(true, Ordering::Release);
    }

    pub fn remove(&self) -> Result<()> {
        self.cancel_download();
        self.enabled.store(false, Ordering::Release);
        self.stop();
        let mut pipes = self.pipes.lock().unwrap();
        *pipes = None;
        self.stop();
        for (name, _) in PACK {
            let f = self.dir.join(name);
            if f.exists() {
                std::fs::remove_file(f)?;
            }
        }
        // Only if nothing else is in it.
        let _ = std::fs::remove_dir(&self.dir);
        self.start_afresh();
        Ok(())
    }
}

impl Drop for PanelModel {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Pipes {
    fn page(&mut self, bytes: &[u8]) -> Result<PageReply> {
        let len = u32::try_from(bytes.len()).context("page over 4 GB")?;
        self.stdin.write_all(&len.to_le_bytes())?;
        self.stdin.write_all(bytes)?;
        self.stdin.flush()?;
        read_reply(&mut self.stdout)
    }
}

fn read_reply<T: serde::de::DeserializeOwned>(from: &mut impl BufRead) -> Result<T> {
    let mut line = String::new();
    ensure!(from.read_line(&mut line)? > 0, "it closed without answering");
    serde_json::from_str(line.trim()).context("answer not understood")
}

/// How closely one of the built-in detection's panels has to match the model's to lend its outline.
const SAME_PANEL: f32 = 0.85;

/// The model finds upright boxes. Where the built-in detection found the same panel and knows it is
/// slanted, its outline is kept, so the spotlight follows the panel's real edges.
fn with_outlines(mut found: Vec<Panel>, shapes: &[Panel]) -> Vec<Panel> {
    for p in &mut found {
        p.poly = shapes.iter().filter(|s| s.poly.is_some() && overlap(p, s) >= SAME_PANEL).find_map(|s| s.poly.clone());
    }
    found
}

fn overlap(a: &Panel, b: &Panel) -> f32 {
    let w = ((a.x + a.w).min(b.x + b.w) - a.x.max(b.x)).max(0.0);
    let h = ((a.y + a.h).min(b.y + b.h) - a.y.max(b.y)).max(0.0);
    let both = w * h;
    both / (a.w * a.h + b.w * b.h - both).max(f32::EPSILON)
}

#[cfg(windows)]
fn on_battery() -> bool {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s) }.is_ok() && s.ACLineStatus == 0
}

#[cfg(not(windows))]
fn on_battery() -> bool {
    false
}

/// `aion-panels.exe`: beside AionComics.exe once installed, or in Cargo's folders for tests and
/// `cargo tauri dev`.
fn find_worker_exe() -> Option<PathBuf> {
    static FOUND: OnceLock<PathBuf> = OnceLock::new();
    if let Some(p) = FOUND.get() {
        return Some(p.clone());
    }
    let name = if cfg!(windows) { "aion-panels.exe" } else { "aion-panels" };
    let beside = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join(name)));
    let built = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dev = [built.join("gen").join("panels").join(name), built.join("target").join("release").join(name)];
    let found = std::env::var_os("AION_PANELS_WORKER_EXE").map(PathBuf::from).into_iter().chain(beside);
    let found = found.chain(dev.into_iter().filter(|_| cfg!(debug_assertions) || cfg!(test))).find(|p| p.is_file())?;
    Some(FOUND.get_or_init(|| found).clone())
}

/// Unpack the pack's files into `dst`, refusing it unless every one is exactly as released.
fn extract_pack(zip_path: &Path, dst: &Path) -> Result<()> {
    let not_it = "That isn't the Advanced Guided View pack, or it's damaged.";
    let mut archive = zip::ZipArchive::new(std::fs::File::open(zip_path)?).context(not_it)?;
    for (name, sha) in PACK {
        let mut entry = archive.by_name(name).context(not_it)?;
        let mut out = std::fs::File::create(dst.join(name))?;
        let mut sum = Sha256Ctx::new(&SHA256);
        let mut buf = [0u8; 65536];
        loop {
            let n = entry.read(&mut buf).context(not_it)?;
            if n == 0 {
                break;
            }
            sum.update(&buf[..n]);
            out.write_all(&buf[..n])?;
        }
        let got: String = sum.finish().as_ref().iter().map(|b| format!("{b:02x}")).collect();
        ensure!(got == sha, not_it);
    }
    Ok(())
}

fn dir_size(dir: &Path) -> u64 {
    std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| e.metadata().ok()).filter(|m| m.is_file()).map(|m| m.len()).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel(x: f32, y: f32, w: f32, h: f32, poly: Option<Vec<[f32; 2]>>) -> Panel {
        Panel { x, y, w, h, poly }
    }

    #[test]
    fn nothing_installed_means_no_answer() {
        let tmp = tempfile::tempdir().unwrap();
        let pm = PanelModel::new(tmp.path(), true);
        assert!(!pm.status().installed);
        assert!(pm.detect(&[], For::Reader).is_none() && pm.detect(&[], For::Ahead).is_none());
    }

    #[test]
    fn a_wrong_pack_is_refused_and_the_installed_one_kept() {
        let tmp = tempfile::tempdir().unwrap();
        let pm = PanelModel::new(tmp.path(), false);
        std::fs::create_dir_all(&pm.dir).unwrap();
        for (name, _) in PACK {
            std::fs::write(pm.dir.join(name), "installed").unwrap();
        }
        let bad = tmp.path().join("bad.zip");
        let mut zw = zip::ZipWriter::new(std::fs::File::create(&bad).unwrap());
        for (name, _) in PACK {
            zw.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            zw.write_all(b"something else").unwrap();
        }
        zw.finish().unwrap();
        assert!(pm.install_from_file(&bad).unwrap_err().to_string().contains("damaged"));
        for (name, _) in PACK {
            assert_eq!(std::fs::read_to_string(pm.dir.join(name)).unwrap(), "installed");
        }
        assert_eq!(std::fs::read_dir(&pm.dir).unwrap().count(), PACK.len(), "nothing left behind");
        assert!(!pm.is_enabled());
    }

    #[test]
    fn a_failed_download_is_reported() {
        let tmp = tempfile::tempdir().unwrap();
        let pm = PanelModel::new(tmp.path(), false);
        // Nothing listens there. (Before a provider was set, this panicked, closing the app.)
        let e = pm.fetch("https://127.0.0.1:9/pack.zip", &|_| {}).unwrap_err();
        assert!(e.to_string().contains("internet connection"), "{e:#}");
    }

    #[test]
    fn crashes_move_it_to_the_processor_then_stop_it() {
        let tmp = tempfile::tempdir().unwrap();
        let pm = PanelModel::new(tmp.path(), true);
        let e = anyhow::anyhow!("crash");
        assert!(pm.fault(&e) && !pm.on_cpu.load(Ordering::Acquire), "once may be bad luck");
        assert!(pm.fault(&e) && pm.on_cpu.load(Ordering::Acquire));
        assert!(pm.fault(&e) && !pm.fault(&e));
        assert!(pm.given_up.load(Ordering::Acquire) && pm.status().error.is_some());
        pm.set_enabled(true);
        assert!(!pm.given_up.load(Ordering::Acquire) && pm.status().error.is_none());
    }

    #[test]
    fn a_stand_in_is_replaced_once() {
        let tmp = tempfile::tempdir().unwrap();
        let pm = PanelModel::new(tmp.path(), true);
        let told = Arc::new(Mutex::new(Vec::new()));
        let t = told.clone();
        pm.on_better(move |id, page| t.lock().unwrap().push((id, page)));
        pm.stood_in(7, 3);
        for (id, page) in [(7, 2), (7, 3), (7, 3)] {
            pm.page_done(id, page);
        }
        assert_eq!(*told.lock().unwrap(), [(7, 3)]);
    }

    #[test]
    fn slanted_outlines_come_from_the_same_panel_only() {
        let slant = Some(vec![[0.0, 0.0], [0.5, 0.0], [0.4, 0.5], [0.0, 0.5]]);
        let shapes = [panel(0.0, 0.0, 0.5, 0.5, slant.clone()), panel(0.5, 0.5, 0.5, 0.5, slant.clone())];
        let out = with_outlines(vec![panel(0.01, 0.0, 0.49, 0.5, None), panel(0.5, 0.5, 0.5, 0.25, None)], &shapes);
        assert_eq!((out[0].poly.clone(), out[1].poly.clone()), (slant, None));
    }

    /// The real helper through everything that can happen to it.
    /// `AION_PANEL_MODEL_DIR=<pack folder> AION_PANEL_TEST_PAGE=<a page> cargo test --lib live_helper -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_helper() {
        let page = std::fs::read(std::env::var("AION_PANEL_TEST_PAGE").unwrap()).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let pm = PanelModel::new(tmp.path(), true);
        let ready = |pm: &PanelModel| pm.ready.load(Ordering::Acquire);
        let t = Instant::now();
        assert!(pm.detect(&page, For::Reader).is_none(), "the reader doesn't wait for it to start");
        assert!(t.elapsed() < Duration::from_millis(100), "{:?}", t.elapsed());
        while !ready(&pm) {
            std::thread::sleep(Duration::from_millis(20));
        }
        println!("ready after {:?}: {:?}", t.elapsed(), pm.status());
        let t = Instant::now();
        let found = pm.detect(&page, For::Reader).unwrap();
        println!("{} panels in {:?}", found.panels.len(), t.elapsed());
        // A page that isn't a picture is no reason to restart, let alone leave the graphics card.
        for _ in 0..5 {
            assert!(pm.detect(b"not a picture", For::Ahead).is_none());
        }
        assert!(ready(&pm) && !pm.on_cpu.load(Ordering::Acquire) && pm.faults.load(Ordering::Acquire) == 0);
        // Crashing once: started again, same answer.
        pm.process.lock().unwrap().as_mut().unwrap().kill().unwrap();
        let again = pm.detect(&page, For::Ahead).unwrap();
        assert!(again.finished && again.panels.len() == found.panels.len());
        assert!(!pm.on_cpu.load(Ordering::Acquire));
        // Stuck: stopped by the watch, and counted as a crash.
        *pm.limit.lock().unwrap() = Some(Instant::now() - Duration::from_secs(1));
        pm.watch();
        *pm.limit.lock().unwrap() = None;
        assert_eq!(pm.detect(&page, For::Ahead).unwrap().panels.len(), found.panels.len(), "on the processor by now");
        assert!(pm.on_cpu.load(Ordering::Acquire) && pm.status().works_ahead);
        // The processor in the middle of a page: neither the reader nor turning it off waits for that.
        let (me, bytes) = (pm.clone(), page.clone());
        let busy = std::thread::spawn(move || me.detect(&bytes, For::Ahead));
        std::thread::sleep(Duration::from_millis(700));
        let t = Instant::now();
        assert!(pm.detect(&page, For::Reader).is_none());
        pm.status();
        pm.set_enabled(false);
        assert!(t.elapsed() < Duration::from_millis(300), "{:?}", t.elapsed());
        assert!(busy.join().unwrap().is_none());
        assert!(pm.process.lock().unwrap().is_none() && !pm.given_up.load(Ordering::Acquire));
    }

    /// Every page listed in the file `AION_PANEL_LIST` (one path a line), as the app would answer it:
    /// a JSON line each in `AION_PANEL_OUT`, to be scored against the checked answers.
    #[test]
    #[ignore]
    fn live_pages() {
        let list = std::fs::read_to_string(std::env::var("AION_PANEL_LIST").unwrap()).unwrap();
        let mut out = std::fs::File::create(std::env::var("AION_PANEL_OUT").unwrap()).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let pm = PanelModel::new(tmp.path(), true);
        for file in list.lines().filter(|l| !l.is_empty()) {
            let bytes = std::fs::read(file).unwrap();
            let t = Instant::now();
            // AION_PANEL_READER=1: as for the page on screen.
            let who = if pm.ready.load(Ordering::Acquire) && std::env::var("AION_PANEL_READER").is_ok() { For::Reader } else { For::Ahead };
            let found = pm.detect(&bytes, who);
            let ms = t.elapsed().as_millis() as u64;
            let finished = found.as_ref().is_some_and(|f| f.finished);
            writeln!(out, "{}", serde_json::json!({ "file": file, "ms": ms, "finished": finished, "panels": found.map(|f| f.panels) })).unwrap();
        }
    }
}
