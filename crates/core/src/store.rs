//! Local chat history and known peer keys (SQLite).

use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use std::path::Path;
use uuid::Uuid;

use crate::proto::Room;

#[derive(Serialize, Clone, Debug, PartialEq)]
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
    db: Connection,
}

fn room_str(r: Room) -> &'static str {
    match r {
        Room::Direct => "direct",
        Room::Public => "public",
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
        Ok(Self { db })
    }

    /// Returns false when the message was already stored (sent again after a reconnect).
    pub fn insert(&self, m: &ChatMessage) -> Result<bool> {
        let n = self.db.execute(
            "INSERT OR IGNORE INTO messages(id, peer, room, mine, text, ts, delivered) VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![m.id.to_string(), m.peer.to_string(), room_str(m.room), m.mine, m.text, m.ts, m.delivered],
        )?;
        Ok(n > 0)
    }

    /// My direct messages to `peer` that have not been confirmed yet, oldest first.
    pub fn undelivered_to(&self, peer: Uuid) -> Result<Vec<ChatMessage>> {
        let mut st = self.db.prepare(
            "SELECT id, text, ts FROM messages WHERE room='direct' AND mine=1 AND delivered=0 AND peer=?1 ORDER BY ts LIMIT 500",
        )?;
        let rows = st.query_map(params![peer.to_string()], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))
        })?;
        Ok(rows
            .filter_map(|r| r.ok())
            .filter_map(|(id, text, ts)| {
                Some(ChatMessage { id: id.parse().ok()?, peer, room: Room::Direct, mine: true, text, ts, delivered: false })
            })
            .collect())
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
        let map = |r: &rusqlite::Row| -> rusqlite::Result<ChatMessage> {
            let id: String = r.get(0)?;
            let peer: String = r.get(1)?;
            let room: String = r.get(2)?;
            Ok(ChatMessage {
                id: id.parse().unwrap_or_default(),
                peer: peer.parse().unwrap_or_default(),
                room: if room == "public" { Room::Public } else { Room::Direct },
                mine: r.get(3)?,
                text: r.get(4)?,
                ts: r.get(5)?,
                delivered: r.get(6)?,
            })
        };
        let cols = "id, peer, room, mine, text, ts, delivered";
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_and_keys() {
        let s = Store::in_memory().unwrap();
        let p = Uuid::new_v4();
        for i in 0..3 {
            s.insert(&ChatMessage { id: Uuid::new_v4(), peer: p, room: Room::Direct, mine: i % 2 == 0, text: format!("m{i}"), ts: i, delivered: false }).unwrap();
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
        let m = ChatMessage { id: Uuid::new_v4(), peer: p, room: Room::Direct, mine: true, text: "x".into(), ts: 1, delivered: false };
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
}
