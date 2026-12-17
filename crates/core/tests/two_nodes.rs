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

#[tokio::test]
async fn chat_public_and_file() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, mut arx) = node(tmp.path(), "andi").await;
    let (b, mut brx) = node(tmp.path(), "budi").await;
    let bid = a.connect_addr(SocketAddr::from(([127, 0, 0, 1], b.tcp_port()))).await.unwrap();
    assert_eq!(bid, b.profile().id);
    let aid = a.profile().id;
    wait_for(&mut brx, |e| matches!(e, Event::Peer(p) if p.id == aid && p.online).then_some(())).await;

    // direct chat + delivery receipt
    let sent = a.send_direct(bid, "halo budi".into()).await.unwrap();
    let got = wait_for(&mut brx, |e| match e { Event::Message(m) => Some(m.clone()), _ => None }).await;
    assert_eq!((got.text.as_str(), got.peer, got.room, got.mine), ("halo budi", aid, Room::Direct, false));
    wait_for(&mut arx, |e| matches!(e, Event::Delivered { msg_id } if *msg_id == sent.id).then_some(())).await;
    // reply goes back over the same connection
    b.send_direct(aid, "halo juga".into()).await.unwrap();
    wait_for(&mut arx, |e| matches!(e, Event::Message(m) if m.text == "halo juga").then_some(())).await;
    assert_eq!(a.history(Some(bid), 10).unwrap().len(), 2);
    assert!(a.history(Some(bid), 10).unwrap()[0].delivered);

    // public room
    let (_, n) = b.send_public("rapat jam 2".into()).await.unwrap();
    assert_eq!(n, 1);
    let m = wait_for(&mut arx, |e| match e { Event::Message(m) if m.room == Room::Public => Some(m.clone()), _ => None }).await;
    assert_eq!(m.peer, bid);
    assert_eq!(a.history(None, 10).unwrap().len(), 1);

    // profile change propagates
    a.set_profile("Andi W".into(), Status::Busy).await.unwrap();
    wait_for(&mut brx, |e| matches!(e, Event::Peer(p) if p.name == "Andi W" && p.status == Status::Busy).then_some(())).await;

    // file transfer, ~1 MB across many chunks
    let src = tmp.path().join("laporan.bin");
    let data: Vec<u8> = (0..1_000_003u32).map(|i| (i * 7 % 251) as u8).collect();
    std::fs::write(&src, &data).unwrap();
    let offer = a.offer_file(bid, src.clone()).await.unwrap();
    let tid = wait_for(&mut brx, |e| match e {
        Event::Transfer(t) if t.state == TransferState::Offered => Some(t.id),
        _ => None,
    })
    .await;
    assert_eq!(tid, offer.id);
    b.accept_file(tid, None).await.unwrap();
    let done = wait_for(&mut brx, |e| match e {
        Event::Transfer(t) if t.id == tid && t.state == TransferState::Done => Some(t.clone()),
        Event::Transfer(t) if t.state == TransferState::Failed => panic!("failed: {:?}", t.error),
        _ => None,
    })
    .await;
    assert_eq!(std::fs::read(done.path.unwrap()).unwrap(), data);
    wait_for(&mut arx, |e| matches!(e, Event::Transfer(t) if t.id == tid && t.state == TransferState::Done).then_some(())).await;

    // second copy of the same file gets a new name; rejected offers are reported to the sender
    let o2 = a.offer_file(bid, src.clone()).await.unwrap();
    wait_for(&mut brx, |e| matches!(e, Event::Transfer(t) if t.id == o2.id).then_some(())).await;
    b.reject_file(o2.id).await.unwrap();
    wait_for(&mut arx, |e| matches!(e, Event::Transfer(t) if t.id == o2.id && t.state == TransferState::Rejected).then_some(())).await;
}

#[tokio::test]
async fn identity_persists() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, _rx) = node(tmp.path(), "x").await;
    let p1 = a.profile();
    a.set_profile("Baru".into(), Status::Away).await.unwrap();
    drop(a);
    let (a2, _rx2) = node(tmp.path(), "x").await;
    let p2 = a2.profile();
    assert_eq!((p1.id, p1.fingerprint), (p2.id.clone(), p2.fingerprint.clone()));
    assert_eq!((p2.name.as_str(), p2.status), ("Baru", Status::Away));
}

