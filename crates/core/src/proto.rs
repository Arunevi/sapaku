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

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Room {
    /// One-to-one chat with the peer on the other end of the connection.
    Direct,
    /// The shared room everyone online receives.
    Public,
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
}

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
