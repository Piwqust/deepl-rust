//! Sealing the sign-in and the history on Linux, in place of Windows DPAPI: ChaCha20-Poly1305 with
//! a random 256-bit key that the desktop's keyring holds (the Secret Service: GNOME Keyring,
//! KWallet, KeePassXC). Without a keyring (a bare window manager, a server) the key sits in a file
//! beside the data that only this user may read; that keeps the files from other users, not from
//! someone who can read this user's files, and the log says so.

use std::path::PathBuf;
use std::sync::OnceLock;

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};

const MAGIC: &[u8; 4] = b"DRS1";
const KEY_FILE: &str = "store.key";

/// `$XDG_DATA_HOME/deepl-rust`, by default `~/.local/share/deepl-rust`.
pub fn data_dir() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| super::super::shell::home().join(".local/share"))
        .join("deepl-rust")
}

/// Where the key came from, for the log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeySource {
    Keyring,
    File,
}

static KEY: OnceLock<Option<([u8; 32], KeySource)>> = OnceLock::new();

const ATTRIBUTES: [(&str, &str); 2] = [("application", "deepl-rust"), ("purpose", "store-key")];

fn keyring_key(create: bool) -> Option<[u8; 32]> {
    super::portal::block_on(async {
        let keyring = oo7::Keyring::new().await.ok()?;
        let _ = keyring.unlock().await;
        if let Some(item) = keyring.search_items(&ATTRIBUTES).await.ok()?.into_iter().next() {
            let secret = item.secret().await.ok()?;
            return secret.as_bytes().try_into().ok();
        }
        if !create {
            return None;
        }
        let mut key = [0u8; 32];
        getrandom::fill(&mut key).ok()?;
        keyring.create_item("DeepL Rust storage key", &ATTRIBUTES, key.to_vec(), true).await.ok()?;
        Some(key)
    })
}

fn file_key(dir: &std::path::Path) -> Option<[u8; 32]> {
    use std::os::unix::fs::OpenOptionsExt;
    let path = dir.join(KEY_FILE);
    if let Ok(bytes) = std::fs::read(&path) {
        return bytes.as_slice().try_into().ok();
    }
    std::fs::create_dir_all(dir).ok()?;
    let mut key = [0u8; 32];
    getrandom::fill(&mut key).ok()?;
    let mut file = std::fs::OpenOptions::new().create_new(true).write(true).mode(0o600).open(&path).ok()?;
    std::io::Write::write_all(&mut file, &key).ok()?;
    Some(key)
}

/// The key: a file key already in use stays in use (so the data stays readable), else the
/// keyring's, else a new file key.
fn key() -> Option<&'static ([u8; 32], KeySource)> {
    KEY.get_or_init(|| {
        let dir = data_dir();
        if dir.join(KEY_FILE).exists() {
            return file_key(&dir).map(|k| (k, KeySource::File));
        }
        // Tests never touch the owner's keyring.
        if !cfg!(test) && std::env::var_os("DEEPL_RUST_NO_KEYRING").is_none() {
            if let Some(key) = keyring_key(true) {
                return Some((key, KeySource::Keyring));
            }
        }
        file_key(&dir).map(|k| (k, KeySource::File))
    })
    .as_ref()
}

pub fn key_source() -> Option<KeySource> {
    key().map(|(_, source)| *source)
}

pub fn seal(data: &[u8]) -> Option<Vec<u8>> {
    seal_with(&key()?.0, data)
}

pub fn unseal(data: &[u8]) -> Option<Vec<u8>> {
    unseal_with(&key()?.0, data)
}

fn seal_with(key: &[u8; 32], data: &[u8]) -> Option<Vec<u8>> {
    let cipher = ChaCha20Poly1305::new(Key::from_slice(key));
    let mut nonce = [0u8; 12];
    getrandom::fill(&mut nonce).ok()?;
    let sealed = cipher.encrypt(Nonce::from_slice(&nonce), data).ok()?;
    let mut out = Vec::with_capacity(4 + 12 + sealed.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&sealed);
    Some(out)
}

fn unseal_with(key: &[u8; 32], data: &[u8]) -> Option<Vec<u8>> {
    let rest = data.strip_prefix(MAGIC)?;
    if rest.len() < 12 {
        return None;
    }
    let (nonce, sealed) = rest.split_at(12);
    ChaCha20Poly1305::new(Key::from_slice(key)).decrypt(Nonce::from_slice(nonce), sealed).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seal_round_trip_with_a_file_key() {
        let dir = std::env::temp_dir().join(format!("deepl-rust-seal-{}-{}", std::process::id(), crate::util::random_hex(4)));
        let key = file_key(&dir).unwrap();
        // The same key comes back from the file.
        assert_eq!(file_key(&dir), Some(key));
        let sealed = seal_with(&key, b"session token").unwrap();
        assert!(sealed.starts_with(MAGIC));
        assert!(!sealed.windows(13).any(|w| w == b"session token"));
        assert_eq!(unseal_with(&key, &sealed).unwrap(), b"session token");
        let mut tampered = sealed.clone();
        *tampered.last_mut().unwrap() ^= 1;
        assert!(unseal_with(&key, &tampered).is_none());
        assert!(unseal_with(&[7u8; 32], &sealed).is_none());
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.join(KEY_FILE)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let _ = std::fs::remove_dir_all(&dir);
    }
}