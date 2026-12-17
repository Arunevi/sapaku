//! Sapaku Web: lets a phone without the app (an iPhone) use Sapaku through a browser.
//!
//! The desktop app runs a small HTTP + WebSocket server on the LAN. A phone opens it by
//! scanning a QR code that carries a one-time join code. Each phone gets its own chat
//! [`Node`] running inside the desktop app, with its own identity, so everyone else on the
//! LAN sees the phone's user as a separate person. The browser drives that node over a
//! WebSocket, uploads files to send over HTTP and downloads files it received over HTTP.

use anyhow::{Context, Result, bail};
use axum::body::Body;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, DefaultBodyLimit, Path as UrlPath, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chat_core::{Node, NodeOptions, Status, TransferState};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::AsyncWriteExt;
use tokio::sync::broadcast;
use uuid::Uuid;

mod tls;

pub const DEFAULT_PORT: u16 = 47710;
const COOKIE: &str = "sapaku_guest";
/// A phone with no open page is shown as away after this long...
const AWAY_AFTER: Duration = Duration::from_secs(60);
/// ...and goes offline (its node stops) after this long.
const OFFLINE_AFTER: Duration = Duration::from_secs(10 * 60);

pub struct WebOptions {
    /// Holds web.json, guests.json and one folder per phone.
    pub data_dir: PathBuf,
    pub port: u16,
    /// Name of this computer's user, shown on the phone ("connected through …").
    pub host_name: String,
    /// UDP discovery for the phones' nodes (off in tests).
    pub discovery: bool,
}

#[derive(Serialize, Deserialize, Clone)]
struct GuestRec {
    id: Uuid,
    name: String,
    /// SHA-256 of the cookie secret, hex.
    secret_hash: String,
    created: i64,
    /// Joined with the "one account" QR: this phone's node uses the computer's account.
    #[serde(default)]
    linked: bool,
}

struct Live {
    node: Node,
    events: broadcast::Sender<String>,
    clients: AtomicUsize,
    /// When the last page closed (None while a page is open).
    idle_since: Mutex<Option<Instant>>,
    away: Mutex<bool>,
}

struct Server {
    port: u16,
    task: tokio::task::AbortHandle,
    /// HTTPS twin for calls (microphone and camera need a secure page).
    secure: Option<(u16, tokio::task::AbortHandle)>,
}

/// How long a link from the plain page to the secure page works.
const HANDOFF_FOR: Duration = Duration::from_secs(120);
/// How long a "masuk lagi" QR for one phone works.
const REJOIN_FOR: Duration = Duration::from_secs(15 * 60);

struct Inner {
    opts: WebOptions,
    code: Mutex<String>,
    guests: Mutex<HashMap<Uuid, GuestRec>>,
    live: tokio::sync::Mutex<HashMap<Uuid, Arc<Live>>>,
    server: Mutex<Option<Server>>,
    host_name: Mutex<String>,
    /// One-time tokens that carry a phone's sign-in from the HTTP page to the HTTPS page.
    handoff: Mutex<HashMap<String, (String, Instant)>>,
    /// One-time codes that sign a known phone in again (shown as a QR on the computer).
    rejoin: Mutex<HashMap<String, (Uuid, Instant)>>,
    /// This computer's own name on the LAN ("sapaku-ab12"), answered by mDNS as
    /// sapaku-ab12.local. Phones that resolve it keep working when the computer's IP changes.
    local_label: String,
    mdns: Mutex<Option<mdns_sd::ServiceDaemon>>,
    /// This computer's account key, for phones that join it (set by the app).
    account: Mutex<Option<Arc<dyn Fn() -> [u8; 32] + Send + Sync>>>,
}

