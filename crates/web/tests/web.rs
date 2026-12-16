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

    // Backup: export the chat, import it again (nothing new), a foreign file needs confirmation.
    ws.send(Message::Text(json!({"re":30,"op":"exportChats","text":"all"}).to_string().into())).await.unwrap();
    let ex = ws_wait(&mut ws, |v| v["re"] == 30).await;
    assert_eq!(ex["ok"], true, "{ex}");
    let file = ex["data"]["data"].as_str().unwrap().to_string();
    assert!(ex["data"]["name"].as_str().unwrap().ends_with(".sapaku"));
    let parsed: Value = serde_json::from_str(&file).unwrap();
    assert_eq!(parsed["owner"]["name"], "Rika");
    assert_eq!(parsed["messages"].as_array().unwrap().len(), 2);
    ws.send(Message::Text(json!({"re":31,"op":"exportChats","text":format!("direct:{budi_id}"),"all":true,"tz":420}).to_string().into())).await.unwrap();
    let tx = ws_wait(&mut ws, |v| v["re"] == 31).await;
    assert!(tx["data"]["data"].as_str().unwrap().contains("Budi: halo rika"), "{tx}");
    ws.send(Message::Text(json!({"re":32,"op":"importChats","text":file}).to_string().into())).await.unwrap();
    let im = ws_wait(&mut ws, |v| v["re"] == 32).await;
    assert_eq!((im["data"]["newMessages"].as_u64(), im["data"]["existingMessages"].as_u64()), (Some(0), Some(2)), "{im}");
    let mut foreign = parsed.clone();
    foreign["owner"]["id"] = json!(uuid::Uuid::new_v4());
    foreign["owner"]["name"] = json!("Orang Lain");
    ws.send(Message::Text(json!({"re":33,"op":"importChats","text":foreign.to_string()}).to_string().into())).await.unwrap();
    let fe = ws_wait(&mut ws, |v| v["re"] == 33).await;
    assert_eq!(fe["ok"], false);
    assert!(fe["error"].as_str().unwrap().contains("akun-lain:Orang Lain"), "{fe}");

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

