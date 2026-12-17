//! "Send to computer": a tiny web page on the local network.
//!
//! When enabled, the desktop app listens on the LAN and shows a QR code.
//! Scanning it with any phone camera opens a page served by YTDL where the
//! user pastes a link and taps Send; the link appears in the desktop app,
//! ready to download. No app, account or cloud is needed on the phone.
//!
//! The other way round, the same page lists the newest finished downloads, and
//! "Send to phone" on a download shows a QR code for its file: the phone
//! downloads it straight from the computer (`/s/<token>/f/<download id>`).
//! Only finished downloads can be fetched, never an arbitrary path.
//!
//! Every URL carries a random secret (`/s/<token>`), so other devices on the
//! network can't push links or fetch files without having scanned the code.
//! The secret can be regenerated from Settings, which unpairs every phone.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::sync::Arc;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Mutex;

use crate::db::Database;

pub const ENABLED_KEY: &str = "remote_enabled";
const TOKEN_KEY: &str = "remote_token";
/// Fixed so a bookmarked page keeps working across restarts; falls back to a
/// free port when taken.
const PREFERRED_PORT: u16 = 47_310;
const MAX_REQUEST: usize = 64 * 1024;
/// Largest file a phone may upload (bigger videos: use a cable).
const MAX_UPLOAD: u64 = 8 * 1024 * 1024 * 1024;
/// When the secret was made (unix seconds) and how long it lives (hours, 0 = always).
const TOKEN_CREATED_KEY: &str = "remote_token_created";
pub const TTL_KEY: &str = "remote_link_ttl";
/// A "send to phone" QR code works this long, for that one file.
const TICKET_TTL_SECS: u64 = 30 * 60;

#[derive(Default)]
pub struct RemoteState {
    running: Option<Running>,
}

struct Running {
    port: u16,
    stop: tokio::sync::watch::Sender<bool>,
    token: String,
}

/// "<download folder>/From phone".
fn upload_dir(app: &AppHandle) -> std::path::PathBuf {
    let custom = app
        .state::<Arc<std::sync::Mutex<Database>>>()
        .lock()
        .ok()
        .and_then(|db| db.get_setting("download_path").ok().flatten())
        .filter(|v| !v.trim().is_empty());
    let base = custom.unwrap_or_else(|| crate::commands::default_download_dir(app));
    std::path::PathBuf::from(base).join("From phone")
}

pub type RemoteHandle = Arc<Mutex<RemoteState>>;

/// A finished download the phone may fetch.
#[derive(Debug, Clone, PartialEq)]
pub struct SharedFile {
    pub id: String,
    pub title: String,
    pub path: String,
    pub size: u64,
}

/// Lists the files on offer (read fresh for every request).
pub type FileList = Arc<dyn Fn() -> Vec<SharedFile> + Send + Sync>;

/// Newest finished downloads whose file still exists.
fn finished_files(app: &AppHandle) -> Vec<SharedFile> {
    let Some(db) = app.try_state::<Arc<std::sync::Mutex<Database>>>() else {
        return Vec::new();
    };
    let Ok(db) = db.lock() else {
        return Vec::new();
    };
    let mut files: Vec<(String, SharedFile)> = db
        .get_downloads()
        .unwrap_or_default()
        .into_iter()
        .filter(|d| d["status"] == "completed")
        .filter_map(|d| {
            let path = d["filePath"].as_str().unwrap_or("").to_string();
            let meta = std::fs::metadata(&path).ok().filter(|m| m.is_file())?;
            Some((
                d["updatedAt"].as_str().unwrap_or("").to_string(),
                SharedFile {
                    id: d["id"].as_str()?.to_string(),
                    title: d["title"].as_str().unwrap_or("").to_string(),
                    path,
                    size: meta.len(),
                },
            ))
        })
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0));
    files.into_iter().map(|(_, f)| f).take(30).collect()
}

fn human_size(bytes: u64) -> String {
    let mb = bytes as f64 / 1_048_576.0;
    if mb >= 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else {
        format!("{:.0} MB", mb.max(0.1))
    }
}

/// MIME type by extension, so phones offer the right app for the file.
fn content_type(path: &str) -> &'static str {
    let ext = std::path::Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "mov" => "video/quicktime",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "opus" | "ogg" => "audio/ogg",
        "flac" => "audio/flac",
        "wav" => "audio/wav",
        _ => "application/octet-stream",
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RemoteInfo {
    /// Page address to open on the phone, or None without a LAN address.
    pub url: Option<String>,
    /// QR code of `url` as an SVG document.
    pub qr_svg: Option<String>,
    pub port: u16,
}

/// Address of this computer on the local network. Connecting a UDP socket
/// sends nothing; it only makes the OS pick the outgoing interface.
fn lan_ip() -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// When a secret made at `created` stops working (`None`: never).
pub fn expires_at(created: u64, ttl_hours: u64) -> Option<u64> {
    (ttl_hours > 0 && created > 0).then(|| created + ttl_hours * 3600)
}

