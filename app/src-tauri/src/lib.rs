//! Tauri shell: exposes the chat core to the web UI as commands and events.

use chat_core::{ChatMessage, ContactPref, Event, Group, Node, NodeOptions, PeerView, Profile, Status, TransferView};
use std::net::SocketAddr;
use std::path::PathBuf;
use tauri::{Emitter, Manager, RunEvent};
use uuid::Uuid;

#[cfg(target_os = "android")]
mod mobile;

struct AppState {
    node: Node,
    /// Sapaku Web for phones without the app (desktop only).
    web: Option<sapaku_web::WebHost>,
    /// Folder for files picked on a phone: the picker gives bytes, not paths, so they are
    /// copied here first and then offered like any other file.
    stage_dir: PathBuf,
}

type R<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn parse_id(s: &str) -> R<Uuid> {
    s.parse().map_err(err)
}

#[tauri::command]
fn get_profile(s: tauri::State<'_, AppState>) -> Profile {
    s.node.profile()
}

#[tauri::command]
async fn set_profile(s: tauri::State<'_, AppState>, name: String, status: Status) -> R<Profile> {
    let p = s.node.set_profile(name, status).await.map_err(|e| format!("{e:#}"))?;
    if let Some(w) = &s.web {
        w.set_host_name(&p.name);
    }
    Ok(p)
}

/// Profile photo from the UI, already shrunk to a small JPEG; `None` removes it.
#[tauri::command]
async fn set_photo(s: tauri::State<'_, AppState>, jpeg: Option<Vec<u8>>) -> R<Profile> {
    s.node.set_photo(jpeg).await.map_err(|e| format!("{e:#}"))
}

fn web(s: &AppState) -> R<&sapaku_web::WebHost> {
    s.web.as_ref().ok_or_else(|| "Sapaku Web tidak tersedia di perangkat ini".to_string())
}

#[tauri::command]
async fn web_status(s: tauri::State<'_, AppState>) -> R<sapaku_web::WebStatus> {
    Ok(web(&s)?.status().await)
}

#[tauri::command]
async fn web_set_enabled(s: tauri::State<'_, AppState>, enabled: bool) -> R<sapaku_web::WebStatus> {
    let w = web(&s)?;
    w.set_enabled(enabled).await.map_err(|e| format!("{e:#}"))?;
    Ok(w.status().await)
}

#[tauri::command]
async fn web_new_code(s: tauri::State<'_, AppState>) -> R<sapaku_web::WebStatus> {
    let w = web(&s)?;
    w.rotate_code();
    Ok(w.status().await)
}

#[tauri::command]
async fn web_remove_guest(s: tauri::State<'_, AppState>, id: String) -> R<sapaku_web::WebStatus> {
    let w = web(&s)?;
    w.remove_guest(parse_id(&id)?).await.map_err(|e| format!("{e:#}"))?;
    Ok(w.status().await)
}

/// One-time code that signs a phone in again after the computer's address changed.
#[tauri::command]
fn web_rejoin_code(s: tauri::State<'_, AppState>, id: String) -> R<String> {
    web(&s)?.rejoin_code(parse_id(&id)?).map_err(|e| format!("{e:#}"))
}

#[tauri::command]
fn qr_svg(text: String) -> R<String> {
    sapaku_web::qr_svg(&text).map_err(|e| format!("{e:#}"))
}

/// Nickname, star and mute for each chat (kept only on this device).
#[tauri::command]
fn contact_prefs(s: tauri::State<'_, AppState>) -> R<Vec<ContactPref>> {
    s.node.contact_prefs().map_err(err)
}

#[tauri::command]
fn set_contact_pref(s: tauri::State<'_, AppState>, key: String, nick: Option<String>, star: bool, mute: bool) -> R<ContactPref> {
    s.node.set_contact_pref(key, nick, star, mute).map_err(|e| format!("{e:#}"))
}

/// Android only: run a SapakuPlugin command (background mode, notifications). Elsewhere a
/// harmless empty answer, so the page can call it without checking the platform.
#[tauri::command]
async fn mobile(app: tauri::AppHandle, cmd: String, args: Option<serde_json::Value>) -> R<serde_json::Value> {
    const ALLOWED: &[&str] = &["getBgMode", "setBgMode", "setSound", "clearNotif", "takeOpenChat", "startScreenShare", "stopScreenShare"];
    if !ALLOWED.contains(&cmd.as_str()) {
        return Err("perintah tidak dikenal".into());
    }
    #[cfg(target_os = "android")]
    {
        let args = args.unwrap_or_else(|| serde_json::json!({}));
        tauri::async_runtime::spawn_blocking(move || mobile::call(&app, &cmd, args)).await.map_err(|e| e.to_string())?
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, args);
        Ok(serde_json::Value::Null)
    }
}