/// Accepts any certificate: the test only checks the HTTPS page works, like a phone that
/// tapped through the warning.
#[derive(Debug)]
struct AnyCert(std::sync::Arc<tokio_rustls::rustls::crypto::CryptoProvider>);
impl tokio_rustls::rustls::client::danger::ServerCertVerifier for AnyCert {
    fn verify_server_cert(
        &self,
        _: &tokio_rustls::rustls::pki_types::CertificateDer<'_>,
        _: &[tokio_rustls::rustls::pki_types::CertificateDer<'_>],
        _: &tokio_rustls::rustls::pki_types::ServerName<'_>,
        _: &[u8],
        _: tokio_rustls::rustls::pki_types::UnixTime,
    ) -> Result<tokio_rustls::rustls::client::danger::ServerCertVerified, tokio_rustls::rustls::Error> {
        Ok(tokio_rustls::rustls::client::danger::ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        m: &[u8],
        c: &tokio_rustls::rustls::pki_types::CertificateDer<'_>,
        d: &tokio_rustls::rustls::DigitallySignedStruct,
    ) -> Result<tokio_rustls::rustls::client::danger::HandshakeSignatureValid, tokio_rustls::rustls::Error> {
        tokio_rustls::rustls::crypto::verify_tls12_signature(m, c, d, &self.0.signature_verification_algorithms)
    }
    fn verify_tls13_signature(
        &self,
        m: &[u8],
        c: &tokio_rustls::rustls::pki_types::CertificateDer<'_>,
        d: &tokio_rustls::rustls::DigitallySignedStruct,
    ) -> Result<tokio_rustls::rustls::client::danger::HandshakeSignatureValid, tokio_rustls::rustls::Error> {
        tokio_rustls::rustls::crypto::verify_tls13_signature(m, c, d, &self.0.signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<tokio_rustls::rustls::SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

/// GET over HTTPS; returns (status, head, body). Also returns the server certificate.
#[allow(deprecated)]
async fn https_get(port: u16, path: &str) -> (u16, String, Vec<u8>, Vec<u8>) {
    use tokio_rustls::rustls;
    let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    let cfg = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .unwrap()
        .dangerous()
        .with_custom_certificate_verifier(std::sync::Arc::new(AnyCert(provider)))
        .with_no_client_auth();
    let tcp = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let name = rustls::pki_types::ServerName::try_from("127.0.0.1").unwrap();
    let mut s = tokio_rustls::TlsConnector::from(std::sync::Arc::new(cfg)).connect(name, tcp).await.unwrap();
    let cert = s.get_ref().1.peer_certificates().unwrap()[0].to_vec();
    s.write_all(format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n").as_bytes()).await.unwrap();
    let mut out = vec![];
    let _ = s.read_to_end(&mut out).await;
    let split = out.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8_lossy(&out[..split]).to_string();
    let status = head.split_whitespace().nth(1).unwrap().parse().unwrap();
    (status, head, out[split + 4..].to_vec(), cert)
}

#[tokio::test]
async fn phone_switches_to_https_and_calls() {
    let tmp = tempfile::tempdir().unwrap();
    let host = WebHost::start(WebOptions { data_dir: tmp.path().join("web"), port: 0, host_name: "Kantor-PC".into(), discovery: false }).await.unwrap();
    let port = host.port().unwrap();
    let sport = host.secure_port().expect("https twin runs");
    assert_eq!(host.status().await.secure_port, Some(sport));
    assert_eq!(http(port, "GET", "/call.js", None, b"").await.0, 200);

    let code = host.code();
    let (_, head, _) = http(port, "POST", "/api/join", None, json!({"code": code, "name":"Rika"}).to_string().as_bytes()).await;
    let cookie = head.lines().find_map(|l| l.strip_prefix("set-cookie: ")).unwrap().split(';').next().unwrap().to_string();

    // The plain page asks for a one-time link to the secure page.
    assert_eq!(http(port, "POST", "/api/secure", None, b"").await.0, 401);
    let (s, _, body) = http(port, "POST", "/api/secure", Some(&cookie), b"").await;
    assert_eq!(s, 200);
    let url = serde_json::from_slice::<Value>(&body).unwrap()["url"].as_str().unwrap().to_string();
    let prefix = format!("https://127.0.0.1:{sport}/masuk-aman?h=");
    assert!(url.starts_with(&prefix), "{url}");
    let path = &url[format!("https://127.0.0.1:{sport}").len()..];

    // Over HTTPS the link signs the phone in with the same cookie, once.
    let (s, head, _, cert) = https_get(sport, path).await;
    assert_eq!(s, 303);
    assert!(head.to_lowercase().contains("location: /"), "{head}");
    let set = head.lines().find_map(|l| l.strip_prefix("set-cookie: ")).expect("cookie set");
    assert_eq!(set.split(';').next().unwrap(), cookie);
    assert!(!set.to_lowercase().contains("secure"), "the plain page must keep its cookie");
    let (_, head, _, _) = https_get(sport, path).await;
    assert!(!head.contains("set-cookie"), "token works once");
    let (s, _, page, _) = https_get(sport, "/").await;
    assert_eq!(s, 200);
    assert!(String::from_utf8_lossy(&page).contains("Kantor-PC"));
    assert!(!cert.is_empty());
    // A restart keeps the same certificate (phones don't see the warning again).
    host.set_enabled(false).await.unwrap();
    host.set_enabled(true).await.unwrap();
    let sport2 = host.secure_port().unwrap();
    assert_eq!(https_get(sport2, "/").await.3, cert);
    let port = host.port().unwrap();

    // Call signaling between the phone page and a desktop user.
    let mut req = format!("ws://127.0.0.1:{port}/ws").into_client_request().unwrap();
    req.headers_mut().insert("cookie", cookie.parse().unwrap());
    let (mut ws, _) = tokio_tungstenite::connect_async(req).await.unwrap();
    let init = ws_wait(&mut ws, |v| v["ev"] == "init").await;
    let phone_id: uuid::Uuid = init["me"]["id"].as_str().unwrap().parse().unwrap();
    let phone_port = init["me"]["tcpPort"].as_u64().unwrap() as u16;
    let mut o = NodeOptions::new(tmp.path().join("budi/data"), tmp.path().join("budi/dl"), "Budi");
    o.tcp_port = 0;
    o.discovery = false;
    let (budi, mut brx) = Node::start(o).await.unwrap();
    budi.connect_addr(SocketAddr::from(([127, 0, 0, 1], phone_port))).await.unwrap();
    let budi_id = budi.profile().id;
    ws_wait(&mut ws, |v| v["data"]["type"] == "peer" && v["data"]["name"] == "Budi" && v["data"]["online"] == true).await;

    budi.send_signal(phone_id, r#"{"t":"ring","call":"c1","video":true}"#.into()).await.unwrap();
    let got = ws_wait(&mut ws, |v| v["data"]["type"] == "signal").await;
    assert_eq!(got["data"]["peer"], budi_id.to_string());
    assert!(got["data"]["data"].as_str().unwrap().contains("ring"));
    ws.send(Message::Text(json!({"re":1,"op":"signal","peer":budi_id,"text":"{\"t\":\"accept\",\"call\":\"c1\"}"}).to_string().into())).await.unwrap();
    assert_eq!(ws_wait(&mut ws, |v| v["re"] == 1).await["ok"], true);
    wait_for(&mut brx, |e| matches!(e, Event::Signal { peer, data } if *peer == phone_id && data.contains("accept")).then_some(())).await;
}

#[tokio::test]
async fn phone_rejoins_with_one_time_code() {
    let tmp = tempfile::tempdir().unwrap();
    let host = WebHost::start(WebOptions { data_dir: tmp.path().join("web"), port: 0, host_name: "Kantor-PC".into(), discovery: false }).await.unwrap();
    let port = host.port().unwrap();

    // The name check answers anyone, so a page on the old address can test the name address.
    let (s, head, body) = http(port, "GET", "/api/ping", None, b"").await;
    assert_eq!(s, 200);
    assert!(head.to_lowercase().contains("access-control-allow-origin: *"), "{head}");
    assert_eq!(serde_json::from_slice::<Value>(&body).unwrap()["app"], "sapaku");

    let code = host.code();
    let (_, head, body) = http(port, "POST", "/api/join", None, json!({"code": code, "name":"Rika"}).to_string().as_bytes()).await;
    let old = head.lines().find_map(|l| l.strip_prefix("set-cookie: ")).unwrap().split(';').next().unwrap().to_string();
    let id: uuid::Uuid = serde_json::from_slice::<Value>(&body).unwrap()["id"].as_str().unwrap().parse().unwrap();

    // Without the name address running there is nothing to move to.
    assert_eq!(http(port, "POST", "/api/pindah", None, b"").await.0, 401);
    assert_eq!(http(port, "POST", "/api/pindah", Some(&old), b"").await.0, 503);

    let rcode = host.rejoin_code(id).unwrap();
    assert!(host.rejoin_code(uuid::Uuid::new_v4()).is_err());
    assert_eq!(http(port, "POST", "/api/rejoin", None, json!({"code":"SALAH1"}).to_string().as_bytes()).await.0, 403);

    let (s, head, body) = http(port, "POST", "/api/rejoin", None, json!({"code": rcode.to_lowercase()}).to_string().as_bytes()).await;
    assert_eq!(s, 200, "{}", String::from_utf8_lossy(&body));
    let me: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(me["id"], id.to_string());
    assert_eq!(me["name"], "Rika");
    let fresh = head.lines().find_map(|l| l.strip_prefix("set-cookie: ")).unwrap().split(';').next().unwrap().to_string();
    assert_ne!(fresh, old);
    assert!(fresh.contains(&id.to_string()), "same phone, same chats");

    // The code works once, and the old sign-in ends.
    assert_eq!(http(port, "POST", "/api/rejoin", None, json!({"code": rcode}).to_string().as_bytes()).await.0, 403);
    assert_eq!(http(port, "GET", "/api/me", Some(&old), b"").await.0, 401);
    assert_eq!(http(port, "GET", "/api/me", Some(&fresh), b"").await.0, 200);
    assert_eq!(host.status().await.guests.len(), 1);

    // A one-time link with a bad token signs nobody in.
    let (s, head, _) = http(port, "GET", "/masuk?h=abc", None, b"").await;
    assert_eq!(s, 303);
    assert!(!head.contains("set-cookie"));
}

#[tokio::test]
async fn phone_joining_with_account_qr_shares_the_computers_account() {
    let tmp = tempfile::tempdir().unwrap();
    let mut o = NodeOptions::new(tmp.path().join("desk/data"), tmp.path().join("desk/dl"), "Desk");
    o.tcp_port = 0;
    o.discovery = false;
    let (desk, _drx) = Node::start(o).await.unwrap();
    let host = WebHost::start(WebOptions { data_dir: tmp.path().join("web"), port: 0, host_name: "Desk".into(), discovery: false }).await.unwrap();
    let n = desk.clone();
    host.set_account_source(move || n.account_secret());
    let port = host.port().unwrap();

    let account_of = |cookie: String| async move {
        let mut req = format!("ws://127.0.0.1:{port}/ws").into_client_request().unwrap();
        req.headers_mut().insert("cookie", cookie.parse().unwrap());
        let (mut ws, _) = tokio_tungstenite::connect_async(req).await.unwrap();
        let init = ws_wait(&mut ws, |v| v["ev"] == "init").await;
        init["me"]["account"].as_str().unwrap().to_string()
    };
    let join = |account: bool| {
        let code = host.code();
        async move {
            let (s, head, _) = http(port, "POST", "/api/join", None, json!({"code": code, "name":"HP", "account": account}).to_string().as_bytes()).await;
            assert_eq!(s, 200, "{head}");
            head.lines().find_map(|l| l.strip_prefix("set-cookie: ")).unwrap().split(';').next().unwrap().to_string()
        }
    };
    // A normal QR: the phone is its own account.
    let plain = account_of(join(false).await).await;
    assert_ne!(plain, desk.profile().account);
    // The one-account QR: same account as the computer.
    let linked = account_of(join(true).await).await;
    assert_eq!(linked, desk.profile().account);
}