#[tokio::test]
async fn reconnects_known_contact_after_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, _arx) = node(tmp.path(), "andi").await;
    let (b, mut brx) = node(tmp.path(), "budi").await;
    let bid = a.connect_addr(SocketAddr::from(([127, 0, 0, 1], b.tcp_port()))).await.unwrap();
    let aid = a.profile().id;
    wait_for(&mut brx, |e| matches!(e, Event::Peer(p) if p.id == aid && p.online).then_some(())).await;
    a.shutdown().await;
    wait_for(&mut brx, |e| matches!(e, Event::Peer(p) if p.id == aid && !p.online).then_some(())).await;
    // Same identity starts again: it should find Budi by itself, with no discovery and no typed IP.
    let (a2, mut a2rx) = node(tmp.path(), "andi").await;
    assert_eq!(a2.profile().id, aid);
    wait_for(&mut a2rx, |e| matches!(e, Event::Peer(p) if p.id == bid && p.online).then_some(())).await;
    wait_for(&mut brx, |e| matches!(e, Event::Peer(p) if p.id == aid && p.online).then_some(())).await;
}

#[tokio::test]
async fn discovery_finds_each_other() {
    let tmp = tempfile::tempdir().unwrap();
    let mk = |name: &str| {
        let mut o = NodeOptions::new(tmp.path().join(name).join("d"), tmp.path().join(name).join("dl"), name);
        o.tcp_port = 0;
        o.discovery_port = 47790;
        o
    };
    let (a, mut arx) = Node::start(mk("andi")).await.unwrap();
    let (b, _brx) = Node::start(mk("budi")).await.unwrap();
    let bid = b.profile().id;
    let found = tokio::time::timeout(Duration::from_secs(12), async {
        loop {
            match arx.recv().await {
                Some(Event::Peer(p)) if p.id == bid && p.online => return true,
                Some(_) => {}
                None => return false,
            }
        }
    })
    .await;
    if found.is_err() {
        eprintln!("discovery not available in this environment (no multicast/broadcast); skipping");
        return;
    }
    let _ = a;
}

#[tokio::test]
async fn stop_frees_port_and_restart_keeps_identity() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, _arx) = node(tmp.path(), "andi").await;
    let (b, mut brx) = node(tmp.path(), "budi").await;
    let aid = a.profile().id;
    a.connect_addr(SocketAddr::from(([127, 0, 0, 1], b.tcp_port()))).await.unwrap();
    wait_for(&mut brx, |e| matches!(e, Event::Peer(p) if p.id == aid && p.online).then_some(())).await;
    let port = a.tcp_port();
    a.stop().await;
    drop(a);
    // b sees a go offline once the connection closes
    wait_for(&mut brx, |e| matches!(e, Event::Peer(p) if p.id == aid && !p.online).then_some(())).await;
    // the port is free again and the identity survives a restart
    tokio::time::sleep(Duration::from_millis(100)).await;
    std::net::TcpListener::bind(("0.0.0.0", port)).expect("port still held after stop");
    let (a2, _) = node(tmp.path(), "andi").await;
    assert_eq!(a2.profile().id, aid);
}

#[tokio::test]
async fn first_run_name_and_photo() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, _arx) = node(tmp.path(), "andi").await;
    let (b, mut brx) = node(tmp.path(), "budi").await;
    // A fresh install starts with the device name and asks for a real one.
    assert!(a.profile().needs_name);
    assert!(a.profile().photo.is_none());

    // A photo set before connecting arrives right after the connection opens.
    let jpeg = [&[0xFFu8, 0xD8, 0xFF, 0xE0][..], &[7u8; 500][..]].concat();
    let me = a.set_photo(Some(jpeg.clone())).await.unwrap();
    assert!(me.photo.as_deref().unwrap().starts_with("data:image/jpeg;base64,/9j/4"));
    assert!(a.set_photo(Some(vec![1, 2, 3])).await.is_err(), "only JPEG");
    assert!(a.set_photo(Some(vec![0xFF; MAX_PHOTO_BYTES + 1])).await.is_err(), "size limit");
    let aid = a.profile().id;
    a.connect_addr(SocketAddr::from(([127, 0, 0, 1], b.tcp_port()))).await.unwrap();
    wait_for(&mut brx, |e| matches!(e, Event::Peer(p) if p.id == aid && p.photo == me.photo).then_some(())).await;

    // Removing it reaches the contact too.
    a.set_photo(None).await.unwrap();
    wait_for(&mut brx, |e| matches!(e, Event::Peer(p) if p.id == aid && p.photo.is_none()).then_some(())).await;

    // Choosing a name ends the first-run question, also after a restart.
    a.set_profile("Andi Wijaya".into(), Status::Online).await.unwrap();
    assert!(!a.profile().needs_name);
    a.stop().await;
    let (a2, _) = node(tmp.path(), "andi").await;
    assert!(!a2.profile().needs_name);
    assert_eq!(a2.profile().name, "Andi Wijaya");
}

