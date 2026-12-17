//! Local chat history and known peer keys (SQLite).

use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use std::path::Path;
use uuid::Uuid;

use crate::proto::Room;

#[derive(Serialize, Clone, Debug, PartialEq, Default)]
pub struct ChatMessage {
    pub id: Uuid,
    /// The other person for direct chats; the sender for public-room messages.
    pub peer: Uuid,
    pub room: Room,
    pub mine: bool,
    pub text: String,
    /// Unix time in milliseconds.
    pub ts: i64,
    pub delivered: bool,
    /// The message this one answers.
    #[serde(rename = "replyTo")]
    pub reply_to: Option<Uuid>,
    /// Mine: the other person opened it. Theirs: I told them I read it.
    pub read: bool,
    /// Removed for everyone by its sender; `text` is then empty.
    pub deleted: bool,
    /// The group this message belongs to (`room` is then `Group`, `peer` the sender).
    pub group: Option<Uuid>,
}

/// A group chat as this device knows it. Every member keeps their own copy; changes travel
/// as a full snapshot with a newer `rev`.
#[derive(Serialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    pub id: Uuid,
    pub name: String,
    /// Who made the group: the only one who can remove other members.
    pub admin: Uuid,
    /// Everyone in the group, me included (unless I left).
    pub members: Vec<Uuid>,
    /// Time of the last change (ms); a snapshot only replaces an older one.
    pub rev: i64,
    /// I am no longer a member (left or removed). The history stays.
    pub left: bool,
}

/// Local-only settings for one chat: nickname, star and mute. `key` is the contact's id,
/// or "public" for the public room. Never sent to anyone.
#[derive(Serialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ContactPref {
    pub key: String,
    pub nick: Option<String>,
    pub star: bool,
    pub mute: bool,
}

pub struct Store {
    pub(crate) db: Connection,
}

