//! Wire formats: UDP discovery beacons and the messages sent over encrypted TCP.

use serde::{Deserialize, Serialize};
use std::net::Ipv4Addr;
use uuid::Uuid;

pub const PROTO_VERSION: u16 = 1;
pub const MAGIC: [u8; 4] = *b"SPLN";
pub const DISCOVERY_PORT: u16 = 47700;
pub const DEFAULT_TCP_PORT: u16 = 47701;
pub const MULTICAST_ADDR: Ipv4Addr = Ipv4Addr::new(239, 255, 77, 77);
/// Noise pattern used for every TCP connection.
pub const NOISE_PARAMS: &str = "Noise_XX_25519_ChaChaPoly_BLAKE2s";
/// Plaintext bytes per file chunk (a Noise message is at most 65535 bytes incl. 16-byte tag).
pub const CHUNK_SIZE: usize = 64 * 1024 - 64;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Online,
    Busy,
    Away,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Room {
    /// One-to-one chat with the peer on the other end of the connection.
    #[default]
    Direct,
    /// The shared room everyone online receives.
    Public,
    /// A group chat (see [`Wire::GroupChat`]). Added last; never sent inside `Chat`, `Reply`
    /// or `Typing`, so older versions never meet it.
    Group,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Beacon {
    pub magic: [u8; 4],
    pub version: u16,
    pub id: Uuid,
    pub name: String,
    pub status: Status,
    pub tcp_port: u16,
    pub pubkey: [u8; 32],
    /// Sent once when the app closes so others mark us offline immediately.
    pub bye: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum Wire {
    Hello { id: Uuid, name: String, status: Status, version: u16, tcp_port: u16 },
    Chat { msg_id: Uuid, ts: i64, text: String, room: Room },
    Ack { msg_id: Uuid },
    Typing { typing: bool, room: Room },
    Status { name: String, status: Status },
    FileOffer { transfer_id: Uuid, name: String, size: u64, sha256: [u8; 32] },
    FileAccept { transfer_id: Uuid },
    FileReject { transfer_id: Uuid },
    FileCancel { transfer_id: Uuid },
    /// First frame on a dedicated data connection opened by the receiver.
    FileStream { transfer_id: Uuid },
    Ping,
    Pong,
    /// Profile photo (small JPEG), sent after Hello and whenever it changes. Empty = no photo.
    /// Added last so older versions just ignore it as an unknown message.
    Photo { jpeg: Vec<u8> },
    /// Call signaling (ring, answer, hang up, WebRTC offer/answer) as opaque JSON text from
    /// the UI. The audio and video themselves go straight between the two devices.
    /// Added last so older versions just ignore it as an unknown message.
    Signal { data: String },
    /// What else this version understands (sent right after Hello). Older versions ignore it
    /// and are treated as level 0: they only get plain `Chat`.
    Caps { level: u16 },
    /// A chat message that answers an earlier one. Only sent to peers with `Caps >= 1`.
    Reply { msg_id: Uuid, ts: i64, text: String, room: Room, reply_to: Uuid },
    /// The receiver opened the direct chat: these messages from the sender were read.
    Read { msg_ids: Vec<Uuid> },
    /// The sender removed one of their messages for everyone.
    Delete { msg_id: Uuid },
    /// The whole group as the sender knows it now (made, renamed, members added or removed,
    /// someone left). Only sent to peers with `Caps >= 2`.
    GroupInfo { group_id: Uuid, name: String, admin: Uuid, members: Vec<Uuid>, rev: i64 },
    /// A message in a group, sent by its writer to each member directly.
    GroupChat { group_id: Uuid, msg_id: Uuid, ts: i64, text: String, reply_to: Option<Uuid> },
    /// "This device belongs to account `account`": a signature by the account key over this
    /// device's id and Noise key. Sent after Hello to peers with `Caps >= 3`.
    AccountClaim { account: [u8; 32], sig: Vec<u8> },
    /// A new device asks to join my account; `proof` comes from the code shown on my screen.
    LinkRequest { proof: [u8; 32] },
    /// The code was right: the account key, for the new device to adopt.
    LinkGrant { secret: [u8; 32] },
    /// The code was wrong or expired.
    LinkDeny,
    /// A chunk of JSON (`SyncPayload`) copied from another device of my own account.
    SyncBatch { data: Vec<u8> },
}

/// Features this version adds on top of `PROTO_VERSION` (see [`Wire::Caps`]).
/// 1: replies, read receipts, delete. 2: groups. 3: accounts (linked devices).
pub const CAPS_LEVEL: u16 = 3;

pub fn encode<T: Serialize>(v: &T) -> anyhow::Result<Vec<u8>> {
    Ok(postcard::to_stdvec(v)?)
}

pub fn decode<'a, T: Deserialize<'a>>(b: &'a [u8]) -> anyhow::Result<T> {
    Ok(postcard::from_bytes(b)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let w = Wire::Chat { msg_id: Uuid::new_v4(), ts: 5, text: "halo".into(), room: Room::Public };
        let b = encode(&w).unwrap();
        assert_eq!(decode::<Wire>(&b).unwrap(), w);
    }
}
