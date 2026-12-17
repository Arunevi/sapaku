//! The running chat node: identity, discovery, connections, chat and file transfer.

use crate::account::{self, Account, LinkOffer, SyncPayload, SyncPref};
use crate::proto::*;
use crate::secure::{self, SecureReader, SecureWriter};
use crate::store::{ChatMessage, ContactPref, Group, Store};
use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::{Notify, mpsc};
use uuid::Uuid;

const BEACON_EVERY: Duration = Duration::from_secs(5);
const OFFLINE_AFTER: Duration = Duration::from_secs(15);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const PROGRESS_EVERY: Duration = Duration::from_millis(150);
const RECONNECT_EVERY: Duration = Duration::from_secs(20);
/// A profile photo has to fit in one encrypted frame (64 KiB) with room to spare.
pub const MAX_PHOTO_BYTES: usize = 48 * 1024;
/// Most people in one group, and the longest group name.
pub const MAX_GROUP_MEMBERS: usize = 256;
const MAX_GROUP_NAME: usize = 60;
/// Largest call signaling message (an SDP offer with candidates is a few KB).
pub const MAX_SIGNAL_BYTES: usize = 32 * 1024;

pub struct NodeOptions {
    /// Where identity.json and history.sqlite live.
    pub data_dir: PathBuf,
    pub download_dir: PathBuf,
    /// Display name used the first time, before the user changes it.
    pub default_name: String,
    /// 0 picks a free port.
    pub tcp_port: u16,
    /// Turn UDP discovery on (off in tests).
    pub discovery: bool,
    pub discovery_port: u16,
}

