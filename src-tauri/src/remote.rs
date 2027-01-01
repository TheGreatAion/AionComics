//! Remote reading is opt-in for one adapter and one desktop session.
//! Only the reader command list and library books are shared.
use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use crate::db;
use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    Method, Request, Response,
    body::{Bytes, Incoming},
    header,
};
use rusqlite::Connection;
use serde::Serialize;
use ring::digest::{SHA256, digest as sha256_digest};
use tauri::{AppHandle, Emitter, Manager};
use tokio_rustls::{TlsAcceptor, rustls};

const PORT_SETTING: &str = "remote_port";
/// Phones with the AionComics app, paired once: their keys' digests, kept across restarts.
const DEVICES_SETTING: &str = "remote_devices";
/// The most apps kept paired at once; pairing one more lets the oldest go.
const MAX_DEVICES: usize = 10;
/// The address shared on, while sharing is on: with a phone app paired, it comes back on there
/// when AionComics starts.
const ON_SETTING: &str = "remote_on_address";
const PORT: u16 = 8642;
const COOKIE: &str = "__Host-aion_key";
const SESSION: i64 = 86400;
const CODE_TTL: i64 = 600;
const MAX_BODY: usize = 1024 * 1024;
type Reply = Response<Full<Bytes>>;

struct Running {
    addr: SocketAddr,
    fingerprint: String,
    access: Arc<Mutex<Access>>,
    _stop: tokio::sync::watch::Sender<()>,
}

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);
static WRONG: LazyLock<Mutex<Wrong>> = LazyLock::new(Mutex::default);

#[derive(Default)]
struct Access {
    pairing: Option<(String, i64)>,
    keys: VecDeque<([u8; 32], i64)>,
    /// The AionComics app on a phone: signed in until "new code", even after AionComics restarts.
    devices: Vec<Device>,
}

#[derive(Clone, Serialize, serde::Deserialize)]
struct Device {
    /// The key's SHA-256, in hex: the key itself is only ever on the phone.
    hash: String,
    name: String,
    added: i64,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn load_devices(conn: &Connection) -> Vec<Device> {
    db::get_setting(conn, DEVICES_SETTING)
        .ok()
        .flatten()
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default()
}

fn save_devices(conn: &Connection, devices: &[Device]) -> anyhow::Result<()> {
    db::set_setting(conn, DEVICES_SETTING, &serde_json::to_string(devices)?)?;
    Ok(())
}

fn sha256(bytes: &[u8]) -> [u8; 32] {
    sha256_digest(&SHA256, bytes).as_ref().try_into().unwrap()
}

fn random_bytes<const N: usize>() -> anyhow::Result<[u8; N]> {
    let mut b = [0; N];
    getrandom::getrandom(&mut b).map_err(|_| anyhow::anyhow!("Secure randomness isn't available."))?;
    Ok(b)
}

impl Access {
    fn code(&mut self, now: i64) -> anyhow::Result<String> {
        if let Some((code, until)) = &self.pairing
            && *until > now
        {
            return Ok(code.clone());
        }
        let n = u32::from_le_bytes(random_bytes()?) % 1_000_000;
        let code = format!("{n:06}");
        self.pairing = Some((code.clone(), now + CODE_TTL));
        Ok(code)
    }

    fn give_key(&mut self, now: i64) -> anyhow::Result<String> {
        let key: String = random_bytes::<32>()?.iter().map(|b| format!("{b:02x}")).collect();
        if self.keys.len() >= 50 {
            self.keys.pop_front();
        }
        self.keys.push_back((sha256(key.as_bytes()), now + SESSION));
        self.pairing = None;
        Ok(key)
    }

    /// A key for the app on a phone, kept until "new code".
    fn give_device_key(&mut self, name: &str, now: i64) -> anyhow::Result<String> {
        let key = hex(&random_bytes::<32>()?);
        if self.devices.len() >= MAX_DEVICES {
            self.devices.remove(0);
        }
        let name: String = name.chars().filter(|c| !c.is_control()).take(60).collect();
        self.devices.push(Device { hash: hex(&sha256(key.as_bytes())), name, added: now });
        self.pairing = None;
        Ok(key)
    }