/// The page secret and when it expires. A missing or expired secret is
/// replaced (phones must scan the new code).
fn token(app: &AppHandle, regenerate: bool) -> Result<(String, Option<u64>), String> {
    let db = app.state::<Arc<std::sync::Mutex<Database>>>();
    let db = db.lock().map_err(|e| e.to_string())?;
    let get = |k: &str| db.get_setting(k).ok().flatten().unwrap_or_default();
    let existing = get(TOKEN_KEY);
    let ttl: u64 = get(TTL_KEY).trim().parse().unwrap_or(0);
    let created: u64 = get(TOKEN_CREATED_KEY).trim().parse().unwrap_or(0);
    let expired = expires_at(created, ttl).is_some_and(|t| now_secs() >= t);
    if !regenerate && existing.len() >= 16 && !expired {
        // Old secrets have no creation time: start counting now.
        let created = if created == 0 {
            let _ = db.save_setting(TOKEN_CREATED_KEY, &now_secs().to_string());
            now_secs()
        } else {
            created
        };
        return Ok((existing, expires_at(created, ttl)));
    }
    let fresh = uuid::Uuid::new_v4().simple().to_string();
    db.save_setting(TOKEN_KEY, &fresh).map_err(|e| e.to_string())?;
    let now = now_secs();
    db.save_setting(TOKEN_CREATED_KEY, &now.to_string()).map_err(|e| e.to_string())?;
    Ok((fresh, expires_at(now, ttl)))
}

/// One-file links for "send to phone": ticket -> (download id, expiry).
static TICKETS: std::sync::OnceLock<std::sync::Mutex<HashMap<String, (String, u64)>>> =
    std::sync::OnceLock::new();

fn tickets() -> &'static std::sync::Mutex<HashMap<String, (String, u64)>> {
    TICKETS.get_or_init(Default::default)
}

fn new_ticket(file_id: &str) -> String {
    let t = uuid::Uuid::new_v4().simple().to_string();
    if let Ok(mut map) = tickets().lock() {
        let now = now_secs();
        map.retain(|_, (_, exp)| *exp > now);
        map.insert(t.clone(), (file_id.to_string(), now + TICKET_TTL_SECS));
    }
    t
}

/// The download a ticket opens, if it exists and hasn't expired.
fn ticket_file(ticket: &str, now: u64) -> Option<String> {
    let map = tickets().lock().ok()?;
    map.iter()
        .find(|(k, _)| same_secret(k, ticket))
        .and_then(|(_, (id, exp))| (*exp > now).then(|| id.clone()))
}

/// Where uploads from the phone go, and who to tell.
#[derive(Clone)]
pub struct UploadTarget {
    pub dir: std::path::PathBuf,
    pub notify: Arc<dyn Fn(std::path::PathBuf) + Send + Sync>,
}

/// Per-server settings shared by every request.
#[derive(Clone, Default)]
pub struct ServerExtras {
    /// Unix time when the page secret stops working.
    pub expires_at: Option<u64>,
    pub upload: Option<UploadTarget>,
}

/// A file name from the phone, made safe: no folders, no reserved
/// characters, not empty, not too long.
pub fn safe_upload_name(raw: &str) -> String {
    let decoded = url::form_urlencoded::parse(format!("n={}", raw.replace('+', "%2B")).as_bytes())
        .next()
        .map(|(_, v)| v.into_owned())
        .unwrap_or_default();
    let base = decoded.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = base
        .chars()
        .map(|c| if c.is_control() || "<>:\"|?*".contains(c) { '_' } else { c })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').trim();
    let name: String = trimmed.chars().take(150).collect();
    if name.is_empty() {
        return "file".into();
    }
    // CON, NUL, COM1… are devices on Windows, even with an extension
    let stem = name.split('.').next().unwrap_or("").trim().to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit());
    if reserved { format!("_{name}") } else { name }
}

/// `dir/name`, or `dir/name (2).ext` … when taken.
pub fn unique_path(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let p = std::path::Path::new(name);
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| name.into());
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..10_000)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|c| !c.exists())
        .unwrap_or(first)
}

#[cfg(any(target_os = "android", target_os = "ios"))]
fn qr_svg(_text: &str) -> Option<String> {
    None
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn qr_svg(text: &str) -> Option<String> {
    use qrcode::render::svg;
    let code = qrcode::QrCode::new(text.as_bytes()).ok()?;
    Some(
        code.render::<svg::Color>()
            .min_dimensions(200, 200)
            .quiet_zone(true)
            .dark_color(svg::Color("#000000"))
            .light_color(svg::Color("#ffffff"))
            .build(),
    )
}

fn info(port: u16, token: &str) -> RemoteInfo {
    let url = lan_ip().map(|ip| format!("http://{}/s/{}", SocketAddr::new(ip, port), token));
    let qr = url.as_deref().and_then(qr_svg);
    RemoteInfo { url, qr_svg: qr, port }
}

/// Compares secrets without leaking how many leading bytes matched.
fn same_secret(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// A JS string literal that can't close the surrounding <script>.
fn js_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into()).replace("</", r"<\/")
}