impl NodeOptions {
    pub fn new(data_dir: impl Into<PathBuf>, download_dir: impl Into<PathBuf>, default_name: impl Into<String>) -> Self {
        Self {
            data_dir: data_dir.into(),
            download_dir: download_dir.into(),
            default_name: default_name.into(),
            tcp_port: DEFAULT_TCP_PORT,
            discovery: true,
            discovery_port: DISCOVERY_PORT,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct IdentityFile {
    id: Uuid,
    name: String,
    status: Status,
    private_key: String,
    public_key: String,
    /// The user typed this name themselves (not the device name we started with).
    /// Missing in files from before this field existed.
    #[serde(default)]
    named: Option<bool>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: Uuid,
    pub name: String,
    pub status: Status,
    pub fingerprint: String,
    pub tcp_port: u16,
    /// First run: the app should ask for a name before anything else.
    pub needs_name: bool,
    /// Profile photo as a data: URL, if set.
    pub photo: Option<String>,
    /// My account id (hex). Devices with the same id are the same person.
    pub account: String,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PeerView {
    pub id: Uuid,
    pub name: String,
    pub status: Status,
    pub ip: Option<String>,
    pub online: bool,
    pub fingerprint: Option<String>,
    /// Profile photo as a data: URL, if the contact has one.
    pub photo: Option<String>,
    /// The account (hex) this device belongs to, if it proved one. Same value = same person.
    pub account: Option<String>,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    In,
    Out,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TransferState {
    /// Incoming offer waiting for the user's answer.
    Offered,
    /// Outgoing offer waiting for the other person's answer.
    Waiting,
    Active,
    Done,
    Failed,
    Rejected,
    Cancelled,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TransferView {
    pub id: Uuid,
    pub peer: Uuid,
    pub name: String,
    pub size: u64,
    pub done_bytes: u64,
    pub direction: Direction,
    pub state: TransferState,
    pub path: Option<String>,
    pub error: Option<String>,
    /// Unix ms when the transfer was created (to place it in the chat timeline).
    pub ts: i64,
}

#[derive(Serialize, Clone, Debug)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Event {
    Peer(PeerView),
    Message(ChatMessage),
    #[serde(rename_all = "camelCase")]
    Delivered { msg_id: Uuid },
    Typing { peer: Uuid, room: Room, typing: bool },
    Transfer(TransferView),
    /// A known contact connected with a different key than before.
    KeyChanged { peer: Uuid, name: String },
    /// Call signaling from a contact (JSON text, see [`Node::send_signal`]).
    Signal { peer: Uuid, data: String },
    /// The other person opened these direct messages of mine.
    #[serde(rename_all = "camelCase")]
    Read { peer: Uuid, msg_ids: Vec<Uuid> },
    /// A message was removed for everyone by its sender.
    #[serde(rename_all = "camelCase")]
    Deleted { msg_id: Uuid },
    /// A group was made or changed (name, members), or I left it.
    Group(Group),
    /// Messages arrived from another device of my own account: reload what is on screen.
    #[serde(rename_all = "camelCase")]
    Synced { new_messages: usize },
    /// My account changed (joined or left a device family) or a linked device appeared.
    Account,
}

struct Peer {
    name: String,
    status: Status,
    addr: Option<SocketAddr>,
    pubkey: Option<[u8; 32]>,
    last_beacon: Option<Instant>,
    conn_gen: Option<u64>,
    online: bool,
    photo: Option<String>,
    /// What the current connection understands beyond plain chat (see [`Wire::Caps`]).
    caps: u16,
    account: Option<[u8; 32]>,
}

impl Peer {
    fn is_online(&self) -> bool {
        self.conn_gen.is_some() || self.last_beacon.is_some_and(|t| t.elapsed() < OFFLINE_AFTER)
    }
}

struct Transfer {
    view: TransferView,
    /// Source file (outgoing) or final file (incoming, once known).
    path: PathBuf,
    sha256: [u8; 32],
    cancel: Arc<AtomicBool>,
}

struct Inner {
    me: RwLock<(Uuid, String, Status)>,
    private_key: [u8; 32],
    public_key: [u8; 32],
    identity_path: PathBuf,
    /// Our own photo (JPEG bytes) and the cache of contacts' photos.
    photo: RwLock<Option<Vec<u8>>>,
    photo_path: PathBuf,
    photos_dir: PathBuf,
    named: AtomicBool,
    download_dir: RwLock<PathBuf>,
    tcp_port: AtomicU16,
    discovery_port: u16,
    peers: Mutex<HashMap<Uuid, Peer>>,
    conns: Mutex<HashMap<Uuid, (u64, SecureWriter)>>,
    next_gen: AtomicU64,
    transfers: Mutex<HashMap<Uuid, Transfer>>,
    store: Mutex<Store>,
    events: mpsc::UnboundedSender<Event>,
    beacon_now: Notify,
    udp: OnceLock<Arc<UdpSocket>>,
    /// Peers we are currently dialing, so discovery doesn't start duplicate attempts.
    dialing: Mutex<std::collections::HashSet<Uuid>>,
    /// Last unicast beacon reply per peer (rate limit).
    replied: Mutex<HashMap<Uuid, Instant>>,
    /// Background loops and connection readers, aborted by [`Node::stop`].
    tasks: Mutex<Vec<tokio::task::AbortHandle>>,
    stopped: AtomicBool,
    account: Mutex<Account>,
    /// A code I am showing so another device can join my account.
    link_offer: Mutex<Option<LinkOffer>>,
    /// I asked this device to let me join; the answer arrives here.
    link_wait: Mutex<Option<(Uuid, tokio::sync::oneshot::Sender<bool>)>>,
}

/// Cheap to clone handle to the running node.
#[derive(Clone)]
pub struct Node {
    inner: Arc<Inner>,
}

/// `data:image/jpeg;base64,...` for showing a photo in the UI.
fn photo_url(jpeg: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(23 + jpeg.len().div_ceil(3) * 4);
    out.push_str("data:image/jpeg;base64,");
    for c in jpeg.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

/// This computer's LAN IPv4 addresses (to show in settings so others can add us by IP).
pub fn local_ipv4s() -> Vec<String> {
    let mut v: Vec<String> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| !i.is_loopback())
        .filter_map(|i| match i.addr {
            if_addrs::IfAddr::V4(a) if !a.ip.is_link_local() => Some(a.ip.to_string()),
            _ => None,
        })
        .collect();
    v.sort();
    v.dedup();
    v
}

pub fn fingerprint(key: &[u8; 32]) -> String {
    let h = Sha256::digest(key);
    let hexs = hex::encode_upper(&h[..10]);
    hexs.as_bytes().chunks(4).map(|c| std::str::from_utf8(c).unwrap_or("")).collect::<Vec<_>>().join(" ")
}

/// Splits messages into groups that serialize to at most [`account::MAX_SYNC_CHUNK`] bytes each.
/// A single message that is still too big is dropped.
fn split_messages(msgs: Vec<crate::backup::BackupMessage>) -> Vec<Vec<crate::backup::BackupMessage>> {
    if msgs.is_empty() {
        return vec![];
    }
    let size = serde_json::to_vec(&msgs).map(|v| v.len()).unwrap_or(usize::MAX);
    if size <= account::MAX_SYNC_CHUNK {
        return vec![msgs];
    }
    if msgs.len() == 1 {
        return vec![];
    }
    let mut a = msgs;
    let b = a.split_off(a.len() / 2);
    let mut out = split_messages(a);
    out.extend(split_messages(b));
    out
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// `dir/name`, or `dir/name (1).ext` etc. if that already exists. Strips path parts from `name`.
fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let clean = Path::new(name).file_name().and_then(|n| n.to_str()).filter(|n| !n.is_empty() && *n != "..").unwrap_or("file");
    let p = dir.join(clean);
    if !p.exists() && !part_path(&p).exists() {
        return p;
    }
    let (stem, ext) = match clean.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (clean.to_string(), String::new()),
    };
    (1..).map(|i| dir.join(format!("{stem} ({i}){ext}"))).find(|p| !p.exists() && !part_path(p).exists()).unwrap()
}

fn part_path(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(".part");
    PathBuf::from(s)
}

async fn hash_file(path: &Path) -> Result<([u8; 32], u64)> {
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || -> Result<([u8; 32], u64)> {
        use std::io::Read;
        let mut f = std::fs::File::open(&path).with_context(|| format!("open {}", path.display()))?;
        let mut h = Sha256::new();
        let mut buf = vec![0u8; 1 << 20];
        let mut total = 0u64;
        loop {
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            h.update(&buf[..n]);
            total += n as u64;
        }
        Ok((h.finalize().into(), total))
    })
    .await?
}

impl Node {
    pub async fn start(opts: NodeOptions) -> Result<(Node, mpsc::UnboundedReceiver<Event>)> {
        std::fs::create_dir_all(&opts.data_dir)?;
        std::fs::create_dir_all(&opts.download_dir)?;
        let identity_path = opts.data_dir.join("identity.json");
        let ident: IdentityFile = match std::fs::read(&identity_path) {
            Ok(b) => serde_json::from_slice(&b).context("identity.json")?,
            Err(_) => {
                let (private, public) = secure::generate_keypair()?;
                let f = IdentityFile {
                    id: Uuid::new_v4(),
                    name: opts.default_name.clone(),
                    status: Status::Online,
                    private_key: hex::encode(private),
                    public_key: hex::encode(public),
                    named: Some(false),
                };
                std::fs::write(&identity_path, serde_json::to_vec_pretty(&f)?)?;
                f
            }
        };
        // Files from older versions: treat the name as chosen unless it is still the device name.
        let named = ident.named.unwrap_or(ident.name != opts.default_name);
        let photo_path = opts.data_dir.join("photo.jpg");
        let photos_dir = opts.data_dir.join("photos");
        let photo = std::fs::read(&photo_path).ok().filter(|b| !b.is_empty() && b.len() <= MAX_PHOTO_BYTES);
        let mut private_key = [0u8; 32];
        let mut public_key = [0u8; 32];
        hex::decode_to_slice(&ident.private_key, &mut private_key)?;
        hex::decode_to_slice(&ident.public_key, &mut public_key)?;

        let listener = match TcpListener::bind((Ipv4Addr::UNSPECIFIED, opts.tcp_port)).await {
            Ok(l) => l,
            // Port taken (e.g. a second copy on the same machine): use any free one.
            Err(_) if opts.tcp_port != 0 => TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).await?,
            Err(e) => return Err(e.into()),
        };
        let store = Store::open(&opts.data_dir.join("history.sqlite"))?;
        let (tx, rx) = mpsc::unbounded_channel();
        let node = Node {
            inner: Arc::new(Inner {
                me: RwLock::new((ident.id, ident.name, ident.status)),
                private_key,
                public_key,
                identity_path,
                photo: RwLock::new(photo),
                photo_path,
                photos_dir,
                named: AtomicBool::new(named),
                download_dir: RwLock::new(opts.download_dir),
                tcp_port: AtomicU16::new(listener.local_addr()?.port()),
                discovery_port: opts.discovery_port,
                peers: Mutex::new(HashMap::new()),
                conns: Mutex::new(HashMap::new()),
                next_gen: AtomicU64::new(1),
                transfers: Mutex::new(HashMap::new()),
                store: Mutex::new(store),
                events: tx,
                beacon_now: Notify::new(),
                udp: OnceLock::new(),
                dialing: Mutex::new(Default::default()),
                replied: Mutex::new(HashMap::new()),
                tasks: Mutex::new(Vec::new()),
                stopped: AtomicBool::new(false),
                account: Mutex::new(Account::load_or_create(&opts.data_dir)?),
                link_offer: Mutex::new(None),
                link_wait: Mutex::new(None),
            }),
        };
        let n = node.clone();
        node.bg(async move {
            loop {
                match listener.accept().await {
                    Ok((s, addr)) => {
                        let n = n.clone();
                        tokio::spawn(async move {
                            if let Err(e) = n.handle_incoming(s, addr).await {
                                tracing::debug!("incoming {addr}: {e:#}");
                            }
                        });
                    }
                    Err(e) => {
                        tracing::warn!("accept: {e}");
                        tokio::time::sleep(Duration::from_millis(200)).await;
                    }
                }
            }
        });
        if opts.discovery {
            if let Err(e) = node.start_discovery().await {
                tracing::warn!("discovery disabled: {e:#}");
            }
        }
        let n = node.clone();
        node.bg(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(2)).await;
                n.sweep();
            }
        });
        // Reconnect to contacts we've talked to before, even if broadcast/multicast is blocked
        // (common with Windows firewall on "Public" networks or Wi-Fi client isolation of multicast).
        let n = node.clone();
        node.bg(async move {
            tokio::time::sleep(Duration::from_secs(1)).await;
            loop {
                n.reconnect_known();
                tokio::time::sleep(RECONNECT_EVERY).await;
            }
        });
        Ok((node, rx))
    }

    /// Spawn a task that [`Node::stop`] aborts.
    fn bg(&self, fut: impl std::future::Future<Output = ()> + Send + 'static) {
        let h = tokio::spawn(fut);
        let mut tasks = lock(&self.inner.tasks);
        tasks.retain(|t| !t.is_finished());
        if self.inner.stopped.load(Ordering::Relaxed) {
            h.abort();
        } else {
            tasks.push(h.abort_handle());
        }
    }

    /// Say goodbye and stop every background task and connection, freeing the ports.
    /// The identity and history stay on disk; [`Node::start`] with the same data dir resumes.
    pub async fn stop(&self) {
        self.shutdown().await;
        self.inner.stopped.store(true, Ordering::Relaxed);
        for t in lock(&self.inner.tasks).drain(..) {
            t.abort();
        }
        for t in lock(&self.inner.transfers).values() {
            t.cancel.store(true, Ordering::Relaxed);
        }
    }

    fn emit(&self, e: Event) {
        let _ = self.inner.events.send(e);
    }

    // ---------- profile & peers ----------

    pub fn profile(&self) -> Profile {
        let (id, name, status) = self.inner.me.read().unwrap().clone();
        Profile {
            id,
            name,
            status,
            fingerprint: fingerprint(&self.inner.public_key),
            tcp_port: self.tcp_port(),
            needs_name: !self.inner.named.load(Ordering::Relaxed),
            photo: self.inner.photo.read().unwrap().as_deref().map(photo_url),
            account: hex::encode(self.my_account()),
        }
    }

    /// Set or remove (`None`) our profile photo and send it to everyone connected.
    /// The app shrinks the picture to a small JPEG first.
    pub async fn set_photo(&self, jpeg: Option<Vec<u8>>) -> Result<Profile> {
        let jpeg = jpeg.filter(|b| !b.is_empty());
        if let Some(b) = &jpeg {
            if b.len() > MAX_PHOTO_BYTES {
                bail!("foto terlalu besar");
            }
            if !b.starts_with(&[0xFF, 0xD8]) {
                bail!("foto harus berformat JPEG");
            }
            std::fs::write(&self.inner.photo_path, b)?;
        } else {
            let _ = std::fs::remove_file(&self.inner.photo_path);
        }
        *self.inner.photo.write().unwrap() = jpeg.clone();
        let bytes = encode(&Wire::Photo { jpeg: jpeg.unwrap_or_default() })?;
        let writers: Vec<SecureWriter> = lock(&self.inner.conns).values().map(|(_, w)| w.clone()).collect();
        for w in writers {
            let _ = w.send(&bytes).await;
        }
        Ok(self.profile())
    }

    fn cached_photo(&self, id: Uuid) -> Option<String> {
        std::fs::read(self.inner.photos_dir.join(format!("{id}.jpg"))).ok().filter(|b| !b.is_empty()).map(|b| photo_url(&b))
    }

    fn store_peer_photo(&self, id: Uuid, jpeg: &[u8]) {
        let path = self.inner.photos_dir.join(format!("{id}.jpg"));
        if jpeg.is_empty() {
            let _ = std::fs::remove_file(path);
        } else if jpeg.len() <= MAX_PHOTO_BYTES && jpeg.starts_with(&[0xFF, 0xD8]) {
            let _ = std::fs::create_dir_all(&self.inner.photos_dir);
            let _ = std::fs::write(path, jpeg);
        } else {
            return;
        }
        let url = (!jpeg.is_empty()).then(|| photo_url(jpeg));
        self.update_peer(id, |p| p.photo = url);
    }

    pub fn tcp_port(&self) -> u16 {
        self.inner.tcp_port.load(Ordering::Relaxed)
    }

    pub fn download_dir(&self) -> PathBuf {
        self.inner.download_dir.read().unwrap().clone()
    }

    pub fn set_download_dir(&self, dir: PathBuf) -> Result<()> {
        std::fs::create_dir_all(&dir)?;
        *self.inner.download_dir.write().unwrap() = dir;
        Ok(())
    }

    pub async fn set_profile(&self, name: String, status: Status) -> Result<Profile> {
        let name = name.trim().chars().take(48).collect::<String>();
        if name.is_empty() {
            bail!("nama tidak boleh kosong");
        }
        {
            let mut me = self.inner.me.write().unwrap();
            me.1 = name.clone();
            me.2 = status;
        }
        let mut f: IdentityFile = serde_json::from_slice(&std::fs::read(&self.inner.identity_path)?)?;
        f.name = name.clone();
        f.status = status;
        f.named = Some(true);
        self.inner.named.store(true, Ordering::Relaxed);
        std::fs::write(&self.inner.identity_path, serde_json::to_vec_pretty(&f)?)?;
        self.inner.beacon_now.notify_one();
        let writers: Vec<SecureWriter> = lock(&self.inner.conns).values().map(|(_, w)| w.clone()).collect();
        let bytes = encode(&Wire::Status { name, status })?;
        for w in writers {
            let _ = w.send(&bytes).await;
        }
        Ok(self.profile())
    }

    fn peer_view(id: Uuid, p: &Peer) -> PeerView {
        PeerView {
            id,
            name: p.name.clone(),
            status: p.status,
            ip: p.addr.map(|a| a.ip().to_string()),
            online: p.online,
            fingerprint: p.pubkey.as_ref().map(fingerprint),
            photo: p.photo.clone(),
            account: p.account.map(hex::encode),
        }
    }

    pub fn peers(&self) -> Vec<PeerView> {
        let mut v: Vec<PeerView> = lock(&self.inner.peers).iter().map(|(id, p)| Self::peer_view(*id, p)).collect();
        v.sort_by(|a, b| b.online.cmp(&a.online).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        v
    }

    /// Recompute online flags and emit changes.
    fn sweep(&self) {
        let mut changed = vec![];
        for (id, p) in lock(&self.inner.peers).iter_mut() {
            let on = p.is_online();
            if on != p.online {
                p.online = on;
                changed.push(Self::peer_view(*id, p));
            }
        }
        for v in changed {
            self.emit(Event::Peer(v));
        }
    }

    fn update_peer(&self, id: Uuid, f: impl FnOnce(&mut Peer)) {
        let known_account = lock(&self.inner.store).peer_account(id).ok().flatten();
        let view = {
            let mut peers = lock(&self.inner.peers);
            let p = peers.entry(id).or_insert_with(|| Peer {
                name: String::new(),
                status: Status::Online,
                addr: None,
                pubkey: None,
                last_beacon: None,
                conn_gen: None,
                online: false,
                photo: self.cached_photo(id),
                caps: 0,
                account: known_account,
            });
            let before = Self::peer_view(id, p);
            f(p);
            p.online = p.is_online();
            let after = Self::peer_view(id, p);
            (before != after).then_some(after)
        };
        if let Some(v) = view {
            self.emit(Event::Peer(v));
        }
    }

    // ---------- discovery ----------

    fn beacon(&self, bye: bool) -> Beacon {
        let (id, name, status) = self.inner.me.read().unwrap().clone();
        Beacon { magic: MAGIC, version: PROTO_VERSION, id, name, status, tcp_port: self.tcp_port(), pubkey: self.inner.public_key, bye }
    }

    async fn start_discovery(&self) -> Result<()> {
        use socket2::{Domain, Protocol, Socket, Type};
        let port = self.inner.discovery_port;
        let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
        s.set_reuse_address(true)?;
        #[cfg(all(unix, not(target_os = "solaris")))]
        s.set_reuse_port(true)?;
        s.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)).into())?;
        s.set_broadcast(true)?;
        s.set_multicast_loop_v4(true).ok();
        s.set_multicast_ttl_v4(1).ok();
        s.set_nonblocking(true)?;
        let sock = Arc::new(UdpSocket::from_std(s.into())?);
        let _ = self.inner.udp.set(sock.clone());

        let n = self.clone();
        let tx = sock.clone();
        self.bg(async move {
            let mut joined: std::collections::HashSet<Ipv4Addr> = Default::default();
            loop {
                n.announce(&tx, &mut joined, port).await;
                tokio::select! {
                    _ = tokio::time::sleep(BEACON_EVERY) => {}
                    _ = n.inner.beacon_now.notified() => {}
                }
            }
        });
        let n = self.clone();
        self.bg(async move {
            let mut buf = vec![0u8; 2048];
            loop {
                let Ok((len, src)) = sock.recv_from(&mut buf).await else {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                };
                if let Ok(b) = decode::<Beacon>(&buf[..len]) {
                    n.on_beacon(b, src).await;
                }
            }
        });
        Ok(())
    }

    /// Send our beacon out of every IPv4 interface: multicast (with the interface chosen
    /// explicitly) and the subnet's own broadcast address. A machine with VPN, Hyper-V, WSL
    /// or Docker adapters otherwise only announces on its default-route interface.
    async fn announce(&self, sock: &UdpSocket, joined: &mut std::collections::HashSet<Ipv4Addr>, port: u16) {
        let Ok(b) = encode(&self.beacon(false)) else { return };
        let ifaces: Vec<if_addrs::Ifv4Addr> = if_addrs::get_if_addrs()
            .unwrap_or_default()
            .into_iter()
            .filter(|i| !i.is_loopback())
            .filter_map(|i| match i.addr {
                if_addrs::IfAddr::V4(v4) if !v4.ip.is_link_local() => Some(v4),
                _ => None,
            })
            .collect();
        let sref = socket2::SockRef::from(sock);
        for i in &ifaces {
            if joined.insert(i.ip) {
                if let Err(e) = sref.join_multicast_v4(&MULTICAST_ADDR, &i.ip) {
                    tracing::debug!("join multicast on {}: {e}", i.ip);
                }
            }
            if sref.set_multicast_if_v4(&i.ip).is_ok() {
                let _ = sock.send_to(&b, (MULTICAST_ADDR, port)).await;
            }
            let bcast = i.broadcast.unwrap_or_else(|| {
                let ip = u32::from(i.ip);
                let mask = u32::from(i.netmask);
                Ipv4Addr::from(ip | !mask)
            });
            if bcast != i.ip {
                let _ = sock.send_to(&b, (bcast, port)).await;
            }
        }
        if ifaces.is_empty() {
            let _ = sock.send_to(&b, (MULTICAST_ADDR, port)).await;
        }
        let _ = sock.send_to(&b, (Ipv4Addr::BROADCAST, port)).await;
    }

    async fn on_beacon(&self, b: Beacon, src: SocketAddr) {
        if b.magic != MAGIC || b.version != PROTO_VERSION || b.id == self.inner.me.read().unwrap().0 {
            return;
        }
        let ip = src.ip();
        let connected = lock(&self.inner.conns).contains_key(&b.id);
        self.update_peer(b.id, |p| {
            p.name = b.name.chars().take(48).collect();
            p.status = b.status;
            p.addr = Some(SocketAddr::new(ip, b.tcp_port));
            if p.pubkey.is_none() {
                p.pubkey = Some(b.pubkey);
            }
            p.last_beacon = if b.bye { None } else { Some(Instant::now()) };
        });
        if b.bye || connected {
            return;
        }
        // Reply straight to the sender. Windows Firewall lets a unicast answer to a
        // broadcast/multicast through for a few seconds even when other inbound UDP is blocked,
        // so the other side learns about us right away.
        let reply = {
            let mut r = lock(&self.inner.replied);
            let due = r.get(&b.id).is_none_or(|t| t.elapsed() > Duration::from_secs(2));
            if due {
                r.insert(b.id, Instant::now());
            }
            due
        };
        if reply {
            if let (Some(sock), Ok(bytes)) = (self.inner.udp.get(), encode(&self.beacon(false))) {
                let _ = sock.send_to(&bytes, src).await;
            }
        }
        // Open the TCP connection now from whichever side can: once connected, both sides
        // see each other online even if one firewall drops the other's beacons.
        self.try_dial(b.id, SocketAddr::new(ip, b.tcp_port));
    }

    /// Background connection attempt; at most one at a time per peer.
    fn try_dial(&self, id: Uuid, addr: SocketAddr) {
        if lock(&self.inner.conns).contains_key(&id) || !lock(&self.inner.dialing).insert(id) {
            return;
        }
        let n = self.clone();
        tokio::spawn(async move {
            match n.dial(addr).await {
                Ok((got, _)) if got != id => tracing::debug!("{addr} is now {got}, expected {id}"),
                Ok(_) => {}
                Err(e) => tracing::debug!("dial {addr}: {e:#}"),
            }
            lock(&n.inner.dialing).remove(&id);
        });
    }

    fn reconnect_known(&self) {
        let known = match lock(&self.inner.store).known_addrs() {
            Ok(k) => k,
            Err(_) => return,
        };
        for (id, name, addr) in known {
            // Show remembered contacts (offline) in the list even before they're reachable.
            if !lock(&self.inner.peers).contains_key(&id) {
                self.update_peer(id, |p| {
                    p.name = name.clone();
                    p.addr = Some(addr);
                });
            }
            let addr = lock(&self.inner.peers).get(&id).and_then(|p| p.addr).unwrap_or(addr);
            self.try_dial(id, addr);
        }
        // Contacts that only came with an imported backup: listed by name, nothing to dial.
        let named = lock(&self.inner.store).imported_contacts().unwrap_or_default();
        for (id, name) in named {
            self.show_named_contact(id, name);
        }
    }

    fn show_named_contact(&self, id: Uuid, name: String) {
        if id != self.my_id() && !lock(&self.inner.peers).contains_key(&id) {
            self.update_peer(id, |p| p.name = name);
        }
    }

    // ---------- backup (export / import of chat history) ----------

    /// Chat history in `scope`, ready to be written to a `.sapaku` file.
    pub fn export_backup(&self, scope: &crate::backup::Scope) -> Result<crate::backup::Backup> {
        let p = self.profile();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
        lock(&self.inner.store).export((p.id, p.name), scope, now)
    }

    /// A finished file: its name and bytes. `txt` = readable text (`tz_min`: reader's UTC
    /// offset in minutes) instead of the importable `.sapaku`.
    pub fn export_file(&self, scope: &str, txt: bool, tz_min: i32) -> Result<(String, Vec<u8>)> {
        let sc = crate::backup::Scope::parse(scope)?;
        let b = self.export_backup(&sc)?;
        let title = b.chat_title(&sc);
        if txt {
            let t = b.to_text(tz_min, &format!("Chat Sapaku: {title}"));
            Ok((crate::backup::file_name(&title, b.exported_at, "txt"), t.into_bytes()))
        } else {
            Ok((crate::backup::file_name(&title, b.exported_at, "sapaku"), b.to_json()?))
        }
    }

    /// Merges a backup file into this device's history. The error `akun-lain:<name>` means
    /// the file belongs to another account; call again with `allow_other_owner` to confirm.
    pub fn import_backup(&self, bytes: &[u8], allow_other_owner: bool) -> Result<crate::backup::ImportReport> {
        let b = crate::backup::Backup::parse(bytes)?;
        let rep = lock(&self.inner.store).import(&b, self.my_id(), allow_other_owner)?;
        for c in &rep.added_contacts {
            self.show_named_contact(c.id, c.name.clone());
        }
        Ok(rep)
    }

    /// Tell others we're leaving. Call before the app exits.
    pub async fn shutdown(&self) {
        if let (Some(sock), Ok(b)) = (self.inner.udp.get(), encode(&self.beacon(true))) {
            let port = self.inner.discovery_port;
            let _ = sock.send_to(&b, (MULTICAST_ADDR, port)).await;
            let _ = sock.send_to(&b, (Ipv4Addr::BROADCAST, port)).await;
        }
        let writers: Vec<SecureWriter> = lock(&self.inner.conns).drain().map(|(_, (_, w))| w).collect();
        for w in writers {
            w.shutdown().await;
        }
    }

    // ---------- connections ----------

    fn hello(&self) -> Wire {
        let (id, name, status) = self.inner.me.read().unwrap().clone();
        Wire::Hello { id, name, status, version: PROTO_VERSION, tcp_port: self.tcp_port() }
    }

    async fn handle_incoming(&self, s: TcpStream, addr: SocketAddr) -> Result<()> {
        let mut ss = tokio::time::timeout(CONNECT_TIMEOUT, secure::handshake(s, &self.inner.private_key, false)).await??;
        let first: Wire = decode(&tokio::time::timeout(CONNECT_TIMEOUT, ss.reader.recv()).await??)?;
        match first {
            Wire::Hello { .. } => {
                ss.writer.send(&encode(&self.hello())?).await?;
                self.register(first, ss.remote_key, addr.ip(), ss.reader, ss.writer)?;
                Ok(())
            }
            Wire::FileStream { transfer_id } => self.serve_file(transfer_id, ss.remote_key, ss.writer).await,
            other => bail!("unexpected first message {other:?}"),
        }
    }

    /// Connect to an address directly (manual "add by IP"). Returns the peer's id.
    pub async fn connect_addr(&self, addr: SocketAddr) -> Result<Uuid> {
        let (id, _) = self.dial(addr).await?;
        Ok(id)
    }

    async fn dial(&self, addr: SocketAddr) -> Result<(Uuid, SecureWriter)> {
        let s = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(addr)).await.context("timeout")??;
        let mut ss = tokio::time::timeout(CONNECT_TIMEOUT, secure::handshake(s, &self.inner.private_key, true)).await??;
        ss.writer.send(&encode(&self.hello())?).await?;
        let hello: Wire = decode(&tokio::time::timeout(CONNECT_TIMEOUT, ss.reader.recv()).await??)?;
        let w = ss.writer.clone();
        let id = self.register(hello, ss.remote_key, addr.ip(), ss.reader, ss.writer)?;
        Ok((id, w))
    }

    fn register(&self, hello: Wire, remote_key: [u8; 32], ip: IpAddr, reader: SecureReader, writer: SecureWriter) -> Result<Uuid> {
        let Wire::Hello { id, name, status, version, tcp_port } = hello else { bail!("expected Hello") };
        if version != PROTO_VERSION {
            bail!("protocol version {version} not supported");
        }
        if id == self.inner.me.read().unwrap().0 {
            bail!("connected to myself");
        }
        let name: String = name.chars().take(48).collect();
        if lock(&self.inner.store).remember_key(id, &name, &remote_key)?.is_some() {
            self.emit(Event::KeyChanged { peer: id, name: name.clone() });
        }
        let _ = lock(&self.inner.store).remember_addr(id, SocketAddr::new(ip, tcp_port));
        let generation = self.inner.next_gen.fetch_add(1, Ordering::Relaxed);
        lock(&self.inner.conns).insert(id, (generation, writer.clone()));
        self.update_peer(id, |p| {
            p.name = name;
            p.status = status;
            p.addr = Some(SocketAddr::new(ip, tcp_port));
            p.pubkey = Some(remote_key);
            p.conn_gen = Some(generation);
            p.caps = 0;
        });
        if let Ok(bytes) = encode(&Wire::Caps { level: CAPS_LEVEL }) {
            let w = writer.clone();
            tokio::spawn(async move {
                let _ = w.send(&bytes).await;
            });
        }
        self.send_claim(&writer);
        // Our photo goes separately: Hello stays small, and older versions ignore it.
        if let Some(jpeg) = self.inner.photo.read().unwrap().clone() {
            if let Ok(bytes) = encode(&Wire::Photo { jpeg }) {
                let w = writer.clone();
                tokio::spawn(async move {
                    let _ = w.send(&bytes).await;
                });
            }
        }
        // Messages written (or removed) while this contact was away go out now. A short wait
        // lets their Caps arrive first, so replies keep their quote.
        {
            let n = self.clone();
            let w = writer.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(400)).await;
                let caps = lock(&n.inner.peers).get(&id).map(|p| p.caps).unwrap_or(0);
                let waiting = lock(&n.inner.store).undelivered_to(id).unwrap_or_default();
                for m in waiting {
                    let Ok(b) = encode(&chat_wire(&m, caps)) else { continue };
                    if w.send(&b).await.is_err() {
                        return;
                    }
                }
                // Groups they are in (so they know the group before its messages), then the
                // group messages they missed. Older versions just ignore both.
                let groups: Vec<Group> = lock(&n.inner.store)
                    .groups()
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|g| !g.left && g.members.contains(&id))
                    .collect();
                for g in groups {
                    let Ok(b) = encode(&group_wire(&g)) else { continue };
                    if w.send(&b).await.is_err() {
                        return;
                    }
                }
                let group_waiting = lock(&n.inner.store).group_outbox_for(id).unwrap_or_default();
                for m in group_waiting {
                    let Some(wire) = group_chat_wire(&m) else { continue };
                    let Ok(b) = encode(&wire) else { continue };
                    if w.send(&b).await.is_err() {
                        return;
                    }
                }
                n.flush_fanout(id, &w).await;
                let removed = lock(&n.inner.store).pending_deletes(id).unwrap_or_default();
                for msg_id in removed {
                    let Ok(b) = encode(&Wire::Delete { msg_id }) else { continue };
                    if w.send(&b).await.is_err() {
                        return;
                    }
                    let _ = lock(&n.inner.store).delete_sent(msg_id);
                }
            });
        }
        let n = self.clone();
        self.bg(async move { n.read_loop(id, generation, reader, writer).await });
        Ok(id)
    }

    async fn read_loop(&self, id: Uuid, generation: u64, mut reader: SecureReader, writer: SecureWriter) {
        loop {
            let msg = match reader.recv().await {
                Ok(b) => b,
                Err(_) => break,
            };
            match decode::<Wire>(&msg) {
                Ok(w) => {
                    if let Err(e) = self.dispatch(id, w, &writer).await {
                        tracing::debug!("dispatch from {id}: {e:#}");
                    }
                }
                Err(e) => tracing::debug!("bad message from {id}: {e}"),
            }
        }
        {
            let mut conns = lock(&self.inner.conns);
            if conns.get(&id).is_some_and(|(g, _)| *g == generation) {
                conns.remove(&id);
            }
        }
        self.update_peer(id, |p| {
            if p.conn_gen == Some(generation) {
                p.conn_gen = None;
            }
        });
    }

    async fn writer_for(&self, peer: Uuid) -> Result<SecureWriter> {
        if let Some((_, w)) = lock(&self.inner.conns).get(&peer) {
            return Ok(w.clone());
        }
        let addr = lock(&self.inner.peers).get(&peer).and_then(|p| p.addr).ok_or_else(|| anyhow!("alamat kontak tidak diketahui"))?;
        let (id, w) = self.dial(addr).await?;
        if id != peer {
            bail!("kontak di alamat itu sudah berganti");
        }
        Ok(w)
    }

    async fn send_to(&self, peer: Uuid, w: &Wire) -> Result<()> {
        let bytes = encode(w)?;
        let writer = self.writer_for(peer).await?;
        if writer.send(&bytes).await.is_ok() {
            return Ok(());
        }
        // Stale connection: drop it and try one fresh connection.
        lock(&self.inner.conns).remove(&peer);
        self.writer_for(peer).await?.send(&bytes).await
    }

    async fn dispatch(&self, from: Uuid, w: Wire, writer: &SecureWriter) -> Result<()> {
        match w {
            Wire::Chat { msg_id, ts, text, room } => self.receive_chat(from, msg_id, ts, text, room, None, writer).await?,
            Wire::Reply { msg_id, ts, text, room, reply_to } => self.receive_chat(from, msg_id, ts, text, room, Some(reply_to), writer).await?,
            Wire::Caps { level } => {
                if let Some(p) = lock(&self.inner.peers).get_mut(&from) {
                    p.caps = level;
                }
            }
            Wire::Read { msg_ids } => {
                let changed = lock(&self.inner.store).mark_read(&msg_ids, Some(from))?;
                if !changed.is_empty() {
                    self.emit(Event::Read { peer: from, msg_ids: changed });
                }
            }
            Wire::Delete { msg_id } => {
                let m = lock(&self.inner.store).get(msg_id)?;
                // Only the sender can remove a message for everyone.
                if let Some(m) = m.filter(|m| !m.mine && m.peer == from && !m.deleted) {
                    lock(&self.inner.store).mark_deleted(m.id, false)?;
                    self.emit(Event::Deleted { msg_id });
                }
            }
            Wire::AccountClaim { account, sig } => self.receive_claim(from, account, &sig),
            Wire::LinkRequest { proof } => self.receive_link_request(from, proof, writer).await?,
            Wire::LinkGrant { secret } => {
                let waiting = lock(&self.inner.link_wait).take();
                match waiting {
                    Some((to, tx)) if to == from => {
                        lock(&self.inner.account).adopt(secret)?;
                        self.announce_account().await;
                        self.emit(Event::Account);
                        let _ = tx.send(true);
                    }
                    other => *lock(&self.inner.link_wait) = other,
                }
            }
            Wire::LinkDeny => {
                let waiting = lock(&self.inner.link_wait).take();
                match waiting {
                    Some((to, tx)) if to == from => {
                        let _ = tx.send(false);
                    }
                    other => *lock(&self.inner.link_wait) = other,
                }
            }
            Wire::SyncBatch { data } => {
                // Only my own other devices may write into my history.
                if self.is_own_device(from) {
                    match self.apply_sync(&data) {
                        Ok(n) if n > 0 => self.emit(Event::Synced { new_messages: n }),
                        Ok(_) => {}
                        Err(e) => tracing::debug!("sync from {from}: {e:#}"),
                    }
                }
            }
            Wire::Ack { msg_id } => {
                let store = lock(&self.inner.store);
                store.fanout_done(msg_id, from)?;
                store.group_outbox_done(msg_id, from)?;
                store.mark_delivered(msg_id)?;
                drop(store);
                self.emit(Event::Delivered { msg_id });
            }
            Wire::GroupInfo { group_id, name, admin, members, rev } => {
                self.receive_group(from, Group { id: group_id, name, admin, members, rev, left: false })?;
            }
            Wire::GroupChat { group_id, msg_id, ts, text, reply_to } => {
                let ok = lock(&self.inner.store).group(group_id)?.is_some_and(|g| !g.left && g.members.contains(&from));
                // Not (or no longer) a group I share with them: no Ack, so it is not counted as delivered.
                if ok {
                    let m = ChatMessage {
                        id: msg_id,
                        peer: from,
                        room: Room::Group,
                        text: text.chars().take(20_000).collect(),
                        ts,
                        delivered: true,
                        reply_to,
                        group: Some(group_id),
                        ..Default::default()
                    };
                    if lock(&self.inner.store).insert(&m)? {
                        self.push_to_own(&m);
                        self.emit(Event::Message(m));
                    }
                    writer.send(&encode(&Wire::Ack { msg_id })?).await?;
                }
            }
            Wire::Typing { typing, room } => self.emit(Event::Typing { peer: from, room, typing }),
            Wire::Status { name, status } => self.update_peer(from, |p| {
                p.name = name.chars().take(48).collect();
                p.status = status;
            }),
            Wire::FileOffer { transfer_id, name, size, sha256 } => {
                let clean = Path::new(&name).file_name().and_then(|n| n.to_str()).unwrap_or("file").to_string();
                let view = TransferView {
                    id: transfer_id,
                    peer: from,
                    name: clean,
                    size,
                    done_bytes: 0,
                    direction: Direction::In,
                    state: TransferState::Offered,
                    path: None,
                    error: None,
                    ts: now_ms(),
                };
                lock(&self.inner.transfers).insert(transfer_id, Transfer { view: view.clone(), path: PathBuf::new(), sha256, cancel: Arc::default() });
                self.emit(Event::Transfer(view));
            }
            Wire::FileAccept { transfer_id } => self.set_state(transfer_id, from, Direction::Out, TransferState::Active, None),
            Wire::FileReject { transfer_id } => self.set_state(transfer_id, from, Direction::Out, TransferState::Rejected, None),
            Wire::FileCancel { transfer_id } => {
                if let Some(t) = lock(&self.inner.transfers).get(&transfer_id) {
                    t.cancel.store(true, Ordering::Relaxed);
                }
                for d in [Direction::In, Direction::Out] {
                    self.set_state(transfer_id, from, d, TransferState::Cancelled, Some("Dibatalkan oleh pengirim/penerima".into()));
                }
            }
            Wire::Photo { jpeg } => self.store_peer_photo(from, &jpeg),
            Wire::Signal { data } => {
                if data.len() <= MAX_SIGNAL_BYTES {
                    self.emit(Event::Signal { peer: from, data });
                }
            }
            Wire::Ping => writer.send(&encode(&Wire::Pong)?).await?,
            Wire::Pong | Wire::Hello { .. } | Wire::FileStream { .. } => {}
        }
        Ok(())
    }

    // ---------- chat ----------

    pub async fn send_direct(&self, peer: Uuid, text: String) -> Result<ChatMessage> {
        self.send_direct_reply(peer, text, None).await
    }

    /// Like [`send_direct`](Self::send_direct), optionally answering an earlier message.
    pub async fn send_direct_reply(&self, peer: Uuid, text: String, reply_to: Option<Uuid>) -> Result<ChatMessage> {
        let text = clean_text(text)?;
        let m = ChatMessage { id: Uuid::new_v4(), peer, room: Room::Direct, mine: true, text, ts: now_ms(), reply_to, ..Default::default() };
        lock(&self.inner.store).insert(&m)?;
        // Not reachable now: the message stays waiting and goes out on the next connection.
        if let Err(e) = self.send_to(peer, &chat_wire(&m, self.caps_of(peer))).await {
            tracing::debug!("send to {peer} later: {e:#}");
        }
        self.fanout_direct(peer, &m).await;
        self.push_to_own(&m);
        Ok(m)
    }

    /// Sends to everyone online. Returns the stored message and how many people got it.
    pub async fn send_public(&self, text: String) -> Result<(ChatMessage, usize)> {
        self.send_public_reply(text, None).await
    }

    pub async fn send_public_reply(&self, text: String, reply_to: Option<Uuid>) -> Result<(ChatMessage, usize)> {
        let text = clean_text(text)?;
        let me = self.inner.me.read().unwrap().0;
        let m = ChatMessage { id: Uuid::new_v4(), peer: me, room: Room::Public, mine: true, text, ts: now_ms(), reply_to, ..Default::default() };
        lock(&self.inner.store).insert(&m)?;
        let targets: Vec<(Uuid, u16)> = lock(&self.inner.peers).iter().filter(|(_, p)| p.online).map(|(id, p)| (*id, p.caps)).collect();
        let sends = targets.iter().map(|(id, caps)| {
            let w = chat_wire(&m, *caps);
            async move { self.send_to(*id, &w).await }
        });
        let ok = futures_join_all(sends).await.into_iter().filter(|r| r.is_ok()).count();
        self.push_to_own(&m);
        Ok((m, ok))
    }

    fn caps_of(&self, peer: Uuid) -> u16 {
        lock(&self.inner.peers).get(&peer).map(|p| p.caps).unwrap_or(0)
    }

    #[allow(clippy::too_many_arguments)]
    async fn receive_chat(&self, from: Uuid, msg_id: Uuid, ts: i64, text: String, room: Room, reply_to: Option<Uuid>, writer: &SecureWriter) -> Result<()> {
        let m = ChatMessage { id: msg_id, peer: from, room, text: text.chars().take(20_000).collect(), ts, delivered: true, reply_to, ..Default::default() };
        // A message sent again after a reconnect is only confirmed, not shown twice.
        if lock(&self.inner.store).insert(&m)? {
            self.emit(Event::Typing { peer: from, room, typing: false });
            self.push_to_own(&m);
            self.emit(Event::Message(m));
        }
        writer.send(&encode(&Wire::Ack { msg_id })?).await?;
        Ok(())
    }

    /// The direct chat with `peer` is open on screen: tell them their messages were read.
    /// Only over a connection that is already up; otherwise next time the chat is opened.
    pub async fn mark_read(&self, peer: Uuid) -> Result<usize> {
        let mut total = self.mark_read_one(peer).await?;
        for s in self.siblings_of(peer) {
            total += self.mark_read_one(s).await.unwrap_or(0);
        }
        Ok(total)
    }

    async fn mark_read_one(&self, peer: Uuid) -> Result<usize> {
        let ids = lock(&self.inner.store).unread_from(peer)?;
        if ids.is_empty() {
            return Ok(0);
        }
        let Some(w) = lock(&self.inner.conns).get(&peer).map(|(_, w)| w.clone()) else { return Ok(0) };
        w.send(&encode(&Wire::Read { msg_ids: ids.clone() })?).await?;
        Ok(lock(&self.inner.store).mark_read(&ids, None)?.len())
    }

    /// Removes a message. `for_everyone` (only my own messages): the text is gone on every
    /// device that got it (a direct contact who is away gets it when they come back);
    /// otherwise only from this device.
    pub async fn delete_message(&self, msg_id: Uuid, for_everyone: bool) -> Result<()> {
        let m = lock(&self.inner.store).get(msg_id)?.context("pesan tidak ditemukan")?;
        if !for_everyone {
            lock(&self.inner.store).remove(msg_id)?;
            return Ok(());
        }
        if !m.mine {
            bail!("hanya pesan sendiri yang bisa dihapus untuk semua");
        }
        if m.deleted {
            return Ok(());
        }
        let wire = Wire::Delete { msg_id };
        match m.room {
            Room::Direct => {
                // Never delivered: nothing to take back, it just won't go out.
                let pending = m.delivered;
                lock(&self.inner.store).mark_deleted(msg_id, pending)?;
                if pending && self.send_to(m.peer, &wire).await.is_ok() {
                    lock(&self.inner.store).delete_sent(msg_id)?;
                }
            }
            Room::Public => {
                lock(&self.inner.store).mark_deleted(msg_id, false)?;
                let targets: Vec<Uuid> = lock(&self.inner.peers).iter().filter(|(_, p)| p.online).map(|(id, _)| *id).collect();
                futures_join_all(targets.iter().map(|id| self.send_to(*id, &wire))).await;
            }
            Room::Group => {
                // Members who never got it simply won't (the outbox skips removed messages).
                lock(&self.inner.store).mark_deleted(msg_id, false)?;
                let members = m.group.and_then(|g| lock(&self.inner.store).group(g).ok().flatten()).map(|g| g.members).unwrap_or_default();
                let targets = self.online_among(&members);
                futures_join_all(targets.iter().map(|id| self.send_to(*id, &wire))).await;
            }
        }
        self.emit(Event::Deleted { msg_id });
        let removed = lock(&self.inner.store).get(msg_id);
        if let Ok(Some(m)) = removed {
            self.push_to_own(&m);
        }
        Ok(())
    }

    /// Empties a direct chat on this device (all devices of that person). Nothing is sent.
    pub fn clear_chat(&self, peer: Uuid) -> Result<usize> {
        let mut ids = vec![peer];
        ids.extend(self.siblings_of(peer));
        lock(&self.inner.store).clear_direct(&ids)
    }

    /// Forgets a contact on this device: chat, key, nickname. Only for contacts that are
    /// away (an online one would just come back) and not my own devices.
    pub fn forget_contact(&self, peer: Uuid) -> Result<usize> {
        let mut ids = vec![peer];
        ids.extend(self.siblings_of(peer));
        for id in &ids {
            if self.is_own_device(*id) {
                bail!("ini perangkatmu sendiri; lepas tautan lewat menu Akun");
            }
            if lock(&self.inner.peers).get(id).is_some_and(|p| p.online) {
                bail!("kontak sedang online; kosongkan chat saja, atau hapus setelah dia offline");
            }
        }
        for id in &ids {
            lock(&self.inner.store).forget_peer(*id)?;
            lock(&self.inner.peers).remove(id);
        }
        Ok(ids.len())
    }

    /// Forgets every contact that is away right now (except my own devices). Returns how many.
    pub fn forget_offline_contacts(&self) -> Result<usize> {
        let away: Vec<Uuid> = lock(&self.inner.peers).iter().filter(|(_, p)| !p.online).map(|(id, _)| *id).collect();
        let mut n = 0;
        for id in away {
            if self.is_own_device(id) {
                continue;
            }
            lock(&self.inner.store).forget_peer(id)?;
            lock(&self.inner.peers).remove(&id);
            n += 1;
        }
        Ok(n)
    }

    // ---------- accounts: several devices, one person ----------

    fn my_account(&self) -> [u8; 32] {
        lock(&self.inner.account).id()
    }

    fn send_claim(&self, w: &SecureWriter) {
        let sig = lock(&self.inner.account).claim(self.my_id(), &self.inner.public_key);
        if let Ok(b) = encode(&Wire::AccountClaim { account: self.my_account(), sig }) {
            let w = w.clone();
            tokio::spawn(async move {
                let _ = w.send(&b).await;
            });
        }
    }

    /// After my account changed: tell everyone connected which account I belong to now.
    async fn announce_account(&self) {
        let writers: Vec<SecureWriter> = lock(&self.inner.conns).values().map(|(_, w)| w.clone()).collect();
        for w in writers {
            self.send_claim(&w);
        }
    }

    fn receive_claim(&self, from: Uuid, account: [u8; 32], sig: &[u8]) {
        let Some(key) = lock(&self.inner.peers).get(&from).and_then(|p| p.pubkey) else { return };
        if !account::verify_claim(&account, sig, from, &key) {
            return;
        }
        let _ = lock(&self.inner.store).set_peer_account(from, &account);
        self.update_peer(from, |p| p.account = Some(account));
        if account == self.my_account() {
            self.emit(Event::Account);
            let n = self.clone();
            tokio::spawn(async move { n.sync_to(from).await });
        } else {
            let n = self.clone();
            tokio::spawn(async move {
                if let Ok(w) = n.writer_for(from).await {
                    n.flush_fanout(from, &w).await;
                }
            });
        }
    }

    /// My other devices (same account), known from their signed claims.
    pub fn own_devices(&self) -> Vec<Uuid> {
        let me = self.my_account();
        let me_id = self.my_id();
        lock(&self.inner.store).peers_of_account(&me).unwrap_or_default().into_iter().filter(|i| *i != me_id).collect()
    }

    fn is_own_device(&self, id: Uuid) -> bool {
        lock(&self.inner.store).peer_account(id).ok().flatten() == Some(self.my_account())
    }

    /// The other devices of the person behind `peer` (not mine).
    fn siblings_of(&self, peer: Uuid) -> Vec<Uuid> {
        let mine = self.my_account();
        let st = lock(&self.inner.store);
        match st.peer_account(peer) {
            Ok(Some(a)) if a != mine => st.peers_of_account(&a).unwrap_or_default().into_iter().filter(|i| *i != peer).collect(),
            _ => vec![],
        }
    }

    /// A message to one device of a person also goes to their other devices; the ones that
    /// are away get it when they connect.
    async fn fanout_direct(&self, peer: Uuid, m: &ChatMessage) {
        for s in self.siblings_of(peer) {
            let online = lock(&self.inner.peers).get(&s).is_some_and(|p| p.online);
            if online && self.send_to(s, &chat_wire(m, self.caps_of(s))).await.is_ok() {
                continue;
            }
            let _ = lock(&self.inner.store).fanout_add(m.id, s);
        }
    }

    async fn flush_fanout(&self, id: Uuid, w: &SecureWriter) {
        let waiting = lock(&self.inner.store).fanout_for(id).unwrap_or_default();
        for m in waiting {
            let Ok(b) = encode(&chat_wire(&m, self.caps_of(id))) else { continue };
            if w.send(&b).await.is_err() {
                return;
            }
        }
    }

    /// Shows a code on this device. Another device types it to join this account.
    pub fn start_link(&self) -> String {
        let o = LinkOffer::new();
        let code = o.code.clone();
        *lock(&self.inner.link_offer) = Some(o);
        code
    }

    pub fn stop_link(&self) {
        *lock(&self.inner.link_offer) = None;
    }

    async fn receive_link_request(&self, from: Uuid, proof: [u8; 32], writer: &SecureWriter) -> Result<()> {
        let guest_key = lock(&self.inner.peers).get(&from).and_then(|p| p.pubkey);
        let ok = {
            let mut o = lock(&self.inner.link_offer);
            match (o.as_mut(), guest_key) {
                (Some(offer), Some(gk)) if offer.valid() => {
                    if account::link_proof(&offer.code, &self.inner.public_key, &gk) == proof {
                        *o = None;
                        true
                    } else {
                        offer.tries += 1;
                        false
                    }
                }
                _ => false,
            }
        };
        if ok {
            let secret = lock(&self.inner.account).secret();
            writer.send(&encode(&Wire::LinkGrant { secret })?).await?;
            self.emit(Event::Account);
        } else {
            writer.send(&encode(&Wire::LinkDeny)?).await?;
        }
        Ok(())
    }

    /// Join the account of the device `host` by typing the code it shows. From now on the
    /// two devices are one person and copy their chats to each other.
    pub async fn link_device(&self, host: Uuid, code: &str) -> Result<()> {
        let code: String = code.chars().filter(|c| c.is_ascii_digit()).collect();
        if code.len() != 6 {
            bail!("kode harus 6 angka");
        }
        let host_key = lock(&self.inner.peers).get(&host).and_then(|p| p.pubkey).context("perangkat itu belum terhubung")?;
        let (tx, rx) = tokio::sync::oneshot::channel();
        *lock(&self.inner.link_wait) = Some((host, tx));
        let proof = account::link_proof(&code, &host_key, &self.inner.public_key);
        if let Err(e) = self.send_to(host, &Wire::LinkRequest { proof }).await {
            *lock(&self.inner.link_wait) = None;
            return Err(e);
        }
        let res = tokio::time::timeout(Duration::from_secs(10), rx).await;
        *lock(&self.inner.link_wait) = None;
        match res {
            Ok(Ok(true)) => Ok(()),
            Ok(Ok(false)) => bail!("kode salah atau sudah kedaluwarsa"),
            _ => bail!("tidak ada jawaban dari perangkat itu"),
        }
    }

    /// The account key, for a phone node that runs inside this app (Sapaku Web) to join it.
    pub fn account_secret(&self) -> [u8; 32] {
        lock(&self.inner.account).secret()
    }

    /// Join the account with this key (no code: the caller already proved the right to).
    pub async fn adopt_account(&self, secret: [u8; 32]) -> Result<()> {
        if lock(&self.inner.account).secret() == secret {
            return Ok(());
        }
        lock(&self.inner.account).adopt(secret)?;
        self.announce_account().await;
        self.emit(Event::Account);
        Ok(())
    }

    /// Leave the account: this device becomes a separate person again. Chats already copied stay.
    pub async fn unlink(&self) -> Result<()> {
        lock(&self.inner.account).reset()?;
        self.announce_account().await;
        self.emit(Event::Account);
        Ok(())
    }

    /// Copies chats to another device of mine: everything new since the last time.
    async fn sync_to(&self, to: Uuid) {
        if let Err(e) = self.try_sync_to(to).await {
            tracing::debug!("sync to {to}: {e:#}");
        }
    }

    async fn try_sync_to(&self, to: Uuid) -> Result<()> {
        const WINDOW_MS: i64 = 7 * 24 * 3600 * 1000;
        let started = now_ms();
        let (me, name) = {
            let m = self.inner.me.read().unwrap();
            (m.0, m.1.clone())
        };
        let (mut backup, prefs, last) = {
            let st = lock(&self.inner.store);
            let last = st.last_sync(to)?;
            let since = if last == 0 { 0 } else { last - WINDOW_MS };
            let b = st.export_since((me, name.clone()), &crate::backup::Scope::All, started, since)?;
            let prefs: Vec<SyncPref> =
                st.prefs()?.into_iter().map(|p| SyncPref { key: p.key, nick: p.nick, star: p.star, mute: p.mute }).collect();
            (b, prefs, last)
        };
        let _ = last;
        let named = self.inner.named.load(Ordering::Relaxed).then_some(name);
        // The chat between these two devices themselves stays out.
        backup.messages.retain(|m| !(m.room == "direct" && m.peer == to));
        let messages = std::mem::take(&mut backup.messages);
        let mut chunks = vec![SyncPayload { backup: Some(backup), prefs, name: named }];
        for c in split_messages(messages) {
            let mut b = chunks[0].backup.clone().unwrap();
            b.contacts.clear();
            b.groups.clear();
            b.messages = c;
            chunks.push(SyncPayload { backup: Some(b), ..Default::default() });
        }
        for c in chunks {
            let data = serde_json::to_vec(&c)?;
            if data.len() > account::MAX_SYNC_CHUNK + 8 * 1024 {
                continue;
            }
            self.send_to(to, &Wire::SyncBatch { data }).await?;
        }
        lock(&self.inner.store).set_last_sync(to, started)?;
        Ok(())
    }

    /// Hand a new or changed message to my other devices that are online right now.
    fn push_to_own(&self, m: &ChatMessage) {
        let targets: Vec<Uuid> = self.own_devices().into_iter().filter(|d| lock(&self.inner.peers).get(d).is_some_and(|p| p.online)).collect();
        if targets.is_empty() {
            return;
        }
        let (me, name) = {
            let x = self.inner.me.read().unwrap();
            (x.0, x.1.clone())
        };
        let m = m.clone();
        let n = self.clone();
        tokio::spawn(async move {
            for to in targets {
                if m.room == Room::Direct && m.peer == to {
                    continue;
                }
                let b = lock(&n.inner.store).backup_of((me, name.clone()), &crate::backup::Scope::All, vec![m.clone()], now_ms(), false);
                let Ok(b) = b else { continue };
                let Ok(data) = serde_json::to_vec(&SyncPayload { backup: Some(b), ..Default::default() }) else { continue };
                if data.len() <= 60 * 1024 {
                    let _ = n.send_to(to, &Wire::SyncBatch { data }).await;
                }
            }
        });
    }

    /// Merges a chunk from another device of mine. Returns how many messages were new.
    fn apply_sync(&self, data: &[u8]) -> Result<usize> {
        let p: SyncPayload = serde_json::from_slice(data)?;
        let me = self.my_id();
        let store = lock(&self.inner.store);
        let mut new = 0;
        if let Some(b) = &p.backup {
            // Groups first: they follow the account, so this device joins them too.
            for g in &b.groups {
                let old = store.group(g.id)?;
                if old.as_ref().is_some_and(|o| o.rev >= g.rev) {
                    continue;
                }
                let origin = b.owner.id;
                let mut members = g.members.clone();
                if members.contains(&origin) && !members.contains(&me) {
                    members.push(me);
                }
                let admin = if g.admin == origin { me } else { g.admin };
                let left = old.as_ref().is_some_and(|o| o.left);
                store.save_group(&Group { id: g.id, name: g.name.chars().take(MAX_GROUP_NAME).collect(), admin, members, rev: g.rev, left })?;
                if let Some(g) = store.group(g.id)? {
                    let _ = self.inner.events.send(Event::Group(g));
                }
            }
            new = store.import(b, me, true)?.new_messages;
        }
        for pf in &p.prefs {
            if store.pref(&pf.key)?.nick.is_none() && !store.pref(&pf.key)?.star && !store.pref(&pf.key)?.mute {
                store.set_pref(&ContactPref { key: pf.key.clone(), nick: pf.nick.clone(), star: pf.star, mute: pf.mute })?;
            }
        }
        Ok(new)
    }

    // ---------- groups ----------

    fn my_id(&self) -> Uuid {
        self.inner.me.read().unwrap().0
    }

    /// Of `ids`, the people (not me) with a live connection or a recent beacon.
    fn online_among(&self, ids: &[Uuid]) -> Vec<Uuid> {
        let me = self.my_id();
        let peers = lock(&self.inner.peers);
        ids.iter().filter(|id| **id != me && peers.get(id).is_some_and(|p| p.online)).copied().collect()
    }

    pub fn groups(&self) -> Result<Vec<Group>> {
        lock(&self.inner.store).groups()
    }

    pub fn group(&self, id: Uuid) -> Result<Option<Group>> {
        lock(&self.inner.store).group(id)
    }

    /// Makes a group with me and `members`. Everyone online hears about it now; the others
    /// when they next connect.
    pub async fn create_group(&self, name: String, members: Vec<Uuid>) -> Result<Group> {
        let me = self.my_id();
        let name = clean_group_name(&name)?;
        let mut all = vec![me];
        for m in members {
            if !all.contains(&m) {
                all.push(m);
            }
        }
        if all.len() < 2 {
            bail!("pilih minimal satu orang");
        }
        if all.len() > MAX_GROUP_MEMBERS {
            bail!("grup paling banyak {MAX_GROUP_MEMBERS} orang");
        }
        let g = Group { id: Uuid::new_v4(), name, admin: me, members: all, rev: now_ms(), left: false };
        lock(&self.inner.store).save_group(&g)?;
        self.emit(Event::Group(g.clone()));
        self.announce_group(&g, &[]).await;
        Ok(g)
    }

    /// Renames a group and/or sets its members. Anyone in the group can rename it and add
    /// people; only the one who made it can remove others.
    pub async fn update_group(&self, id: Uuid, name: Option<String>, members: Option<Vec<Uuid>>) -> Result<Group> {
        let me = self.my_id();
        let old = lock(&self.inner.store).group(id)?.context("grup tidak ditemukan")?;
        if old.left || !old.members.contains(&me) {
            bail!("kamu sudah tidak ada di grup ini");
        }
        let mut g = old.clone();
        if let Some(n) = name {
            g.name = clean_group_name(&n)?;
        }
        if let Some(list) = members {
            let mut all = vec![];
            for m in std::iter::once(me).chain(list) {
                if !all.contains(&m) {
                    all.push(m);
                }
            }
            if all.len() > MAX_GROUP_MEMBERS {
                bail!("grup paling banyak {MAX_GROUP_MEMBERS} orang");
            }
            if me != old.admin && old.members.iter().any(|m| !all.contains(m)) {
                bail!("hanya pembuat grup yang bisa mengeluarkan orang");
            }
            g.members = all;
        }
        if g == old {
            return Ok(g);
        }
        g.rev = now_ms().max(old.rev + 1);
        lock(&self.inner.store).save_group(&g)?;
        self.emit(Event::Group(g.clone()));
        // People who were removed also hear it, so their copy shows they are out.
        let removed: Vec<Uuid> = old.members.iter().filter(|m| !g.members.contains(m)).copied().collect();
        self.announce_group(&g, &removed).await;
        Ok(g)
    }

    /// Leaves a group. Its history stays on this device.
    pub async fn leave_group(&self, id: Uuid) -> Result<Group> {
        let me = self.my_id();
        let old = lock(&self.inner.store).group(id)?.context("grup tidak ditemukan")?;
        if old.left {
            return Ok(old);
        }
        let mut g = old.clone();
        g.members.retain(|m| *m != me);
        g.rev = now_ms().max(old.rev + 1);
        // The others get the new member list; I keep it too, marked as left.
        self.announce_group(&g, &[]).await;
        g.left = true;
        lock(&self.inner.store).save_group(&g)?;
        self.emit(Event::Group(g.clone()));
        Ok(g)
    }

    async fn announce_group(&self, g: &Group, also: &[Uuid]) {
        let wire = group_wire(g);
        let mut targets = self.online_among(&g.members);
        targets.extend(self.online_among(also));
        futures_join_all(targets.iter().map(|id| self.send_to(*id, &wire))).await;
    }

    /// A group snapshot from `from`. Only members can change a group, a newer `rev` wins,
    /// and only the admin may remove someone other than themselves.
    fn receive_group(&self, from: Uuid, mut g: Group) -> Result<()> {
        let me = self.my_id();
        g.name = g.name.trim().chars().take(MAX_GROUP_NAME).collect();
        if g.name.is_empty() || g.members.len() > MAX_GROUP_MEMBERS {
            return Ok(());
        }
        let mut seen = std::collections::HashSet::new();
        g.members.retain(|m| seen.insert(*m));
        let old = lock(&self.inner.store).group(g.id)?;
        match &old {
            None => {
                // A new group: it has to include me and come from one of its members.
                if !g.members.contains(&me) || !(g.members.contains(&from) || g.admin == from) {
                    return Ok(());
                }
            }
            Some(o) => {
                if g.rev <= o.rev || !o.members.contains(&from) || g.admin != o.admin {
                    return Ok(());
                }
                let removed_others = o.members.iter().any(|m| *m != from && !g.members.contains(m));
                if removed_others && from != o.admin {
                    return Ok(());
                }
            }
        }
        g.left = !g.members.contains(&me);
        if g.left && old.as_ref().is_none_or(|o| o.left) {
            return Ok(());
        }
        lock(&self.inner.store).save_group(&g)?;
        self.emit(Event::Group(g));
        Ok(())
    }

    /// Writes in a group. Members who are online get it now, the rest when they next connect.
    pub async fn send_group(&self, id: Uuid, text: String, reply_to: Option<Uuid>) -> Result<ChatMessage> {
        let me = self.my_id();
        let g = lock(&self.inner.store).group(id)?.context("grup tidak ditemukan")?;
        if g.left || !g.members.contains(&me) {
            bail!("kamu sudah tidak ada di grup ini");
        }
        let text = clean_text(text)?;
        let m = ChatMessage { id: Uuid::new_v4(), peer: me, room: Room::Group, mine: true, text, ts: now_ms(), reply_to, group: Some(id), ..Default::default() };
        let others: Vec<Uuid> = g.members.iter().filter(|x| **x != me).copied().collect();
        {
            let store = lock(&self.inner.store);
            store.insert(&m)?;
            store.group_outbox_add(m.id, &others)?;
        }
        if let Some(wire) = group_chat_wire(&m) {
            let targets = self.online_among(&others);
            futures_join_all(targets.iter().map(|id| self.send_to(*id, &wire))).await;
        }
        self.push_to_own(&m);
        Ok(m)
    }

    pub fn group_history(&self, id: Uuid, limit: usize) -> Result<Vec<ChatMessage>> {
        lock(&self.inner.store).group_history(id, limit)
    }

    /// Messages on this device whose text contains `q`, newest first.
    pub fn search(&self, q: &str) -> Result<Vec<ChatMessage>> {
        lock(&self.inner.store).search(q, 100)
    }

    /// One stored message (for showing what a reply answers).
    pub fn message(&self, msg_id: Uuid) -> Result<Option<ChatMessage>> {
        lock(&self.inner.store).get(msg_id)
    }

    pub async fn send_typing(&self, peer: Option<Uuid>, typing: bool) {
        match peer {
            Some(p) => {
                let _ = self.send_to(p, &Wire::Typing { typing, room: Room::Direct }).await;
            }
            None => {
                let writers: Vec<SecureWriter> = lock(&self.inner.conns).values().map(|(_, w)| w.clone()).collect();
                if let Ok(b) = encode(&Wire::Typing { typing, room: Room::Public }) {
                    for w in writers {
                        let _ = w.send(&b).await;
                    }
                }
            }
        }
    }

    /// Sends call signaling (JSON text made by the UI) to one contact over the encrypted
    /// connection. Nothing is stored.
    pub async fn send_signal(&self, peer: Uuid, data: String) -> Result<()> {
        if data.len() > MAX_SIGNAL_BYTES {
            bail!("data panggilan terlalu besar");
        }
        self.send_to(peer, &Wire::Signal { data }).await
    }

    /// Nickname, star and mute for every chat that has any (only on this device).
    pub fn contact_prefs(&self) -> Result<Vec<ContactPref>> {
        lock(&self.inner.store).prefs()
    }

    /// `key` is a contact id or "public".
    pub fn contact_pref(&self, key: &str) -> ContactPref {
        lock(&self.inner.store).pref(key).unwrap_or_else(|_| ContactPref { key: key.to_string(), ..Default::default() })
    }

    pub fn set_contact_pref(&self, key: String, nick: Option<String>, star: bool, mute: bool) -> Result<ContactPref> {
        if key != "public" && key.parse::<Uuid>().is_err() {
            bail!("kontak tidak dikenal");
        }
        let nick = nick
            .map(|n| n.chars().filter(|c| !c.is_control()).take(48).collect::<String>().trim().to_string())
            .filter(|n| !n.is_empty());
        let p = ContactPref { key, nick, star, mute };
        lock(&self.inner.store).set_pref(&p)?;
        Ok(p)
    }

    /// `peer` None = public room.
    pub fn history(&self, peer: Option<Uuid>, limit: usize) -> Result<Vec<ChatMessage>> {
        // A person with several devices is one chat: show what came from all of them.
        match peer {
            Some(p) => {
                let mut ids = vec![p];
                ids.extend(self.siblings_of(p));
                lock(&self.inner.store).history_multi(&ids, limit)
            }
            None => lock(&self.inner.store).history(None, limit),
        }
    }

    // ---------- file transfer ----------

    pub fn transfers(&self) -> Vec<TransferView> {
        lock(&self.inner.transfers).values().map(|t| t.view.clone()).collect()
    }

    fn set_state(&self, id: Uuid, peer: Uuid, dir: Direction, state: TransferState, error: Option<String>) {
        let view = {
            let mut ts = lock(&self.inner.transfers);
            let Some(t) = ts.get_mut(&id) else { return };
            if t.view.peer != peer || t.view.direction != dir {
                return;
            }
            if matches!(t.view.state, TransferState::Done | TransferState::Failed | TransferState::Cancelled | TransferState::Rejected) {
                return;
            }
            t.view.state = state;
            if error.is_some() {
                t.view.error = error;
            }
            t.view.clone()
        };
        self.emit(Event::Transfer(view));
    }

    fn progress(&self, id: Uuid, done: u64) {
        let view = {
            let mut ts = lock(&self.inner.transfers);
            let Some(t) = ts.get_mut(&id) else { return };
            t.view.done_bytes = done;
            t.view.clone()
        };
        self.emit(Event::Transfer(view));
    }

    pub async fn offer_file(&self, peer: Uuid, path: PathBuf) -> Result<TransferView> {
        let meta = tokio::fs::metadata(&path).await.with_context(|| format!("file {}", path.display()))?;
        if !meta.is_file() {
            bail!("bukan file: {}", path.display());
        }
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file").to_string();
        let id = Uuid::new_v4();
        let mut view = TransferView {
            id,
            peer,
            name: name.clone(),
            size: meta.len(),
            done_bytes: 0,
            direction: Direction::Out,
            state: TransferState::Waiting,
            path: Some(path.display().to_string()),
            error: None,
            ts: now_ms(),
        };
        let (sha256, size) = hash_file(&path).await?;
        view.size = size;
        lock(&self.inner.transfers).insert(id, Transfer { view: view.clone(), path: path.clone(), sha256, cancel: Arc::default() });
        self.emit(Event::Transfer(view.clone()));
        if let Err(e) = self.send_to(peer, &Wire::FileOffer { transfer_id: id, name, size, sha256 }).await {
            self.set_state(id, peer, Direction::Out, TransferState::Failed, Some(format!("{e:#}")));
            return Err(e);
        }
        Ok(view)
    }

    pub async fn reject_file(&self, id: Uuid) -> Result<()> {
        let peer = self.incoming_offer(id)?;
        self.set_state(id, peer, Direction::In, TransferState::Rejected, None);
        self.send_to(peer, &Wire::FileReject { transfer_id: id }).await
    }

    pub async fn cancel_transfer(&self, id: Uuid) -> Result<()> {
        let (peer, dir) = {
            let ts = lock(&self.inner.transfers);
            let t = ts.get(&id).ok_or_else(|| anyhow!("transfer tidak ditemukan"))?;
            t.cancel.store(true, Ordering::Relaxed);
            (t.view.peer, t.view.direction)
        };
        self.set_state(id, peer, dir, TransferState::Cancelled, None);
        let _ = self.send_to(peer, &Wire::FileCancel { transfer_id: id }).await;
        Ok(())
    }

    fn incoming_offer(&self, id: Uuid) -> Result<Uuid> {
        let ts = lock(&self.inner.transfers);
        let t = ts.get(&id).ok_or_else(|| anyhow!("transfer tidak ditemukan"))?;
        if t.view.direction != Direction::In || t.view.state != TransferState::Offered {
            bail!("transfer ini tidak menunggu jawaban");
        }
        Ok(t.view.peer)
    }

    /// Accept an incoming file. `save_as` overrides the download folder location.
    pub async fn accept_file(&self, id: Uuid, save_as: Option<PathBuf>) -> Result<()> {
        let peer = self.incoming_offer(id)?;
        self.set_state(id, peer, Direction::In, TransferState::Active, None);
        let _ = self.send_to(peer, &Wire::FileAccept { transfer_id: id }).await;
        let n = self.clone();
        tokio::spawn(async move {
            if let Err(e) = n.receive_file(id, peer, save_as).await {
                n.set_state(id, peer, Direction::In, TransferState::Failed, Some(format!("{e:#}")));
            }
        });
        Ok(())
    }

    async fn receive_file(&self, id: Uuid, peer: Uuid, save_as: Option<PathBuf>) -> Result<()> {
        let (name, size, expected, cancel) = {
            let ts = lock(&self.inner.transfers);
            let t = ts.get(&id).ok_or_else(|| anyhow!("transfer hilang"))?;
            (t.view.name.clone(), t.view.size, t.sha256, t.cancel.clone())
        };
        let (addr, key) = {
            let peers = lock(&self.inner.peers);
            let p = peers.get(&peer).ok_or_else(|| anyhow!("kontak tidak dikenal"))?;
            (p.addr.ok_or_else(|| anyhow!("alamat kontak tidak diketahui"))?, p.pubkey)
        };
        let s = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(addr)).await.context("timeout")??;
        let mut ss = secure::handshake(s, &self.inner.private_key, true).await?;
        if Some(ss.remote_key) != key {
            bail!("kunci pengirim tidak cocok");
        }
        ss.writer.send(&encode(&Wire::FileStream { transfer_id: id })?).await?;

        let dest = match save_as {
            Some(p) => p,
            None => unique_path(&self.download_dir(), &name),
        };
        let part = part_path(&dest);
        let mut file = tokio::fs::File::create(&part).await.with_context(|| format!("create {}", part.display()))?;
        let mut hasher = Sha256::new();
        let mut got = 0u64;
        let mut last = Instant::now();
        let result: Result<()> = async {
            while got < size {
                if cancel.load(Ordering::Relaxed) {
                    bail!("dibatalkan");
                }
                let chunk = tokio::time::timeout(Duration::from_secs(30), ss.reader.recv()).await.context("koneksi macet")??;
                if chunk.is_empty() || got + chunk.len() as u64 > size {
                    bail!("data file tidak valid");
                }
                hasher.update(&chunk);
                file.write_all(&chunk).await?;
                got += chunk.len() as u64;
                if last.elapsed() >= PROGRESS_EVERY {
                    last = Instant::now();
                    self.progress(id, got);
                }
            }
            file.flush().await?;
            drop(file);
            if <[u8; 32]>::from(hasher.finalize()) != expected {
                bail!("hash tidak cocok, file rusak");
            }
            tokio::fs::rename(&part, &dest).await?;
            Ok(())
        }
        .await;
        if let Err(e) = result {
            let _ = tokio::fs::remove_file(&part).await;
            return Err(e);
        }
        self.progress(id, got);
        {
            let mut ts = lock(&self.inner.transfers);
            if let Some(t) = ts.get_mut(&id) {
                t.path = dest.clone();
                t.view.path = Some(dest.display().to_string());
            }
        }
        self.set_state(id, peer, Direction::In, TransferState::Done, None);
        Ok(())
    }

    async fn serve_file(&self, id: Uuid, remote_key: [u8; 32], writer: SecureWriter) -> Result<()> {
        let (peer, path, cancel) = {
            let ts = lock(&self.inner.transfers);
            let t = ts.get(&id).ok_or_else(|| anyhow!("unknown transfer"))?;
            if t.view.direction != Direction::Out || !matches!(t.view.state, TransferState::Waiting | TransferState::Active) {
                bail!("transfer not available");
            }
            (t.view.peer, t.path.clone(), t.cancel.clone())
        };
        let key = lock(&self.inner.peers).get(&peer).and_then(|p| p.pubkey);
        if key != Some(remote_key) {
            bail!("data connection from wrong key");
        }
        self.set_state(id, peer, Direction::Out, TransferState::Active, None);
        let r: Result<u64> = async {
            let mut f = tokio::fs::File::open(&path).await?;
            let mut buf = vec![0u8; CHUNK_SIZE];
            let mut sent = 0u64;
            let mut last = Instant::now();
            loop {
                if cancel.load(Ordering::Relaxed) {
                    bail!("dibatalkan");
                }
                let n = f.read(&mut buf).await?;
                if n == 0 {
                    break;
                }
                writer.send(&buf[..n]).await?;
                sent += n as u64;
                if last.elapsed() >= PROGRESS_EVERY {
                    last = Instant::now();
                    self.progress(id, sent);
                }
            }
            Ok(sent)
        }
        .await;
        match r {
            Ok(sent) => {
                self.progress(id, sent);
                self.set_state(id, peer, Direction::Out, TransferState::Done, None);
                writer.shutdown().await;
                Ok(())
            }
            Err(e) => {
                self.set_state(id, peer, Direction::Out, TransferState::Failed, Some(format!("{e:#}")));
                Err(e)
            }
        }
    }
}

