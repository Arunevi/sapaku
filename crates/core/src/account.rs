//! One person, several devices. Every device has its own id and Noise key (as before), plus an
//! *account key* (Ed25519). Linking a device means giving it the account key of another device.
//! Devices with the same account key vouch for each other with a signed claim, so contacts can
//! show them as one person and my own devices can copy chats to each other.

use anyhow::{Context, Result, bail};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use uuid::Uuid;

/// How long a link code works, and how many wrong tries it survives.
pub const LINK_CODE_TTL: Duration = Duration::from_secs(5 * 60);
pub const LINK_MAX_TRIES: u8 = 3;

#[derive(Serialize, Deserialize)]
struct AccountFile {
    secret: String,
}

pub struct Account {
    key: SigningKey,
    path: PathBuf,
}

fn random_seed() -> [u8; 32] {
    let mut s = [0u8; 32];
    s[..16].copy_from_slice(Uuid::new_v4().as_bytes());
    s[16..].copy_from_slice(Uuid::new_v4().as_bytes());
    s
}

fn claim_message(device: Uuid, noise_pub: &[u8; 32]) -> Vec<u8> {
    let mut m = b"sapaku-account-claim-v1".to_vec();
    m.extend_from_slice(device.as_bytes());
    m.extend_from_slice(noise_pub);
    m
}

impl Account {
    /// Loads `account.json` in `dir`, or makes a fresh account for a device on its own.
    pub fn load_or_create(dir: &Path) -> Result<Self> {
        let path = dir.join("account.json");
        if let Ok(b) = std::fs::read(&path) {
            let f: AccountFile = serde_json::from_slice(&b).context("account.json")?;
            let mut seed = [0u8; 32];
            hex::decode_to_slice(&f.secret, &mut seed)?;
            return Ok(Self { key: SigningKey::from_bytes(&seed), path });
        }
        let a = Self { key: SigningKey::from_bytes(&random_seed()), path };
        a.save()?;
        Ok(a)
    }

    fn save(&self) -> Result<()> {
        let f = AccountFile { secret: hex::encode(self.key.to_bytes()) };
        std::fs::write(&self.path, serde_json::to_vec_pretty(&f)?)?;
        Ok(())
    }

    /// The account id: its public key.
    pub fn id(&self) -> [u8; 32] {
        self.key.verifying_key().to_bytes()
    }

    pub fn secret(&self) -> [u8; 32] {
        self.key.to_bytes()
    }

    /// Join the account whose secret is `secret` (this device's old, lonely account is dropped).
    pub fn adopt(&mut self, secret: [u8; 32]) -> Result<()> {
        self.key = SigningKey::from_bytes(&secret);
        self.save()
    }

    /// Leave the account: a fresh one that no other device shares.
    pub fn reset(&mut self) -> Result<()> {
        self.key = SigningKey::from_bytes(&random_seed());
        self.save()
    }

    /// Signature proving this device (`device`, `noise_pub`) belongs to the account.
    pub fn claim(&self, device: Uuid, noise_pub: &[u8; 32]) -> Vec<u8> {
        self.key.sign(&claim_message(device, noise_pub)).to_bytes().to_vec()
    }
}

/// Checks a claim received from a device we are connected to.
pub fn verify_claim(account: &[u8; 32], sig: &[u8], device: Uuid, noise_pub: &[u8; 32]) -> bool {
    let Ok(vk) = VerifyingKey::from_bytes(account) else { return false };
    let Ok(sig) = Signature::from_slice(sig) else { return false };
    vk.verify(&claim_message(device, noise_pub), &sig).is_ok()
}

/// Proof that the person typing the code is looking at the other device's screen. Bound to
/// both Noise keys so it cannot be replayed on another connection.
pub fn link_proof(code: &str, host_key: &[u8; 32], guest_key: &[u8; 32]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"sapaku-link-v1");
    h.update(code.as_bytes());
    h.update(host_key);
    h.update(guest_key);
    h.finalize().into()
}

/// A code shown on this device that another device may use to join the account.
pub struct LinkOffer {
    pub code: String,
    pub expires: Instant,
    pub tries: u8,
}

impl LinkOffer {
    pub fn new() -> Self {
        let n = u32::from_le_bytes(Uuid::new_v4().as_bytes()[..4].try_into().unwrap()) % 1_000_000;
        Self { code: format!("{n:06}"), expires: Instant::now() + LINK_CODE_TTL, tries: 0 }
    }

    pub fn valid(&self) -> bool {
        self.tries < LINK_MAX_TRIES && Instant::now() < self.expires
    }
}

impl Default for LinkOffer {
    fn default() -> Self {
        Self::new()
    }
}

/// Everything one device copies to another of the same account (a chunk of it).
#[derive(Serialize, Deserialize, Default)]
pub struct SyncPayload {
    pub backup: Option<crate::backup::Backup>,
    pub prefs: Vec<SyncPref>,
    /// My display name, if I picked one myself.
    pub name: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct SyncPref {
    pub key: String,
    pub nick: Option<String>,
    pub star: bool,
    pub mute: bool,
}

/// Largest JSON chunk we put in one frame (frames are at most 65535 bytes).
pub const MAX_SYNC_CHUNK: usize = 48 * 1024;

pub fn check_secret_len(b: &[u8]) -> Result<[u8; 32]> {
    match b.try_into() {
        Ok(a) => Ok(a),
        Err(_) => bail!("kunci akun tidak valid"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claim_roundtrip_and_tamper() {
        let d = tempfile::tempdir().unwrap();
        let a = Account::load_or_create(d.path()).unwrap();
        let (dev, key) = (Uuid::new_v4(), [5u8; 32]);
        let sig = a.claim(dev, &key);
        assert!(verify_claim(&a.id(), &sig, dev, &key));
        assert!(!verify_claim(&a.id(), &sig, Uuid::new_v4(), &key));
        assert!(!verify_claim(&a.id(), &sig, dev, &[6u8; 32]));
        assert!(!verify_claim(&[1u8; 32], &sig, dev, &key));
        // Same file, same account.
        assert_eq!(Account::load_or_create(d.path()).unwrap().id(), a.id());
    }

    #[test]
    fn adopt_and_reset() {
        let (d1, d2) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let a = Account::load_or_create(d1.path()).unwrap();
        let mut b = Account::load_or_create(d2.path()).unwrap();
        assert_ne!(a.id(), b.id());
        b.adopt(a.secret()).unwrap();
        assert_eq!(a.id(), b.id());
        assert_eq!(Account::load_or_create(d2.path()).unwrap().id(), a.id());
        b.reset().unwrap();
        assert_ne!(a.id(), b.id());
    }

    #[test]
    fn link_offer_expires_after_wrong_tries() {
        let mut o = LinkOffer::new();
        assert_eq!(o.code.len(), 6);
        assert!(o.valid());
        o.tries = LINK_MAX_TRIES;
        assert!(!o.valid());
        assert_ne!(link_proof("123456", &[1; 32], &[2; 32]), link_proof("123456", &[1; 32], &[3; 32]));
    }
}