/// Decodes `application/x-www-form-urlencoded` (only what the page sends).
fn form_value(body: &str, key: &str) -> Option<String> {
    url::form_urlencoded::parse(body.as_bytes())
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.into_owned())
}

/// Page shown on the phone. Text comes from the app's current language.
fn page(strings: &HashMap<String, String>, token: &str, files: &[SharedFile]) -> String {
    let s = |k: &str, fallback: &str| html_escape(strings.get(k).map(String::as_str).unwrap_or(fallback));
    let file_items: String = if files.is_empty() {
        format!("<li class=\"e\">{}</li>", s("noFiles", "No finished downloads yet."))
    } else {
        files
            .iter()
            .map(|f| {
                let name = std::path::Path::new(&f.path)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                format!(
                    "<li><a href=\"/s/{token}/f/{id}\" download=\"{name}\"><b>{title}</b><span>{size}</span></a></li>",
                    token = token,
                    id = html_escape(&f.id),
                    name = html_escape(&name),
                    title = html_escape(if f.title.is_empty() { &name } else { &f.title }),
                    size = human_size(f.size),
                )
            })
            .collect()
    };
    format!(
        r#"<!doctype html><html><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="color-scheme" content="light dark"><title>{title}</title>
<style>
:root{{--p:#0a84ff;font-family:system-ui,-apple-system,"Segoe UI",Roboto,sans-serif}}
body{{margin:0;min-height:100vh;display:grid;place-items:center;background:Canvas;color:CanvasText}}
main{{width:min(420px,100% - 32px)}}
input,button{{font:inherit}}
h1{{font-size:24px;margin:0 0 4px}} p{{margin:0 0 20px;opacity:.7;font-size:15px}}
input{{box-sizing:border-box;width:100%;height:52px;border-radius:26px;border:1px solid color-mix(in srgb,CanvasText 20%,transparent);padding:0 20px;font-size:16px;background:transparent;color:inherit}}
button{{margin-top:12px;width:100%;height:52px;border:0;border-radius:26px;background:var(--p);color:#fff;font-size:16px;font-weight:600}}
button:active{{transform:scale(.98)}} #s{{min-height:22px;margin-top:14px;text-align:center;font-size:15px}}
h2{{font-size:17px;margin:32px 0 8px}} ul{{list-style:none;margin:0;padding:0}}
li a{{display:flex;gap:12px;justify-content:space-between;align-items:center;padding:12px 4px;border-bottom:1px solid color-mix(in srgb,CanvasText 12%,transparent);color:inherit;text-decoration:none}}
li b{{font-weight:500;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}} li span{{flex:none;opacity:.6;font-size:14px}}
li.e{{opacity:.6;padding:12px 4px;font-size:15px}}
.up span{{display:flex;align-items:center;justify-content:center;height:52px;border-radius:26px;border:1px dashed color-mix(in srgb,CanvasText 30%,transparent);font-size:16px;font-weight:500}}
#us{{min-height:22px;margin-top:10px;text-align:center;font-size:15px;word-break:break-all}}
</style></head><body><main>
<h1>{title}</h1><p>{hint}</p>
<form id="f"><input id="u" name="url" type="url" inputmode="url" autocomplete="off" placeholder="{placeholder}" required>
<button type="submit">{send}</button></form><div id="s" role="status"></div>
<h2>{upload_title}</h2>
<label class="up"><input id="fi" type="file" multiple hidden><span>{choose}</span></label>
<div id="us" role="status"></div>
<h2>{files_title}</h2><ul>{file_items}</ul>
</main><script>
const f=document.getElementById('f'),u=document.getElementById('u'),s=document.getElementById('s');
const q=new URLSearchParams(location.search).get('url'); if(q) u.value=q;
f.onsubmit=async e=>{{e.preventDefault();s.textContent='…';
try{{const r=await fetch('/s/{token}/send',{{method:'POST',headers:{{'Content-Type':'application/x-www-form-urlencoded'}},body:'url='+encodeURIComponent(u.value.trim())}});
s.textContent=r.ok?{sent}:{failed}; if(r.ok) u.value='';}}catch(_){{s.textContent={offline};}}}};
const fi=document.getElementById('fi'),us=document.getElementById('us');
fi.onchange=async()=>{{for(const file of fi.files){{await new Promise(done=>{{const x=new XMLHttpRequest();
x.open('POST','/s/{token}/upload');x.setRequestHeader('X-File-Name',encodeURIComponent(file.name));
x.upload.onprogress=e=>{{if(e.lengthComputable)us.textContent=file.name+' · '+Math.round(e.loaded/e.total*100)+'%';}};
x.onload=()=>{{us.textContent=x.status===200?{uploaded}:(x.status===413?{too_big}:{upload_failed});done();}};
x.onerror=()=>{{us.textContent={offline};done();}};x.send(file);}});}}fi.value='';}};
</script></body></html>"#,
        title = s("title", "Send to YTDL"),
        hint = s("hint", "Paste a video link. It opens in YTDL on your computer."),
        placeholder = s("placeholder", "https://…"),
        send = s("send", "Send"),
        sent = js_str(strings.get("sent").map(String::as_str).unwrap_or("Sent ✓")),
        failed = js_str(strings.get("failed").map(String::as_str).unwrap_or("This link can't be sent.")),
        offline = js_str(strings.get("offline").map(String::as_str).unwrap_or("YTDL isn't reachable.")),
        token = token,
        files_title = s("files", "From your computer"),
        file_items = file_items,
        upload_title = s("uploadTitle", "To your computer"),
        choose = s("uploadChoose", "Choose files"),
        uploaded = js_str(strings.get("uploaded").map(String::as_str).unwrap_or("Sent ✓ Check your computer.")),
        upload_failed = js_str(strings.get("uploadFailed").map(String::as_str).unwrap_or("The file wasn't sent.")),
        too_big = js_str(strings.get("uploadTooBig").map(String::as_str).unwrap_or("The file is too big.")),
    )
}

enum Reply {
    Html(u16, String),
    Text(u16, &'static str),
    File(SharedFile),
}

/// Routes one parsed request. Pure, so it is unit-tested without sockets.
fn route(
    method: &str,
    path: &str,
    body: &str,
    token: &str,
    strings: &HashMap<String, String>,
    files: &[SharedFile],
) -> (Reply, Option<String>) {
    let path = path.split('?').next().unwrap_or("");
    let rest = match path.strip_prefix("/s/") {
        Some(r) => r,
        None => return (Reply::Text(404, "Not found"), None),
    };
    let (given, action) = rest.split_once('/').unwrap_or((rest, ""));
    if !same_secret(given, token) {
        return (Reply::Text(403, "This link is no longer valid. Scan the code in YTDL again."), None);
    }
    match (method, action) {
        ("GET", "") => (Reply::Html(200, page(strings, token, files)), None),
        ("GET", a) if a.starts_with("f/") => match files.iter().find(|f| f.id == a[2..]) {
            Some(f) => (Reply::File(f.clone()), None),
            None => (Reply::Text(404, "This file is no longer available."), None),
        },
        ("POST", "send") => match form_value(body, "url") {
            Some(url) if crate::commands::validate_url(&url).is_ok() => {
                (Reply::Text(200, "ok"), Some(url.trim().to_string()))
            }
            _ => (Reply::Text(400, "Invalid link"), None),
        },
        _ => (Reply::Text(405, "Method not allowed"), None),
    }
}

async fn handle<F: Fn(String)>(
    mut stream: tokio::net::TcpStream,
    on_link: F,
    token: String,
    strings: Arc<std::sync::Mutex<HashMap<String, String>>>,
    files: FileList,
    extras: ServerExtras,
) {
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    // Read headers, then as much body as Content-Length says (bounded).
    let (head_end, content_len) = loop {
        let n = match tokio::time::timeout(std::time::Duration::from_secs(10), stream.read(&mut chunk)).await {
            Ok(Ok(0)) | Ok(Err(_)) | Err(_) => return,
            Ok(Ok(n)) => n,
        };
        buf.extend_from_slice(&chunk[..n]);
        if buf.len() > MAX_REQUEST {
            return;
        }
        let end = buf
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .map(|p| (p, 4))
            .or_else(|| buf.windows(2).position(|w| w == b"\n\n").map(|p| (p, 2)));
        if let Some((pos, sep)) = end {
            let head = String::from_utf8_lossy(&buf[..pos]).to_string();
            let len = head
                .lines()
                .find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    k.eq_ignore_ascii_case("content-length").then(|| v.trim().parse::<usize>().ok())?
                })
                .unwrap_or(0);
            // Uploads stream to disk below; everything else is small.
            let first = head.lines().next().unwrap_or("");
            if first.starts_with("POST ") && first.contains("/upload") {
                upload(&mut stream, &head, &buf[pos + sep..], len as u64, &token, &extras).await;
                return;
            }
            break (pos + sep, len.min(MAX_REQUEST));
        }
    };
    while buf.len() < head_end + content_len {
        match tokio::time::timeout(std::time::Duration::from_secs(10), stream.read(&mut chunk)).await {
            Ok(Ok(n)) if n > 0 => buf.extend_from_slice(&chunk[..n]),
            _ => break,
        }
    }
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let mut first = head.lines().next().unwrap_or("").split_whitespace();
    let (method, path) = (first.next().unwrap_or(""), first.next().unwrap_or(""));
    let body_end = (head_end + content_len).min(buf.len());
    let body = String::from_utf8_lossy(&buf[head_end..body_end]).to_string();

    // A one-file "send to phone" link.
    if let Some(ticket) = path.strip_prefix("/t/") {
        let ticket = ticket.split('?').next().unwrap_or("");
        let found = ticket_file(ticket, now_secs()).and_then(|id| files().into_iter().find(|f| f.id == id));
        match found {
            Some(f) if method == "GET" => send_file(&mut stream, &f).await,
            _ => {
                let msg = "This link has expired. Choose \"Send to phone\" in YTDL again.";
                let _ = stream
                    .write_all(
                        format!(
                            "HTTP/1.1 410 Gone\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            msg.len(),
                            msg
                        )
                        .as_bytes(),
                    )
                    .await;
            }
        }
        return;
    }
    if extras.expires_at.is_some_and(|t| now_secs() >= t) {
        let msg = "This link has expired. Scan the new code in YTDL.";
        let _ = stream
            .write_all(
                format!(
                    "HTTP/1.1 403 Forbidden\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    msg.len(),
                    msg
                )
                .as_bytes(),
            )
            .await;
        return;
    }

    let strings = strings.lock().map(|s| s.clone()).unwrap_or_default();
    let offered = if path.contains("/f/") || !path.contains("/send") { files() } else { Vec::new() };
    let (reply, link) = route(method, path, &body, &token, &strings, &offered);
    if let Some(url) = link {
        log::info!("[remote] link received from {:?}", stream.peer_addr().ok());
        on_link(url);
    }
    let (status, ctype, body) = match reply {
        Reply::Html(s, b) => (s, "text/html; charset=utf-8", b),
        Reply::Text(s, b) => (s, "text/plain; charset=utf-8", b.to_string()),
        Reply::File(f) => {
            send_file(&mut stream, &f).await;
            return;
        }
    };
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        _ => "Method Not Allowed",
    };
    let response = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n{}",
        status, reason, ctype, body.len(), body
    );
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.shutdown().await;
}

/// Saves a file the phone sends (`POST /s/<secret>/upload`, raw body,
/// name in `X-File-Name`) into the upload folder.
async fn upload(
    stream: &mut tokio::net::TcpStream,
    head: &str,
    already: &[u8],
    len: u64,
    token: &str,
    extras: &ServerExtras,
) {
    async fn reply(stream: &mut tokio::net::TcpStream, status: &str, body: &str) {
        let _ = stream
            .write_all(
                format!(
                    "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .await;
        let _ = stream.shutdown().await;
    }
    let path = head.lines().next().unwrap_or("").split_whitespace().nth(1).unwrap_or("");
    let given = path
        .strip_prefix("/s/")
        .and_then(|r| r.strip_suffix("/upload"))
        .unwrap_or("");
    if !same_secret(given, token) || extras.expires_at.is_some_and(|t| now_secs() >= t) {
        return reply(stream, "403 Forbidden", "This link is no longer valid.").await;
    }
    let Some(target) = &extras.upload else {
        return reply(stream, "403 Forbidden", "Uploads are off.").await;
    };
    if len == 0 {
        return reply(stream, "400 Bad Request", "Empty file").await;
    }
    if len > MAX_UPLOAD {
        return reply(stream, "413 Payload Too Large", "Too big").await;
    }
    let name = head
        .lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim().eq_ignore_ascii_case("x-file-name").then(|| v.trim().to_string())
        })
        .map(|n| safe_upload_name(&n))
        .unwrap_or_else(|| "file".into());
    if tokio::fs::create_dir_all(&target.dir).await.is_err() {
        return reply(stream, "500 Internal Server Error", "No folder").await;
    }
    let dest = unique_path(&target.dir, &name);
    let part = dest.with_file_name(format!(
        "{}.part",
        dest.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
    ));
    let Ok(mut file) = tokio::fs::File::create(&part).await else {
        return reply(stream, "500 Internal Server Error", "Can't write").await;
    };
    let mut written = 0u64;
    let first = &already[..already.len().min(len as usize)];
    let mut ok = file.write_all(first).await.is_ok();
    written += first.len() as u64;
    let mut chunk = vec![0u8; 256 * 1024];
    while ok && written < len {
        let want = chunk.len().min((len - written) as usize);
        match tokio::time::timeout(std::time::Duration::from_secs(30), stream.read(&mut chunk[..want])).await {
            Ok(Ok(n)) if n > 0 => {
                ok = file.write_all(&chunk[..n]).await.is_ok();
                written += n as u64;
            }
            _ => ok = false,
        }
    }
    ok = ok && file.flush().await.is_ok();
    drop(file);
    if !ok || written != len || tokio::fs::rename(&part, &dest).await.is_err() {
        let _ = tokio::fs::remove_file(&part).await;
        return reply(stream, "400 Bad Request", "Upload interrupted").await;
    }
    log::info!("[remote] received a file from {:?}", stream.peer_addr().ok());
    (target.notify)(dest);
    reply(stream, "200 OK", "ok").await;
}

/// Streams a finished download to the phone as an attachment.
async fn send_file(stream: &mut tokio::net::TcpStream, f: &SharedFile) {
    let Ok(mut file) = tokio::fs::File::open(&f.path).await else {
        let _ = stream
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .await;
        return;
    };
    let name = std::path::Path::new(&f.path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "video".into());
    // ASCII fallback + RFC 5987 UTF-8 name, so non-Latin titles survive.
    let ascii: String = name
        .chars()
        .map(|c| if c.is_ascii_graphic() && c != '"' && c != '\\' || c == ' ' { c } else { '_' })
        .collect();
    let encoded: String = url::form_urlencoded::byte_serialize(name.as_bytes()).collect::<String>().replace('+', "%20");
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nContent-Disposition: attachment; filename=\"{}\"; filename*=UTF-8''{}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        content_type(&f.path),
        f.size,
        ascii,
        encoded
    );
    if stream.write_all(head.as_bytes()).await.is_err() {
        return;
    }
    log::info!("[remote] sending a file to {:?}", stream.peer_addr().ok());
    let _ = tokio::io::copy(&mut file, stream).await;
    let _ = stream.shutdown().await;
}

