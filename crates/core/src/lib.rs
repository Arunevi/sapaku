//! Core of the LAN chat app: discovery, encrypted chat and file transfer. No UI code.

pub mod account;
pub mod backup;
pub mod node;
pub mod proto;
pub mod secure;
pub mod store;

pub use node::{Direction, Event, MAX_PHOTO_BYTES, MAX_SIGNAL_BYTES, Node, NodeOptions, PeerView, Profile, TransferState, TransferView};
pub use proto::{Room, Status};
pub use backup::{Backup, ImportReport, Scope};
pub use store::{ChatMessage, ContactPref, Group};