/// Cheap to clone handle to the web host.
#[derive(Clone)]
pub struct WebHost {
    inner: Arc<Inner>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct GuestView {
    pub id: Uuid,
    pub name: String,
    /// A page is open on the phone right now.
    pub connected: bool,
    /// The phone's chat node is running (connected, or closed less than 10 minutes ago).
    pub running: bool,
    pub created: i64,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct WebStatus {
    pub enabled: bool,
    pub port: Option<u16>,
    /// One join link per LAN address, most likely first.
    pub urls: Vec<String>,
    /// QR code (SVG) for the first link.
    pub qr_svg: Option<String>,
    /// Port of the HTTPS page used for calls, if it could start.
    pub secure_port: Option<u16>,
    /// Address by name (http://sapaku-ab12.local:port/), when mDNS could start.
    pub local_url: Option<String>,
    pub guests: Vec<GuestView>,
    pub error: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Settings {
    enabled: bool,
}

/// Stable LAN name for this computer, made once and kept in local-name.txt.
fn local_label(dir: &Path) -> String {
    let path = dir.join("local-name.txt");
    if let Ok(s) = std::fs::read_to_string(&path) {
        let s = s.trim();
        if s.len() <= 40 && s.starts_with("sapaku-") && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return s.to_string();
        }
    }
    let label = format!("sapaku-{}", &random_hex(3)[..5]);
    let _ = std::fs::write(&path, &label);
    label
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn random_hex(bytes: usize) -> String {
    let mut out = String::new();
    while out.len() < bytes * 2 {
        out.push_str(&Uuid::new_v4().simple().to_string());
    }
    out.truncate(bytes * 2);
    out
}

/// Short code people could also type: no 0/O/1/I.
fn new_code() -> String {
    const ABC: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    Uuid::new_v4().as_bytes()[..8].iter().map(|b| ABC[(*b as usize) % ABC.len()] as char).collect()
}

fn sha_hex(s: &str) -> String {
    hex::encode(Sha256::digest(s.as_bytes()))
}

fn eq_ct(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Only devices on the local network may use the web app.
fn is_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v.is_private() || v.is_loopback() || v.is_link_local(),
        IpAddr::V6(v) => {
            if let Some(v4) = v.to_ipv4_mapped() {
                return is_local(IpAddr::V4(v4));
            }
            v.is_loopback() || (v.segments()[0] & 0xfe00) == 0xfc00 || (v.segments()[0] & 0xffc0) == 0xfe80
        }
    }
}

/// LAN addresses, home/office Wi-Fi ranges first.
fn ranked_ips() -> Vec<Ipv4Addr> {
    let mut ips: Vec<Ipv4Addr> = chat_core::node::local_ipv4s().iter().filter_map(|s| s.parse().ok()).filter(|ip: &Ipv4Addr| ip.is_private()).collect();
    ips.sort_by_key(|ip| match ip.octets() {
        [192, 168, ..] => 0,
        [10, ..] => 1,
        _ => 2,
    });
    ips
}

impl WebHost {
    /// Load saved guests and, if enabled in settings (the default), start serving.
    pub async fn start(opts: WebOptions) -> Result<WebHost> {
        std::fs::create_dir_all(&opts.data_dir)?;
        let guests: Vec<GuestRec> = std::fs::read(opts.data_dir.join("guests.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let enabled = std::fs::read(opts.data_dir.join("web.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<Settings>(&b).ok())
            .is_none_or(|s| s.enabled);
        let host = WebHost {
            inner: Arc::new(Inner {
                code: Mutex::new(new_code()),
                guests: Mutex::new(guests.into_iter().map(|g| (g.id, g)).collect()),
                live: tokio::sync::Mutex::new(HashMap::new()),
                server: Mutex::new(None),
                host_name: Mutex::new(opts.host_name.clone()),
                handoff: Mutex::new(HashMap::new()),
                rejoin: Mutex::new(HashMap::new()),
                local_label: local_label(&opts.data_dir),
                mdns: Mutex::new(None),
                account: Mutex::new(None),
                opts,
            }),
        };
        if enabled {
            host.serve().await?;
        }
        let h = host.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(10)).await;
                h.reap().await;
            }
        });
        Ok(host)
    }

    async fn serve(&self) -> Result<()> {
        if lock(&self.inner.server).is_some() {
            return Ok(());
        }
        let port = self.inner.opts.port;
        let listener = match tokio::net::TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).await {
            Ok(l) => l,
            Err(e) if port != 0 => {
                tracing::warn!("web port {port}: {e}; using a free port");
                tokio::net::TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).await?
            }
            Err(e) => return Err(e.into()),
        };
        let port = listener.local_addr()?.port();
        let app = self.router();
        let plain = app.clone();
        let task = tokio::spawn(async move {
            if let Err(e) = axum::serve(listener, plain.into_make_service_with_connect_info::<SocketAddr>()).await {
                tracing::warn!("web server: {e}");
            }
        });
        // Calls from a phone's browser need HTTPS; chat keeps working without it.
        let secure = match self.serve_secure(port, app).await {
            Ok(s) => Some(s),
            Err(e) => {
                tracing::warn!("Sapaku Web HTTPS: {e:#}");
                None
            }
        };
        *lock(&self.inner.server) = Some(Server { port, task: task.abort_handle(), secure });
        if self.inner.opts.discovery {
            match self.start_mdns(port) {
                Ok(d) => *lock(&self.inner.mdns) = Some(d),
                Err(e) => tracing::warn!("Sapaku Web mDNS: {e:#}"),
            }
        }
        Ok(())
    }

    /// Answer "sapaku-xxxx.local" with this computer's current LAN addresses.
    fn start_mdns(&self, port: u16) -> Result<mdns_sd::ServiceDaemon> {
        let d = mdns_sd::ServiceDaemon::new()?;
        let label = &self.inner.local_label;
        let ips: Vec<IpAddr> = ranked_ips().into_iter().map(IpAddr::V4).collect();
        let info = mdns_sd::ServiceInfo::new("_sapaku-web._tcp.local.", label, &format!("{label}.local."), &ips[..], port, None)?.enable_addr_auto();
        d.register(info)?;
        Ok(d)
    }

    fn stop_mdns(&self) {
        if let Some(d) = lock(&self.inner.mdns).take() {
            let _ = d.shutdown();
        }
    }

    /// http://sapaku-xxxx.local:port, while mDNS is answering.
    fn local_base(&self) -> Option<String> {
        if lock(&self.inner.mdns).is_none() {
            return None;
        }
        Some(format!("http://{}.local:{}", self.inner.local_label, self.port()?))
    }

    /// One-time code that signs this phone in again, keeping its name, chats and files.
    /// The app shows it as a QR (`http://<address>/?r=CODE`) next to the phone; works for 15 minutes.
    pub fn rejoin_code(&self, id: Uuid) -> Result<String> {
        if !lock(&self.inner.guests).contains_key(&id) {
            bail!("HP ini sudah tidak terdaftar");
        }
        let code = new_code();
        let mut m = lock(&self.inner.rejoin);
        m.retain(|_, (g, t)| t.elapsed() < REJOIN_FOR && *g != id);
        m.insert(code.clone(), (id, Instant::now()));
        Ok(code)
    }

    fn rejoin(&self, code: &str) -> Result<(GuestRec, String)> {
        let code = code.trim().to_uppercase();
        let found = {
            let mut m = lock(&self.inner.rejoin);
            let key = m.keys().find(|k| eq_ct(k.as_bytes(), code.as_bytes())).cloned();
            key.and_then(|k| m.remove(&k)).filter(|(_, t)| t.elapsed() < REJOIN_FOR)
        };
        let Some((id, _)) = found else { bail!("Kode masuk lagi sudah kedaluwarsa. Buat kode baru di komputer.") };
        // A fresh secret: the phone's old sign-in (on an address that no longer works) ends.
        let secret = random_hex(32);
        let rec = {
            let mut g = lock(&self.inner.guests);
            let rec = g.get_mut(&id).context("HP ini sudah tidak terdaftar")?;
            rec.secret_hash = sha_hex(&secret);
            rec.clone()
        };
        self.save_guests()?;
        Ok((rec.clone(), format!("{}.{}", rec.id, secret)))
    }

    async fn serve_secure(&self, http_port: u16, app: Router) -> Result<(u16, tokio::task::AbortHandle)> {
        let want = if self.inner.opts.port == 0 { 0 } else { http_port.wrapping_add(1) };
        let listener = match tokio::net::TcpListener::bind((Ipv4Addr::UNSPECIFIED, want)).await {
            Ok(l) => l,
            Err(e) if want != 0 => {
                tracing::warn!("https port {want}: {e}; using a free port");
                tokio::net::TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).await?
            }
            Err(e) => return Err(e.into()),
        };
        let port = listener.local_addr()?.port();
        let dir = self.inner.opts.data_dir.join("tls");
        let mut ips: Vec<IpAddr> = ranked_ips().into_iter().map(IpAddr::V4).collect();
        ips.push(IpAddr::V4(Ipv4Addr::LOCALHOST));
        let name = self.host_name();
        let (cert, key) = tokio::task::spawn_blocking(move || tls::load_or_create(&dir, &ips, &name)).await??;
        let acceptor = tls::acceptor(cert, key)?;
        let task = tokio::spawn(tls::serve(listener, acceptor, app));
        Ok((port, task.abort_handle()))
    }

    /// Port of the HTTPS page (for calls), if it is running.
    pub fn secure_port(&self) -> Option<u16> {
        lock(&self.inner.server).as_ref().and_then(|s| s.secure.as_ref().map(|(p, _)| *p))
    }

    /// Turn the web app on or off (remembered across restarts). Off also takes every phone offline.
    pub async fn set_enabled(&self, enabled: bool) -> Result<()> {
        std::fs::write(self.inner.opts.data_dir.join("web.json"), serde_json::to_vec(&Settings { enabled })?)?;
        if enabled {
            self.serve().await
        } else {
            self.stop_mdns();
            if let Some(s) = lock(&self.inner.server).take() {
                s.task.abort();
                if let Some((_, t)) = s.secure {
                    t.abort();
                }
            }
            let all: Vec<Arc<Live>> = self.inner.live.lock().await.drain().map(|(_, l)| l).collect();
            for l in all {
                l.node.stop().await;
            }
            Ok(())
        }
    }

    /// The computer user's name changed (shown on phones as "connected through …").
    pub fn set_host_name(&self, name: &str) {
        *lock(&self.inner.host_name) = name.to_string();
    }

    fn host_name(&self) -> String {
        lock(&self.inner.host_name).clone()
    }

    pub fn port(&self) -> Option<u16> {
        lock(&self.inner.server).as_ref().map(|s| s.port)
    }

    /// Issue a new join code; links shown before stop working.
    pub fn rotate_code(&self) {
        *lock(&self.inner.code) = new_code();
    }

    pub fn code(&self) -> String {
        lock(&self.inner.code).clone()
    }

    pub async fn status(&self) -> WebStatus {
        let port = self.port();
        let code = self.code();
        let urls: Vec<String> = match port {
            Some(p) => ranked_ips().iter().map(|ip| format!("http://{ip}:{p}/?k={code}")).collect(),
            None => vec![],
        };
        let qr_svg = urls.first().and_then(|u| qr_svg(u).ok());
        let live = self.inner.live.lock().await;
        let mut guests: Vec<GuestView> = lock(&self.inner.guests)
            .values()
            .map(|g| {
                let l = live.get(&g.id);
                GuestView {
                    id: g.id,
                    name: g.name.clone(),
                    connected: l.is_some_and(|l| l.clients.load(Ordering::Relaxed) > 0),
                    running: l.is_some(),
                    created: g.created,
                }
            })
            .collect();
        guests.sort_by(|a, b| b.connected.cmp(&a.connected).then(b.running.cmp(&a.running)).then(b.created.cmp(&a.created)));
        WebStatus { enabled: port.is_some(), port, urls, qr_svg, secure_port: self.secure_port(), local_url: self.local_base().map(|b| b + "/"), guests, error: None }
    }

    /// Disconnect a phone and forget it: its link stops working, its data is deleted.
    pub async fn remove_guest(&self, id: Uuid) -> Result<()> {
        if let Some(l) = self.inner.live.lock().await.remove(&id) {
            l.node.stop().await;
        }
        lock(&self.inner.guests).remove(&id);
        self.save_guests()?;
        let dir = self.guest_dir(id);
        if dir.exists() {
            std::fs::remove_dir_all(&dir).with_context(|| format!("hapus {}", dir.display()))?;
        }
        Ok(())
    }

    /// (phone node id, its TCP port) for every running phone. For tests and the demo.
    #[doc(hidden)]
    pub async fn guest_ports(&self) -> Vec<(Uuid, u16)> {
        self.inner.live.lock().await.values().map(|l| (l.node.profile().id, l.node.tcp_port())).collect()
    }

    /// Stop every phone's node (call before the app exits).
    pub async fn shutdown(&self) {
        self.stop_mdns();
        let all: Vec<Arc<Live>> = self.inner.live.lock().await.drain().map(|(_, l)| l).collect();
        for l in all {
            l.node.stop().await;
        }
    }

    fn guest_dir(&self, id: Uuid) -> PathBuf {
        self.inner.opts.data_dir.join("guests").join(id.to_string())
    }

    fn files_dir(&self, id: Uuid) -> PathBuf {
        self.guest_dir(id).join("files")
    }

    fn save_guests(&self) -> Result<()> {
        let list: Vec<GuestRec> = lock(&self.inner.guests).values().cloned().collect();
        let path = self.inner.opts.data_dir.join("guests.json");
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(&list)?)?;
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }

    /// Where phones that join with the "one account" QR get this computer's account key.
    pub fn set_account_source(&self, f: impl Fn() -> [u8; 32] + Send + Sync + 'static) {
        *lock(&self.inner.account) = Some(Arc::new(f));
    }

    fn join(&self, code: &str, name: &str, linked: bool) -> Result<(GuestRec, String)> {
        if linked && lock(&self.inner.account).is_none() {
            bail!("Komputer ini belum bisa menautkan akun");
        }
        let name: String = name.trim().chars().take(48).collect();
        if name.is_empty() {
            bail!("Nama tidak boleh kosong");
        }
        {
            let mut cur = lock(&self.inner.code);
            if !eq_ct(cur.as_bytes(), code.trim().to_uppercase().as_bytes()) {
                bail!("Kode QR sudah kedaluwarsa. Pindai ulang kode di komputer.");
            }
            // One-time: the next phone needs the next code.
            *cur = new_code();
        }
        let secret = random_hex(32);
        let rec = GuestRec { id: Uuid::new_v4(), name, secret_hash: sha_hex(&secret), created: now_ms(), linked };
        lock(&self.inner.guests).insert(rec.id, rec.clone());
        self.save_guests()?;
        Ok((rec.clone(), format!("{}.{}", rec.id, secret)))
    }

    fn auth(&self, headers: &HeaderMap) -> Option<GuestRec> {
        self.auth_cookie(headers).map(|(g, _)| g)
    }

    /// The signed-in phone and its raw cookie value.
    fn auth_cookie(&self, headers: &HeaderMap) -> Option<(GuestRec, String)> {
        let cookies = headers.get_all(header::COOKIE);
        for c in cookies.iter().filter_map(|v| v.to_str().ok()) {
            for part in c.split(';') {
                let Some((k, v)) = part.trim().split_once('=') else { continue };
                if k != COOKIE {
                    continue;
                }
                let Some((id, secret)) = v.split_once('.') else { continue };
                let Ok(id) = id.parse::<Uuid>() else { continue };
                if let Some(g) = lock(&self.inner.guests).get(&id)
                    && eq_ct(g.secret_hash.as_bytes(), sha_hex(secret).as_bytes())
                {
                    return Some((g.clone(), v.to_string()));
                }
            }
        }
        None
    }

    /// The phone's running node, started if needed.
    async fn live(&self, g: &GuestRec) -> Result<Arc<Live>> {
        let mut map = self.inner.live.lock().await;
        if let Some(l) = map.get(&g.id) {
            return Ok(l.clone());
        }
        let dir = self.guest_dir(g.id);
        let mut o = NodeOptions::new(dir.join("data"), self.files_dir(g.id), g.name.clone());
        o.tcp_port = 0;
        o.discovery = self.inner.opts.discovery;
        let (node, mut rx) = Node::start(o).await?;
        if node.profile().name != g.name || node.profile().status != Status::Online {
            node.set_profile(g.name.clone(), Status::Online).await?;
        }
        if g.linked {
            let src = lock(&self.inner.account).clone();
            if let Some(src) = src {
                node.adopt_account(src()).await?;
            }
        }
        let (tx, _) = broadcast::channel(512);
        let live = Arc::new(Live { node, events: tx.clone(), clients: AtomicUsize::new(0), idle_since: Mutex::new(Some(Instant::now())), away: Mutex::new(false) });
        tokio::spawn(async move {
            while let Some(ev) = rx.recv().await {
                if let Ok(s) = serde_json::to_string(&serde_json::json!({ "ev": "core", "data": ev })) {
                    let _ = tx.send(s);
                }
            }
        });
        map.insert(g.id, live.clone());
        Ok(live)
    }

    /// Mark idle phones away, and stop the nodes of phones gone for a long time.
    async fn reap(&self) {
        let mut stop = vec![];
        let mut away = vec![];
        {
            let mut map = self.inner.live.lock().await;
            map.retain(|id, l| {
                let idle = *lock(&l.idle_since);
                match idle {
                    Some(t) if t.elapsed() > OFFLINE_AFTER => {
                        stop.push(l.clone());
                        false
                    }
                    Some(t) if t.elapsed() > AWAY_AFTER && !*lock(&l.away) => {
                        *lock(&l.away) = true;
                        away.push((*id, l.clone()));
                        true
                    }
                    _ => true,
                }
            });
        }
        for l in stop {
            l.node.stop().await;
        }
        for (id, l) in away {
            let name = lock(&self.inner.guests).get(&id).map(|g| g.name.clone()).unwrap_or_else(|| l.node.profile().name);
            let _ = l.node.set_profile(name, Status::Away).await;
        }
    }

    fn router(&self) -> Router {
        Router::new()
            .route("/", get(page_index))
            .route("/app.js", get(|| async { asset("text/javascript; charset=utf-8", APP_JS) }))
            .route("/style.css", get(|| async { asset("text/css; charset=utf-8", STYLE_CSS) }))
            .route("/manifest.webmanifest", get(|| async { asset("application/manifest+json", MANIFEST) }))
            .route("/icon-180.png", get(|| async { asset("image/png", ICON_180) }))
            .route("/icon-512.png", get(|| async { asset("image/png", ICON_512) }))
            .route("/font.woff2", get(|| async { asset("font/woff2", FONT) }))
            .route("/call.js", get(|| async { asset("text/javascript; charset=utf-8", CALL_JS) }))
            .route("/api/me", get(api_me))
            .route("/api/secure", post(api_secure))
            .route("/masuk-aman", get(secure_enter))
            .route("/api/ping", get(api_ping))
            .route("/api/pindah", post(api_move))
            .route("/masuk", get(plain_enter))
            .route("/api/rejoin", post(api_rejoin))
            .route("/api/join", post(api_join))
            .route("/api/logout", post(api_logout))
            .route("/api/upload/{peer}", post(api_upload).layer(DefaultBodyLimit::disable()))
            .route("/api/file/{id}", get(api_file))
            .route("/ws", get(api_ws))
            .layer(middleware::from_fn(only_lan))
            .with_state(self.clone())
    }
}