static PAGE_STRINGS: std::sync::OnceLock<Arc<std::sync::Mutex<HashMap<String, String>>>> =
    std::sync::OnceLock::new();

fn page_strings() -> Arc<std::sync::Mutex<HashMap<String, String>>> {
    PAGE_STRINGS.get_or_init(Default::default).clone()
}

async fn start_inner(app: &AppHandle, state: &RemoteHandle, regenerate: bool) -> Result<RemoteInfo, String> {
    let mut st = state.lock().await;
    if regenerate {
        if let Some(r) = st.running.take() {
            let _ = r.stop.send(true);
        }
    }
    let (token, expires) = token(app, regenerate)?;
    if let Some(r) = &st.running {
        if r.token == token {
            return Ok(info(r.port, &token));
        }
        // The secret expired while running: restart with the new one.
        let _ = r.stop.send(true);
        st.running = None;
    }
    let listener = match tokio::net::TcpListener::bind(("0.0.0.0", PREFERRED_PORT)).await {
        Ok(l) => l,
        Err(_) => tokio::net::TcpListener::bind(("0.0.0.0", 0)).await.map_err(|e| e.to_string())?,
    };
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let (stop_tx, mut stop_rx) = tokio::sync::watch::channel(false);
    let app2 = app.clone();
    let token2 = token.clone();
    let strings = page_strings();
    let files_app = app.clone();
    let files: FileList = Arc::new(move || finished_files(&files_app));
    let notify_app = app.clone();
    let extras = ServerExtras {
        expires_at: expires,
        upload: Some(UploadTarget {
            dir: upload_dir(app),
            notify: Arc::new(move |path: std::path::PathBuf| {
                let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                let _ = notify_app.emit(
                    "remote-file",
                    serde_json::json!({ "name": name, "path": path.to_string_lossy() }),
                );
            }),
        }),
    };
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::select! {
                accepted = listener.accept() => {
                    if let Ok((stream, _)) = accepted {
                        let app3 = app2.clone();
                        let emit = move |url: String| {
                            let _ = app3.emit("remote-link", serde_json::json!({ "url": url }));
                        };
                        tauri::async_runtime::spawn(handle(stream, emit, token2.clone(), strings.clone(), files.clone(), extras.clone()));
                    }
                }
                _ = stop_rx.changed() => break,
            }
        }
        log::info!("[remote] receiver stopped");
    });
    log::info!("[remote] receiver listening on port {}", port);
    st.running = Some(Running { port, stop: stop_tx, token: token.clone() });
    Ok(info(port, &token))
}