async fn futures_join_all<F: std::future::Future>(fs: impl Iterator<Item = F>) -> Vec<F::Output> {
    let mut out = vec![];
    // Few peers on a LAN: sequential awaits keep this dependency-free and simple.
    for f in fs {
        out.push(f.await);
    }
    out
}

fn clean_text(text: String) -> Result<String> {
    let text = text.trim_end().to_string();
    if text.trim().is_empty() {
        bail!("pesan kosong");
    }
    Ok(text)
}

fn clean_group_name(name: &str) -> Result<String> {
    let n: String = name.trim().chars().take(MAX_GROUP_NAME).collect();
    if n.is_empty() {
        bail!("nama grup kosong");
    }
    Ok(n)
}

fn group_wire(g: &Group) -> Wire {
    Wire::GroupInfo { group_id: g.id, name: g.name.clone(), admin: g.admin, members: g.members.clone(), rev: g.rev }
}

fn group_chat_wire(m: &ChatMessage) -> Option<Wire> {
    Some(Wire::GroupChat { group_id: m.group?, msg_id: m.id, ts: m.ts, text: m.text.clone(), reply_to: m.reply_to })
}

/// A reply keeps its quote only for peers that understand it; others get the plain text.
fn chat_wire(m: &ChatMessage, caps: u16) -> Wire {
    match m.reply_to {
        Some(reply_to) if caps >= 1 => Wire::Reply { msg_id: m.id, ts: m.ts, text: m.text.clone(), room: m.room, reply_to },
        _ => Wire::Chat { msg_id: m.id, ts: m.ts, text: m.text.clone(), room: m.room },
    }
}
