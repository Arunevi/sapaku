//! Tauri shell: exposes the chat core to the web UI as commands and events.

use chat_core::{ChatMessage, Event, Node, NodeOptions, PeerView, Profile, Status, TransferView};
use std::net::SocketAddr;
use std::path::PathBuf;
use tauri::{Emitter, Manager, RunEvent};
use uuid::Uuid;

struct AppState {
    node: Node,
    /// Sapaku Web for phones without the app (desktop only).
    web: Option<sapaku_web::WebHost>,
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

#[tauri::command]
fn qr_svg(text: String) -> R<String> {
    sapaku_web::qr_svg(&text).map_err(|e| format!("{e:#}"))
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
async fn send_direct(s: tauri::State<'_, AppState>, peer: String, text: String) -> R<ChatMessage> {
    s.node.send_direct(parse_id(&peer)?, text).await.map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn send_public(s: tauri::State<'_, AppState>, text: String) -> R<ChatMessage> {
    s.node.send_public(text).await.map(|(m, _)| m).map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn send_typing(s: tauri::State<'_, AppState>, peer: Option<String>, typing: bool) -> R<()> {
    let peer = peer.as_deref().map(parse_id).transpose()?;
    s.node.send_typing(peer, typing).await;
    Ok(())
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

pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            // SAPAKU_DATA_DIR lets a second copy run on the same computer (testing).
            let data_dir = match std::env::var_os("SAPAKU_DATA_DIR") {
                Some(d) => PathBuf::from(d),
                None => app.path().app_data_dir()?,
            };
            let downloads = app
                .path()
                .download_dir()
                .unwrap_or_else(|_| data_dir.join("downloads"))
                .join(app.package_info().name.clone());
            let default_name = std::env::var("USER").or_else(|_| std::env::var("USERNAME")).unwrap_or_else(|_| "Pengguna".into());
            let web_dir = data_dir.join("web");
            let opts = NodeOptions::new(data_dir, downloads, default_name);
            let (node, mut rx) = tauri::async_runtime::block_on(Node::start(opts))?;
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                while let Some(ev) = rx.recv().await {
                    let _ = handle.emit("core", &ev);
                    if let Event::KeyChanged { name, .. } = &ev {
                        tracing::warn!("key changed for {name}");
                    }
                }
            });
            #[cfg(desktop)]
            let web = {
                let opts = sapaku_web::WebOptions { data_dir: web_dir, port: sapaku_web::DEFAULT_PORT, host_name: node.profile().name, discovery: true };
                match tauri::async_runtime::block_on(sapaku_web::WebHost::start(opts)) {
                    Ok(w) => Some(w),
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
            app.manage(AppState { node, web });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_profile,
            set_profile,
            list_peers,
            history,
            send_direct,
            send_public,
            send_typing,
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
            qr_svg,
        ])
        .build(tauri::generate_context!())
        .expect("error while building app");

    app.run(|handle, event| {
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
    });
}