/// Android: tell the person about something new while Sapaku is not on screen. Runs in Rust
/// (not the page) so it keeps working while the page sleeps in the background.
#[cfg(target_os = "android")]
fn android_notify(app: &tauri::AppHandle, node: &Node, ev: &Event) {
    let name = |id: uuid::Uuid| {
        let key = id.to_string();
        node.contact_pref(&key).nick.or_else(|| node.peers().into_iter().find(|p| p.id == id).map(|p| p.name)).unwrap_or_else(|| "Seseorang".into())
    };
    let clip = |t: &str| -> String {
        let one = t.split_whitespace().collect::<Vec<_>>().join(" ");
        if one.chars().count() > 300 { one.chars().take(300).collect::<String>() + "…" } else { one }
    };
    let (key, title, body, call) = match ev {
        Event::Message(m) if !m.mine => {
            let key = match (m.room, m.group) {
                (chat_core::Room::Public, _) => "public".to_string(),
                (chat_core::Room::Group, Some(g)) => format!("g:{g}"),
                _ => m.peer.to_string(),
            };
            if node.contact_pref(&key).mute {
                return;
            }
            match m.room {
                chat_core::Room::Public => (key, "Ruang Umum".to_string(), format!("{}: {}", name(m.peer), clip(&m.text)), false),
                chat_core::Room::Group => {
                    let title = m.group.and_then(|g| node.group(g).ok().flatten()).map(|g| g.name).unwrap_or_else(|| "Grup".into());
                    (key, title, format!("{}: {}", name(m.peer), clip(&m.text)), false)
                }
                chat_core::Room::Direct => (key, name(m.peer), clip(&m.text), false),
            }
        }
        Event::Transfer(t) if t.direction == chat_core::Direction::In && t.state == chat_core::TransferState::Offered => {
            let key = t.peer.to_string();
            if node.contact_pref(&key).mute {
                return;
            }
            (key, name(t.peer), format!("Ingin mengirim file: {}", t.name), false)
        }
        Event::Signal { peer, data } => {
            let v: serde_json::Value = serde_json::from_str(data).unwrap_or_default();
            let key = peer.to_string();
            match v.get("t").and_then(|t| t.as_str()) {
                Some("ring") => {
                    let video = v.get("video").and_then(|x| x.as_bool()).unwrap_or(false);
                    (key, name(*peer), if video { "Video call masuk".into() } else { "Telpon masuk".into() }, true)
                }
                Some("end") | Some("reject") | Some("busy") => {
                    let _ = mobile::call(app, "clearCall", serde_json::json!({ "key": key }));
                    return;
                }
                _ => return,
            }
        }
        _ => return,
    };
    mobile::notify(app, &key, &title, &body, call);
}

/// Show a code on this device so another device can join this account.
#[tauri::command]
fn link_start(s: tauri::State<'_, AppState>) -> String {
    s.node.start_link()
}

#[tauri::command]
fn link_stop(s: tauri::State<'_, AppState>) {
    s.node.stop_link()
}

/// Join the account of the nearby device `host` with the code it shows.
#[tauri::command]
async fn link_device(s: tauri::State<'_, AppState>, host: String, code: String) -> R<Profile> {
    s.node.link_device(parse_id(&host)?, &code).await.map_err(|e| format!("{e:#}"))?;
    Ok(s.node.profile())
}

#[tauri::command]
async fn unlink(s: tauri::State<'_, AppState>) -> R<Profile> {
    s.node.unlink().await.map_err(|e| format!("{e:#}"))?;
    Ok(s.node.profile())
}

#[tauri::command]
fn own_devices(s: tauri::State<'_, AppState>) -> Vec<String> {
    s.node.own_devices().iter().map(|i| i.to_string()).collect()
}

#[tauri::command]
fn list_peers(s: tauri::State<'_, AppState>) -> Vec<PeerView> {
    s.node.peers()
}