    fn authenticated(&self, key: &str, now: i64) -> bool {
        if key.is_empty() {
            return false;
        }
        let digest = sha256(key.as_bytes());
        let hashed = hex(&digest);
        self.keys.iter().any(|(hash, until)| *until > now && *hash == digest)
            || self.devices.iter().any(|d| d.hash.len() == hashed.len() && d.hash.bytes().zip(hashed.bytes()).fold(0u8, |a, (x, y)| a | (x ^ y)) == 0)
    }
}

/// A new code, and every device signed out: browsers and paired apps alike.
pub fn new_code(conn: &Connection) -> anyhow::Result<()> {
    let running = RUNNING.lock().unwrap();
    let server = running.as_ref().ok_or_else(|| anyhow::anyhow!("Sharing is off."))?;
    *server.access.lock().unwrap() = Access::default();
    save_devices(conn, &[])?;
    Ok(())
}

/// Wrong codes, kept for each device (by its address) so a stranger guessing doesn't make your
/// own new phone wait. Every device's wrong codes together are kept too, for whoever changes
/// address to guess again.
#[derive(Default)]
struct Wrong {
    devices: HashMap<IpAddr, Tries>,
    /// When each of the last hour's wrong codes from any device came.
    recent: VecDeque<i64>,
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Tries {
    /// Wrong codes in a row.
    count: u32,
    /// Until when (unix seconds) this device's codes aren't listened to.
    until: i64,
    /// Pauses since its last right code: each is twice as long as the one before.
    pauses: u32,
    /// Its last wrong code, so a device not seen for a day is forgotten.
    last: i64,
}

/// More wrong codes than this in an hour, from all devices together, and none are listened to
/// until the hour is up. Only a guesser with many addresses gets near it; a device already in
/// isn't affected.
const ALL_PER_HOUR: usize = 30;
/// Bumped by each reading change from another device, so the window hears of them once they settle.
static CHANGES: AtomicU64 = AtomicU64::new(0);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    on: bool,
    addresses: Vec<String>,
    address: Option<String>,
    url: Option<String>,
    qr: Option<String>,
    fingerprint: Option<String>,
    code: String,
    devices: usize,
    problem: Option<String>,
}

fn qr(url: &str) -> Option<String> {
    use qrcode::render::svg;
    let code = qrcode::QrCode::new(url.as_bytes()).ok()?;
    Some(
        code.render::<svg::Color>()
            .quiet_zone(true)
            .dark_color(svg::Color("#000000"))
            .light_color(svg::Color("#ffffff"))
            .build(),
    )
}

/// Tailscale gives each device an address from 100.64.0.0 to 100.127.255.255.
fn tailscale(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    a == 100 && (64..128).contains(&b)
}

/// Adapters that don't lead to the home network: virtual machines on this PC (WSL, Hyper-V,
/// VirtualBox, VMware) and VPNs (Cloudflare WARP and the like), whose addresses a phone can't reach.
fn virtual_adapter(name: &str) -> bool {
    let n = name.to_lowercase();
    [
        "vethernet",
        "virtualbox",
        "vmware",
        "wsl",
        "hyper-v",
        "loopback",
        "docker",
        "warp",
        "cloudflare",
        "vpn",
        "wireguard",
        "zerotier",
        "nordlynx",
        "proton",
        "tap-",
    ]
    .iter()
    .any(|v| n.contains(v))
}

fn addresses() -> Vec<Ipv4Addr> {
    if std::env::var_os("AION_REMOTE_LOCAL").is_some() {
        return vec![Ipv4Addr::LOCALHOST];
    }
    let mut ips = Vec::new();
    for i in if_addrs::get_if_addrs().unwrap_or_default() {
        let IpAddr::V4(ip) = i.ip() else { continue };
        if (tailscale(ip) && i.name.to_lowercase().contains("tailscale")) || (ip.is_private() && !virtual_adapter(&i.name)) {
            ips.push(ip);
        }
    }
    ips.sort_by_key(|ip| (!tailscale(*ip), *ip));
    ips.dedup();
    ips
}

pub fn status(_: &Connection, problem: Option<String>) -> anyhow::Result<Status> {
    let addresses = addresses().iter().map(ToString::to_string).collect();
    let running = RUNNING.lock().unwrap();
    let server = running.as_ref();
    let url = server.map(|r| format!("https://{}", r.addr));
    let (code, devices) = if let Some(r) = server {
        let mut access = r.access.lock().unwrap();
        let now = crate::scan::now();
        access.keys.retain(|(_, until)| *until > now);
        (access.code(now)?, access.keys.len() + access.devices.len())
    } else {
        (String::new(), 0)
    };
    Ok(Status {
        on: server.is_some(),
        addresses,
        address: server.map(|s| s.addr.ip().to_string()),
        qr: url.as_deref().and_then(qr),
        url,
        fingerprint: server.map(|s| s.fingerprint.clone()),
        code,
        devices,
        problem,
    })
}

/// Keep a stable, per-address certificate so a device can recognize this PC.
fn identity(dir: &std::path::Path, ip: Ipv4Addr) -> anyhow::Result<(TlsAcceptor, String)> {
    use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};
    let path = dir.join(format!("reader-{ip}.dpapi"));
    let stored = std::fs::read(&path)
        .ok()
        .and_then(|b| crate::secrets::open(&b).ok())
        .and_then(|bytes| serde_json::from_slice::<(Vec<u8>, Vec<u8>)>(&bytes).ok());
    let (cert, key) = if let Some(pair) = stored {
        pair
    } else {
        let generated = rcgen::generate_simple_self_signed(vec![ip.to_string()])?;
        let pair = (generated.cert.der().to_vec(), generated.signing_key.serialize_der());
        crate::secrets::save(&path, &serde_json::to_vec(&pair)?)?;
        pair
    };
    let fingerprint = sha256(&cert)
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":");
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()?
        .with_no_client_auth()
        .with_single_cert(vec![CertificateDer::from(cert)], PrivatePkcs8KeyDer::from(key).into())?;
    Ok((TlsAcceptor::from(Arc::new(config)), fingerprint))
}