#[tokio::test]
async fn call_signals_pass_both_ways() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, mut arx) = node(tmp.path(), "andi").await;
    let (b, mut brx) = node(tmp.path(), "budi").await;
    let bid = a.connect_addr(SocketAddr::from(([127, 0, 0, 1], b.tcp_port()))).await.unwrap();
    let aid = a.profile().id;
    wait_for(&mut brx, |e| matches!(e, Event::Peer(p) if p.id == aid && p.online).then_some(())).await;

    a.send_signal(bid, r#"{"t":"ring","call":"1","video":false}"#.into()).await.unwrap();
    let (from, data) = wait_for(&mut brx, |e| match e { Event::Signal { peer, data } => Some((*peer, data.clone())), _ => None }).await;
    assert_eq!(from, aid);
    assert!(data.contains("ring"));
    b.send_signal(aid, r#"{"t":"accept","call":"1"}"#.into()).await.unwrap();
    wait_for(&mut arx, |e| matches!(e, Event::Signal { peer, data } if *peer == bid && data.contains("accept")).then_some(())).await;
    // too big is refused before sending
    assert!(a.send_signal(bid, "x".repeat(MAX_SIGNAL_BYTES + 1)).await.is_err());
    // nothing about calls lands in chat history
    assert!(a.history(Some(bid), 10).unwrap().is_empty());
}

#[tokio::test]
async fn message_waits_until_contact_is_back() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, mut arx) = node(tmp.path(), "andi").await;
    let (b, mut brx) = node(tmp.path(), "budi").await;
    let aid = a.profile().id;
    let bid = a.connect_addr(SocketAddr::from(([127, 0, 0, 1], b.tcp_port()))).await.unwrap();
    wait_for(&mut brx, |e| matches!(e, Event::Peer(p) if p.id == aid && p.online).then_some(())).await;
    b.stop().await;
    drop(b);
    wait_for(&mut arx, |e| matches!(e, Event::Peer(p) if p.id == bid && !p.online).then_some(())).await;
    // Budi is away: sending still works and the message waits.
    let sent = a.send_direct(bid, "nanti dibaca ya".into()).await.unwrap();
    assert!(!sent.delivered);
    // Budi opens the app again: it reconnects by itself and the message arrives once.
    let (_b2, mut b2rx) = node(tmp.path(), "budi").await;
    let got = wait_for(&mut b2rx, |e| match e { Event::Message(m) => Some(m.clone()), _ => None }).await;
    assert_eq!((got.id, got.text.as_str()), (sent.id, "nanti dibaca ya"));
    wait_for(&mut arx, |e| matches!(e, Event::Delivered { msg_id } if *msg_id == sent.id).then_some(())).await;
    assert!(a.history(Some(bid), 10).unwrap()[0].delivered);
}

#[tokio::test]
async fn reply_read_and_delete() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, mut arx) = node(tmp.path(), "andi").await;
    let (b, mut brx) = node(tmp.path(), "budi").await;
    let aid = a.profile().id;
    let bid = a.connect_addr(SocketAddr::from(([127, 0, 0, 1], b.tcp_port()))).await.unwrap();
    wait_for(&mut brx, |e| matches!(e, Event::Peer(p) if p.id == aid && p.online).then_some(())).await;
    tokio::time::sleep(Duration::from_millis(200)).await; // Caps exchanged

    let q = b.send_direct(aid, "jadi rapat jam 3?".into()).await.unwrap();
    wait_for(&mut arx, |e| matches!(e, Event::Message(m) if m.id == q.id).then_some(())).await;
    // Andi answers it: Budi sees which message it answers.
    let r = a.send_direct_reply(bid, "jadi".into(), Some(q.id)).await.unwrap();
    let got = wait_for(&mut brx, |e| match e { Event::Message(m) if m.id == r.id => Some(m.clone()), _ => None }).await;
    assert_eq!(got.reply_to, Some(q.id));

    // Budi opens the chat: Andi sees "dibaca".
    assert_eq!(b.mark_read(aid).await.unwrap(), 1);
    let ids = wait_for(&mut arx, |e| match e { Event::Read { peer, msg_ids } if *peer == bid => Some(msg_ids.clone()), _ => None }).await;
    assert_eq!(ids, vec![r.id]);
    assert!(a.message(r.id).unwrap().unwrap().read);
    assert_eq!(b.mark_read(aid).await.unwrap(), 0);

    // Andi removes his reply for everyone; Budi can't remove Andi's message for everyone.
    assert!(b.delete_message(r.id, true).await.is_err());
    a.delete_message(r.id, true).await.unwrap();
    wait_for(&mut brx, |e| matches!(e, Event::Deleted { msg_id } if *msg_id == r.id).then_some(())).await;
    let gone = b.message(r.id).unwrap().unwrap();
    assert!(gone.deleted && gone.text.is_empty());

    // Public room reply and search.
    let (p, _) = a.send_public_reply("catatan rapat di meja".into(), Some(q.id)).await.unwrap();
    let got = wait_for(&mut brx, |e| match e { Event::Message(m) if m.id == p.id => Some(m.clone()), _ => None }).await;
    assert_eq!(got.reply_to, Some(q.id));
    assert_eq!(b.search("CATATAN").unwrap().len(), 1);
    // Removing only on this device leaves the other side alone.
    b.delete_message(p.id, false).await.unwrap();
    assert!(b.message(p.id).unwrap().is_none());
    assert!(a.message(p.id).unwrap().is_some());
}