#[tauri::command]
fn history(s: tauri::State<'_, AppState>, peer: Option<String>, limit: Option<usize>) -> R<Vec<ChatMessage>> {
    let peer = peer.as_deref().map(parse_id).transpose()?;
    s.node.history(peer, limit.unwrap_or(200)).map_err(err)
}

#[tauri::command]
async fn send_direct(s: tauri::State<'_, AppState>, peer: String, text: String, reply_to: Option<String>) -> R<ChatMessage> {
    let reply_to = reply_to.as_deref().map(parse_id).transpose()?;
    s.node.send_direct_reply(parse_id(&peer)?, text, reply_to).await.map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn send_public(s: tauri::State<'_, AppState>, text: String, reply_to: Option<String>) -> R<ChatMessage> {
    let reply_to = reply_to.as_deref().map(parse_id).transpose()?;
    s.node.send_public_reply(text, reply_to).await.map(|(m, _)| m).map_err(|e| format!("{e:#}"))
}

/// The direct chat with `peer` is on screen: tell them it was read.
#[tauri::command]
async fn mark_read(s: tauri::State<'_, AppState>, peer: String) -> R<usize> {
    s.node.mark_read(parse_id(&peer)?).await.map_err(|e| format!("{e:#}"))
}

/// `all`: remove my message for everyone; otherwise only from this device.
#[tauri::command]
async fn delete_message(s: tauri::State<'_, AppState>, id: String, all: bool) -> R<()> {
    s.node.delete_message(parse_id(&id)?, all).await.map_err(|e| format!("{e:#}"))
}

/// Empties a direct chat on this device only.
#[tauri::command]
fn clear_chat(s: tauri::State<'_, AppState>, peer: String) -> R<usize> {
    s.node.clear_chat(parse_id(&peer)?).map_err(|e| format!("{e:#}"))
}

/// Forgets a contact that is away (chat, key, nickname) on this device only.
#[tauri::command]
fn forget_contact(s: tauri::State<'_, AppState>, peer: String) -> R<usize> {
    s.node.forget_contact(parse_id(&peer)?).map_err(|e| format!("{e:#}"))
}

/// Forgets every contact that is away right now.
#[tauri::command]
fn forget_offline_contacts(s: tauri::State<'_, AppState>) -> R<usize> {
    s.node.forget_offline_contacts().map_err(|e| format!("{e:#}"))
}

#[tauri::command]
fn search_messages(s: tauri::State<'_, AppState>, q: String) -> R<Vec<ChatMessage>> {
    s.node.search(&q).map_err(err)
}

#[tauri::command]
fn get_message(s: tauri::State<'_, AppState>, id: String) -> R<Option<ChatMessage>> {
    s.node.message(parse_id(&id)?).map_err(err)
}

#[tauri::command]
fn list_groups(s: tauri::State<'_, AppState>) -> R<Vec<Group>> {
    s.node.groups().map_err(err)
}

#[tauri::command]
fn group_history(s: tauri::State<'_, AppState>, id: String, limit: Option<usize>) -> R<Vec<ChatMessage>> {
    s.node.group_history(parse_id(&id)?, limit.unwrap_or(200)).map_err(err)
}

#[tauri::command]
async fn create_group(s: tauri::State<'_, AppState>, name: String, members: Vec<String>) -> R<Group> {
    let members = members.iter().map(|m| parse_id(m)).collect::<R<Vec<_>>>()?;
    s.node.create_group(name, members).await.map_err(|e| format!("{e:#}"))
}

/// Rename (`name`) and/or set the members (`members`, me excluded) of a group.
#[tauri::command]
async fn update_group(s: tauri::State<'_, AppState>, id: String, name: Option<String>, members: Option<Vec<String>>) -> R<Group> {
    let members = members.map(|l| l.iter().map(|m| parse_id(m)).collect::<R<Vec<_>>>()).transpose()?;
    s.node.update_group(parse_id(&id)?, name, members).await.map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn leave_group(s: tauri::State<'_, AppState>, id: String) -> R<Group> {
    s.node.leave_group(parse_id(&id)?).await.map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn send_group(s: tauri::State<'_, AppState>, id: String, text: String, reply_to: Option<String>) -> R<ChatMessage> {
    let reply_to = reply_to.as_deref().map(parse_id).transpose()?;
    s.node.send_group(parse_id(&id)?, text, reply_to).await.map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn send_typing(s: tauri::State<'_, AppState>, peer: Option<String>, typing: bool) -> R<()> {
    let peer = peer.as_deref().map(parse_id).transpose()?;
    s.node.send_typing(peer, typing).await;
    Ok(())
}

/// Call signaling (ring, answer, hang up, WebRTC offer/answer) to one contact.
#[tauri::command]
async fn send_signal(s: tauri::State<'_, AppState>, peer: String, data: String) -> R<()> {
    s.node.send_signal(parse_id(&peer)?, data).await.map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn connect_ip(s: tauri::State<'_, AppState>, addr: String) -> R<String> {
    let addr = addr.trim();
    let sa: SocketAddr = match addr.parse() {
        Ok(a) => a,
        Err(_) => format!("{addr}:{}", chat_core::proto::DEFAULT_TCP_PORT).parse().map_err(|_| "Alamat IP tidak valid".to_string())?,
    };
    s.node.connect_addr(sa).await.map(|id| id.to_string()).map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn offer_files(s: tauri::State<'_, AppState>, peer: String, paths: Vec<String>) -> R<Vec<TransferView>> {
    let peer = parse_id(&peer)?;
    let mut out = vec![];
    for p in paths {
        out.push(s.node.offer_file(peer, PathBuf::from(p)).await.map_err(|e| format!("{e:#}"))?);
    }
    Ok(out)
}

#[tauri::command]
async fn accept_file(s: tauri::State<'_, AppState>, id: String, save_as: Option<String>) -> R<()> {
    s.node.accept_file(parse_id(&id)?, save_as.map(PathBuf::from)).await.map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn reject_file(s: tauri::State<'_, AppState>, id: String) -> R<()> {
    s.node.reject_file(parse_id(&id)?).await.map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn cancel_transfer(s: tauri::State<'_, AppState>, id: String) -> R<()> {
    s.node.cancel_transfer(parse_id(&id)?).await.map_err(|e| format!("{e:#}"))
}

#[tauri::command]
fn list_transfers(s: tauri::State<'_, AppState>) -> Vec<TransferView> {
    s.node.transfers()
}

#[tauri::command]
fn local_ips() -> Vec<String> {
    chat_core::node::local_ipv4s()
}

#[tauri::command]
fn download_dir(s: tauri::State<'_, AppState>) -> String {
    s.node.download_dir().display().to_string()
}

#[tauri::command]
fn set_download_dir(s: tauri::State<'_, AppState>, dir: String) -> R<()> {
    s.node.set_download_dir(PathBuf::from(dir)).map_err(err)
}

/// Start copying a picked file into the staging folder; returns the path to append to.
#[tauri::command]
fn stage_begin(s: tauri::State<'_, AppState>, name: String) -> R<String> {
    let clean: String = name
        .chars()
        .map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c })
        .collect();
    let clean = clean.trim().trim_start_matches('.');
    let clean = if clean.is_empty() { "file" } else { clean };
    let dir = s.stage_dir.join(Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir).map_err(err)?;
    let path = dir.join(clean);
    std::fs::File::create(&path).map_err(err)?;
    Ok(path.display().to_string())
}

/// Append one base64 chunk to a staged file (only inside the staging folder).
#[tauri::command]
fn stage_append(s: tauri::State<'_, AppState>, path: String, data: String) -> R<()> {
    use base64::Engine;
    use std::io::Write;
    let path = PathBuf::from(path);
    let dir = s.stage_dir.canonicalize().map_err(err)?;
    let real = path.canonicalize().map_err(err)?;
    if !real.starts_with(&dir) {
        return Err("Lokasi file tidak valid".into());
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(data).map_err(err)?;
    let mut f = std::fs::OpenOptions::new().append(true).open(&real).map_err(err)?;
    f.write_all(&bytes).map_err(err)
}

const MAX_BACKUP_BYTES: u64 = 256 * 1024 * 1024;

/// Writes the chat history (`scope`: "all", "public", "direct:<id>", "group:<id>") to a file.
/// `path`: where the person chose to save it; without it the file goes into the download
/// folder. `txt`: readable text instead of a `.sapaku` backup. Returns the path written.
#[tauri::command]
fn export_chats(s: tauri::State<'_, AppState>, scope: String, txt: bool, tz_min: i32, path: Option<String>) -> R<String> {
    let (name, bytes) = s.node.export_file(&scope, txt, tz_min).map_err(|e| format!("{e:#}"))?;
    let target = match path {
        Some(p) if !p.is_empty() => PathBuf::from(p),
        _ => {
            let dir = s.node.download_dir();
            std::fs::create_dir_all(&dir).map_err(err)?;
            dir.join(name)
        }
    };
    std::fs::write(&target, bytes).map_err(err)?;
    Ok(target.display().to_string())
}

/// Default file name for the save dialog.
#[tauri::command]
fn export_name(s: tauri::State<'_, AppState>, scope: String, txt: bool) -> R<String> {
    s.node.export_file(&scope, txt, 0).map(|(n, _)| n).map_err(|e| format!("{e:#}"))
}

/// Merges a `.sapaku` file into this device's history. Error text `akun-lain:<name>`: the file
/// belongs to another account; call again with `allow_other` once the person confirms.
#[tauri::command]
fn import_chats(s: tauri::State<'_, AppState>, path: String, allow_other: bool) -> R<chat_core::ImportReport> {
    let meta = std::fs::metadata(&path).map_err(err)?;
    if meta.len() > MAX_BACKUP_BYTES {
        return Err("File terlalu besar".into());
    }
    let bytes = std::fs::read(&path).map_err(err)?;
    s.node.import_backup(&bytes, allow_other).map_err(|e| format!("{e:#}"))
}

#[tauri::command]
fn platform() -> &'static str {
    if cfg!(target_os = "android") {
        "android"
    } else if cfg!(target_os = "ios") {
        "ios"
    } else {
        "desktop"
    }
}

/// Open a received file with the phone's default app.
#[tauri::command]
fn open_file(app: tauri::AppHandle, path: String, share: bool) -> R<()> {
    #[cfg(target_os = "android")]
    {
        mobile::open_file(&app, path, share)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, path, share);
        Err("Hanya untuk ponsel".into())
    }
}

/// Colour the phone's status bar area to match the app theme.
#[tauri::command]
fn set_bar_theme(app: tauri::AppHandle, dark: bool) {
    #[cfg(target_os = "android")]
    mobile::set_theme(&app, dark);
    #[cfg(not(target_os = "android"))]
    let _ = (app, dark);
}

/// Android: newest APK version on the update server ("" when there is none yet).
#[tauri::command]
async fn mobile_latest_version(app: tauri::AppHandle) -> R<String> {
    #[cfg(target_os = "android")]
    {
        tauri::async_runtime::spawn_blocking(move || mobile::latest_version(&app))
            .await
            .map_err(|e| e.to_string())?
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        Err("Hanya untuk ponsel".into())
    }
}

/// Android: download that version's APK in the browser.
#[tauri::command]
fn mobile_open_update(app: tauri::AppHandle, version: String) -> R<()> {
    #[cfg(target_os = "android")]
    {
        mobile::open_update_page(&app, version)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, version);
        Err("Hanya untuk ponsel".into())
    }
}

/// Where received files go on a phone: the public Download/Sapaku folder when the system
/// lets us write there, otherwise the app's own folder (still reachable from a file manager).
#[cfg(target_os = "android")]
fn android_downloads(app: &tauri::App, name: &str) -> Option<PathBuf> {
    let public = PathBuf::from("/storage/emulated/0/Download").join(name);
    let ok = std::fs::create_dir_all(&public).is_ok() && {
        let probe = public.join(".sapaku-tulis");
        let r = std::fs::write(&probe, b"ok").is_ok();
        let _ = std::fs::remove_file(&probe);
        r
    };
    if ok { Some(public) } else { app.path().download_dir().ok() }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        // Calls: the person starts or answers a call themselves, so let Sapaku's own page use
        // the microphone and camera without the web view asking again. The system still asks
        // once (macOS, Android) and its privacy settings still apply (Windows).
        .on_permission_request(|_, kind| match kind {
            tauri::webview::PermissionKind::Microphone | tauri::webview::PermissionKind::Camera => tauri::webview::PermissionResponse::Allow,
            _ => tauri::webview::PermissionResponse::Default,
        })
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init());
    #[cfg(desktop)]
    let builder = builder
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build());
    #[cfg(target_os = "android")]
    let builder = builder.plugin(mobile::init());
    let app = builder
        .setup(|app| {
            // SAPAKU_DATA_DIR lets a second copy run on the same computer (testing).
            let data_dir = match std::env::var_os("SAPAKU_DATA_DIR") {
                Some(d) => PathBuf::from(d),
                None => app.path().app_data_dir()?,
            };
            let app_name = app.package_info().name.clone();
            #[cfg(not(target_os = "android"))]
            let downloads = app
                .path()
                .download_dir()
                .unwrap_or_else(|_| data_dir.join("downloads"))
                .join(&app_name);
            #[cfg(target_os = "android")]
            let downloads = android_downloads(app, &app_name).unwrap_or_else(|| data_dir.join("downloads"));
            #[cfg(not(target_os = "android"))]
            let default_name = std::env::var("USER").or_else(|_| std::env::var("USERNAME")).unwrap_or_else(|_| "Pengguna".into());
            let web_dir = data_dir.join("web");
            #[cfg(target_os = "android")]
            let default_name = mobile::device_name(app.handle()).unwrap_or_else(|| "Pengguna HP".into());
            // Staged copies of picked files from an earlier run are no longer needed.
            let stage_dir = app.path().app_cache_dir().unwrap_or_else(|_| data_dir.join("cache")).join("kirim");
            let _ = std::fs::remove_dir_all(&stage_dir);
            std::fs::create_dir_all(&stage_dir)?;
            let opts = NodeOptions::new(data_dir, downloads, default_name);
            let (node, mut rx) = tauri::async_runtime::block_on(Node::start(opts))?;
            let handle = app.handle().clone();
            #[cfg(target_os = "android")]
            let notify_node = node.clone();
            tauri::async_runtime::spawn(async move {
                while let Some(ev) = rx.recv().await {
                    let _ = handle.emit("core", &ev);
                    #[cfg(target_os = "android")]
                    {
                        let (h, n, e) = (handle.clone(), notify_node.clone(), ev.clone());
                        tauri::async_runtime::spawn_blocking(move || android_notify(&h, &n, &e));
                    }
                    if let Event::KeyChanged { name, .. } = &ev {
                        tracing::warn!("key changed for {name}");
                    }
                }
            });
            #[cfg(desktop)]
            let web = {
                let opts = sapaku_web::WebOptions { data_dir: web_dir, port: sapaku_web::DEFAULT_PORT, host_name: node.profile().name, discovery: true };
                match tauri::async_runtime::block_on(sapaku_web::WebHost::start(opts)) {
                    Ok(w) => {
                        // Phones that join with the "one account" QR use this computer's account.
                        let n = node.clone();
                        w.set_account_source(move || n.account_secret());
                        Some(w)
                    }
                    Err(e) => {
                        tracing::warn!("Sapaku Web: {e:#}");
                        None
                    }
                }
            };
            #[cfg(not(desktop))]
            let web = {
                let _ = web_dir;
                None
            };
            app.manage(AppState { node, web, stage_dir });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_profile,
            set_profile,
            set_photo,
            list_peers,
            link_start,
            link_stop,
            link_device,
            unlink,
            own_devices,
            history,
            send_direct,
            send_public,
            mark_read,
            delete_message,
            clear_chat,
            forget_contact,
            forget_offline_contacts,
            search_messages,
            get_message,
            list_groups,
            group_history,
            create_group,
            update_group,
            leave_group,
            send_group,
            send_typing,
            send_signal,
            connect_ip,
            offer_files,
            accept_file,
            reject_file,
            cancel_transfer,
            list_transfers,
            download_dir,
            set_download_dir,
            local_ips,
            web_status,
            web_set_enabled,
            web_new_code,
            web_remove_guest,
            web_rejoin_code,
            qr_svg,
            stage_begin,
            stage_append,
            export_chats,
            export_name,
            import_chats,
            platform,
            open_file,
            set_bar_theme,
            mobile_latest_version,
            mobile_open_update,
            contact_prefs,
            set_contact_pref,
            mobile,
        ])
        .build(tauri::generate_context!())
        .expect("error while building app");

    app.run(|handle, event| {
        // Desktop only: on Android the system ends the process itself, and with "jalan terus
        // di latar belakang" the chat must keep running after the window closes.
        #[cfg(desktop)]
        if let RunEvent::ExitRequested { .. } = event {
            let state = handle.state::<AppState>();
            let node = state.node.clone();
            let web = state.web.clone();
            tauri::async_runtime::block_on(async move {
                if let Some(w) = web {
                    w.shutdown().await;
                }
                node.shutdown().await;
            });
        }
        #[cfg(not(desktop))]
        let _ = (handle, event);
    });
}
