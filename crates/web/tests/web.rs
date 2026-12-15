use chat_core::*;
use futures_util::{SinkExt, StreamExt};
use sapaku_web::{WebHost, WebOptions};
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};

/// Minimal HTTP/1.1 client: returns (status, headers, body).
async fn http(port: u16, method: &str, path: &str, cookie: Option<&str>, body: &[u8]) -> (u16, String, Vec<u8>) {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nContent-Length: {}\r\n", body.len());
    if let Some(c) = cookie {
        req.push_str(&format!("Cookie: {c}\r\n"));
    }
    if method == "POST" && body.first() == Some(&b'{') {
        req.push_str("Content-Type: application/json\r\n");
    }
    req.push_str("\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    s.write_all(body).await.unwrap();
    let mut out = vec![];
    s.read_to_end(&mut out).await.unwrap();
    let split = out.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8_lossy(&out[..split]).to_string();
    let mut body = out[split + 4..].to_vec();
    if head.to_lowercase().contains("transfer-encoding: chunked") {
        let mut plain = vec![];
        let mut rest = &body[..];
        loop {
            let nl = rest.windows(2).position(|w| w == b"\r\n").unwrap();
            let n = usize::from_str_radix(std::str::from_utf8(&rest[..nl]).unwrap().trim(), 16).unwrap();
            if n == 0 {
                break;
            }
            plain.extend_from_slice(&rest[nl + 2..nl + 2 + n]);
            rest = &rest[nl + 2 + n + 2..];
        }
        body = plain;
    }
    let status = head.split_whitespace().nth(1).unwrap().parse().unwrap();
    (status, head, body)
}

async fn wait_for<T>(rx: &mut UnboundedReceiver<Event>, mut f: impl FnMut(&Event) -> Option<T>) -> T {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Some(v) = f(&rx.recv().await.unwrap()) {
                return v;
            }
        }
    })
    .await
    .expect("timed out")
}

type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn ws_wait(ws: &mut Ws, mut f: impl FnMut(&Value) -> bool) -> Value {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Message::Text(t) = ws.next().await.unwrap().unwrap() {
                let v: Value = serde_json::from_str(&t).unwrap();
                if f(&v) {
                    return v;
                }
            }
        }
    })
    .await
    .expect("timed out waiting on websocket")
}

