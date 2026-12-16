use chat_core::*;
use std::net::SocketAddr;
use std::time::Duration;
use tokio::sync::mpsc::UnboundedReceiver;

async fn node(dir: &std::path::Path, name: &str) -> (Node, UnboundedReceiver<Event>) {
    let mut o = NodeOptions::new(dir.join(name).join("data"), dir.join(name).join("dl"), name);
    o.tcp_port = 0;
    o.discovery = false;
    Node::start(o).await.unwrap()
}

async fn wait_for<T>(rx: &mut UnboundedReceiver<Event>, mut f: impl FnMut(&Event) -> Option<T>) -> T {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let e = rx.recv().await.expect("channel closed");
            if let Some(v) = f(&e) {
                return v;
            }
        }
    })
    .await
    .expect("timed out waiting for event")
}

fn addr(n: &Node) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], n.tcp_port()))
}

async fn until(mut f: impl FnMut() -> bool) {
    for _ in 0..100 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("condition not reached");
}

#[tokio::test]
async fn link_sync_and_one_contact() {
    let tmp = tempfile::tempdir().unwrap();
    let (desk, _drx) = node(tmp.path(), "desktop").await;
    let (phone, mut prx) = node(tmp.path(), "phone").await;
    let (budi, mut brx) = node(tmp.path(), "budi").await;
    assert_ne!(desk.profile().account, phone.profile().account);

    // Budi writes to the desktop before anything is linked.
    let bid = budi.profile().id;
    let did = desk.connect_addr(addr(&budi)).await.unwrap();
    assert_eq!(did, bid);
    desk.send_direct(bid, "dari desktop".into()).await.unwrap();
    wait_for(&mut brx, |e| matches!(e, Event::Message(m) if m.text == "dari desktop").then_some(())).await;
    budi.send_direct(desk.profile().id, "balasan budi".into()).await.unwrap();
    until(|| desk.history(Some(bid), 10).unwrap().len() == 2).await;

    // Link the phone with a code. Wrong code first.
    let host = phone.connect_addr(addr(&desk)).await.unwrap();
    let code = desk.start_link();
    let wrong = if code == "000000" { "111111" } else { "000000" };
    assert!(phone.link_device(host, wrong).await.is_err());
    phone.link_device(host, &code).await.unwrap();
    assert_eq!(phone.profile().account, desk.profile().account);
    // The code only works once.
    assert!(phone.link_device(host, &code).await.is_err());

    // Desktop history shows up on the phone.
    until(|| phone.history(Some(bid), 10).map(|h| h.len()).unwrap_or(0) == 2).await;
    assert!(phone.history(Some(bid), 10).unwrap().iter().any(|m| m.text == "balasan budi" && !m.mine));
    assert!(phone.history(Some(bid), 10).unwrap().iter().any(|m| m.text == "dari desktop" && m.mine));
    assert_eq!(phone.own_devices(), vec![desk.profile().id]);

    // Phone connects to Budi and writes: the desktop gets a copy marked as mine.
    phone.connect_addr(addr(&budi)).await.unwrap();
    let pid = phone.profile().id;
    until(|| budi.peers().iter().any(|p| p.id == pid && p.account.is_some())).await;
    // Budi now sees the two devices as one person.
    let accs: Vec<_> = budi.peers().into_iter().filter(|p| p.id == pid || p.id == desk.profile().id).map(|p| p.account).collect();
    assert_eq!(accs.len(), 2);
    assert!(accs[0].is_some() && accs[0] == accs[1]);

    phone.send_direct(bid, "dari hp".into()).await.unwrap();
    until(|| desk.history(Some(bid), 10).unwrap().iter().any(|m| m.text == "dari hp" && m.mine)).await;
    wait_for(&mut brx, |e| matches!(e, Event::Message(m) if m.text == "dari hp").then_some(())).await;

    // Budi writes to the phone only; the desktop gets it too, and Budi sees one chat.
    budi.send_direct(pid, "satu orang".into()).await.unwrap();
    wait_for(&mut prx, |e| matches!(e, Event::Message(m) if m.text == "satu orang").then_some(())).await;
    until(|| desk.history(Some(bid), 20).unwrap().iter().any(|m| m.text == "satu orang")).await;
    let hist = budi.history(Some(pid), 50).unwrap();
    assert!(hist.iter().any(|m| m.text == "satu orang" && m.mine));
    assert!(hist.iter().any(|m| m.text == "dari hp"), "history of both devices merged");
    assert!(hist.iter().any(|m| m.text == "dari desktop"));

    // Leaving the account makes the phone a separate person again.
    phone.unlink().await.unwrap();
    assert_ne!(phone.profile().account, desk.profile().account);
    until(|| desk.own_devices().is_empty()).await;
}

#[tokio::test]
async fn groups_and_names_follow_the_account() {
    let tmp = tempfile::tempdir().unwrap();
    let (desk, _drx) = node(tmp.path(), "desktop").await;
    let (phone, _prx) = node(tmp.path(), "phone").await;
    let (budi, mut brx) = node(tmp.path(), "budi").await;
    let bid = desk.connect_addr(addr(&budi)).await.unwrap();
    let g = desk.create_group("Tim".into(), vec![bid]).await.unwrap();
    wait_for(&mut brx, |e| matches!(e, Event::Group(x) if x.id == g.id).then_some(())).await;
    desk.send_group(g.id, "halo tim".into(), None).await.unwrap();
    wait_for(&mut brx, |e| matches!(e, Event::Message(m) if m.text == "halo tim").then_some(())).await;
    desk.set_contact_pref(bid.to_string(), Some("Pak Budi".into()), true, false).unwrap();

    let host = phone.connect_addr(addr(&desk)).await.unwrap();
    let code = desk.start_link();
    phone.link_device(host, &code).await.unwrap();

    until(|| phone.group_history(g.id, 10).map(|h| h.len()).unwrap_or(0) == 1).await;
    let pg = phone.group(g.id).unwrap().unwrap();
    assert!(!pg.left && pg.members.contains(&phone.profile().id) && pg.admin == phone.profile().id);
    assert_eq!(phone.contact_pref(&bid.to_string()).nick.as_deref(), Some("Pak Budi"));

    // A message in the group written on the phone reaches the desktop, and the other way round.
    phone.connect_addr(addr(&budi)).await.unwrap();
    phone.send_group(g.id, "dari hp".into(), None).await.unwrap();
    until(|| desk.group_history(g.id, 10).unwrap().iter().any(|m| m.text == "dari hp" && m.mine)).await;
}