pub fn start(app: &AppHandle, conn: &Connection, selected: Option<&str>) -> anyhow::Result<()> {
    let mut running = RUNNING.lock().unwrap();
    if running.is_some() {
        return Ok(());
    }
    let ip = addresses()
        .into_iter()
        .find(|ip| Some(ip.to_string().as_str()) == selected)
        .ok_or_else(|| anyhow::anyhow!("Select an available network address."))?;
    let first = db::get_setting(conn, PORT_SETTING)?.and_then(|p| p.parse().ok()).unwrap_or(PORT);
    let listener = (first..first.saturating_add(10))
        .chain(PORT..PORT + 10)
        .find_map(|port| std::net::TcpListener::bind((ip, port)).ok())
        .ok_or_else(|| anyhow::anyhow!("Can't listen on this address. Check your network and try again."))?;
    listener.set_nonblocking(true)?;
    let addr = listener.local_addr()?;
    let (tls, fingerprint) = identity(&app.state::<crate::Shared>().data_dir, ip)?;
    let access = Arc::new(Mutex::new(Access { devices: load_devices(conn), ..Access::default() }));
    access.lock().unwrap().code(crate::scan::now())?;
    db::set_setting(conn, PORT_SETTING, &addr.port().to_string())?;
    let (stop, mut closed) = tokio::sync::watch::channel(());
    *running = Some(Running {
        addr,
        fingerprint,
        access: access.clone(),
        _stop: stop,
    });
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        use hyper_util::rt::{TokioIo, TokioTimer};
        let Ok(listener) = tokio::net::TcpListener::from_std(listener) else {
            return;
        };
        let connections = Arc::new(tokio::sync::Semaphore::new(32));
        let work = Arc::new(tokio::sync::Semaphore::new(12));
        loop {
            let socket = tokio::select! {
                biased;
                _ = closed.changed() => break,
                result = listener.accept() => result,
            };
            let Ok((socket, peer)) = socket else {
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            };
            let Ok(permit) = connections.clone().try_acquire_owned() else {
                continue;
            };
            let (app, tls, access, work, mut closed) = (app.clone(), tls.clone(), access.clone(), work.clone(), closed.clone());
            tauri::async_runtime::spawn(async move {
                let _permit = permit;
                let serve = async move {
                    let Ok(Ok(stream)) = tokio::time::timeout(Duration::from_secs(8), tls.accept(socket)).await else {
                        return;
                    };
                    let service = hyper::service::service_fn(move |req| {
                        let (app, access, work) = (app.clone(), access.clone(), work.clone());
                        async move { Ok::<_, std::convert::Infallible>(dispatch(req, addr, peer.ip(), app, access, work).await) }
                    });
                    let _ = hyper::server::conn::http1::Builder::new()
                        .timer(TokioTimer::new())
                        .header_read_timeout(Duration::from_secs(10))
                        .max_buf_size(32768)
                        .serve_connection(TokioIo::new(stream), service)
                        .await;
                };
                tokio::select! {
                    _ = closed.changed() => (),
                    // Long enough for the phone app to take a whole book over a slow connection.
                    _ = tokio::time::timeout(Duration::from_secs(1800),serve) => (),
                }
            });
        }
    });
    Ok(())
}

