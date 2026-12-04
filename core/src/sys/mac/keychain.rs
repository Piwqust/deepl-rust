//! DPAPI's role on macOS: a random 256-bit key lives in the login Keychain as a generic password,
//! and the files (sign-in, history, proxy password) are sealed with it (XChaCha20-Poly1305), so a
//! large history never sits in a Keychain item and a copied file is useless on another account.
//!
//! The key is made once. A Keychain that refuses (locked, or the owner clicked Deny) never
//! causes a new key: that would make every sealed file unreadable.

use std::sync::Mutex;

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};

#[cfg(not(test))]
const SERVICE: &str = "DeepL Rust";
#[cfg(not(test))]
const ACCOUNT: &str = "file key";
const MAGIC: &[u8; 4] = b"DRK1";
const NONCE: usize = 24;
/// errSecItemNotFound.
#[cfg(not(test))]
const NOT_FOUND: i32 = -25300;

static KEY: Mutex<Option<[u8; 32]>> = Mutex::new(None);

fn key() -> Option<[u8; 32]> {
    let mut slot = KEY.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(key) = *slot {
        return Some(key);
    }
    let key = load_or_create()?;
    *slot = Some(key);
    Some(key)
}

/// Tests never touch the owner's Keychain: one key per test process.
#[cfg(test)]
fn load_or_create() -> Option<[u8; 32]> {
    let mut key = [0u8; 32];
    getrandom::fill(&mut key).ok()?;
    Some(key)
}

#[cfg(not(test))]
fn load_or_create() -> Option<[u8; 32]> {
    use security_framework::passwords::{generic_password, set_generic_password, PasswordOptions};
    match generic_password(PasswordOptions::new_generic_password(SERVICE, ACCOUNT)) {
        Ok(stored) if stored.len() == 32 => {
            let mut key = [0u8; 32];
            key.copy_from_slice(&stored);
            Some(key)
        }
        Ok(_) => None,
        Err(e) if e.code() == NOT_FOUND => {
            let mut key = [0u8; 32];
            getrandom::fill(&mut key).ok()?;
            set_generic_password(SERVICE, ACCOUNT, &key).ok()?;
            Some(key)
        }
        Err(_) => None,
    }
}

pub fn seal(data: &[u8]) -> Option<Vec<u8>> {
    let cipher = XChaCha20Poly1305::new_from_slice(&key()?).ok()?;
    let mut nonce = [0u8; NONCE];
    getrandom::fill(&mut nonce).ok()?;
    let sealed = cipher.encrypt(XNonce::from_slice(&nonce), data).ok()?;
    let mut out = Vec::with_capacity(MAGIC.len() + NONCE + sealed.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&sealed);
    Some(out)
}

pub fn open(data: &[u8]) -> Option<Vec<u8>> {
    let rest = data.strip_prefix(MAGIC.as_slice())?;
    if rest.len() < NONCE {
        return None;
    }
    let (nonce, sealed) = rest.split_at(NONCE);
    let cipher = XChaCha20Poly1305::new_from_slice(&key()?).ok()?;
    cipher.decrypt(XNonce::from_slice(nonce), sealed).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sealed_data_opens_and_tampering_is_caught() {
        let sealed = seal(b"very-secret-value").unwrap();
        assert!(!sealed.windows(6).any(|w| w == b"secret"));
        assert_eq!(open(&sealed).unwrap(), b"very-secret-value");
        let mut broken = sealed.clone();
        *broken.last_mut().unwrap() ^= 1;
        assert!(open(&broken).is_none());
        assert!(open(b"DRK1short").is_none());
    }
}