pub fn qr_svg(text: &str) -> Result<String> {
    use qrcode::render::svg;
    let code = qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::M).map_err(|e| anyhow::anyhow!("QR: {e:?}"))?;
    Ok(code.render::<svg::Color>().quiet_zone(false).min_dimensions(200, 200).dark_color(svg::Color("#0F172A")).light_color(svg::Color("#FFFFFF")).build())
}

// ---------- assets ----------

const INDEX_HTML: &str = include_str!("../assets/index.html");
const APP_JS: &[u8] = include_bytes!("../assets/app.js");
/// Calls are shared with the app, so the phone page uses the app's own file.
const CALL_JS: &[u8] = include_bytes!("../../../app/ui/call.js");
const STYLE_CSS: &[u8] = include_bytes!("../assets/style.css");
const MANIFEST: &[u8] = include_bytes!("../assets/manifest.webmanifest");
const ICON_180: &[u8] = include_bytes!("../assets/icon-180.png");
const ICON_512: &[u8] = include_bytes!("../assets/icon-512.png");
const FONT: &[u8] = include_bytes!("../../../app/ui/fonts/PlusJakartaSans.woff2");

fn asset(ct: &'static str, body: &'static [u8]) -> Response {
    ([(header::CONTENT_TYPE, ct), (header::CACHE_CONTROL, "no-cache")], body).into_response()
}