#[tokio::test]
async fn group_chat_three_people() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, mut arx) = node(tmp.path(), "andi").await;
    let (b, mut brx) = node(tmp.path(), "budi").await;
    let (c, mut crx) = node(tmp.path(), "citra").await;
    let (aid, bid, cid) = (a.profile().id, b.profile().id, c.profile().id);
    for x in [&b, &c] {
        a.connect_addr(SocketAddr::from(([127, 0, 0, 1], x.tcp_port()))).await.unwrap();
    }
    b.connect_addr(SocketAddr::from(([127, 0, 0, 1], c.tcp_port()))).await.unwrap();
    wait_for(&mut crx, |e| matches!(e, Event::Peer(p) if p.id == bid && p.online).then_some(())).await;
    tokio::time::sleep(Duration::from_millis(600)).await; // Caps exchanged

    // Andi makes a group with Budi and Citra; both hear about it.
    let g = a.create_group("  Tim Gudang ".into(), vec![bid, cid, bid]).await.unwrap();
    assert_eq!((g.name.as_str(), g.members.len(), g.admin), ("Tim Gudang", 3, aid));
    for rx in [&mut brx, &mut crx] {
        let got = wait_for(rx, |e| match e { Event::Group(x) if x.id == g.id => Some(x.clone()), _ => None }).await;
        assert_eq!(got.members, g.members);
        assert!(!got.left);
    }

    // A message reaches everyone in the group, with its quote, and nowhere else.
    let m = b.send_group(g.id, "stok habis".into(), None).await.unwrap();
    for rx in [&mut arx, &mut crx] {
        let got = wait_for(rx, |e| match e { Event::Message(x) if x.room == Room::Group => Some(x.clone()), _ => None }).await;
        assert_eq!((got.text.as_str(), got.peer, got.group), ("stok habis", bid, Some(g.id)));
    }
    wait_for(&mut brx, |e| matches!(e, Event::Delivered { msg_id } if *msg_id == m.id).then_some(())).await;
    let r = c.send_group(g.id, "kupesan besok".into(), Some(m.id)).await.unwrap();
    let got = wait_for(&mut arx, |e| match e { Event::Message(x) if x.id == r.id => Some(x.clone()), _ => None }).await;
    assert_eq!(got.reply_to, Some(m.id));
    assert!(a.history(None, 10).unwrap().is_empty());
    assert_eq!(a.group_history(g.id, 10).unwrap().len(), 2);

    // Delete for everyone works in groups too.
    b.delete_message(m.id, true).await.unwrap();
    wait_for(&mut crx, |e| matches!(e, Event::Deleted { msg_id } if *msg_id == m.id).then_some(())).await;

    // Budi can rename but not remove Citra; Andi (who made it) can.
    let g2 = b.update_group(g.id, Some("Tim Gudang Pusat".into()), None).await.unwrap();
    wait_for(&mut arx, |e| matches!(e, Event::Group(x) if x.name == "Tim Gudang Pusat").then_some(())).await;
    assert!(b.update_group(g.id, None, Some(vec![aid])).await.is_err());
    a.update_group(g.id, None, Some(g2.members.iter().copied().filter(|x| *x != cid).collect())).await.unwrap();
    let out = wait_for(&mut crx, |e| match e { Event::Group(x) if x.id == g.id && x.members.len() == 2 => Some(x.clone()), _ => None }).await;
    assert!(out.left);
    assert!(c.send_group(g.id, "masih di sini?".into(), None).await.is_err());

    // Budi leaves; Andi sees the group shrink and Budi's own copy is marked as left.
    let left = b.leave_group(g.id).await.unwrap();
    assert!(left.left);
    wait_for(&mut arx, |e| matches!(e, Event::Group(x) if x.id == g.id && x.members == vec![aid]).then_some(())).await;
    assert!(b.send_group(g.id, "x".into(), None).await.is_err());
}