/// Sharing as it was before AionComics closed, when a phone app is paired: it needs the PC there.
pub fn resume(app: &AppHandle, conn: &Connection) {
    let Some(address) = db::get_setting(conn, ON_SETTING).ok().flatten().filter(|a| !a.is_empty()) else {
        return;
    };
    if !load_devices(conn).is_empty() {
        let _ = start(app, conn, Some(&address));
    }
}

/// Remember whether sharing is on, and where, for `resume`.
pub fn remember(conn: &Connection, address: Option<&str>) {
    let _ = db::set_setting(conn, ON_SETTING, address.unwrap_or(""));
}

pub fn on() -> bool {
    RUNNING.lock().unwrap().is_some()
}

pub fn stop() {
    if let Some(server) = RUNNING.lock().unwrap().take() {
        *server.access.lock().unwrap() = Access::default();
    }
}

fn reply(status: u16, mime: &str, body: Vec<u8>) -> Reply {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, mime)
        .header("X-Content-Type-Options", "nosniff")
        .header("X-Frame-Options", "DENY")
        .header("Referrer-Policy", "no-referrer")
        .header(header::CACHE_CONTROL, "no-store")
        .body(Full::new(Bytes::from(body)))
        .unwrap()
}

fn json(status: u16, v: &serde_json::Value) -> Reply {
    reply(status, "application/json", serde_json::to_vec(v).unwrap_or_default())
}

fn cookie(mut response: Reply, key: &str, ttl: i64) -> Reply {
    let value = format!("{COOKIE}={key}; Path=/; Secure; Max-Age={ttl}; HttpOnly; SameSite=Strict");
    response.headers_mut().insert(header::SET_COOKIE, value.parse().unwrap());
    response
}