async fn page_index(State(h): State<WebHost>) -> Response {
    let html = INDEX_HTML.replace("{{HOST}}", &html_escape(&h.host_name()));
    ([(header::CONTENT_TYPE, "text/html; charset=utf-8"), (header::CACHE_CONTROL, "no-cache")], html).into_response()
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

// ---------- API ----------

async fn only_lan(ConnectInfo(addr): ConnectInfo<SocketAddr>, req: Request, next: Next) -> Response {
    if !is_local(addr.ip()) {
        return (StatusCode::FORBIDDEN, "Sapaku Web hanya untuk jaringan lokal").into_response();
    }
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    h.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    res
}

fn fail(code: StatusCode, msg: impl Into<String>) -> Response {
    (code, Json(serde_json::json!({ "error": msg.into() }))).into_response()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MeView {
    id: Uuid,
    name: String,
    host: String,
}

async fn api_me(State(h): State<WebHost>, headers: HeaderMap) -> Response {
    match h.auth(&headers) {
        Some(g) => Json(MeView { id: g.id, name: g.name, host: h.host_name() }).into_response(),
        None => fail(StatusCode::UNAUTHORIZED, "belum masuk"),
    }
}

#[derive(Deserialize)]
struct JoinReq {
    code: String,
    name: String,
    /// Joined with the QR that makes the phone one account with the computer.
    #[serde(default)]
    account: bool,
}

async fn api_join(State(h): State<WebHost>, Json(req): Json<JoinReq>) -> Response {
    match h.join(&req.code, &req.name, req.account) {
        Ok((g, cookie)) => {
            let set = format!("{COOKIE}={cookie}; Path=/; Max-Age=31536000; HttpOnly; SameSite=Strict");
            let mut res = Json(MeView { id: g.id, name: g.name, host: h.host_name() }).into_response();
            if let Ok(v) = HeaderValue::from_str(&set) {
                res.headers_mut().insert(header::SET_COOKIE, v);
            }
            res
        }
        Err(e) => fail(StatusCode::FORBIDDEN, format!("{e:#}")),
    }
}

/// From the plain page: a one-time link that opens the HTTPS page already signed in.
async fn api_secure(State(h): State<WebHost>, headers: HeaderMap) -> Response {
    let Some((_, cookie)) = h.auth_cookie(&headers) else { return fail(StatusCode::UNAUTHORIZED, "belum masuk") };
    let Some(port) = h.secure_port() else { return fail(StatusCode::SERVICE_UNAVAILABLE, "Mode aman belum bisa dinyalakan di komputer ini") };
    // The address the phone already reached this computer at.
    let host = headers.get(header::HOST).and_then(|v| v.to_str().ok()).unwrap_or("");
    let host = match host.rsplit_once(':') {
        Some((hn, p)) if p.chars().all(|c| c.is_ascii_digit()) && !hn.is_empty() => hn,
        _ => host,
    };
    if host.is_empty() || !host.chars().all(|c| c.is_ascii_alphanumeric() || ".-:[]".contains(c)) {
        return fail(StatusCode::BAD_REQUEST, "alamat tidak dikenal");
    }
    let token = random_hex(24);
    {
        let mut m = lock(&h.inner.handoff);
        m.retain(|_, (_, t)| t.elapsed() < HANDOFF_FOR);
        m.insert(token.clone(), (cookie, Instant::now()));
    }
    Json(serde_json::json!({ "url": format!("https://{host}:{port}/masuk-aman?h={token}") })).into_response()
}

fn sign_in_cookie(cookie: &str) -> Option<HeaderValue> {
    HeaderValue::from_str(&format!("{COOKIE}={cookie}; Path=/; Max-Age=31536000; HttpOnly; SameSite=Strict")).ok()
}

fn new_handoff(h: &WebHost, cookie: String) -> String {
    let token = random_hex(24);
    let mut m = lock(&h.inner.handoff);
    m.retain(|_, (_, t)| t.elapsed() < HANDOFF_FOR);
    m.insert(token.clone(), (cookie, Instant::now()));
    token
}

/// Lets a page on the IP address check whether the name address reaches this same computer.
async fn api_ping(State(h): State<WebHost>) -> Response {
    (
        [(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"), (header::CACHE_CONTROL, "no-store")],
        Json(serde_json::json!({ "app": "sapaku", "name": h.inner.local_label })),
    )
        .into_response()
}

/// From a page on the IP address: a one-time link that opens the same page by name, still
/// signed in, so the phone keeps working when the computer's IP address changes.
async fn api_move(State(h): State<WebHost>, headers: HeaderMap) -> Response {
    let Some((_, cookie)) = h.auth_cookie(&headers) else { return fail(StatusCode::UNAUTHORIZED, "belum masuk") };
    let Some(base) = h.local_base() else { return fail(StatusCode::SERVICE_UNAVAILABLE, "nama komputer belum aktif") };
    let token = new_handoff(&h, cookie);
    Json(serde_json::json!({ "url": format!("{base}/masuk?h={token}"), "name": format!("{}.local", h.inner.local_label) })).into_response()
}

/// Trade a one-time token for the sign-in cookie on this address (the name address).
async fn plain_enter(State(h): State<WebHost>, req: Request) -> Response {
    let token = req.uri().query().and_then(|q| q.split('&').find_map(|kv| kv.strip_prefix("h="))).unwrap_or("").to_string();
    let found = lock(&h.inner.handoff).remove(&token).filter(|(_, t)| t.elapsed() < HANDOFF_FOR);
    let mut res = (StatusCode::SEE_OTHER, [(header::LOCATION, "/")]).into_response();
    if let Some(v) = found.and_then(|(c, _)| sign_in_cookie(&c)) {
        res.headers_mut().insert(header::SET_COOKIE, v);
    }
    res
}

#[derive(Deserialize)]
struct RejoinReq {
    code: String,
}

async fn api_rejoin(State(h): State<WebHost>, Json(req): Json<RejoinReq>) -> Response {
    match h.rejoin(&req.code) {
        Ok((g, cookie)) => {
            let mut res = Json(MeView { id: g.id, name: g.name, host: h.host_name() }).into_response();
            if let Some(v) = sign_in_cookie(&cookie) {
                res.headers_mut().insert(header::SET_COOKIE, v);
            }
            res
        }
        Err(e) => fail(StatusCode::FORBIDDEN, format!("{e:#}")),
    }
}

/// On the HTTPS page: trade the one-time token for the same sign-in cookie, then open the app.
async fn secure_enter(State(h): State<WebHost>, req: Request) -> Response {
    let token = req.uri().query().and_then(|q| q.split('&').find_map(|kv| kv.strip_prefix("h="))).unwrap_or("").to_string();
    let found = lock(&h.inner.handoff).remove(&token).filter(|(_, t)| t.elapsed() < HANDOFF_FOR);
    let mut res = (StatusCode::SEE_OTHER, [(header::LOCATION, "/")]).into_response();
    if let (Some((cookie, _)), Some(_)) = (found, req.extensions().get::<tls::Secure>()) {
        // Not marked Secure: the plain page on the same address must keep the same cookie.
        if let Ok(v) = HeaderValue::from_str(&format!("{COOKIE}={cookie}; Path=/; Max-Age=31536000; HttpOnly; SameSite=Strict")) {
            res.headers_mut().insert(header::SET_COOKIE, v);
        }
    }
    res
}

async fn api_logout(State(h): State<WebHost>, headers: HeaderMap) -> Response {
    if let Some(g) = h.auth(&headers) {
        let _ = h.remove_guest(g.id).await;
    }
    let mut res = StatusCode::NO_CONTENT.into_response();
    res.headers_mut().insert(header::SET_COOKIE, HeaderValue::from_static("sapaku_guest=; Path=/; Max-Age=0"));
    res
}

#[derive(Deserialize)]
struct UploadQ {
    name: String,
}

/// Body is the raw file. Saved under the phone's folder, then offered to `peer`.
async fn api_upload(State(h): State<WebHost>, headers: HeaderMap, UrlPath(peer): UrlPath<Uuid>, Query(q): Query<UploadQ>, body: Body) -> Response {
    let Some(g) = h.auth(&headers) else { return fail(StatusCode::UNAUTHORIZED, "belum masuk") };
    let live = match h.live(&g).await {
        Ok(l) => l,
        Err(e) => return fail(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")),
    };
    let dir = h.guest_dir(g.id).join("outbox").join(Uuid::new_v4().simple().to_string());
    let name = Path::new(&q.name).file_name().and_then(|n| n.to_str()).filter(|n| !n.is_empty() && *n != "..").unwrap_or("file").to_string();
    let path = dir.join(&name);
    let res: Result<()> = async {
        tokio::fs::create_dir_all(&dir).await?;
        let mut f = tokio::fs::File::create(&path).await?;
        let mut stream = body.into_data_stream();
        while let Some(chunk) = stream.next().await {
            f.write_all(&chunk.context("unggahan terputus")?).await?;
        }
        f.flush().await?;
        Ok(())
    }
    .await;
    if let Err(e) = res {
        let _ = tokio::fs::remove_dir_all(&dir).await;
        return fail(StatusCode::BAD_REQUEST, format!("{e:#}"));
    }
    match live.node.offer_file(peer, path).await {
        Ok(t) => Json(t).into_response(),
        Err(e) => {
            let _ = tokio::fs::remove_dir_all(&dir).await;
            fail(StatusCode::BAD_GATEWAY, format!("{e:#}"))
        }
    }
}

fn content_type(name: &str) -> &'static str {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "pdf" => "application/pdf",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

#[derive(Deserialize)]
struct FileQ {
    dl: Option<u8>,
}

/// A file this phone received (or sent), streamed back to the browser.
async fn api_file(State(h): State<WebHost>, headers: HeaderMap, UrlPath(id): UrlPath<Uuid>, Query(q): Query<FileQ>) -> Response {
    let Some(g) = h.auth(&headers) else { return fail(StatusCode::UNAUTHORIZED, "belum masuk") };
    let Some(live) = h.inner.live.lock().await.get(&g.id).cloned() else { return fail(StatusCode::NOT_FOUND, "tidak ada") };
    let Some(t) = live.node.transfers().into_iter().find(|t| t.id == id) else { return fail(StatusCode::NOT_FOUND, "tidak ada") };
    if t.state != TransferState::Done && t.direction == chat_core::Direction::In {
        return fail(StatusCode::NOT_FOUND, "file belum selesai");
    }
    let Some(path) = t.path.map(PathBuf::from) else { return fail(StatusCode::NOT_FOUND, "tidak ada") };
    // Only files inside this phone's own folder.
    let root = h.guest_dir(g.id);
    let ok = match (std::fs::canonicalize(&path), std::fs::canonicalize(&root)) {
        (Ok(p), Ok(r)) => p.starts_with(r),
        _ => false,
    };
    if !ok {
        return fail(StatusCode::NOT_FOUND, "tidak ada");
    }
    let file = match tokio::fs::File::open(&path).await {
        Ok(f) => f,
        Err(_) => return fail(StatusCode::NOT_FOUND, "file sudah dihapus"),
    };
    let len = file.metadata().await.map(|m| m.len()).unwrap_or(0);
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file").to_string();
    let ascii: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || ".-_ ()".contains(c) { c } else { '_' }).collect();
    let enc: String = name.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    let disp = format!("{}; filename=\"{ascii}\"; filename*=UTF-8''{enc}", if q.dl == Some(1) { "attachment" } else { "inline" });
    let mut res = Body::from_stream(tokio_util::io::ReaderStream::new(file)).into_response();
    let hs = res.headers_mut();
    hs.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type(&name)));
    hs.insert(header::CONTENT_LENGTH, HeaderValue::from(len));
    if let Ok(v) = HeaderValue::from_str(&disp) {
        hs.insert(header::CONTENT_DISPOSITION, v);
    }
    hs.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=86400"));
    res
}

async fn api_ws(State(h): State<WebHost>, headers: HeaderMap, ws: WebSocketUpgrade) -> Response {
    // Same-origin pages only (a page on another site can't drive the phone's chat).
    if let (Some(origin), Some(host)) = (headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()), headers.get(header::HOST).and_then(|v| v.to_str().ok())) {
        let o = origin.trim_start_matches("http://").trim_start_matches("https://");
        if o != host {
            return fail(StatusCode::FORBIDDEN, "origin");
        }
    }
    let Some(g) = h.auth(&headers) else { return fail(StatusCode::UNAUTHORIZED, "belum masuk") };
    let live = match h.live(&g).await {
        Ok(l) => l,
        Err(e) => return fail(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")),
    };
    ws.on_upgrade(move |socket| client(h, g, live, socket))
}

#[derive(Deserialize)]
struct Req {
    #[serde(default)]
    re: Option<u64>,
    /// Minutes to add to UTC for the reader's local time (readable chat export).
    #[serde(default)]
    tz: Option<i32>,
    #[serde(default, rename = "replyTo")]
    reply_to: Option<Uuid>,
    #[serde(default)]
    all: Option<bool>,
    op: String,
    #[serde(default)]
    peer: Option<Uuid>,
    #[serde(default)]
    id: Option<Uuid>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    typing: Option<bool>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    limit: Option<usize>,
    #[serde(default)]
    group: Option<Uuid>,
    #[serde(default)]
    members: Option<Vec<Uuid>>,
}

async fn client(h: WebHost, g: GuestRec, live: Arc<Live>, socket: WebSocket) {
    live.clients.fetch_add(1, Ordering::Relaxed);
    *lock(&live.idle_since) = None;
    if std::mem::replace(&mut *lock(&live.away), false) {
        let _ = live.node.set_profile(g.name.clone(), Status::Online).await;
    }
    let mut events = live.events.subscribe();
    let (mut tx, mut rx) = socket.split();
    let init = serde_json::json!({
        "ev": "init",
        "me": live.node.profile(),
        "host": h.host_name(),
        "peers": live.node.peers(),
        "transfers": live.node.transfers(),
        "groups": live.node.groups().unwrap_or_default(),
    });
    let mut ok = tx.send(Message::Text(init.to_string().into())).await.is_ok();
    let mut ping = tokio::time::interval(Duration::from_secs(25));
    let mut check = tokio::time::interval(Duration::from_secs(3));
    while ok {
        tokio::select! {
            ev = events.recv() => match ev {
                Ok(s) => ok = tx.send(Message::Text(s.into())).await.is_ok(),
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    // Too far behind: let the page reload its state.
                    let resync = serde_json::json!({ "ev": "init", "me": live.node.profile(), "host": h.host_name(), "peers": live.node.peers(), "transfers": live.node.transfers(), "groups": live.node.groups().unwrap_or_default() });
                    ok = tx.send(Message::Text(resync.to_string().into())).await.is_ok();
                }
                Err(_) => ok = false,
            },
            msg = rx.next() => match msg {
                Some(Ok(Message::Text(t))) => {
                    let reply = handle(&h, &g, &live, &t).await;
                    if let Some(r) = reply {
                        ok = tx.send(Message::Text(r.to_string().into())).await.is_ok();
                    }
                }
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => ok = false,
                _ => {}
            },
            _ = ping.tick() => ok = tx.send(Message::Ping(Vec::new().into())).await.is_ok(),
            _ = check.tick() => {
                // Removed on the computer (or the web app was switched off): tell the page and close.
                let gone = !lock(&h.inner.guests).contains_key(&g.id) || h.port().is_none();
                if gone {
                    let _ = tx.send(Message::Text(r#"{"ev":"removed"}"#.into())).await;
                    let _ = tx.send(Message::Close(None)).await;
                    ok = false;
                }
            }
        }
    }
    if live.clients.fetch_sub(1, Ordering::Relaxed) == 1 {
        *lock(&live.idle_since) = Some(Instant::now());
    }
}

async fn handle(h: &WebHost, g: &GuestRec, live: &Live, text: &str) -> Option<serde_json::Value> {
    let req: Req = match serde_json::from_str(text) {
        Ok(r) => r,
        Err(e) => return Some(serde_json::json!({ "ok": false, "error": e.to_string() })),
    };
    let n = &live.node;
    let res: Result<serde_json::Value> = async {
        Ok(match req.op.as_str() {
            "ping" => serde_json::Value::Null,
            "history" => serde_json::to_value(n.history(req.peer, req.limit.unwrap_or(200).min(1000))?)?,
            "send" => {
                let text = req.text.unwrap_or_default();
                if text.trim().is_empty() {
                    bail!("pesan kosong");
                }
                match (req.group, req.peer) {
                    (Some(g), _) => serde_json::to_value(n.send_group(g, text, req.reply_to).await?)?,
                    (None, Some(p)) => serde_json::to_value(n.send_direct_reply(p, text, req.reply_to).await?)?,
                    (None, None) => serde_json::to_value(n.send_public_reply(text, req.reply_to).await?.0)?,
                }
            }
            "groups" => serde_json::to_value(n.groups()?)?,
            "groupHistory" => serde_json::to_value(n.group_history(req.id.context("id")?, req.limit.unwrap_or(200).min(1000))?)?,
            "groupCreate" => serde_json::to_value(n.create_group(req.name.unwrap_or_default(), req.members.unwrap_or_default()).await?)?,
            "groupUpdate" => serde_json::to_value(n.update_group(req.id.context("id")?, req.name, req.members).await?)?,
            "groupLeave" => serde_json::to_value(n.leave_group(req.id.context("id")?).await?)?,
            "read" => serde_json::to_value(n.mark_read(req.peer.context("peer")?).await?)?,
            "delete" => {
                n.delete_message(req.id.context("id")?, req.all.unwrap_or(false)).await?;
                serde_json::Value::Null
            }
            "clearChat" => serde_json::to_value(n.clear_chat(req.peer.context("peer")?)?)?,
            "forgetContact" => serde_json::to_value(n.forget_contact(req.peer.context("peer")?)?)?,
            "forgetOffline" => serde_json::to_value(n.forget_offline_contacts()?)?,
            "search" => serde_json::to_value(n.search(&req.text.unwrap_or_default())?)?,
            // Backup: `text` = scope ("all", "public", "direct:<id>", "group:<id>"), `all` = readable text.
            "exportChats" => {
                let (name, bytes) = n.export_file(&req.text.unwrap_or_else(|| "all".into()), req.all.unwrap_or(false), req.tz.unwrap_or(0))?;
                serde_json::json!({ "name": name, "data": String::from_utf8(bytes)? })
            }
            // `text` = the file's content; `all` = confirmed that it belongs to another account.
            "importChats" => serde_json::to_value(n.import_backup(req.text.unwrap_or_default().as_bytes(), req.all.unwrap_or(false))?)?,
            // Linked devices: show a code, join with a code, leave, list my other devices.
            "linkStart" => serde_json::to_value(n.start_link())?,
            "linkStop" => {
                n.stop_link();
                serde_json::Value::Null
            }
            "link" => {
                n.link_device(req.peer.context("peer")?, &req.text.unwrap_or_default()).await?;
                serde_json::to_value(n.profile())?
            }
            "unlink" => {
                n.unlink().await?;
                serde_json::to_value(n.profile())?
            }
            "ownDevices" => serde_json::to_value(n.own_devices())?,
            "message" => serde_json::to_value(n.message(req.id.context("id")?)?)?,
            "typing" => {
                n.send_typing(req.peer, req.typing.unwrap_or(false)).await;
                serde_json::Value::Null
            }
            "signal" => {
                n.send_signal(req.peer.context("peer")?, req.text.unwrap_or_default()).await?;
                serde_json::Value::Null
            }
            "accept" => {
                n.accept_file(req.id.context("id")?, None).await?;
                serde_json::Value::Null
            }
            "reject" => {
                n.reject_file(req.id.context("id")?).await?;
                serde_json::Value::Null
            }
            "cancel" => {
                n.cancel_transfer(req.id.context("id")?).await?;
                serde_json::Value::Null
            }
            "profile" => {
                let name = req.name.unwrap_or_default();
                let p = n.set_profile(name, Status::Online).await?;
                if let Some(rec) = lock(&h.inner.guests).get_mut(&g.id) {
                    rec.name = p.name.clone();
                }
                h.save_guests()?;
                serde_json::to_value(p)?
            }
            other => bail!("perintah tidak dikenal: {other}"),
        })
    }
    .await;
    let re = req.re?;
    Some(match res {
        Ok(data) => serde_json::json!({ "re": re, "ok": true, "data": data }),
        Err(e) => serde_json::json!({ "re": re, "ok": false, "error": format!("{e:#}") }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_addresses() {
        assert!(is_local("192.168.1.5".parse().unwrap()));
        assert!(is_local("10.0.0.2".parse().unwrap()));
        assert!(is_local("127.0.0.1".parse().unwrap()));
        assert!(is_local("::ffff:192.168.1.5".parse().unwrap()));
        assert!(is_local("fe80::1".parse().unwrap()));
        assert!(!is_local("8.8.8.8".parse().unwrap()));
        assert!(!is_local("2001:4860::1".parse().unwrap()));
    }

    #[test]
    fn codes_and_qr() {
        let c = new_code();
        assert_eq!(c.len(), 8);
        assert!(c.chars().all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit()));
        assert!(qr_svg("http://192.168.1.20:47710/?k=ABCDEFGH").unwrap().starts_with("<?xml"));
    }
}