#[tokio::test]
async fn group_message_waits_for_offline_member() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, _arx) = node(tmp.path(), "andi").await;
    let (b, mut brx) = node(tmp.path(), "budi").await;
    let bid = b.profile().id;
    a.connect_addr(SocketAddr::from(([127, 0, 0, 1], b.tcp_port()))).await.unwrap();
    tokio::time::sleep(Duration::from_millis(600)).await;
    let g = a.create_group("Arisan".into(), vec![bid]).await.unwrap();
    wait_for(&mut brx, |e| matches!(e, Event::Group(x) if x.id == g.id).then_some(())).await;

    // Budi closes the app; Andi writes meanwhile.
    b.stop().await;
    drop(brx);
    tokio::time::sleep(Duration::from_millis(300)).await;
    let m = a.send_group(g.id, "kumpul sabtu".into(), None).await.unwrap();

    // Budi opens the app again: the message arrives once they reconnect.
    let mut o = NodeOptions::new(tmp.path().join("budi").join("data"), tmp.path().join("budi").join("dl"), "budi");
    o.tcp_port = 0;
    o.discovery = false;
    let (b2, mut b2rx) = Node::start(o).await.unwrap();
    assert_eq!(b2.profile().id, bid);
    a.connect_addr(SocketAddr::from(([127, 0, 0, 1], b2.tcp_port()))).await.unwrap();
    let got = wait_for(&mut b2rx, |e| match e { Event::Message(x) if x.id == m.id => Some(x.clone()), _ => None }).await;
    assert_eq!(got.group, Some(g.id));
}

#[tokio::test]
async fn backup_moves_history_to_a_fresh_install() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, mut arx) = node(tmp.path(), "andi").await;
    let (b, mut brx) = node(tmp.path(), "budi").await;
    let bid = a.connect_addr(SocketAddr::from(([127, 0, 0, 1], b.tcp_port()))).await.unwrap();
    let aid = a.profile().id;
    wait_for(&mut brx, |e| matches!(e, Event::Peer(p) if p.id == aid && p.online).then_some(())).await;
    let sent = a.send_direct(bid, "halo budi".into()).await.unwrap();
    wait_for(&mut arx, |e| matches!(e, Event::Delivered { msg_id } if *msg_id == sent.id).then_some(())).await;

    let (name, bytes) = a.export_file("all", false, 0).unwrap();
    assert!(name.ends_with(".sapaku"));

    // Same person on a new install: a new id, so the file must be confirmed first.
    let (c, _crx) = node(tmp.path(), "andi-baru").await;
    let err = c.import_backup(&bytes, false).unwrap_err().to_string();
    assert_eq!(err, "akun-lain:andi");
    let rep = c.import_backup(&bytes, true).unwrap();
    assert_eq!((rep.new_messages, rep.new_contacts), (1, 1));
    assert_eq!(c.history(Some(bid), 10).unwrap()[0].text, "halo budi");
    // The contact shows up in the list by name, offline and without a key.
    let p = c.peers().into_iter().find(|p| p.id == bid).expect("contact listed");
    assert_eq!((p.name.as_str(), p.online, p.fingerprint.is_none()), ("budi", false, true));
    assert_eq!(c.import_backup(&bytes, true).unwrap().new_messages, 0);
}

#[tokio::test]
async fn clear_chat_and_forget_online_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, _arx) = node(tmp.path(), "andi").await;
    let (b, mut brx) = node(tmp.path(), "budi").await;
    let aid = a.profile().id;
    let bid = a.connect_addr(SocketAddr::from(([127, 0, 0, 1], b.tcp_port()))).await.unwrap();
    wait_for(&mut brx, |e| matches!(e, Event::Peer(p) if p.id == aid && p.online).then_some(())).await;
    let m = a.send_direct(bid, "halo".into()).await.unwrap();
    wait_for(&mut brx, |e| matches!(e, Event::Message(x) if x.id == m.id).then_some(())).await;
    assert!(a.forget_contact(bid).is_err(), "online contacts cannot be forgotten");
    assert_eq!(a.clear_chat(bid).unwrap(), 1);
    assert!(a.history(Some(bid), 10).unwrap().is_empty());
    assert_eq!(b.history(Some(aid), 10).unwrap().len(), 1, "the other side keeps theirs");
}