async fn dispatch(
    req: Request<Incoming>,
    addr: SocketAddr,
    peer: IpAddr,
    app: AppHandle,
    access: Arc<Mutex<Access>>,
    work: Arc<tokio::sync::Semaphore>,
) -> Reply {
    let (parts, body) = req.into_parts();
    let h = |name| parts.headers.get(name).and_then(|v| v.to_str().ok()).unwrap_or("");
    let path = parts.uri.path().to_owned();
    let post = parts.method == Method::POST;
    if h(header::HOST) != addr.to_string()
        || post && (h(header::ORIGIN) != format!("https://{addr}") || h(header::CONTENT_TYPE) != "application/json")
    {
        return json(403, &"Wrong origin".into());
    }
    // A browser signs in with a cookie; the AionComics app on a phone sends its key itself.
    let bearer = h(header::AUTHORIZATION).strip_prefix("Bearer ").unwrap_or("").to_owned();
    let key = if !bearer.is_empty() {
        bearer
    } else {
        h(header::COOKIE)
            .split(';')
            .filter_map(|s| s.trim().split_once('='))
            .find_map(|(k, v)| (k == COOKIE).then_some(v))
            .unwrap_or("")
            .to_owned()
    };
    let login_request = path == "/api/login" && post;
    let private = path.starts_with("/api/") || path.starts_with("/img/") || path.starts_with("/file/");
    if private && !login_request && !access.lock().unwrap().authenticated(&key, crate::scan::now()) {
        return json(401, &"Type the code".into());
    }
    let args = if post && path.starts_with("/api/") {
        let limit = if login_request { 256 } else { MAX_BODY };
        let Ok(Ok(bytes)) = tokio::time::timeout(Duration::from_secs(10), Limited::new(body, limit).collect()).await else {
            return json(413, &"Request too large or slow".into());
        };
        let Ok(args) = serde_json::from_slice::<serde_json::Value>(&bytes.to_bytes()) else {
            return json(400, &"Invalid request".into());
        };
        args
    } else if parts.method == Method::GET {
        serde_json::Value::Null
    } else {
        return json(405, &"Unsupported method".into());
    };
    if login_request {
        let typed = args["code"].as_str().unwrap_or("").trim();
        let device = args["device"].as_str().map(str::to_owned);
        let reply = login(&mut access.lock().unwrap(), typed, device.as_deref(), peer, &mut WRONG.lock().unwrap());
        if device.is_some() && reply.status() == 200 {
            let devices = access.lock().unwrap().devices.clone();
            let state = app.state::<crate::Shared>();
            let _ = save_devices(&state.conn.lock().unwrap(), &devices);
        }
        return reply;
    }
    if private && !access.lock().unwrap().authenticated(&key, crate::scan::now()) {
        return json(401, &"Type the code".into());
    }
    if path == "/api/logout" && post {
        let digest = sha256(key.as_bytes());
        let mut a = access.lock().unwrap();
        a.keys.retain(|(hash, _)| *hash != digest);
        let before = a.devices.len();
        a.devices.retain(|d| d.hash != hex(&digest));
        if a.devices.len() != before {
            let devices = a.devices.clone();
            drop(a);
            let state = app.state::<crate::Shared>();
            let _ = save_devices(&state.conn.lock().unwrap(), &devices);
        }
        return cookie(json(200, &serde_json::json!({})), "", 0);
    }
    if path == "/api/hello" {
        return json(200, &serde_json::json!({}));
    }
    let Ok(permit) = work.try_acquire_owned() else {
        return json(503, &"Try again shortly".into());
    };
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let state = app.state::<crate::Shared>().inner().clone();
        if let Some(cmd) = path.strip_prefix("/api/").filter(|_| post) {
            if cmd == "report" {
                let text = args["text"].as_str().unwrap_or("?");
                note(&state.data_dir, &crate::reports::redact_credentials(text));
                return json(200, &serde_json::json!({}));
            }
            match crate::remote_call(&app, cmd, &args) {
                Ok(value) => {
                    if matches!(
                        cmd,
                        "save_progress"
                            | "save_guided_spot"
                            | "toggle_bookmark"
                            | "set_wanted"
                            | "rate_book"
                            | "rate_series"
                            | "skip_suggestion"
                    ) {
                        changed(&app);
                    }
                    json(200, &value)
                }
                Err(_) => json(400, &"This request couldn't be completed.".into()),
            }
        } else if let Some(id) = path.strip_prefix("/file/") {
            // A whole book, for the phone app to keep a copy of.
            let book = id.parse::<i64>().ok().filter(|&id| id > 0).and_then(|id| state.comic_path(id).ok());
            match book.and_then(|(p, _)| std::fs::read(p).ok()) {
                Some(bytes) => reply(200, "application/octet-stream", bytes),
                None => reply(404, "text/plain", b"Not found".to_vec()),
            }
        } else if let Some(img) = path.strip_prefix("/img/") {
            match crate::image(&state, img, true) {
                Ok((bytes, mime, _)) => reply(200, mime, bytes),
                Err(_) => reply(404, "text/plain", b"Not found".to_vec()),
            }
        } else {
            asset(&app, &path)
        }
    })
    .await
    .unwrap_or_else(|_| json(500, &"Request failed".into()))
}

