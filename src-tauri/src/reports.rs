//! Reports of bugs and of what bugs you. Drafts and sent reports are kept in a folder of their own
//! beside the library database (never in it, nor in its backups), one folder each: report.json, as
//! the window writes it, and the pictures and files added to it. Nothing leaves this PC until you
//! press Send; then the report goes to AionComics' report service, which gives back a number and a
//! private key, used to see its replies and to answer them.

use crate::*;
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use std::io::Write;

/// Where reports are sent. Empty: this copy can't send them, only save them as a file.
const REPORT_URL: &str = "https://aioncomics-reports.aioncomics-reports.workers.dev";
/// What a report may carry, all files together, and any one file added from the PC.
const MOST_SENT: u64 = 30 << 20;
const MOST_FILE: u64 = 25 << 20;
/// Files that can be added to a report.
const FILE_TYPES: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp", "mp4", "webm", "mkv", "mov", "txt", "log", "json"];

fn service() -> Option<String> {
    #[cfg(debug_assertions)]
    if let Ok(url) = std::env::var("AION_REPORT_URL") {
        let url = url.trim().trim_end_matches('/');
        if !url.is_empty() {
            let parsed = tauri::Url::parse(url).ok()?;
            return (parsed.scheme() == "http" && matches!(parsed.host_str(),Some("127.0.0.1" | "localhost" | "[::1]"))
                && parsed.origin().ascii_serialization() == url).then(|| url.to_string());
        }
    }
    Some(REPORT_URL.to_string())
}

fn bound_service(report: &serde_json::Value) -> CmdResult<String> {
    let endpoint = service().ok_or("Sending is unavailable.")?;
    if report["service"].as_str().unwrap_or(REPORT_URL) != endpoint {
        return Err("This report belongs to a different service.".into());
    }
    Ok(endpoint)
}

fn public_report(mut report: serde_json::Value) -> serde_json::Value {
    if let Some(remote) = report["remote"].as_object_mut() {
        remote.remove("token");
        remote.remove("protected");
    }
    report
}

fn protect_token(report: &mut serde_json::Value) -> CmdResult<()> {
    if let Some(token) = report["remote"]["token"].as_str() {
        let sealed = B64.encode(secrets::seal(token.as_bytes()).map_err(err)?);
        let remote = report["remote"].as_object_mut().unwrap();
        remote.remove("token");
        remote.insert("protected".into(), sealed.into());
    }
    Ok(())
}

fn folder(state: &AppState) -> PathBuf {
    state.data_dir.join("reports")
}

/// A report's own folder. Its id is made by the window from letters, digits and dashes.
fn report_dir(state: &AppState, id: &str) -> CmdResult<PathBuf> {
    if id.is_empty() || id.len() > 40 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err("That report isn't here.".into());
    }
    Ok(folder(state).join(id))
}

/// A file name that stays inside the report's folder.
fn clean_name(name: &str) -> String {
    let base: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ') { c } else { '_' })
        .collect();
    let base = base.trim().trim_start_matches('.').to_string();
    if base.is_empty() { "file".into() } else { base.chars().take(80).collect() }
}

fn ext_of(name: &str) -> String {
    Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase()
}

fn mime(name: &str) -> &'static str {
    match ext_of(name).as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "mov" => "video/quicktime",
        "json" => "application/json",
        _ => "text/plain",
    }
}

fn read_report(dir: &Path) -> Option<serde_json::Value> {
    let mut report: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("report.json")).ok()?).ok()?;
    if report["remote"]["token"].is_string() && protect_token(&mut report).is_ok() {
        let _ = write_report(dir, &report);
    }
    Some(report)
}

