//! Try Sapaku Web without the desktop app: `cargo run -p sapaku_web --example demo`.
//! Starts the web host plus two pretend desktop users who reply to the phone.
use chat_core::*;
use sapaku_web::{WebHost, WebOptions};
use std::net::SocketAddr;
use std::time::Duration;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let dir = std::env::temp_dir().join(format!("sapaku-web-demo-{}", std::process::id()));
    let host = WebHost::start(WebOptions { data_dir: dir.join("web"), port: 47710, host_name: "Kantor-PC".into(), discovery: false }).await?;
    let port = host.port().unwrap();
    println!("buka: http://127.0.0.1:{port}/?k={}", host.code());
    let mut people = vec![];
    for name in ["Budi Santoso", "Sari Wulandari"] {
        let mut o = NodeOptions::new(dir.join(name).join("data"), dir.join(name).join("dl"), name);
        o.tcp_port = 0;
        o.discovery = false;
        let (n, rx) = Node::start(o).await?;
        people.push((n, rx));
    }
    people[1].0.set_profile("Sari Wulandari".into(), Status::Busy).await?;
    // When a phone node appears, the pretend users connect to it and say hello.
    let h = host.clone();
    tokio::spawn(async move {
        let mut seen = std::collections::HashSet::new();
        let mut rxs: Vec<_> = people.into_iter().collect();
        loop {
            if let Some(p) = h.guest_ports().await.into_iter().find(|(id, _)| !seen.contains(id)) {
                seen.insert(p.0);
                for (n, _) in &rxs {
                    let _ = n.connect_addr(SocketAddr::from(([127, 0, 0, 1], p.1))).await;
                }
                tokio::time::sleep(Duration::from_millis(400)).await;
                let _ = rxs[0].0.send_public("Rapat jam 3 jadi ya, semuanya".into()).await;
                let _ = rxs[0].0.send_direct(p.0, "Rik, foto whiteboard tadi masih ada?".into()).await;
            }
            for (i, (n, rx)) in rxs.iter_mut().enumerate() {
                while let Ok(ev) = rx.try_recv() {
                    match ev {
                        // Budi answers in groups too.
                        Event::Message(m) if !m.mine && m.room == Room::Group && i == 0 => {
                            let n = n.clone();
                            tokio::spawn(async move {
                                tokio::time::sleep(Duration::from_millis(800)).await;
                                if let Some(g) = m.group {
                                    let _ = n.send_group(g, "Oke, dicatat di grup 👍".into(), Some(m.id)).await;
                                }
                            });
                        }
                        Event::Message(m) if !m.mine && m.room == Room::Direct => {
                            let n = n.clone();
                            tokio::spawn(async move {
                                let _ = n.send_typing(Some(m.peer), true).await;
                                tokio::time::sleep(Duration::from_millis(1500)).await;
                                let _ = n.send_direct(m.peer, format!("Siap, \"{}\" sudah kuterima 👍", m.text)).await;
                            });
                        }
                        Event::Transfer(t) if t.state == TransferState::Offered => {
                            let _ = n.accept_file(t.id, None).await;
                        }
                        _ => {}
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    });
    tokio::signal::ctrl_c().await?;
    Ok(())
}