fn room_str(r: Room) -> &'static str {
    match r {
        Room::Direct => "direct",
        Room::Public => "public",
        Room::Group => "group",
    }
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        Self::init(Connection::open(path)?)
    }

    pub fn in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(db: Connection) -> Result<Self> {
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS messages(
               id TEXT PRIMARY KEY, peer TEXT NOT NULL, room TEXT NOT NULL, mine INTEGER NOT NULL,
               text TEXT NOT NULL, ts INTEGER NOT NULL, delivered INTEGER NOT NULL DEFAULT 0);
             CREATE INDEX IF NOT EXISTS messages_room ON messages(room, peer, ts);
             CREATE TABLE IF NOT EXISTS peers(id TEXT PRIMARY KEY, name TEXT NOT NULL, pubkey BLOB NOT NULL);",
        )?;
        // v0.1.1: remember each contact's last address so we can reconnect without discovery.
        let has_addr = db.prepare("SELECT addr FROM peers LIMIT 0").is_ok();
        if !has_addr {
            db.execute_batch("ALTER TABLE peers ADD COLUMN addr TEXT")?;
        }
        // v0.1.9: nickname, star and mute per chat (only on this device).
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS contact_prefs(
               key TEXT PRIMARY KEY, nick TEXT, star INTEGER NOT NULL DEFAULT 0, mute INTEGER NOT NULL DEFAULT 0);",
        )?;
        // v0.1.11: replies, read receipts, removed messages.
        if db.prepare("SELECT reply_to FROM messages LIMIT 0").is_err() {
            db.execute_batch(
                "ALTER TABLE messages ADD COLUMN reply_to TEXT;
                 ALTER TABLE messages ADD COLUMN read INTEGER NOT NULL DEFAULT 0;
                 ALTER TABLE messages ADD COLUMN deleted INTEGER NOT NULL DEFAULT 0;
                 ALTER TABLE messages ADD COLUMN del_pending INTEGER NOT NULL DEFAULT 0;",
            )?;
        }
        // v0.1.12: group chats.
        if db.prepare("SELECT grp FROM messages LIMIT 0").is_err() {
            db.execute_batch(
                "ALTER TABLE messages ADD COLUMN grp TEXT;
                 CREATE INDEX IF NOT EXISTS messages_grp ON messages(grp, ts);",
            )?;
        }
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS groups(
               id TEXT PRIMARY KEY, name TEXT NOT NULL, admin TEXT NOT NULL, members TEXT NOT NULL,
               rev INTEGER NOT NULL, left_group INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE IF NOT EXISTS group_outbox(
               msg_id TEXT NOT NULL, member TEXT NOT NULL, PRIMARY KEY(msg_id, member));
             -- v0.1.14: names of contacts that came from an imported backup (no key yet).
             CREATE TABLE IF NOT EXISTS contact_names(id TEXT PRIMARY KEY, name TEXT NOT NULL);
             -- v0.1.16: which account (public key) each contact device belongs to, messages still
             -- to be sent to another device of a contact, and when we last synced with my own devices.
             CREATE TABLE IF NOT EXISTS peer_accounts(peer TEXT PRIMARY KEY, account BLOB NOT NULL);
             CREATE TABLE IF NOT EXISTS fanout(msg_id TEXT NOT NULL, target TEXT NOT NULL, PRIMARY KEY(msg_id, target));
             CREATE TABLE IF NOT EXISTS sync_state(peer TEXT PRIMARY KEY, last_sync INTEGER NOT NULL);",
        )?;
        Ok(Self { db })
    }

    /// Returns false when the message was already stored (sent again after a reconnect).
    pub fn insert(&self, m: &ChatMessage) -> Result<bool> {
        let n = self.db.execute(
            "INSERT OR IGNORE INTO messages(id, peer, room, mine, text, ts, delivered, reply_to, grp) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![
                m.id.to_string(),
                m.peer.to_string(),
                room_str(m.room),
                m.mine,
                m.text,
                m.ts,
                m.delivered,
                m.reply_to.map(|r| r.to_string()),
                m.group.map(|g| g.to_string())
            ],
        )?;
        Ok(n > 0)
    }

    /// My direct messages to `peer` that have not been confirmed yet, oldest first.
    pub fn undelivered_to(&self, peer: Uuid) -> Result<Vec<ChatMessage>> {
        self.select("room='direct' AND mine=1 AND delivered=0 AND deleted=0 AND peer=?1 ORDER BY ts LIMIT 500", params![peer.to_string()])
    }

    /// My direct messages to `peer` removed for everyone while they were away.
    pub fn pending_deletes(&self, peer: Uuid) -> Result<Vec<Uuid>> {
        let mut st = self.db.prepare("SELECT id FROM messages WHERE room='direct' AND mine=1 AND del_pending=1 AND peer=?1")?;
        let rows = st.query_map(params![peer.to_string()], |r| r.get::<_, String>(0))?;
        Ok(rows.filter_map(|r| r.ok()?.parse().ok()).collect())
    }

    pub fn delete_sent(&self, id: Uuid) -> Result<()> {
        self.db.execute("UPDATE messages SET del_pending=0 WHERE id=?1", params![id.to_string()])?;
        Ok(())
    }

    pub fn get(&self, id: Uuid) -> Result<Option<ChatMessage>> {
        Ok(self.select("id=?1", params![id.to_string()])?.into_iter().next())
    }

    /// Removes a message for everyone: the text goes, a "deleted" mark stays.
    /// `pending`: a direct message whose removal still has to reach the other person.
    pub fn mark_deleted(&self, id: Uuid, pending: bool) -> Result<()> {
        self.db.execute("UPDATE messages SET text='', deleted=1, del_pending=?2 WHERE id=?1", params![id.to_string(), pending])?;
        Ok(())
    }

    /// Removes a message from this device only.
    pub fn remove(&self, id: Uuid) -> Result<bool> {
        Ok(self.db.execute("DELETE FROM messages WHERE id=?1", params![id.to_string()])? > 0)
    }

    /// Removes every direct message with these contacts from this device only.
    pub fn clear_direct(&self, peers: &[Uuid]) -> Result<usize> {
        let mut n = 0;
        for p in peers {
            let id = p.to_string();
            self.db.execute("DELETE FROM fanout WHERE msg_id IN (SELECT id FROM messages WHERE room='direct' AND peer=?1)", params![id])?;
            n += self.db.execute("DELETE FROM messages WHERE room='direct' AND peer=?1", params![id])?;
        }
        Ok(n)
    }

    /// Forgets a contact on this device: the chat with them, their key, address, nickname
    /// and account link. They show up again only if they come back online.
    pub fn forget_peer(&self, peer: Uuid) -> Result<()> {
        self.clear_direct(&[peer])?;
        let id = peer.to_string();
        for q in [
            "DELETE FROM peers WHERE id=?1",
            "DELETE FROM contact_prefs WHERE key=?1",
            "DELETE FROM contact_names WHERE id=?1",
            "DELETE FROM peer_accounts WHERE peer=?1",
            "DELETE FROM fanout WHERE target=?1",
            "DELETE FROM sync_state WHERE peer=?1",
        ] {
            self.db.execute(q, params![id])?;
        }
        Ok(())
    }

    /// Their direct messages that I have not confirmed as read yet.
    pub fn unread_from(&self, peer: Uuid) -> Result<Vec<Uuid>> {
        let mut st = self
            .db
            .prepare("SELECT id FROM messages WHERE room='direct' AND mine=0 AND read=0 AND deleted=0 AND peer=?1 LIMIT 1000")?;
        let rows = st.query_map(params![peer.to_string()], |r| r.get::<_, String>(0))?;
        Ok(rows.filter_map(|r| r.ok()?.parse().ok()).collect())
    }

    /// Marks messages read. With `mine_to`, only my direct messages to that person count
    /// (their read receipt); otherwise their messages to me. Returns the ids that changed.
    pub fn mark_read(&self, ids: &[Uuid], mine_to: Option<Uuid>) -> Result<Vec<Uuid>> {
        let mut out = Vec::new();
        for id in ids.iter().take(1000) {
            let n = match mine_to {
                Some(p) => self.db.execute(
                    "UPDATE messages SET read=1, delivered=1 WHERE id=?1 AND room='direct' AND mine=1 AND peer=?2 AND read=0",
                    params![id.to_string(), p.to_string()],
                )?,
                None => self.db.execute("UPDATE messages SET read=1 WHERE id=?1 AND mine=0", params![id.to_string()])?,
            };
            if n > 0 {
                out.push(*id);
            }
        }
        Ok(out)
    }

    /// Messages whose text contains `q` (any case), newest first.
    pub fn search(&self, q: &str, limit: usize) -> Result<Vec<ChatMessage>> {
        let q = q.trim();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let like = format!("%{}%", q.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        self.select("deleted=0 AND text LIKE ?1 ESCAPE '\\' ORDER BY ts DESC LIMIT ?2", params![like, limit as i64])
    }

    pub(crate) fn select(&self, filter: &str, p: impl rusqlite::Params) -> Result<Vec<ChatMessage>> {
        let mut st = self.db.prepare(&format!("SELECT {COLS} FROM messages WHERE {filter}"))?;
        let rows = st.query_map(p, row_message)?.collect::<Result<_, _>>()?;
        Ok(rows)
    }

    pub fn prefs(&self) -> Result<Vec<ContactPref>> {
        let mut st = self.db.prepare("SELECT key, nick, star, mute FROM contact_prefs")?;
        let rows = st.query_map([], |r| Ok(ContactPref { key: r.get(0)?, nick: r.get(1)?, star: r.get(2)?, mute: r.get(3)? }))?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn pref(&self, key: &str) -> Result<ContactPref> {
        Ok(self
            .db
            .query_row("SELECT key, nick, star, mute FROM contact_prefs WHERE key=?1", params![key], |r| {
                Ok(ContactPref { key: r.get(0)?, nick: r.get(1)?, star: r.get(2)?, mute: r.get(3)? })
            })
            .optional()?
            .unwrap_or_else(|| ContactPref { key: key.to_string(), ..Default::default() }))
    }

    pub fn set_pref(&self, p: &ContactPref) -> Result<()> {
        if p.nick.is_none() && !p.star && !p.mute {
            self.db.execute("DELETE FROM contact_prefs WHERE key=?1", params![p.key])?;
        } else {
            self.db.execute(
                "INSERT INTO contact_prefs(key, nick, star, mute) VALUES (?1,?2,?3,?4)
                 ON CONFLICT(key) DO UPDATE SET nick=excluded.nick, star=excluded.star, mute=excluded.mute",
                params![p.key, p.nick, p.star, p.mute],
            )?;
        }
        Ok(())
    }

    pub fn mark_delivered(&self, id: Uuid) -> Result<()> {
        self.db.execute("UPDATE messages SET delivered=1 WHERE id=?1", params![id.to_string()])?;
        Ok(())
    }

    /// Latest `limit` messages, oldest first. `peer` = None means the public room.
    pub fn history(&self, peer: Option<Uuid>, limit: usize) -> Result<Vec<ChatMessage>> {
        let map = row_message;
        let cols = COLS;
        let mut out: Vec<ChatMessage> = match peer {
            Some(p) => {
                let mut st = self.db.prepare(&format!(
                    "SELECT {cols} FROM messages WHERE room='direct' AND peer=?1 ORDER BY ts DESC LIMIT ?2"
                ))?;
                st.query_map(params![p.to_string(), limit as i64], map)?.collect::<Result<_, _>>()?
            }
            None => {
                let mut st = self
                    .db
                    .prepare(&format!("SELECT {cols} FROM messages WHERE room='public' ORDER BY ts DESC LIMIT ?1"))?;
                st.query_map(params![limit as i64], map)?.collect::<Result<_, _>>()?
            }
        };
        out.reverse();
        Ok(out)
    }

    /// Latest `limit` direct messages with any of `peers` (several devices of one person), oldest first.
    pub fn history_multi(&self, peers: &[Uuid], limit: usize) -> Result<Vec<ChatMessage>> {
        if peers.len() == 1 {
            return self.history(Some(peers[0]), limit);
        }
        let list = peers.iter().map(|p| format!("'{p}'")).collect::<Vec<_>>().join(",");
        let mut out = self.select(&format!("room='direct' AND peer IN ({list}) ORDER BY ts DESC LIMIT ?1"), params![limit as i64])?;
        out.reverse();
        Ok(out)
    }

    /// Messages with `ts >= since`, oldest first.
    pub fn messages_since(&self, since: i64) -> Result<Vec<ChatMessage>> {
        self.select("ts>=?1 ORDER BY ts", params![since])
    }

    pub fn set_peer_account(&self, peer: Uuid, account: &[u8; 32]) -> Result<()> {
        self.db.execute(
            "INSERT INTO peer_accounts(peer, account) VALUES (?1,?2) ON CONFLICT(peer) DO UPDATE SET account=excluded.account",
            params![peer.to_string(), account.to_vec()],
        )?;
        Ok(())
    }

    pub fn peer_account(&self, peer: Uuid) -> Result<Option<[u8; 32]>> {
        let v: Option<Vec<u8>> =
            self.db.query_row("SELECT account FROM peer_accounts WHERE peer=?1", params![peer.to_string()], |r| r.get(0)).optional()?;
        Ok(v.and_then(|v| v.try_into().ok()))
    }

    /// Every known device of the account `account`.
    pub fn peers_of_account(&self, account: &[u8; 32]) -> Result<Vec<Uuid>> {
        let mut st = self.db.prepare("SELECT peer FROM peer_accounts WHERE account=?1")?;
        let rows = st.query_map(params![account.to_vec()], |r| r.get::<_, String>(0))?;
        Ok(rows.flatten().filter_map(|s| s.parse().ok()).collect())
    }

    pub fn last_sync(&self, peer: Uuid) -> Result<i64> {
        Ok(self
            .db
            .query_row("SELECT last_sync FROM sync_state WHERE peer=?1", params![peer.to_string()], |r| r.get(0))
            .optional()?
            .unwrap_or(0))
    }

    pub fn set_last_sync(&self, peer: Uuid, ts: i64) -> Result<()> {
        self.db.execute(
            "INSERT INTO sync_state(peer, last_sync) VALUES (?1,?2) ON CONFLICT(peer) DO UPDATE SET last_sync=excluded.last_sync",
            params![peer.to_string(), ts],
        )?;
        Ok(())
    }

    pub fn fanout_add(&self, msg_id: Uuid, target: Uuid) -> Result<()> {
        self.db.execute("INSERT OR IGNORE INTO fanout(msg_id, target) VALUES (?1,?2)", params![msg_id.to_string(), target.to_string()])?;
        Ok(())
    }

    pub fn fanout_done(&self, msg_id: Uuid, target: Uuid) -> Result<()> {
        self.db.execute("DELETE FROM fanout WHERE msg_id=?1 AND target=?2", params![msg_id.to_string(), target.to_string()])?;
        Ok(())
    }

    /// Messages still waiting to go to `target` (another device of a contact I wrote to).
    pub fn fanout_for(&self, target: Uuid) -> Result<Vec<ChatMessage>> {
        self.select("id IN (SELECT msg_id FROM fanout WHERE target=?1) ORDER BY ts", params![target.to_string()])
    }

    /// Latest `limit` messages of a group, oldest first.
    pub fn group_history(&self, group: Uuid, limit: usize) -> Result<Vec<ChatMessage>> {
        let mut out = self.select("room='group' AND grp=?1 ORDER BY ts DESC LIMIT ?2", params![group.to_string(), limit as i64])?;
        out.reverse();
        Ok(out)
    }

    pub fn groups(&self) -> Result<Vec<Group>> {
        let mut st = self.db.prepare("SELECT id, name, admin, members, rev, left_group FROM groups ORDER BY name")?;
        let rows = st.query_map([], row_group)?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn group(&self, id: Uuid) -> Result<Option<Group>> {
        Ok(self
            .db
            .query_row("SELECT id, name, admin, members, rev, left_group FROM groups WHERE id=?1", params![id.to_string()], row_group)
            .optional()?)
    }

    pub fn save_group(&self, g: &Group) -> Result<()> {
        let members = g.members.iter().map(|m| m.to_string()).collect::<Vec<_>>().join(",");
        self.db.execute(
            "INSERT INTO groups(id, name, admin, members, rev, left_group) VALUES (?1,?2,?3,?4,?5,?6)
             ON CONFLICT(id) DO UPDATE SET name=excluded.name, admin=excluded.admin, members=excluded.members,
               rev=excluded.rev, left_group=excluded.left_group",
            params![g.id.to_string(), g.name, g.admin.to_string(), members, g.rev, g.left],
        )?;
        Ok(())
    }

    /// Remember that `members` still have to get my group message `msg_id`.
    pub fn group_outbox_add(&self, msg_id: Uuid, members: &[Uuid]) -> Result<()> {
        for m in members {
            self.db.execute(
                "INSERT OR IGNORE INTO group_outbox(msg_id, member) VALUES (?1,?2)",
                params![msg_id.to_string(), m.to_string()],
            )?;
        }
        Ok(())
    }

    /// `member` confirmed `msg_id`. Returns true when that row existed (a group message).
    pub fn group_outbox_done(&self, msg_id: Uuid, member: Uuid) -> Result<bool> {
        Ok(self.db.execute(
            "DELETE FROM group_outbox WHERE msg_id=?1 AND member=?2",
            params![msg_id.to_string(), member.to_string()],
        )? > 0)
    }

    /// My group messages that `member` has not confirmed yet, oldest first.
    pub fn group_outbox_for(&self, member: Uuid) -> Result<Vec<ChatMessage>> {
        self.select(
            "deleted=0 AND id IN (SELECT msg_id FROM group_outbox WHERE member=?1) ORDER BY ts LIMIT 500",
            params![member.to_string()],
        )
    }

    pub fn remember_addr(&self, id: Uuid, addr: std::net::SocketAddr) -> Result<()> {
        self.db.execute("UPDATE peers SET addr=?2 WHERE id=?1", params![id.to_string(), addr.to_string()])?;
        Ok(())
    }

    /// Contacts we have connected to before, with their last known address.
    pub fn known_addrs(&self) -> Result<Vec<(Uuid, String, std::net::SocketAddr)>> {
        let mut st = self.db.prepare("SELECT id, name, addr FROM peers WHERE addr IS NOT NULL")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?;
        Ok(rows
            .filter_map(|r| r.ok())
            .filter_map(|(id, name, a)| Some((id.parse().ok()?, name, a.parse().ok()?)))
            .collect())
    }

    /// Returns the previously trusted key if it differs from `key` (then the new key is stored).
    pub fn remember_key(&self, id: Uuid, name: &str, key: &[u8; 32]) -> Result<Option<Vec<u8>>> {
        let old: Option<Vec<u8>> = self
            .db
            .query_row("SELECT pubkey FROM peers WHERE id=?1", params![id.to_string()], |r| r.get(0))
            .optional()?;
        self.db.execute(
            "INSERT INTO peers(id, name, pubkey) VALUES (?1,?2,?3)
             ON CONFLICT(id) DO UPDATE SET name=excluded.name, pubkey=excluded.pubkey",
            params![id.to_string(), name, key.to_vec()],
        )?;
        Ok(old.filter(|o| o.as_slice() != key))
    }
}

const COLS: &str = "id, peer, room, mine, text, ts, delivered, reply_to, read, deleted, grp";

fn row_message(r: &rusqlite::Row) -> rusqlite::Result<ChatMessage> {
    let id: String = r.get(0)?;
    let peer: String = r.get(1)?;
    let room: String = r.get(2)?;
    let reply: Option<String> = r.get(7)?;
    Ok(ChatMessage {
        id: id.parse().unwrap_or_default(),
        peer: peer.parse().unwrap_or_default(),
        room: match room.as_str() {
            "public" => Room::Public,
            "group" => Room::Group,
            _ => Room::Direct,
        },
        mine: r.get(3)?,
        text: r.get(4)?,
        ts: r.get(5)?,
        delivered: r.get(6)?,
        reply_to: reply.and_then(|s| s.parse().ok()),
        read: r.get(8)?,
        deleted: r.get(9)?,
        group: r.get::<_, Option<String>>(10)?.and_then(|s| s.parse().ok()),
    })
}

fn row_group(r: &rusqlite::Row) -> rusqlite::Result<Group> {
    let id: String = r.get(0)?;
    let admin: String = r.get(2)?;
    let members: String = r.get(3)?;
    Ok(Group {
        id: id.parse().unwrap_or_default(),
        name: r.get(1)?,
        admin: admin.parse().unwrap_or_default(),
        members: members.split(',').filter_map(|m| m.parse().ok()).collect(),
        rev: r.get(4)?,
        left: r.get(5)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clear_and_forget() {
        let s = Store::in_memory().unwrap();
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        for (peer, text) in [(a, "x"), (a, "y"), (b, "z")] {
            s.insert(&ChatMessage { id: Uuid::new_v4(), peer, room: Room::Direct, mine: true, text: text.into(), ts: 1, ..Default::default() }).unwrap();
        }
        s.remember_key(a, "A", &[1; 32]).unwrap();
        assert_eq!(s.clear_direct(&[a]).unwrap(), 2);
        assert!(s.history(Some(a), 10).unwrap().is_empty());
        assert_eq!(s.history(Some(b), 10).unwrap().len(), 1);
        s.forget_peer(a).unwrap();
        assert!(s.remember_key(a, "A", &[2; 32]).unwrap().is_none(), "key forgotten");
        assert_eq!(s.history(Some(b), 10).unwrap().len(), 1);
    }

    #[test]
    fn history_and_keys() {
        let s = Store::in_memory().unwrap();
        let p = Uuid::new_v4();
        for i in 0..3 {
            s.insert(&ChatMessage { id: Uuid::new_v4(), peer: p, room: Room::Direct, mine: i % 2 == 0, text: format!("m{i}"), ts: i, ..Default::default() }).unwrap();
        }
        let h = s.history(Some(p), 2).unwrap();
        assert_eq!(h.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(), ["m1", "m2"]);
        assert!(s.history(None, 10).unwrap().is_empty());
        assert_eq!(s.remember_key(p, "a", &[1; 32]).unwrap(), None);
        assert_eq!(s.remember_key(p, "a", &[1; 32]).unwrap(), None);
        assert_eq!(s.remember_key(p, "a", &[2; 32]).unwrap(), Some(vec![1; 32]));
        s.remember_addr(p, "10.0.0.5:47701".parse().unwrap()).unwrap();
        assert_eq!(s.known_addrs().unwrap(), vec![(p, "a".to_string(), "10.0.0.5:47701".parse().unwrap())]);
    }

    #[test]
    fn outbox_and_prefs() {
        let s = Store::in_memory().unwrap();
        let p = Uuid::new_v4();
        let m = ChatMessage { id: Uuid::new_v4(), peer: p, room: Room::Direct, mine: true, text: "x".into(), ts: 1, ..Default::default() };
        assert!(s.insert(&m).unwrap());
        assert!(!s.insert(&m).unwrap());
        assert_eq!(s.undelivered_to(p).unwrap(), vec![m.clone()]);
        s.mark_delivered(m.id).unwrap();
        assert!(s.undelivered_to(p).unwrap().is_empty());

        assert_eq!(s.pref("public").unwrap(), ContactPref { key: "public".into(), ..Default::default() });
        let pr = ContactPref { key: p.to_string(), nick: Some("Mas Budi".into()), star: true, mute: false };
        s.set_pref(&pr).unwrap();
        assert_eq!(s.pref(&p.to_string()).unwrap(), pr);
        assert_eq!(s.prefs().unwrap(), vec![pr.clone()]);
        s.set_pref(&ContactPref { key: p.to_string(), ..Default::default() }).unwrap();
        assert!(s.prefs().unwrap().is_empty());
    }

    #[test]
    fn read_reply_delete_search() {
        let s = Store::in_memory().unwrap();
        let p = Uuid::new_v4();
        let theirs = ChatMessage { id: Uuid::new_v4(), peer: p, text: "Rapat jam 3, 100% hadir_ya".into(), ts: 1, delivered: true, ..Default::default() };
        let mine = ChatMessage { id: Uuid::new_v4(), peer: p, mine: true, text: "siap".into(), ts: 2, reply_to: Some(theirs.id), ..Default::default() };
        s.insert(&theirs).unwrap();
        s.insert(&mine).unwrap();
        assert_eq!(s.get(mine.id).unwrap().unwrap().reply_to, Some(theirs.id));

        assert_eq!(s.unread_from(p).unwrap(), vec![theirs.id]);
        assert_eq!(s.mark_read(&[theirs.id], None).unwrap(), vec![theirs.id]);
        assert!(s.unread_from(p).unwrap().is_empty());
        // A receipt only counts for my own messages to that person.
        assert!(s.mark_read(&[mine.id], Some(Uuid::new_v4())).unwrap().is_empty());
        assert_eq!(s.mark_read(&[mine.id, theirs.id], Some(p)).unwrap(), vec![mine.id]);
        assert!(s.get(mine.id).unwrap().unwrap().read);

        assert_eq!(s.search("RAPAT", 10).unwrap().len(), 1);
        assert_eq!(s.search("100%", 10).unwrap().len(), 1);
        assert!(s.search("0%h", 10).unwrap().is_empty());
        assert!(s.search("r_pat", 10).unwrap().is_empty());
        assert!(s.search("  ", 10).unwrap().is_empty());

        s.mark_deleted(mine.id, true).unwrap();
        let d = s.get(mine.id).unwrap().unwrap();
        assert!(d.deleted && d.text.is_empty());
        assert_eq!(s.pending_deletes(p).unwrap(), vec![mine.id]);
        s.delete_sent(mine.id).unwrap();
        assert!(s.pending_deletes(p).unwrap().is_empty());
        assert!(s.search("siap", 10).unwrap().is_empty());
        assert!(s.remove(theirs.id).unwrap());
        assert_eq!(s.history(Some(p), 10).unwrap().len(), 1);
    }

    #[test]
    fn groups_and_outbox() {
        let s = Store::in_memory().unwrap();
        let (me, a, b) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let g = Group { id: Uuid::new_v4(), name: "Tim Gudang".into(), admin: me, members: vec![me, a, b], rev: 5, left: false };
        s.save_group(&g).unwrap();
        assert_eq!(s.group(g.id).unwrap(), Some(g.clone()));
        let m = ChatMessage { id: Uuid::new_v4(), peer: me, room: Room::Group, mine: true, text: "halo tim".into(), ts: 1, group: Some(g.id), ..Default::default() };
        s.insert(&m).unwrap();
        // Group messages stay out of the public room and direct chats.
        assert!(s.history(None, 10).unwrap().is_empty());
        assert!(s.history(Some(me), 10).unwrap().is_empty());
        assert_eq!(s.group_history(g.id, 10).unwrap(), vec![m.clone()]);
        s.group_outbox_add(m.id, &[a, b]).unwrap();
        assert_eq!(s.group_outbox_for(a).unwrap(), vec![m.clone()]);
        assert!(s.group_outbox_done(m.id, a).unwrap());
        assert!(!s.group_outbox_done(m.id, a).unwrap());
        assert!(s.group_outbox_for(a).unwrap().is_empty());
        assert_eq!(s.group_outbox_for(b).unwrap().len(), 1);
        assert_eq!(s.search("TIM", 10).unwrap()[0].group, Some(g.id));
        s.save_group(&Group { left: true, rev: 6, ..g.clone() }).unwrap();
        assert!(s.groups().unwrap()[0].left);
    }

}