fn write_report(dir: &Path, report: &serde_json::Value) -> CmdResult<()> {
    std::fs::create_dir_all(dir).map_err(err)?;
    let tmp = dir.join("report.json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(report).map_err(err)?).map_err(err)?;
    std::fs::rename(&tmp, dir.join("report.json")).map_err(err)
}

const HOME: &str = if cfg!(windows) { "USERPROFILE" } else { "HOME" };

/// Paths that would say who you are or where your files live, each with what goes in its place.
fn private_paths(state: &AppState) -> Vec<(String, &'static str)> {
    let mut out = vec![(state.data_dir.to_string_lossy().to_string(), "<AionComics data>")];
    if let Some(root) = state.root() {
        out.push((root.to_string_lossy().to_string(), "<comics folder>"));
    }
    for (var, as_) in [("LOCALAPPDATA", "<local app data>"), ("APPDATA", "<app data>"), (HOME, "<home>")] {
        if let Some(v) = std::env::var_os(var) {
            out.push((v.to_string_lossy().to_string(), as_));
        }
    }
    if let Some(user) = std::env::var_os(if cfg!(windows) { "USERNAME" } else { "USER" }).filter(|u| u.len() > 2) {
        out.push((user.to_string_lossy().to_string(), "<user>"));
    }
    out.retain(|(p, _)| p.len() > 2);
    // Longest first, so a folder inside the home folder is named for what it is.
    out.sort_by_key(|(p, _)| std::cmp::Reverse(p.len()));
    out
}

pub(crate) fn redact_credentials(text: &str) -> String {
    static SECRET: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(||
        regex::Regex::new(r"(?i)(?:api[_-]?key|token|password|aion_key|aion_admin)\s*(?:=|:|%3d)\s*[^\s&#,;]+|bearer\s+[^\s,;]+").unwrap());
    SECRET.replace_all(text, "[redacted]").into_owned()
}

/// Takes your folders and user name out of a piece of text, whichever way its slashes go.
fn scrub_text(text: &str, paths: &[(String, &'static str)]) -> String {
    let mut text = redact_credentials(text);
    for (p, as_) in paths {
        let pattern = regex::escape(p).replace(r"\\", r"[\\/]+");
        if let Ok(re) = regex::Regex::new(&format!("(?i){pattern}")) {
            text = re.replace_all(&text, *as_).into_owned();
        }
    }
    text
}

fn scrub(v: &mut serde_json::Value, paths: &[(String, &'static str)]) {
    match v {
        serde_json::Value::String(s) => *s = scrub_text(s, paths),
        serde_json::Value::Array(a) => a.iter_mut().for_each(|x| scrub(x, paths)),
        serde_json::Value::Object(o) => {
            for (k, value) in o {
                match k.to_ascii_lowercase().as_str() {
                    "api_key" | "apikey" | "cv_api_key" | "access_token" | "authorization" | "password" | "token" | "cookie" => {
                        *value = "[redacted]".into();
                    }
                    _ => scrub(value, paths),
                }
            }
        }
        _ => {}
    }
}

fn http_client() -> Result<reqwest::Client, (bool, String)> {
    if tokio_rustls::rustls::crypto::CryptoProvider::get_default().is_none() {
        let _ = tokio_rustls::rustls::crypto::ring::default_provider().install_default();
    }
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(90))
        .user_agent(format!("AionComics/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| (true, "Couldn't reach the report service. Check the internet connection.".into()))
}

/// The service's answer, or why there wasn't one in plain words. `offline`: it couldn't be reached,
/// or is busy or full for now (worth trying again later), rather than turned away for good.
fn ask(req: reqwest::RequestBuilder, body: Option<&serde_json::Value>) -> Result<serde_json::Value, (bool, String)> {
    let req = match body {
        Some(b) => req.header("Content-Type", "application/json").body(b.to_string()),
        None => req,
    };
    let res = tauri::async_runtime::block_on(async {
        let r = req.send().await.map_err(|_| (true, "Couldn't reach the report service. Check the internet connection.".to_string()))?;
        let status = r.status().as_u16();
        let text = r.text().await.unwrap_or_default();
        Ok::<_, (bool, String)>((status, text))
    })?;
    let (code, text) = res;
    if (200..300).contains(&code) {
        serde_json::from_str(&text).map_err(|_| (false, "The report service answered oddly.".to_string()))
    } else {
        let said = serde_json::from_str::<serde_json::Value>(&text).ok().and_then(|v| v["error"].as_str().map(String::from));
        // Busy or full for now (429), or down (5xx): worth trying again later, like no internet.
        Err((code == 429 || code >= 500, said.unwrap_or_else(|| format!("The report service turned it away ({code})."))))
    }
}

fn cleaned_file(dir: &Path, name: &str, paths: &[(String, &'static str)]) -> CmdResult<Vec<u8>> {
    let path = dir.join(clean_name(name));
    let ext = ext_of(name);
    if !FILE_TYPES.contains(&ext.as_str()) || std::fs::metadata(&path).map_err(err)?.len() > MOST_FILE {
        return Err("Choose a supported attachment up to 25 MB.".into());
    }
    let bytes = std::fs::read(path).map_err(err)?;
    if matches!(ext.as_str(),"txt"|"log"|"json") {
        if bytes.len() > 512 * 1024 { return Err("Text attachments can be up to 512 KB.".into()); }
        let text = std::str::from_utf8(&bytes).map_err(|_| "Save text files as UTF-8.")?;
        if ext == "json" {
            let mut value = serde_json::from_str(text).map_err(|_| "That JSON file couldn't be read.")?;
            scrub(&mut value,paths);
            return serde_json::to_vec(&value).map_err(err);
        }
        return Ok(scrub_text(text,paths).into_bytes());
    }
    Ok(bytes)
}

#[tauri::command(async)]
pub(crate) fn report_preview(state: State<Shared>, mut payload: serde_json::Value) -> serde_json::Value {
    scrub(&mut payload, &private_paths(&state));
    payload
}

/// The files a payload names (from a report's files folder, `dir`), read in and added to it, under the size limit.
fn with_files(dir: &Path, list: &serde_json::Value, paths: &[(String, &'static str)]) -> CmdResult<Vec<serde_json::Value>> {
    let mut total = 0;
    let mut out = Vec::new();
    for a in list.as_array().into_iter().flatten() {
        let Some(name) = a["name"].as_str() else { continue };
        if out.len() >= 12 { return Err("Choose up to 12 attachments.".into()); }
        let bytes = cleaned_file(dir,name,paths)?;
        total += bytes.len() as u64;
        if total > MOST_SENT {
            return Err("That's too much to send at once (30 MB at most). Leave out a clip or a file.".into());
        }
        let mut a = a.clone();
        scrub(&mut a, paths);
        a["type"] = mime(name).into();
        a["data"] = B64.encode(&bytes).into();
        out.push(a);
    }
    Ok(out)
}

// ---------- kept on this PC ----------

#[tauri::command(async)]
pub(crate) fn report_list(state: State<Shared>) -> Vec<serde_json::Value> {
    let mut list: Vec<serde_json::Value> = std::fs::read_dir(folder(&state))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| read_report(&e.path()).map(public_report))
        .collect();
    list.sort_by_key(|r| std::cmp::Reverse(r["updatedAt"].as_i64().unwrap_or(0)));
    list
}

#[tauri::command(async)]
pub(crate) fn report_save(state: State<Shared>, report: serde_json::Value) -> CmdResult<serde_json::Value> {
    let id = report["id"].as_str().unwrap_or_default().to_string();
    let dir = report_dir(&state, &id)?;
    let mut report = report;
    if let Some(obj) = report.as_object_mut() {
        obj.remove("remote");
        obj.remove("service");
    }
    // What the service said stays as it was: only sending and asking it change those.
    if let Some(kept) = read_report(&dir) {
        for k in ["service", "remote", "server", "sentAt", "queued", "payload"] {
            if !kept[k].is_null() {
                report[k] = kept[k].clone();
            }
        }
        // A sent report stays sent.
        if kept["status"] == "sent" {
            report["status"] = "sent".into();
        }
    }
    report["updatedAt"] = (scan::now() * 1000).into();
    write_report(&dir, &report)?;
    Ok(public_report(report))
}

#[tauri::command(async)]
pub(crate) fn report_delete(state: State<Shared>, id: String) -> CmdResult<()> {
    let dir = report_dir(&state, &id)?;
    if dir.exists() {
        std::fs::remove_dir_all(dir).map_err(err)?;
    }
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn report_delete_all(state: State<Shared>) -> CmdResult<()> {
    let dir = folder(&state);
    if dir.exists() {
        std::fs::remove_dir_all(dir).map_err(err)?;
    }
    Ok(())
}

/// A picture made in the window (a screenshot, marked up or not), kept with the report.
#[tauri::command(async)]
pub(crate) fn report_add_file(state: State<Shared>, id: String, name: String, data: String) -> CmdResult<u64> {
    let dir = report_dir(&state, &id)?.join("files");
    std::fs::create_dir_all(&dir).map_err(err)?;
    let b64 = data.split_once(";base64,").map(|(_, d)| d).unwrap_or(&data);
    let bytes = B64.decode(b64.trim()).map_err(err)?;
    std::fs::write(dir.join(clean_name(&name)), &bytes).map_err(err)?;
    Ok(bytes.len() as u64)
}

#[derive(Serialize)]
pub(crate) struct Added {
    name: String,
    size: u64,
}

/// A file from the PC (a picture or a clip you already have), copied in under a name of its own.
#[tauri::command(async)]
pub(crate) fn report_copy_file(state: State<Shared>, id: String, path: String) -> CmdResult<Added> {
    let from = Path::new(&path);
    let ext = ext_of(&path);
    if !FILE_TYPES.contains(&ext.as_str()) {
        return Err("Add a picture, a clip or a text file.".into());
    }
    let size = std::fs::metadata(from).map_err(err)?.len();
    if size > MOST_FILE {
        return Err("That file is too big to send (25 MB at most).".into());
    }
    let dir = report_dir(&state, &id)?.join("files");
    std::fs::create_dir_all(&dir).map_err(err)?;
    let stem = clean_name(&from.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default());
    let mut name = format!("{stem}.{ext}");
    let mut n = 2;
    while dir.join(&name).exists() {
        name = format!("{stem} {n}.{ext}");
        n += 1;
    }
    std::fs::copy(from, dir.join(&name)).map_err(err)?;
    Ok(Added { name, size })
}

/// A file of the report, to show: as a data address the window can draw.
#[tauri::command(async)]
pub(crate) fn report_file(state: State<Shared>, id: String, name: String) -> CmdResult<String> {
    let path = report_dir(&state, &id)?.join("files").join(clean_name(&name));
    let bytes = std::fs::read(path).map_err(err)?;
    Ok(format!("data:{};base64,{}", mime(&name), B64.encode(bytes)))
}

#[tauri::command(async)]
pub(crate) fn report_remove_file(state: State<Shared>, id: String, name: String) -> CmdResult<()> {
    let path = report_dir(&state, &id)?.join("files").join(clean_name(&name));
    let _ = std::fs::remove_file(path);
    Ok(())
}

/// The report as one file to send another way: a zip of the report in words, the same as the
/// service would get, and its pictures and files.
#[tauri::command(async)]
pub(crate) fn report_export(state: State<Shared>, id: String, path: String, text: String, payload: serde_json::Value) -> CmdResult<()> {
    let dir = report_dir(&state, &id)?;
    let paths = private_paths(&state);
    let mut payload = payload;
    let originals = payload["attachments"].clone();
    scrub(&mut payload, &paths);
    let mut z = zip::ZipWriter::new(std::fs::File::create(&path).map_err(err)?);
    let opts = zip::write::SimpleFileOptions::default();
    z.start_file("report.md", opts).map_err(err)?;
    z.write_all(scrub_text(&text, &paths).as_bytes()).map_err(err)?;
    z.start_file("report.json", opts).map_err(err)?;
    z.write_all(&serde_json::to_vec_pretty(&payload).map_err(err)?).map_err(err)?;
    for a in originals.as_array().into_iter().flatten() {
        let Some(name) = a["name"].as_str() else { continue };
        let bytes = cleaned_file(&dir.join("files"), name, &paths)?;
        z.start_file(format!("files/{}", clean_name(&scrub_text(name, &paths))), opts).map_err(err)?;
        z.write_all(&bytes).map_err(err)?;
    }
    z.finish().map_err(err)?;
    Ok(())
}

// ---------- what AionComics knows about itself ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Diagnostics {
    version: String,
    windows: String,
    arch: String,
    memory_gb: Option<f64>,
    libraries: usize,
    series: i64,
    books: i64,
    /// The last few times AionComics closed by itself, with your folders taken out.
    crashes: Vec<String>,
    /// Whether this copy can send reports (or only save them as a file).
    can_send: bool,
}

#[cfg(windows)]
fn windows_name() -> String {
    let key = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE).open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
    let Ok(key) = key else { return "Windows".into() };
    let get = |k: &str| key.get_value::<String, _>(k).unwrap_or_default();
    let build: u32 = get("CurrentBuildNumber").parse().unwrap_or(0);
    // Windows 11 still calls itself Windows 10 here; its build number gives it away.
    let name = if build >= 22000 { get("ProductName").replace("Windows 10", "Windows 11") } else { get("ProductName") };
    let release = get("DisplayVersion");
    format!("{name} {release} (build {build})").replace("  ", " ").trim().to_string()
}
#[cfg(target_os = "macos")]
fn windows_name() -> String {
    crate::mac::system_name()
}
#[cfg(not(any(windows, target_os = "macos")))]
fn windows_name() -> String {
    std::env::consts::OS.into()
}

#[cfg(windows)]
fn memory_gb() -> Option<f64> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut m) }.ok()?;
    Some((m.ullTotalPhys as f64 / (1u64 << 30) as f64 * 10.0).round() / 10.0)
}
#[cfg(target_os = "macos")]
fn memory_gb() -> Option<f64> {
    Some((crate::mac::memory_bytes() as f64 / (1u64 << 30) as f64 * 10.0).round() / 10.0)
}
#[cfg(not(any(windows, target_os = "macos")))]
fn memory_gb() -> Option<f64> {
    None
}

/// crash.log's lines (see crash_log in lib.rs): "<when> <version> on <thread> at <place>: <what>".
fn crash_lines(state: &AppState) -> Vec<(i64, String)> {
    std::fs::read_to_string(state.data_dir.join("crash.log"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| Some((l.split(' ').next()?.parse::<i64>().ok()?, l.to_string())))
        .collect()
}

#[tauri::command(async)]
pub(crate) fn report_diagnostics(state: State<Shared>) -> Diagnostics {
    let (libraries, series, books) = {
        let conn = state.read();
        let cols = db::collections(&conn).unwrap_or_default();
        (cols.len(), cols.iter().map(|c| c.series_count).sum(), cols.iter().map(|c| c.comic_count).sum())
    };
    let paths = private_paths(&state);
    let lines = crash_lines(&state);
    Diagnostics {
        version: env!("CARGO_PKG_VERSION").into(),
        windows: windows_name(),
        arch: std::env::consts::ARCH.into(),
        memory_gb: memory_gb(),
        libraries,
        series,
        books,
        crashes: lines.iter().rev().take(3).map(|(_, l)| scrub_text(l, &paths)).collect(),
        can_send: service().is_some(),
    }
}

#[derive(Serialize)]
pub(crate) struct Crash {
    at: i64,
    text: String,
}

/// The last time AionComics closed by itself, if that's happened since you last heard about it.
#[tauri::command(async)]
pub(crate) fn report_crash_pending(state: State<Shared>) -> Option<Crash> {
    let seen: i64 = db::get_setting(&state.read(), "report_crash_seen").ok().flatten().and_then(|s| s.parse().ok()).unwrap_or(0);
    // Only a recent one: an old crash from before this was asked about isn't news.
    let recent = scan::now() - 3 * 86_400;
    let (at, line) = crash_lines(&state).into_iter().last().filter(|(at, _)| *at > seen && *at > recent)?;
    Some(Crash { at, text: scrub_text(&line, &private_paths(&state)) })
}

#[tauri::command(async)]
pub(crate) fn report_crash_seen(state: State<Shared>, at: i64) -> CmdResult<()> {
    db::set_setting(&state.conn.lock().unwrap(), "report_crash_seen", &at.to_string()).map_err(err)
}

// ---------- a picture of the window ----------

/// When a picture was last asked for (ms since the epoch).
static LAST_PICTURE: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

/// A clip is being recorded: pictures of the window are being taken one after another.
pub(crate) fn recording() -> bool {
    crate::now_ms() - LAST_PICTURE.load(std::sync::atomic::Ordering::SeqCst) < 1500
}

/// Capture only the webview surface, even when another window covers it.
#[tauri::command(async)]
pub(crate) fn report_screenshot(window: tauri::WebviewWindow) -> CmdResult<String> {
    LAST_PICTURE.store(crate::now_ms(), std::sync::atomic::Ordering::SeqCst);
    #[cfg(windows)]
    {
        use webview2_com::{CapturePreviewCompletedHandler, Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG};
        use windows::Win32::UI::Shell::{IStream_Read, IStream_Reset, IStream_Size, SHCreateMemStream};
        let (tx, rx) = std::sync::mpsc::channel();
        window.with_webview(move |view| unsafe {
            let Some(stream) = SHCreateMemStream(None) else { return };
            let Ok(web) = view.controller().CoreWebView2() else { return };
            let source = stream.clone();
            let done = CapturePreviewCompletedHandler::create(Box::new(move |result| {
                let png = result.and_then(|_| {
                    let n = IStream_Size(&source)?;
                    if n == 0 || n > MOST_FILE { return Err(windows::core::Error::from_hresult(windows::core::HRESULT(-1))); }
                    IStream_Reset(&source)?;
                    let mut data = vec![0u8; n as usize];
                    IStream_Read(&source, data.as_mut_ptr().cast(), n as u32)?;
                    Ok(data)
                });
                let _ = tx.send(png.map_err(err));
                Ok(())
            }));
            let _ = web.CapturePreview(COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG, &stream, &done);
        }).map_err(err)?;
        let png = rx.recv_timeout(std::time::Duration::from_secs(8)).map_err(|_| "Couldn't capture the app window.")??;
        Ok(format!("data:image/png;base64,{}", B64.encode(png)))
    }
    #[cfg(target_os = "macos")]
    {
        let (tx, rx) = std::sync::mpsc::channel();
        window.with_webview(move |view| unsafe {
            crate::mac::snapshot(view.inner(), move |png| {
                let _ = tx.send(png);
            });
        }).map_err(err)?;
        let png = rx.recv_timeout(std::time::Duration::from_secs(8)).map_err(|_| "Couldn't capture the app window.")??;
        if png.is_empty() || png.len() as u64 > MOST_FILE as u64 {
            return Err("Couldn't capture the app window.".into());
        }
        Ok(format!("data:image/png;base64,{}", B64.encode(png)))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = window;
        Err("Screenshots don't work on this system.".into())
    }
}

// ---------- the report service ----------

/// Sends a report: what you chose to send (`payload`, made by the window) and the files it names.
/// If the service can't be reached, the report waits and goes the next time it can.
#[tauri::command(async)]
pub(crate) fn report_send(state: State<Shared>, id: String, payload: serde_json::Value) -> CmdResult<serde_json::Value> {
    let dir = report_dir(&state, &id)?;
    let mut report = read_report(&dir).ok_or("That report isn't here.")?;
    let mut payload = payload;
    // Keep the local lookup names only in the outbox. Scrub before transmission.
    let files = payload["attachments"].take();
    scrub(&mut payload, &private_paths(&state));
    payload["attachments"] = files;
    report["service"] = service().ok_or("Sending is unavailable.")?.into();
    report["payload"] = payload;
    report["status"] = "queued".into();
    send_one(&state, &dir, report)
}

fn send_one(state: &AppState, dir: &Path, mut report: serde_json::Value) -> CmdResult<serde_json::Value> {
    let url = bound_service(&report)?;
    let mut body = report["payload"].clone();
    body["attachments"] = with_files(&dir.join("files"), &report["payload"]["attachments"], &private_paths(state))?.into();
    body["app"] = env!("CARGO_PKG_VERSION").into();
    write_report(dir, &report)?;
    let client = http_client().map_err(|(_, w)| w)?;
    match ask(client.post(format!("{url}/api/reports")), Some(&body)) {
        Ok(got) => {
            report["remote"] = serde_json::json!({ "id": got["id"], "token": got["token"] });
            protect_token(&mut report)?;
            remote_of(&report)?;
            report["status"] = "sent".into();
            report["sentAt"] = (scan::now() * 1000).into();
            report["server"] = serde_json::json!({ "status": "new", "messages": [] });
            report["queued"] = serde_json::Value::Null;
            write_report(dir, &report)?;
            Ok(public_report(report))
        }
        Err((offline, why)) => {
            if offline {
                report["queued"] = why.clone().into();
                write_report(dir, &report)?;
                Ok(public_report(report))
            } else {
                report["status"] = "draft".into();
                write_report(dir, &report)?;
                Err(why)
            }
        }
    }
}

/// Reports that waited for the internet: sent now if the service can be reached.
#[tauri::command(async)]
pub(crate) fn report_send_waiting(state: State<Shared>) -> usize {
    let mut sent = 0;
    for e in std::fs::read_dir(folder(&state)).into_iter().flatten().flatten() {
        let dir = e.path();
        let Some(r) = read_report(&dir) else { continue };
        if r["status"] == "queued" {
            match send_one(&state, &dir, r) {
                Ok(r) if r["status"] == "sent" => sent += 1,
                // Still can't reach it: the rest won't either.
                Ok(_) => break,
                Err(_) => {}
            }
        }
    }
    sent
}

fn remote_of(report: &serde_json::Value) -> CmdResult<(String, String)> {
    let id = report["remote"]["id"].as_u64().ok_or("Missing report number.")?.to_string();
    let encoded = report["remote"]["protected"].as_str().ok_or("Missing report key.")?;
    let token = String::from_utf8(secrets::open(&B64.decode(encoded).map_err(err)?).map_err(err)?).map_err(err)?;
    if token.len()!=48 || !token.bytes().all(|b|b.is_ascii_hexdigit()) {
        return Err("Invalid report key.".into());
    }
    Ok((id, token))
}

/// Where a sent report stands, and its replies, from the service.
#[tauri::command(async)]
pub(crate) fn report_refresh(state: State<Shared>, id: String) -> CmdResult<serde_json::Value> {
    let dir = report_dir(&state, &id)?;
    let mut report = read_report(&dir).ok_or("That report isn't here.")?;
    let url = bound_service(&report)?;
    let (rid, token) = remote_of(&report)?;
    let client = http_client().map_err(|(_, w)| w)?;
    let got = ask(client.get(format!("{url}/api/reports/{rid}")).header("Authorization", format!("Bearer {token}")), None).map_err(|(_, w)| w)?;
    report["server"] = got;
    write_report(&dir, &report)?;
    Ok(public_report(report))
}

/// An answer to a reply, with any pictures or files added to it.
#[tauri::command(async)]
pub(crate) fn report_reply(state: State<Shared>, id: String, text: String, files: serde_json::Value) -> CmdResult<serde_json::Value> {
    let dir = report_dir(&state, &id)?;
    let mut report = read_report(&dir).ok_or("That report isn't here.")?;
    let url = bound_service(&report)?;
    let (rid, token) = remote_of(&report)?;
    let paths = private_paths(&state);
    let body = serde_json::json!({ "text": scrub_text(&text, &paths), "attachments": with_files(&dir.join("files"), &files, &paths)? });
    let client = http_client().map_err(|(_, w)| w)?;
    let got = ask(
        client.post(format!("{url}/api/reports/{rid}/messages")).header("Authorization", format!("Bearer {token}")),
        Some(&body),
    )
    .map_err(|(_, w)| w)?;
    report["server"] = got;
    write_report(&dir, &report)?;
    Ok(public_report(report))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_and_user_name_come_out() {
        let paths = vec![(r"C:\Users\Sam\AppData\Roaming\com.aion.comics".to_string(), "<AionComics data>"), (r"C:\Users\Sam".to_string(), "<home>"), ("Sam".to_string(), "<user>")];
        let mut paths = paths;
        paths.sort_by_key(|(p, _)| std::cmp::Reverse(p.len()));
        let said = scrub_text(r"open c:/users/sam/appdata/roaming/com.aion.comics/library.db failed; C:\Users\Sam\Comics\x.cbz; hi Sam", &paths);
        assert_eq!(said, r"open <AionComics data>/library.db failed; <home>\Comics\x.cbz; hi <user>");
    }

    #[test]
    fn credentials_do_not_reach_the_preview() {
        let text = "https://example.org/?api_key=secret&x=1 Authorization: Bearer private";
        assert_eq!(redact_credentials(text), "https://example.org/?[redacted]&x=1 Authorization: [redacted]");
        let mut data = serde_json::json!({"nested":{"api_key":"private"}});
        scrub(&mut data,&[]);
        assert_eq!(data["nested"]["api_key"],"[redacted]");
        assert!(bound_service(&serde_json::json!({"service":"https://other.invalid"})).is_err());
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn private_reply_key_stays_in_rust() {
        let token = "b".repeat(48);
        let mut r = serde_json::json!({"remote":{"id": 4, "token":token}});
        protect_token(&mut r).unwrap();
        assert!(!r.to_string().contains(&token));
        assert_eq!(remote_of(&r).unwrap().1,token);
        assert_eq!(public_report(r)["remote"],serde_json::json!({"id":4}));
    }

    #[test]
    fn names_stay_in_the_folder() {
        assert_eq!(clean_name("../../evil.png"), "_.._evil.png");
        assert_eq!(clean_name("..\\x.png"), "_x.png");
        assert_eq!(clean_name("Screenshot 1.png"), "Screenshot 1.png");
        assert_eq!(clean_name(""), "file");
    }
}