/// Starts (or returns) the receiver. `strings` localises the phone page.
#[tauri::command]
pub async fn remote_start(
    app: AppHandle,
    state: State<'_, RemoteHandle>,
    strings: HashMap<String, String>,
) -> Result<RemoteInfo, String> {
    if cfg!(any(target_os = "android", target_os = "ios")) {
        return Err("unsupported".into());
    }
    if let Ok(mut s) = page_strings().lock() {
        *s = strings;
    }
    start_inner(&app, state.inner(), false).await
}

#[tauri::command]
pub async fn remote_stop(state: State<'_, RemoteHandle>) -> Result<(), String> {
    if let Some(r) = state.lock().await.running.take() {
        let _ = r.stop.send(true);
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileLink {
    pub url: Option<String>,
    pub qr_svg: Option<String>,
    /// The receiver was not running before (the UI stops it again after).
    pub started: bool,
}

/// "Send to phone": starts the receiver if needed and returns a QR code
/// that downloads this finished file on the phone.
#[tauri::command]
pub async fn remote_file_link(
    app: AppHandle,
    state: State<'_, RemoteHandle>,
    id: String,
    strings: HashMap<String, String>,
) -> Result<FileLink, String> {
    if cfg!(any(target_os = "android", target_os = "ios")) {
        return Err("unsupported".into());
    }
    if !finished_files(&app).iter().any(|f| f.id == id) {
        return Err("file_missing".into());
    }
    let was_running = state.lock().await.running.is_some();
    if let Ok(mut s) = page_strings().lock() {
        if !strings.is_empty() {
            *s = strings;
        }
    }
    let info = start_inner(&app, state.inner(), false).await?;
    // A one-file link that expires: the QR doesn't open the whole page.
    let ticket = new_ticket(&id);
    let url = lan_ip().map(|ip| format!("http://{}/t/{}", SocketAddr::new(ip, info.port), ticket));
    let qr = url.as_deref().and_then(qr_svg);
    Ok(FileLink { url, qr_svg: qr, started: !was_running })
}

/// New secret: phones that scanned the old code can no longer send.
#[tauri::command]
pub async fn remote_reset(app: AppHandle, state: State<'_, RemoteHandle>) -> Result<RemoteInfo, String> {
    start_inner(&app, state.inner(), true).await
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: &str = "0123456789abcdef0123456789abcdef";

    fn sample() -> Vec<SharedFile> {
        vec![SharedFile { id: "d1".into(), title: "Clip <1>".into(), path: "C:/v/clip.mp4".into(), size: 5 * 1_048_576 }]
    }

    fn run(method: &str, path: &str, body: &str) -> (u16, Option<String>) {
        let (reply, link) = route(method, path, body, T, &HashMap::new(), &sample());
        let code = match reply {
            Reply::Html(c, _) | Reply::Text(c, _) => c,
            Reply::File(_) => 200,
        };
        (code, link)
    }

    #[test]
    fn offers_only_finished_files() {
        assert_eq!(run("GET", &format!("/s/{}/f/d1", T), "").0, 200);
        assert_eq!(run("GET", &format!("/s/{}/f/..%2F..%2Fetc", T), "").0, 404);
        assert_eq!(run("GET", &format!("/s/{}/f/other", T), "").0, 404);
        assert_eq!(run("GET", "/s/wrong/f/d1", "").0, 403);
        let html = page(&HashMap::new(), T, &sample());
        assert!(html.contains(&format!("/s/{}/f/d1", T)));
        assert!(html.contains("Clip &lt;1&gt;"));
        assert!(html.contains("5 MB"));
        assert!(page(&HashMap::new(), T, &[]).contains("No finished downloads yet."));
        assert_eq!(content_type("a/b.MP4"), "video/mp4");
        assert_eq!(content_type("a/b.xyz"), "application/octet-stream");
    }

    #[test]
    fn needs_the_secret() {
        assert_eq!(run("GET", "/", "").0, 404);
        assert_eq!(run("GET", "/s/wrong", "").0, 403);
        assert_eq!(run("GET", &format!("/s/{}0", T), "").0, 403);
        assert_eq!(run("GET", &format!("/s/{}?url=x", T), "").0, 200);
    }

    #[test]
    fn accepts_only_real_links() {
        let path = format!("/s/{}/send", T);
        let (code, link) = run("POST", &path, "url=https%3A%2F%2Fwww.youtube.com%2Fwatch%3Fv%3Dabc");
        assert_eq!((code, link.as_deref()), (200, Some("https://www.youtube.com/watch?v=abc")));
        assert_eq!(run("POST", &path, "url=javascript%3Aalert(1)"), (400, None));
        assert_eq!(run("POST", &path, "url=http%3A%2F%2Flocalhost%3A1420%2F"), (400, None));
        assert_eq!(run("POST", &path, "nothing=1"), (400, None));
        assert_eq!(run("GET", &path, "").0, 405);
    }

    #[test]
    fn page_escapes_translations() {
        let mut s = HashMap::new();
        s.insert("title".to_string(), "<b>Hi</b>".to_string());
        s.insert("sent".to_string(), "\"ok\"</script>".to_string());
        let html = page(&s, T, &[]);
        assert!(html.contains("&lt;b&gt;Hi&lt;/b&gt;"));
        assert!(!html.contains("ok\\\"</script>"));
        assert!(html.contains(r"<\/script>"));
        assert!(html.contains(&format!("/s/{}/send", T)));
    }

    /// Real HTTP over a socket: page, a sent link, and a rejected secret.
    #[tokio::test]
    async fn serves_over_tcp() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let got = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let got2 = got.clone();
        let dir = std::env::temp_dir().join(format!("ytdl-remote-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Видео.mp4");
        std::fs::write(&path, b"0123456789").unwrap();
        let file2 = SharedFile { id: "d1".into(), title: "Видео".into(), path: path.to_string_lossy().to_string(), size: 10 };
        let upload_dir = dir.join("From phone");
        let upload_dir2 = upload_dir.clone();
        let got_files = Arc::new(std::sync::Mutex::new(Vec::<std::path::PathBuf>::new()));
        let got_files2 = got_files.clone();
        tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                let got3 = got2.clone();
                let file = file2.clone();
                let up_dir = upload_dir2.clone();
                let got_files = got_files2.clone();
                tokio::spawn(handle(
                    stream,
                    move |u| got3.lock().unwrap().push(u),
                    T.to_string(),
                    Arc::new(std::sync::Mutex::new(HashMap::new())),
                    Arc::new(move || vec![file.clone()]),
                    ServerExtras {
                        expires_at: None,
                        upload: Some(UploadTarget {
                            dir: up_dir,
                            notify: Arc::new(move |p| got_files.lock().unwrap().push(p)),
                        }),
                    },
                ));
            }
        });
        async fn send(addr: SocketAddr, raw: String) -> String {
            let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
            s.write_all(raw.as_bytes()).await.unwrap();
            let mut out = String::new();
            s.read_to_string(&mut out).await.unwrap();
            out
        }
        // CRLF like browsers send, plus one bare-LF request (scripts, tests).
        let page = send(addr, format!("GET /s/{} HTTP/1.1\r\nHost: x\r\n\r\n", T)).await;
        assert!(page.starts_with("HTTP/1.1 200 OK"));
        assert!(page.contains("text/html"));

        let body = "url=https%3A%2F%2Fvimeo.com%2F76979871";
        let sent = send(addr, format!(
            "POST /s/{}/send HTTP/1.1\r\nHost: x\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n{}",
            T, body.len(), body
        )).await;
        assert!(sent.starts_with("HTTP/1.1 200 OK"), "{}", sent);
        assert_eq!(got.lock().unwrap().as_slice(), ["https://vimeo.com/76979871".to_string()]);

        let denied = send(addr, "GET /s/nope HTTP/1.1\n\n".to_string()).await;
        assert!(denied.starts_with("HTTP/1.1 403"));

        let file = send(addr, format!("GET /s/{}/f/d1 HTTP/1.1\r\nHost: x\r\n\r\n", T)).await;
        assert!(file.starts_with("HTTP/1.1 200 OK"), "{}", file);
        assert!(file.contains("Content-Type: video/mp4"));
        assert!(file.contains("Content-Length: 10"));
        assert!(file.contains("filename*=UTF-8''%D0%92%D0%B8%D0%B4%D0%B5%D0%BE.mp4"), "{}", file);
        assert!(file.ends_with("\r\n\r\n0123456789"));

        // Upload from the phone: raw body, name in a header.
        let payload = "x".repeat(300_000);
        let up = send(addr, format!(
            "POST /s/{}/upload HTTP/1.1\r\nHost: x\r\nX-File-Name: {}\r\nContent-Length: {}\r\n\r\n{}",
            T, "%D0%A4%D0%BE%D1%82%D0%BE%20..%2F1.jpg", payload.len(), payload
        )).await;
        assert!(up.starts_with("HTTP/1.1 200 OK"), "{}", up);
        let saved = upload_dir.join("Фото ..%2F1.jpg".replace("%2F", "/").rsplit('/').next().unwrap());
        assert_eq!(std::fs::read(&saved).map(|b| b.len()).unwrap_or(0), 300_000, "{:?}", saved);
        assert_eq!(got_files.lock().unwrap().as_slice(), [saved.clone()]);
        let bad = send(addr, "POST /s/nope/upload HTTP/1.1\r\nContent-Length: 1\r\n\r\nx".to_string()).await;
        assert!(bad.starts_with("HTTP/1.1 403"));

        // One-file ticket links.
        let ticket = new_ticket("d1");
        let via_ticket = send(addr, format!("GET /t/{} HTTP/1.1\r\n\r\n", ticket)).await;
        assert!(via_ticket.ends_with("0123456789"), "{}", via_ticket);
        let gone = send(addr, "GET /t/0000 HTTP/1.1\r\n\r\n".to_string()).await;
        assert!(gone.starts_with("HTTP/1.1 410"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn upload_names_and_expiry() {
        assert_eq!(safe_upload_name("%D0%A4%D0%BE%D1%82%D0%BE.jpg"), "Фото.jpg");
        assert_eq!(safe_upload_name("..%2F..%2Fetc%2Fpasswd"), "passwd");
        assert_eq!(safe_upload_name("C%3A%5Cevil%5Ca%3Cb%3E.mp4"), "a_b_.mp4");
        assert_eq!(safe_upload_name(""), "file");
        assert_eq!(safe_upload_name("..."), "file");
        assert_eq!(safe_upload_name("a+b.txt"), "a+b.txt");
        assert_eq!(safe_upload_name("CON.txt"), "_CON.txt");
        assert_eq!(safe_upload_name("nul"), "_nul");
        assert_eq!(safe_upload_name("com1.mp4"), "_com1.mp4");
        assert_eq!(safe_upload_name("console.txt"), "console.txt");
        assert_eq!(expires_at(1000, 0), None);
        assert_eq!(expires_at(1000, 2), Some(1000 + 7200));
        assert_eq!(expires_at(0, 2), None);
        let t = new_ticket("d9");
        assert_eq!(ticket_file(&t, now_secs()).as_deref(), Some("d9"));
        assert_eq!(ticket_file(&t, now_secs() + TICKET_TTL_SECS + 1), None);
        assert_eq!(ticket_file("nope", now_secs()), None);
    }

    #[test]
    fn secret_compare() {
        assert!(same_secret("abc", "abc"));
        assert!(!same_secret("abc", "abd"));
        assert!(!same_secret("abc", "abcd"));
    }
}