// External books have negative IDs and exist only in the desktop session.
// Check at both remote entry points, before consulting any page or thumbnail cache.
pub fn validate_args(_cmd: &str, args: &serde_json::Value) -> Result<(), String> {
    for k in ["id", "book", "series"] {
        if args.get(k).and_then(|v| v.as_i64()).is_some_and(|id| id <= 0) {
            return Err("Unknown book".into());
        }
    }
    if let Some(ids) = args["ids"].as_array()
        && (ids.len() > 4096 || ids.iter().any(|v| v.as_i64().is_none_or(|id| id <= 0)))
    {
        return Err("Invalid selection".into());
    }
    for k in ["page", "from", "pageCount", "screen"] {
        if let Some(n) = args.get(k).filter(|v| !v.is_null())
            && n.as_u64().is_none_or(|n| n > if k == "screen" { 16384 } else { 1_000_000 })
        {
            return Err("Invalid page".into());
        }
    }
    Ok(())
}

pub fn validate_image(parts: &[&str]) -> anyhow::Result<()> {
    anyhow::ensure!(
        parts.get(1).and_then(|id| id.parse::<i64>().ok()).is_some_and(|id| id > 0),
        "Unknown book"
    );
    if let Some(n) = parts.get(2) {
        anyhow::ensure!(n.parse::<u64>()? <= 1_000_000, "Invalid page");
    }
    if let Some(h) = parts.get(3) {
        anyhow::ensure!((1..=16384).contains(&h.parse::<u32>()?), "Invalid size");
    }
    Ok(())
}

/// What went wrong for a device, one line each, in remote.log beside the library database: a phone's
/// browser shows no errors, so this is where they can be looked at. Kept small: once it grows past
/// a quarter of a megabyte, it starts over (the last one kept as remote.old.log).
fn note(data_dir: &std::path::Path, line: &str) {
    use std::io::Write;
    let path = data_dir.join("remote.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 256 * 1024) {
        let _ = std::fs::rename(&path, data_dir.join("remote.old.log"));
    }
    let line: String = line.chars().filter(|c| !c.is_control()).take(2000).collect();
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{} {line}", crate::scan::now());
    }
}

/// How long the pause is after the `n`th run of wrong codes (counting from 0), in seconds.
fn pause_after(n: u32) -> i64 {
    (60_i64 << n.min(6)).min(3600)
}

fn login(access: &mut Access, typed: &str, device: Option<&str>, from: IpAddr, wrong: &mut Wrong) -> Reply {
    let now = crate::scan::now();
    wrong.devices.retain(|_, t| t.until > now || now - t.last < 86_400);
    while wrong.recent.front().is_some_and(|&t| now - t >= 3600) {
        wrong.recent.pop_front();
    }
    let all_until = if wrong.recent.len() >= ALL_PER_HOUR {
        wrong.recent[0] + 3600
    } else {
        0
    };
    let until = wrong.devices.get(&from).map_or(0, |t| t.until).max(all_until);
    if now < until {
        let mins = (until - now + 59) / 60;
        let wait = if mins <= 1 {
            "a minute".to_string()
        } else {
            format!("{mins} minutes")
        };
        return json(429, &format!("Too many wrong codes. Wait {wait}, then try again.").into());
    }
    let right = access.pairing.as_ref().is_some_and(|(c, until)| {
        *until > now && c.len() == typed.len() && c.bytes().zip(typed.bytes()).fold(0u8, |a, (x, y)| a | (x ^ y)) == 0
    });
    if !right {
        wrong.recent.push_back(now);
        let t = wrong.devices.entry(from).or_default();
        t.count += 1;
        t.last = now;
        // A few slips are fine; then a pause that doubles each time (1 minute, 2, 4… up to an hour),
        // so going through the million codes would take years.
        if t.count >= 5 {
            *t = Tries {
                count: 0,
                until: now + pause_after(t.pauses),
                pauses: t.pauses + 1,
                last: now,
            };
        }
        return json(401, &"That code isn't right.".into());
    }
    wrong.devices.remove(&from);
    // The app on a phone keeps its key itself, and keeps it until "new code".
    if let Some(name) = device {
        return match access.give_device_key(name, now) {
            Ok(key) => json(200, &serde_json::json!({ "key": key })),
            Err(_) => json(503, &"Can't sign in right now.".into()),
        };
    }
    match access.give_key(now) {
        Ok(key) => cookie(json(200, &serde_json::json!({})), &key, SESSION),
        Err(_) => json(503, &"Can't sign in right now.".into()),
    }
}

