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
    std::env::var("AION_REPORT_URL")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| (!REPORT_URL.is_empty()).then(|| REPORT_URL.to_string()))
        .map(|s| s.trim().trim_end_matches('/').to_string())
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
    serde_json::from_slice(&std::fs::read(dir.join("report.json")).ok()?).ok()
}

fn write_report(dir: &Path, report: &serde_json::Value) -> CmdResult<()> {
    std::fs::create_dir_all(dir).map_err(err)?;
    let tmp = dir.join("report.json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(report).map_err(err)?).map_err(err)?;
    std::fs::rename(&tmp, dir.join("report.json")).map_err(err)
}

/// Paths that would say who you are or where your files live, each with what goes in its place.
fn private_paths(state: &AppState) -> Vec<(String, &'static str)> {
    let mut out = vec![(state.data_dir.to_string_lossy().to_string(), "<AionComics data>")];
    if let Some(root) = state.root() {
        out.push((root.to_string_lossy().to_string(), "<comics folder>"));
    }
    for (var, as_) in [("LOCALAPPDATA", "<local app data>"), ("APPDATA", "<app data>"), ("USERPROFILE", "<home>")] {
        if let Some(v) = std::env::var_os(var) {
            out.push((v.to_string_lossy().to_string(), as_));
        }
    }
    if let Some(user) = std::env::var_os("USERNAME").filter(|u| u.len() > 2) {
        out.push((user.to_string_lossy().to_string(), "<user>"));
    }
    out.retain(|(p, _)| p.len() > 2);
    // Longest first, so a folder inside the home folder is named for what it is.
    out.sort_by_key(|(p, _)| std::cmp::Reverse(p.len()));
    out
}

/// Takes your folders and Windows user name out of a piece of text, whichever way its slashes go.
fn scrub_text(text: &str, paths: &[(String, &'static str)]) -> String {
    let mut text = text.to_string();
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
        serde_json::Value::Object(o) => o.values_mut().for_each(|x| scrub(x, paths)),
        _ => {}
    }
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(90))
        .user_agent(&format!("AionComics/{}", env!("CARGO_PKG_VERSION")))
        .build()
}

/// The service's answer, or why there wasn't one in plain words. `offline`: it couldn't be reached,
/// or is busy or full for now (worth trying again later), rather than turned away for good.
fn ask(req: ureq::Request, body: Option<&serde_json::Value>) -> Result<serde_json::Value, (bool, String)> {
    let res = match body {
        Some(b) => req.set("Content-Type", "application/json").send_string(&b.to_string()),
        None => req.call(),
    };
    match res {
        Ok(r) => r.into_string().ok().and_then(|s| serde_json::from_str(&s).ok()).ok_or((false, "The report service answered oddly.".to_string())),
        Err(ureq::Error::Status(code, r)) => {
            let said = r.into_string().ok().and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok()).and_then(|v| v["error"].as_str().map(String::from));
            // Busy or full for now (429), or down (5xx): worth trying again later, like no internet.
            Err((code == 429 || code >= 500, said.unwrap_or_else(|| format!("The report service turned it away ({code})."))))
        }
        Err(ureq::Error::Transport(_)) => Err((true, "Couldn't reach the report service. Check the internet connection.".into())),
    }
}

