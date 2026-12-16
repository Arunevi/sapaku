//! Export and import of chat history (`.sapaku` file = JSON).
//!
//! Import is a merge: messages are matched by their unique id, so importing the same file
//! twice changes nothing and existing messages are never overwritten. Keys, profile photo
//! and transferred files are not part of a backup. Contacts that are new on this device are
//! stored by name only (no key), so an imported file can never plant a trusted key.

use anyhow::{Result, bail};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

use crate::proto::Room;
use crate::store::{Group, Store};

pub const FORMAT: &str = "sapaku-chat";
pub const FORMAT_VERSION: u32 = 1;
/// Refuse absurd files (also bounds memory use while importing).
pub const MAX_MESSAGES: usize = 2_000_000;
const MAX_TEXT: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub enum Scope {
    All,
    /// One direct chat.
    Direct(Uuid),
    Public,
    Group(Uuid),
}

impl Scope {
    /// "all", "public", "direct:<id>" or "group:<id>".
    pub fn parse(s: &str) -> Result<Scope> {
        Ok(match s.split_once(':') {
            None if s == "all" => Scope::All,
            None if s == "public" => Scope::Public,
            Some(("direct", id)) => Scope::Direct(id.parse()?),
            Some(("group", id)) => Scope::Group(id.parse()?),
            _ => bail!("cakupan ekspor tidak dikenal"),
        })
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Owner {
    pub id: Uuid,
    pub name: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct BackupContact {
    pub id: Uuid,
    pub name: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct BackupGroup {
    pub id: Uuid,
    pub name: String,
    pub admin: Uuid,
    pub members: Vec<Uuid>,
    pub rev: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BackupMessage {
    pub id: Uuid,
    pub peer: Uuid,
    /// "direct", "public" or "group".
    pub room: String,
    pub mine: bool,
    pub text: String,
    pub ts: i64,
    #[serde(default)]
    pub reply_to: Option<Uuid>,
    #[serde(default)]
    pub read: bool,
    #[serde(default)]
    pub deleted: bool,
    #[serde(default)]
    pub group: Option<Uuid>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Backup {
    pub format: String,
    pub version: u32,
    /// Unix time in milliseconds.
    pub exported_at: i64,
    pub app_version: String,
    pub owner: Owner,
    pub contacts: Vec<BackupContact>,
    pub groups: Vec<BackupGroup>,
    pub messages: Vec<BackupMessage>,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    /// Messages that were not on this device yet.
    pub new_messages: usize,
    /// Messages that were already here (left untouched).
    pub existing_messages: usize,
    /// Existing messages that the file shows as removed for everyone.
    pub removed_messages: usize,
    /// Entries that were malformed and skipped.
    pub skipped: usize,
    pub new_contacts: usize,
    pub new_groups: usize,
    /// The contacts added by name only, so the caller can show them in its list.
    #[serde(skip)]
    pub added_contacts: Vec<BackupContact>,
}

fn room_name(r: Room) -> &'static str {
    match r {
        Room::Direct => "direct",
        Room::Public => "public",
        Room::Group => "group",
    }
}

impl Backup {
    pub fn parse(bytes: &[u8]) -> Result<Backup> {
        let b: Backup = serde_json::from_slice(bytes).map_err(|_| anyhow::anyhow!("bukan file cadangan Sapaku"))?;
        if b.format != FORMAT {
            bail!("bukan file cadangan Sapaku");
        }
        if b.version > FORMAT_VERSION {
            bail!("file ini dibuat versi Sapaku yang lebih baru; perbarui aplikasi dulu");
        }
        if b.messages.len() > MAX_MESSAGES {
            bail!("file terlalu besar");
        }
        Ok(b)
    }

    /// Name of the one chat this backup holds, for titles and file names.
    pub fn chat_title(&self, scope: &Scope) -> String {
        match scope {
            Scope::All => "Semua chat".into(),
            Scope::Public => "Ruang Umum".into(),
            Scope::Direct(p) => self.contacts.iter().find(|c| c.id == *p).map(|c| c.name.clone()).unwrap_or_else(|| "Chat".into()),
            Scope::Group(g) => self.groups.iter().find(|x| x.id == *g).map(|x| x.name.clone()).unwrap_or_else(|| "Grup".into()),
        }
    }

    pub fn to_json(&self) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec(self)?)
    }

    /// A readable copy for people (not importable). `tz_min`: minutes to add to UTC for
    /// the reader's local time. `mine_name`: how to label my own lines.
    pub fn to_text(&self, tz_min: i32, title: &str) -> String {
        let names: HashMap<Uuid, &str> = self.contacts.iter().map(|c| (c.id, c.name.as_str())).collect();
        let mut msgs: Vec<&BackupMessage> = self.messages.iter().collect();
        msgs.sort_by_key(|m| m.ts);
        let mut out = format!("{title}\nDiekspor dari Sapaku, {}\n\n", fmt_time(self.exported_at, tz_min));
        let mut last_day = String::new();
        for m in msgs {
            let t = fmt_time(m.ts, tz_min);
            let (day, hm) = t.split_at(10);
            if day != last_day {
                out.push_str(&format!("--- {day} ---\n"));
                last_day = day.to_string();
            }
            let who = if m.mine { self.owner.name.as_str() } else { names.get(&m.peer).copied().unwrap_or("?") };
            let body = if m.deleted { "(pesan dihapus)" } else { m.text.as_str() };
            out.push_str(&format!("[{}] {}: {}\n", hm.trim(), who, body.replace('\n', "\n    ")));
        }
        out
    }
}

/// "YYYY-MM-DD HH:MM" for a unix time in ms shifted by `tz_min`.
fn fmt_time(ms: i64, tz_min: i32) -> String {
    let secs = ms.div_euclid(1000) + tz_min as i64 * 60;
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}", rem / 3600, rem % 3600 / 60)
}

impl Store {
    fn all_names(&self) -> Result<HashMap<Uuid, String>> {
        let mut out = HashMap::new();
        for sql in ["SELECT id, name FROM contact_names", "SELECT id, name FROM peers"] {
            let mut st = self.db.prepare(sql)?;
            let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            for (id, name) in rows.flatten() {
                if let Ok(id) = id.parse() {
                    out.insert(id, name);
                }
            }
        }
        Ok(out)
    }

    /// Contacts known only by name (from an imported backup).
    pub fn imported_contacts(&self) -> Result<Vec<(Uuid, String)>> {
        let mut st = self.db.prepare("SELECT id, name FROM contact_names")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        Ok(rows.flatten().filter_map(|(id, n)| Some((id.parse().ok()?, n))).collect())
    }

    /// Everything in `scope` as a backup. `me`: my id and name.
    pub fn export(&self, me: (Uuid, String), scope: &Scope, now_ms: i64) -> Result<Backup> {
        self.export_since(me, scope, now_ms, 0)
    }

    /// Like [`export`](Self::export), only messages with `ts >= since`.
    pub fn export_since(&self, me: (Uuid, String), scope: &Scope, now_ms: i64, since: i64) -> Result<Backup> {
        let filter = match scope {
            Scope::All => "1=1".to_string(),
            Scope::Direct(p) => format!("room='direct' AND peer='{p}'"),
            Scope::Public => "room='public'".to_string(),
            Scope::Group(g) => format!("room='group' AND grp='{g}'"),
        };
        let msgs = self.select(&format!("({filter}) AND ts>={since} ORDER BY ts"), [])?;
        self.backup_of(me, scope, msgs, now_ms, true)
    }

    /// A backup holding exactly `msgs` (plus the contacts and groups they need). `whole`:
    /// for `Scope::All`, also every known contact and group.
    pub fn backup_of(&self, me: (Uuid, String), scope: &Scope, msgs: Vec<crate::store::ChatMessage>, now_ms: i64, whole: bool) -> Result<Backup> {
        let names = self.all_names()?;
        let mut group_ids: HashSet<Uuid> = msgs.iter().filter_map(|m| m.group).collect();
        if let Scope::Group(g) = scope {
            group_ids.insert(*g);
        }
        let groups: Vec<Group> = self.groups()?.into_iter().filter(|g| group_ids.contains(&g.id) || (whole && matches!(scope, Scope::All))).collect();
        // Contacts: everyone who wrote or is addressed in these messages, plus group members.
        let mut ids: HashSet<Uuid> = msgs.iter().filter(|m| m.peer != me.0).map(|m| m.peer).collect();
        for g in &groups {
            ids.extend(g.members.iter().copied().chain([g.admin]).filter(|i| *i != me.0));
        }
        if whole && matches!(scope, Scope::All) {
            ids.extend(names.keys().copied().filter(|i| *i != me.0));
        }
        let mut contacts: Vec<BackupContact> =
            ids.into_iter().filter_map(|id| names.get(&id).map(|n| BackupContact { id, name: n.clone() })).collect();
        contacts.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        Ok(Backup {
            format: FORMAT.into(),
            version: FORMAT_VERSION,
            exported_at: now_ms,
            app_version: env!("CARGO_PKG_VERSION").into(),
            owner: Owner { id: me.0, name: me.1 },
            contacts,
            groups: groups.into_iter().map(|g| BackupGroup { id: g.id, name: g.name, admin: g.admin, members: g.members, rev: g.rev }).collect(),
            messages: msgs
                .into_iter()
                .map(|m| BackupMessage {
                    id: m.id,
                    peer: m.peer,
                    room: room_name(m.room).into(),
                    mine: m.mine,
                    text: if m.deleted { String::new() } else { m.text },
                    ts: m.ts,
                    reply_to: m.reply_to,
                    read: m.read,
                    deleted: m.deleted,
                    group: m.group,
                })
                .collect(),
        })
    }

    /// Merges a backup into this device. `me`: my id. Refuses a backup of another account
    /// unless `allow_other_owner` (e.g. the same person on a new install).
    pub fn import(&self, b: &Backup, me: Uuid, allow_other_owner: bool) -> Result<ImportReport> {
        if b.owner.id != me && !allow_other_owner {
            bail!("akun-lain:{}", b.owner.name);
        }
        let mut rep = ImportReport::default();
        let known = self.all_names()?;
        let tx = self.db.unchecked_transaction()?;
        for c in &b.contacts {
            if c.id == me || c.id.is_nil() || known.contains_key(&c.id) {
                continue;
            }
            let name: String = c.name.chars().take(48).collect();
            if tx.execute("INSERT OR IGNORE INTO contact_names(id, name) VALUES (?1,?2)", params![c.id.to_string(), name])? > 0 {
                rep.new_contacts += 1;
                rep.added_contacts.push(BackupContact { id: c.id, name });
            }
        }
        let have_group = |id: Uuid| -> Result<bool> {
            Ok(tx.query_row("SELECT COUNT(*) FROM groups WHERE id=?1", params![id.to_string()], |r| r.get::<_, i64>(0))? > 0)
        };
        for g in &b.groups {
            if g.id.is_nil() || have_group(g.id)? {
                continue;
            }
            // History only: I am not a member of a group I never joined on this device.
            let members = g.members.iter().map(|m| m.to_string()).collect::<Vec<_>>().join(",");
            let name: String = g.name.chars().take(64).collect();
            tx.execute(
                "INSERT INTO groups(id, name, admin, members, rev, left_group) VALUES (?1,?2,?3,?4,?5,1)",
                params![g.id.to_string(), name, g.admin.to_string(), members, g.rev],
            )?;
            rep.new_groups += 1;
        }
        for m in &b.messages {
            let room = match m.room.as_str() {
                "direct" | "public" | "group" => m.room.as_str(),
                _ => {
                    rep.skipped += 1;
                    continue;
                }
            };
            let bad = m.id.is_nil()
                || m.peer.is_nil()
                || m.text.len() > MAX_TEXT
                || (room == "group") != m.group.is_some()
                || (room == "direct" && m.peer == me);
            if bad {
                rep.skipped += 1;
                continue;
            }
            let text = if m.deleted { "" } else { m.text.as_str() };
            let n = tx.execute(
                "INSERT OR IGNORE INTO messages(id, peer, room, mine, text, ts, delivered, reply_to, read, deleted, grp)
                 VALUES (?1,?2,?3,?4,?5,?6,1,?7,?8,?9,?10)",
                params![
                    m.id.to_string(),
                    m.peer.to_string(),
                    room,
                    m.mine,
                    text,
                    m.ts,
                    m.reply_to.map(|r| r.to_string()),
                    m.read || m.mine,
                    m.deleted,
                    m.group.map(|g| g.to_string())
                ],
            )?;
            if n > 0 {
                rep.new_messages += 1;
            } else {
                rep.existing_messages += 1;
                if m.deleted
                    && tx.execute("UPDATE messages SET text='', deleted=1 WHERE id=?1 AND deleted=0", params![m.id.to_string()])? > 0
                {
                    rep.removed_messages += 1;
                }
            }
        }
        tx.commit()?;
        Ok(rep)
    }
}

/// "Sapaku-Budi-20261216.sapaku": safe on every file system.
pub fn file_name(title: &str, exported_at: i64, ext: &str) -> String {
    let clean: String = title
        .chars()
        .map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c })
        .take(40)
        .collect();
    let clean = clean.trim().trim_matches('.');
    let d = fmt_time(exported_at, 0);
    let d: String = d[..10].chars().filter(|c| *c != '-').collect();
    if clean.is_empty() || clean == "Semua chat" { format!("Sapaku-cadangan-{d}.{ext}") } else { format!("Sapaku-{clean}-{d}.{ext}") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::ChatMessage;

    fn msg(peer: Uuid, mine: bool, text: &str, ts: i64) -> ChatMessage {
        ChatMessage { id: Uuid::new_v4(), peer, mine, text: text.into(), ts, delivered: true, ..Default::default() }
    }

    #[test]
    fn roundtrip_merge_and_idempotent() {
        let (me, a) = (Uuid::new_v4(), Uuid::new_v4());
        let s1 = Store::in_memory().unwrap();
        s1.remember_key(a, "Budi", &[7; 32]).unwrap();
        let m1 = msg(a, false, "halo", 1_000);
        let mut m2 = msg(a, true, "hai\nbaris dua", 2_000);
        m2.reply_to = Some(m1.id);
        let pubmsg = ChatMessage { room: Room::Public, ..msg(a, false, "umum", 3_000) };
        let g = Group { id: Uuid::new_v4(), name: "Tim".into(), admin: me, members: vec![me, a], rev: 3, left: false };
        s1.save_group(&g).unwrap();
        let gm = ChatMessage { room: Room::Group, group: Some(g.id), ..msg(a, false, "dalam grup", 4_000) };
        for m in [&m1, &m2, &pubmsg, &gm] {
            s1.insert(m).unwrap();
        }
        let b = s1.export((me, "Saya".into()), &Scope::All, 9).unwrap();
        assert_eq!(b.messages.len(), 4);
        assert_eq!(b.contacts, vec![BackupContact { id: a, name: "Budi".into() }]);
        let parsed = Backup::parse(&b.to_json().unwrap()).unwrap();
        assert_eq!(parsed, b);

        let s2 = Store::in_memory().unwrap();
        let r = s2.import(&parsed, me, false).unwrap();
        assert_eq!((r.new_messages, r.existing_messages, r.new_contacts, r.new_groups, r.skipped), (4, 0, 1, 1, 0));
        assert_eq!(s2.history(Some(a), 10).unwrap().len(), 2);
        assert_eq!(s2.history(Some(a), 10).unwrap()[1].reply_to, Some(m1.id));
        assert_eq!(s2.history(None, 10).unwrap().len(), 1);
        assert_eq!(s2.group_history(g.id, 10).unwrap().len(), 1);
        assert!(s2.groups().unwrap()[0].left);
        assert_eq!(s2.imported_contacts().unwrap(), vec![(a, "Budi".to_string())]);
        // No key was planted for the contact.
        assert!(s2.known_addrs().unwrap().is_empty());
        assert_eq!(s2.remember_key(a, "Budi", &[9; 32]).unwrap(), None);
        // Mine: the import marks them read; theirs keep their flag.
        // Again: nothing new.
        let r2 = s2.import(&parsed, me, false).unwrap();
        assert_eq!((r2.new_messages, r2.existing_messages, r2.new_contacts, r2.new_groups), (0, 4, 0, 0));
    }

    #[test]
    fn merge_keeps_existing_and_applies_removal() {
        let (me, a) = (Uuid::new_v4(), Uuid::new_v4());
        let s = Store::in_memory().unwrap();
        let m = msg(a, false, "rahasia", 1);
        let local_only = msg(a, true, "hanya di sini", 2);
        s.insert(&m).unwrap();
        s.insert(&local_only).unwrap();
        let mut b = Store::in_memory().unwrap().export((me, "S".into()), &Scope::All, 0).unwrap();
        b.messages.push(BackupMessage {
            id: m.id, peer: a, room: "direct".into(), mine: false, text: "".into(), ts: 1, reply_to: None, read: false, deleted: true, group: None,
        });
        let r = s.import(&b, me, false).unwrap();
        assert_eq!((r.new_messages, r.existing_messages, r.removed_messages), (0, 1, 1));
        assert!(s.get(m.id).unwrap().unwrap().deleted);
        assert_eq!(s.get(local_only.id).unwrap().unwrap().text, "hanya di sini");
    }

    #[test]
    fn rejects_foreign_and_bad_input() {
        let (me, other, a) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let s = Store::in_memory().unwrap();
        let mut b = Store::in_memory().unwrap().export((other, "Orang Lain".into()), &Scope::All, 0).unwrap();
        let err = s.import(&b, me, false).unwrap_err().to_string();
        assert_eq!(err, "akun-lain:Orang Lain");
        b.messages.push(BackupMessage { id: Uuid::new_v4(), peer: a, room: "aneh".into(), mine: false, text: "x".into(), ts: 1, reply_to: None, read: false, deleted: false, group: None });
        b.messages.push(BackupMessage { id: Uuid::new_v4(), peer: a, room: "group".into(), mine: false, text: "x".into(), ts: 1, reply_to: None, read: false, deleted: false, group: None });
        b.messages.push(BackupMessage { id: Uuid::new_v4(), peer: a, room: "direct".into(), mine: false, text: "ok".into(), ts: 1, reply_to: None, read: false, deleted: false, group: None });
        let r = s.import(&b, me, true).unwrap();
        assert_eq!((r.new_messages, r.skipped), (1, 2));
        assert!(Backup::parse(b"{}").is_err());
        assert!(Backup::parse(br#"{"format":"lain"}"#).is_err());
        let mut newer = b.clone();
        newer.version = 99;
        assert!(Backup::parse(&newer.to_json().unwrap()).unwrap_err().to_string().contains("lebih baru"));
    }

    #[test]
    fn scoped_export_and_text() {
        let (me, a, c) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let s = Store::in_memory().unwrap();
        s.remember_key(a, "Budi", &[1; 32]).unwrap();
        s.remember_key(c, "Cici", &[2; 32]).unwrap();
        s.insert(&msg(a, false, "satu", 1_700_000_000_000)).unwrap();
        s.insert(&msg(a, true, "dua", 1_700_000_060_000)).unwrap();
        s.insert(&msg(c, false, "lain", 5)).unwrap();
        let b = s.export((me, "Saya".into()), &Scope::Direct(a), 0).unwrap();
        assert_eq!(b.messages.len(), 2);
        assert_eq!(b.contacts.len(), 1);
        // 1_700_000_000 = 2023-11-14 22:13:20 UTC; +420 min (WIB) = 2023-11-15 05:13.
        let t = b.to_text(420, "Chat dengan Budi");
        assert!(t.contains("--- 2023-11-15 ---"), "{t}");
        assert!(t.contains("[05:13] Budi: satu"), "{t}");
        assert!(t.contains("[05:14] Saya: dua"), "{t}");
        assert_eq!(fmt_time(0, 0), "1970-01-01 00:00");
        assert_eq!(Scope::parse(&format!("direct:{a}")).unwrap(), Scope::Direct(a));
        assert_eq!(Scope::parse("all").unwrap(), Scope::All);
        assert!(Scope::parse("direct:x").is_err() && Scope::parse("drop table").is_err());
        assert_eq!(b.chat_title(&Scope::Direct(a)), "Budi");
        assert_eq!(file_name("Tim/A:B", 1_700_000_000_000, "sapaku"), "Sapaku-Tim_A_B-20231114.sapaku");
        assert_eq!(file_name("Semua chat", 0, "txt"), "Sapaku-cadangan-19700101.txt");
    }
}