fn asset(app: &AppHandle, path: &str) -> Reply {
    let resolver = app.asset_resolver();
    let file = Some(path).filter(|p| *p != "/").and_then(|p| resolver.get(p.to_string()));
    let Some(a) = file.or_else(|| resolver.get("index.html".to_string())) else {
        return reply(404, "text/plain", b"Not found".to_vec());
    };
    let mut r = reply(200, &a.mime_type, a.bytes);
    if path.starts_with("/_app/immutable/") && a.mime_type != "text/html" {
        r.headers_mut()
            .insert(header::CACHE_CONTROL, "public, max-age=31536000, immutable".parse().unwrap());
    }
    if let Some(csp) = a.csp_header.and_then(|s| s.parse().ok()) {
        r.headers_mut().insert(header::CONTENT_SECURITY_POLICY, csp);
    }
    r
}

/// Tell the window that reading changed on another device, once a few seconds pass with no more:
/// a page turn each few seconds shouldn't have it refetch its screen each time.
fn changed(app: &AppHandle) {
    let n = CHANGES.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(3)).await;
        if CHANGES.load(Ordering::SeqCst) == n {
            let _ = app.emit("library-changed", ());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pauses_grow_to_an_hour() {
        assert_eq!([0, 1, 2, 5, 6, 7, 40].map(pause_after), [60, 120, 240, 1920, 3600, 3600, 3600]);
        // Once the pauses top out that's five guesses an hour: the million codes would take over 20 years.
    }

    #[test]
    fn paired_apps_stay_until_new_code() {
        let mut a = Access::default();
        let code = a.code(crate::scan::now()).unwrap();
        let r = login(&mut a, &code, Some("Pixel"), device(1), &mut Wrong::default());
        assert_eq!(r.status(), 200);
        assert_eq!(a.devices.len(), 1);
        assert_eq!(a.devices[0].name, "Pixel");
        // The code is used up, and no cookie key was handed out.
        assert!(a.pairing.is_none() && a.keys.is_empty());
        let key = a.give_device_key("Tablet", 0).unwrap();
        // Long after a browser's day would be up.
        assert!(a.authenticated(&key, 400 * 86_400));
        assert!(!a.authenticated("", 0));
        assert!(!a.authenticated("nope", 0));
        for n in 0..MAX_DEVICES {
            a.give_device_key(&format!("{n}"), 0).unwrap();
        }
        assert_eq!(a.devices.len(), MAX_DEVICES);
        assert!(!a.authenticated(&key, 0), "the oldest lets go");
    }

    #[test]
    fn codes_and_keys() {
        let mut a = Access::default();
        let code = a.code(1).unwrap();
        assert_eq!(code.len(), 6);
        assert_eq!(a.code(2).unwrap(), code);
        let key = a.give_key(3).unwrap();
        assert!(a.pairing.is_none());
        assert!(a.authenticated(&key, 4));
        assert!(!a.authenticated(&key, 3 + SESSION));
        assert!(!a.authenticated("nope", 4));
        a = Access::default();
        assert!(!a.authenticated(&key, 4));
        a.pairing = Some((code.clone(), 0));
        assert_eq!(login(&mut a, &code, None, device(1), &mut Wrong::default()).status(), 401);
    }

    #[test]
    fn remote_library_boundary() {
        for path in [
            "page/-1/2",
            "thumb/-3/1",
            "screen/-2/4/720",
            "print/-1",
            "resume/-1/4",
            "cover/-4",
            "screen/1/1/999999",
        ] {
            assert!(validate_image(&path.split('/').collect::<Vec<_>>()).is_err());
        }
        assert!(validate_image(&["page", "12", "1"]).is_ok());
        assert!(validate_args("open_comic", &serde_json::json!({"id":-2})).is_err());
        assert!(validate_args("casts", &serde_json::json!({"ids":[1,-2]})).is_err());
    }

    fn device(n: u8) -> IpAddr {
        IpAddr::V4(Ipv4Addr::new(192, 168, 1, n))
    }

    #[test]
    fn wrong_codes_wait() {
        let mut c = Access::default();
        let right = c.code(crate::scan::now()).unwrap();
        let wrong = if right == "000000" { "111111" } else { "000000" };
        let mut w = Wrong::default();
        let (them, you) = (device(66), device(20));
        for _ in 0..5 {
            assert_eq!(login(&mut c, wrong, None, them, &mut w).status(), 401);
        }
        assert_eq!(
            login(&mut c, &right, None, them, &mut w).status(),
            429,
            "even the right code waits after five wrong ones"
        );
        assert_eq!(
            login(&mut c, &right, None, you, &mut w).status(),
            200,
            "another device doesn't wait for the one guessing"
        );
        // The next pause is twice as long; a right code starts the count over.
        let until = w.devices[&them].until;
        w.devices.get_mut(&them).unwrap().until = 0;
        for _ in 0..5 {
            login(&mut c, wrong, None, them, &mut w);
        }
        let t = w.devices[&them];
        assert!(
            (55..=65).contains(&(t.until - until)),
            "the second pause (2 minutes) ends about a minute after the first would have"
        );
        assert_eq!(t.pauses, 2);
        w.devices.get_mut(&them).unwrap().until = 0;
        let fresh = c.code(crate::scan::now()).unwrap();
        assert_eq!(login(&mut c, &fresh, None, them, &mut w).status(), 200);
        assert!(!w.devices.contains_key(&them));
    }

    #[test]
    fn many_addresses_guessing_wait_together() {
        let mut c = Access::default();
        let right = c.code(crate::scan::now()).unwrap();
        let wrong = if right == "000000" { "111111" } else { "000000" };
        let mut w = Wrong::default();
        // A new address for every guess, so no one device ever reaches five.
        for n in 0..ALL_PER_HOUR as u8 {
            assert_eq!(login(&mut c, wrong, None, device(100 + n), &mut w).status(), 401);
        }
        assert_eq!(
            login(&mut c, &right, None, device(20), &mut w).status(),
            429,
            "then everyone waits out the hour"
        );
        // An hour on, the old guesses no longer count.
        for t in w.recent.iter_mut() {
            *t -= 3600;
        }
        assert_eq!(login(&mut c, &right, None, device(20), &mut w).status(), 200);
    }

    /// What this PC would show: `cargo test --lib remote::tests::these_addresses -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn these_addresses() {
        println!("{:?}", addresses());
    }

    #[test]
    fn address_kinds() {
        assert!(tailscale(Ipv4Addr::new(100, 101, 2, 3)));
        assert!(!tailscale(Ipv4Addr::new(100, 1, 2, 3)));
        assert!(virtual_adapter("vEthernet (WSL (Hyper-V firewall))"));
        assert!(virtual_adapter("CloudflareWARP"));
        assert!(!virtual_adapter("Wi-Fi"));
        assert!(!virtual_adapter("Ethernet"));
    }
}