/// The files a payload names (from a report's files folder, `dir`), read in and added to it, under the size limit.
fn with_files(dir: &Path, list: &serde_json::Value) -> CmdResult<Vec<serde_json::Value>> {
    let mut total = 0;
    let mut out = Vec::new();
    for a in list.as_array().into_iter().flatten() {
        let Some(name) = a["name"].as_str() else { continue };
        let path = dir.join(clean_name(name));
        let bytes = std::fs::read(&path).map_err(|_| format!("{name} is no longer with the report."))?;
        total += bytes.len() as u64;
        if total > MOST_SENT {
            return Err("That's too much to send at once (30 MB at most). Leave out a clip or a file.".into());
        }
        let mut a = a.clone();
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
        .filter_map(|e| read_report(&e.path()))
        .collect();
    list.sort_by_key(|r| std::cmp::Reverse(r["updatedAt"].as_i64().unwrap_or(0)));
    list
}

#[tauri::command(async)]
pub(crate) fn report_save(state: State<Shared>, report: serde_json::Value) -> CmdResult<serde_json::Value> {
    let id = report["id"].as_str().unwrap_or_default().to_string();
    let dir = report_dir(&state, &id)?;
    let mut report = report;
    // What the service said stays as it was: only sending and asking it change those.
    if let Some(kept) = read_report(&dir) {
        for k in ["remote", "server", "sentAt", "queued", "payload"] {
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
    Ok(report)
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
    scrub(&mut payload, &paths);
    let mut z = zip::ZipWriter::new(std::fs::File::create(&path).map_err(err)?);
    let opts = zip::write::SimpleFileOptions::default();
    z.start_file("report.md", opts).map_err(err)?;
    z.write_all(scrub_text(&text, &paths).as_bytes()).map_err(err)?;
    z.start_file("report.json", opts).map_err(err)?;
    z.write_all(&serde_json::to_vec_pretty(&payload).map_err(err)?).map_err(err)?;
    for a in payload["attachments"].as_array().into_iter().flatten() {
        let Some(name) = a["name"].as_str() else { continue };
        if let Ok(bytes) = std::fs::read(dir.join("files").join(clean_name(name))) {
            z.start_file(format!("files/{}", clean_name(name)), opts).map_err(err)?;
            z.write_all(&bytes).map_err(err)?;
        }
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
#[cfg(not(windows))]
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
#[cfg(not(windows))]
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

/// The window as it is on screen, as a PNG data address. Whatever is over AionComics is in it too,
/// so the window is brought to the front first.
#[tauri::command(async)]
pub(crate) fn report_screenshot(window: tauri::WebviewWindow) -> CmdResult<String> {
    let _ = window.set_focus();
    std::thread::sleep(std::time::Duration::from_millis(60));
    let pos = window.inner_position().map_err(err)?;
    let size = window.inner_size().map_err(err)?;
    let (mut x, mut y, mut w, mut h) = (pos.x, pos.y, size.width as i32, size.height as i32);
    // A maximized window reaches a little past its screen's edges: keep to the screen.
    if let Ok(Some(m)) = window.current_monitor() {
        let (mx, my) = (m.position().x, m.position().y);
        let (mw, mh) = (m.size().width as i32, m.size().height as i32);
        let (x2, y2) = ((x + w).min(mx + mw), (y + h).min(my + mh));
        x = x.max(mx);
        y = y.max(my);
        w = x2 - x;
        h = y2 - y;
    }
    if w <= 0 || h <= 0 {
        return Err("The window isn't on screen.".into());
    }
    let rgba = grab(x, y, w, h)?;
    let img = image::RgbaImage::from_raw(w as u32, h as u32, rgba).ok_or("Couldn't make the picture.")?;
    let mut png = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).map_err(err)?;
    Ok(format!("data:image/png;base64,{}", B64.encode(png)))
}

#[cfg(windows)]
fn grab(x: i32, y: i32, w: i32, h: i32) -> CmdResult<Vec<u8>> {
    use windows::Win32::Graphics::Gdi::*;
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bmp.into());
        let copied = BitBlt(mem, 0, 0, w, h, Some(screen), x, y, SRCCOPY | CAPTUREBLT);
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut px = vec![0u8; (w * h * 4) as usize];
        SelectObject(mem, old);
        let lines = GetDIBits(mem, bmp, 0, h as u32, Some(px.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        copied.map_err(err)?;
        if lines == 0 {
            return Err("Couldn't take the picture.".into());
        }
        // Blue, green, red, nothing → red, green, blue, solid.
        for p in px.chunks_exact_mut(4) {
            p.swap(0, 2);
            p[3] = 255;
        }
        Ok(px)
    }
}
#[cfg(not(windows))]
fn grab(_: i32, _: i32, _: i32, _: i32) -> CmdResult<Vec<u8>> {
    Err("Screenshots work on Windows only.".into())
}

// ---------- the report service ----------

/// Sends a report: what you chose to send (`payload`, made by the window) and the files it names.
/// If the service can't be reached, the report waits and goes the next time it can.
#[tauri::command(async)]
pub(crate) fn report_send(state: State<Shared>, id: String, payload: serde_json::Value) -> CmdResult<serde_json::Value> {
    let dir = report_dir(&state, &id)?;
    let mut report = read_report(&dir).ok_or("That report isn't here.")?;
    let mut payload = payload;
    scrub(&mut payload, &private_paths(&state));
    report["payload"] = payload;
    report["status"] = "queued".into();
    write_report(&dir, &report)?;
    send_one(&dir, report)
}

fn send_one(dir: &Path, mut report: serde_json::Value) -> CmdResult<serde_json::Value> {
    let Some(url) = service() else {
        return Err("Sending isn't set up in this version of AionComics yet. Save the report as a file instead.".into());
    };
    let mut body = report["payload"].clone();
    body["attachments"] = with_files(&dir.join("files"), &report["payload"]["attachments"])?.into();
    body["app"] = env!("CARGO_PKG_VERSION").into();
    match ask(agent().post(&format!("{url}/api/reports")), Some(&body)) {
        Ok(got) => {
            report["remote"] = serde_json::json!({ "id": got["id"], "token": got["token"] });
            report["status"] = "sent".into();
            report["sentAt"] = (scan::now() * 1000).into();
            report["server"] = serde_json::json!({ "status": "new", "messages": [] });
            report["queued"] = serde_json::Value::Null;
            write_report(dir, &report)?;
            Ok(report)
        }
        Err((offline, why)) => {
            if offline {
                report["queued"] = why.clone().into();
                write_report(dir, &report)?;
                Ok(report)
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
            match send_one(&dir, r) {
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
    let id = report["remote"]["id"].to_string().trim_matches('"').to_string();
    let token = report["remote"]["token"].as_str().unwrap_or_default().to_string();
    if id.is_empty() || id == "null" || token.is_empty() {
        return Err("This report hasn't been sent.".into());
    }
    Ok((id, token))
}

/// Where a sent report stands, and its replies, from the service.
#[tauri::command(async)]
pub(crate) fn report_refresh(state: State<Shared>, id: String) -> CmdResult<serde_json::Value> {
    let dir = report_dir(&state, &id)?;
    let mut report = read_report(&dir).ok_or("That report isn't here.")?;
    let url = service().ok_or("Sending isn't set up in this version of AionComics.")?;
    let (rid, token) = remote_of(&report)?;
    let got = ask(agent().get(&format!("{url}/api/reports/{rid}")).set("Authorization", &format!("Bearer {token}")), None).map_err(|(_, w)| w)?;
    report["server"] = got;
    write_report(&dir, &report)?;
    Ok(report)
}

/// An answer to a reply, with any pictures or files added to it.
#[tauri::command(async)]
pub(crate) fn report_reply(state: State<Shared>, id: String, text: String, files: serde_json::Value) -> CmdResult<serde_json::Value> {
    let dir = report_dir(&state, &id)?;
    let mut report = read_report(&dir).ok_or("That report isn't here.")?;
    let url = service().ok_or("Sending isn't set up in this version of AionComics.")?;
    let (rid, token) = remote_of(&report)?;
    let paths = private_paths(&state);
    let body = serde_json::json!({ "text": scrub_text(&text, &paths), "attachments": with_files(&dir.join("files"), &files)? });
    let got = ask(
        agent().post(&format!("{url}/api/reports/{rid}/messages")).set("Authorization", &format!("Bearer {token}")),
        Some(&body),
    )
    .map_err(|(_, w)| w)?;
    report["server"] = got;
    write_report(&dir, &report)?;
    Ok(report)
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
    fn names_stay_in_the_folder() {
        assert_eq!(clean_name("../../evil.png"), "_.._evil.png");
        assert_eq!(clean_name("..\\x.png"), "_x.png");
        assert_eq!(clean_name("Screenshot 1.png"), "Screenshot 1.png");
        assert_eq!(clean_name(""), "file");
    }
}