#[tokio::test]
async fn phone_joins_chats_and_swaps_files() {
    let tmp = tempfile::tempdir().unwrap();
    let host = WebHost::start(WebOptions { data_dir: tmp.path().join("web"), port: 0, host_name: "Kantor-PC".into(), discovery: false }).await.unwrap();
    let port = host.port().unwrap();
    let st = host.status().await;
    assert!(st.enabled);

    // The page loads with the host's name, assets are served.
    let (s, _, body) = http(port, "GET", "/", None, b"").await;
    assert_eq!(s, 200);
    assert!(String::from_utf8_lossy(&body).contains("Kantor-PC"));
    assert_eq!(http(port, "GET", "/app.js", None, b"").await.0, 200);
    assert_eq!(http(port, "GET", "/api/me", None, b"").await.0, 401);

    // Wrong code is refused; the right one works once.
    let (s, _, _) = http(port, "POST", "/api/join", None, json!({"code":"WRONG123","name":"Rika"}).to_string().as_bytes()).await;
    assert_eq!(s, 403);
    let code = host.code();
    let (s, head, _) = http(port, "POST", "/api/join", None, json!({"code": code.to_lowercase(), "name":"Rika"}).to_string().as_bytes()).await;
    assert_eq!(s, 200, "{head}");
    let cookie = head.lines().find_map(|l| l.strip_prefix("set-cookie: ")).unwrap().split(';').next().unwrap().to_string();
    let (s, _, _) = http(port, "POST", "/api/join", None, json!({"code": code, "name":"Lain"}).to_string().as_bytes()).await;
    assert_eq!(s, 403, "join code must be one-time");
    let (s, _, me) = http(port, "GET", "/api/me", Some(&cookie), b"").await;
    assert_eq!(s, 200);
    assert_eq!(serde_json::from_slice::<Value>(&me).unwrap()["name"], "Rika");

    // WebSocket without the cookie is refused.
    let req = format!("ws://127.0.0.1:{port}/ws").into_client_request().unwrap();
    assert!(tokio_tungstenite::connect_async(req).await.is_err());

    let mut req = format!("ws://127.0.0.1:{port}/ws").into_client_request().unwrap();
    req.headers_mut().insert("cookie", cookie.parse().unwrap());
    let (mut ws, _) = tokio_tungstenite::connect_async(req).await.unwrap();
    let init = ws_wait(&mut ws, |v| v["ev"] == "init").await;
    assert_eq!(init["me"]["name"], "Rika");
    assert_eq!(init["host"], "Kantor-PC");
    let phone_id: uuid::Uuid = init["me"]["id"].as_str().unwrap().parse().unwrap();
    let phone_port = init["me"]["tcpPort"].as_u64().unwrap() as u16;
    assert!(host.status().await.guests.iter().any(|g| g.name == "Rika" && g.connected));

    // A desktop user on the LAN.
    let mut o = NodeOptions::new(tmp.path().join("budi/data"), tmp.path().join("budi/dl"), "Budi");
    o.tcp_port = 0;
    o.discovery = false;
    let (budi, mut brx) = Node::start(o).await.unwrap();
    let got = budi.connect_addr(SocketAddr::from(([127, 0, 0, 1], phone_port))).await.unwrap();
    assert_eq!(got, phone_id, "the phone is its own person on the LAN");
    let budi_id = budi.profile().id;
    ws_wait(&mut ws, |v| v["ev"] == "core" && v["data"]["type"] == "peer" && v["data"]["name"] == "Budi" && v["data"]["online"] == true).await;

    // Budi -> phone
    budi.send_direct(phone_id, "halo rika".into()).await.unwrap();
    ws_wait(&mut ws, |v| v["data"]["type"] == "message" && v["data"]["text"] == "halo rika").await;
    // phone -> Budi
    ws.send(Message::Text(json!({"re":1,"op":"send","peer":budi_id,"text":"halo budi"}).to_string().into())).await.unwrap();
    let r = ws_wait(&mut ws, |v| v["re"] == 1).await;
    assert_eq!(r["ok"], true, "{r}");
    wait_for(&mut brx, |e| matches!(e, Event::Message(m) if m.text == "halo budi" && m.peer == phone_id).then_some(())).await;
    ws.send(Message::Text(json!({"re":2,"op":"history","peer":budi_id}).to_string().into())).await.unwrap();
    let h = ws_wait(&mut ws, |v| v["re"] == 2).await;
    assert_eq!(h["data"].as_array().unwrap().len(), 2);

    // phone uploads a photo for Budi
    let photo: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
    let (s, _, t) = http(port, "POST", &format!("/api/upload/{budi_id}?name=foto%20rapat.jpg"), Some(&cookie), &photo).await;
    assert_eq!(s, 200, "{}", String::from_utf8_lossy(&t));
    let tid = wait_for(&mut brx, |e| match e {
        Event::Transfer(t) if t.state == TransferState::Offered => Some(t.id),
        _ => None,
    })
    .await;
    budi.accept_file(tid, None).await.unwrap();
    let done = wait_for(&mut brx, |e| match e {
        Event::Transfer(t) if t.id == tid && t.state == TransferState::Done => Some(t.clone()),
        _ => None,
    })
    .await;
    assert_eq!(std::fs::read(done.path.unwrap()).unwrap(), photo);
    assert!(done.name == "foto rapat.jpg");

    // Budi sends a file to the phone; the phone accepts and downloads it.
    let doc = tmp.path().join("laporan.pdf");
    std::fs::write(&doc, b"%PDF-1.4 isi laporan").unwrap();
    let offer = budi.offer_file(phone_id, doc).await.unwrap();
    ws_wait(&mut ws, |v| v["data"]["type"] == "transfer" && v["data"]["state"] == "offered").await;
    ws.send(Message::Text(json!({"re":3,"op":"accept","id":offer.id}).to_string().into())).await.unwrap();
    ws_wait(&mut ws, |v| v["data"]["type"] == "transfer" && v["data"]["id"] == offer.id.to_string() && v["data"]["state"] == "done").await;
    let (s, head, body) = http(port, "GET", &format!("/api/file/{}?dl=1", offer.id), Some(&cookie), b"").await;
    assert_eq!(s, 200);
    assert_eq!(body, b"%PDF-1.4 isi laporan");
    assert!(head.contains("application/pdf") && head.contains("attachment"), "{head}");
    // Not without the cookie.
    assert_eq!(http(port, "GET", &format!("/api/file/{}", offer.id), None, b"").await.0, 401);

    // Rename from the phone.
    ws.send(Message::Text(json!({"re":4,"op":"profile","name":"Rika A"}).to_string().into())).await.unwrap();
    ws_wait(&mut ws, |v| v["re"] == 4).await;
    wait_for(&mut brx, |e| matches!(e, Event::Peer(p) if p.id == phone_id && p.name == "Rika A").then_some(())).await;

    // Removing the phone on the computer closes its page and its link.
    let gid = host.status().await.guests[0].id;
    host.remove_guest(gid).await.unwrap();
    ws_wait(&mut ws, |v| v["ev"] == "removed").await;
    assert_eq!(http(port, "GET", "/api/me", Some(&cookie), b"").await.0, 401);
    wait_for(&mut brx, |e| matches!(e, Event::Peer(p) if p.id == phone_id && !p.online).then_some(())).await;

    // Switching the web app off frees the port.
    host.set_enabled(false).await.unwrap();
    assert!(host.port().is_none());
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(tokio::net::TcpStream::connect(("127.0.0.1", port)).await.is_err());
}
