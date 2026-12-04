//! Files in %LOCALAPPDATA%\DeepL Rust. The sign-in and the history are encrypted with Windows DPAPI
//! for this Windows user. The log records events and timings only: no texts and no tokens.
//!
//! On macOS the folder is ~/Library/Application Support/DeepLRust and the same files are sealed
//! with a key kept in the login Keychain (`sys::mac::keychain`).

use std::fs;
use std::io::Write;
use std::path::PathBuf;
#[cfg(windows)]
use std::ptr::{null, null_mut};

use serde_json::Value;
#[cfg(windows)]
use windows_sys::Win32::Foundation::{LocalFree, SYSTEMTIME};
#[cfg(windows)]
use windows_sys::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};
#[cfg(windows)]
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

#[derive(Clone)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(dir: PathBuf) -> Store {
        Store { dir }
    }

    #[cfg(windows)]
    pub fn default_dir() -> PathBuf {
        local_app_data().join("DeepLRust")
    }

    #[cfg(target_os = "macos")]
    pub fn default_dir() -> PathBuf {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        home.join("Library").join("Application Support").join("DeepLRust")
    }

    /// `$XDG_DATA_HOME/deepl-rust` (by default `~/.local/share/deepl-rust`).
    #[cfg(target_os = "linux")]
    pub fn default_dir() -> PathBuf {
        crate::sys::linux::seal::data_dir()
    }

    /// The app used to be called Tolmach and kept its files in %LOCALAPPDATA%\Tolmach. On the
    /// first start under the new name the sign-in, history and settings move over, so nobody has
    /// to sign in again. DPAPI ties the files to the Windows user, not to the folder.
    #[cfg(windows)]
    pub fn adopt_old_files(dir: &std::path::Path) {
        let old = local_app_data().join("Tolmach");
        if dir.exists() || !old.is_dir() {
            return;
        }
        if fs::create_dir_all(dir).is_err() {
            return;
        }
        for name in ["client.json", "session.bin", "history.bin", "settings.json"] {
            let _ = fs::copy(old.join(name), dir.join(name));
        }
    }

    /// Nothing to adopt on macOS: no earlier version ran there.
    #[cfg(not(windows))]
    pub fn adopt_old_files(_dir: &std::path::Path) {}

    pub fn dir(&self) -> &PathBuf {
        &self.dir
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    pub fn exists(&self, name: &str) -> bool {
        self.path(name).exists()
    }

    pub fn read_json(&self, name: &str) -> Option<Value> {
        serde_json::from_slice(&fs::read(self.path(name)).ok()?).ok()
    }

    pub fn write_json(&self, name: &str, value: &Value) -> Result<(), String> {
        let text = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
        self.write(name, &text)
    }

    pub fn read_secret(&self, name: &str) -> Option<Vec<u8>> {
        dpapi(&fs::read(self.path(name)).ok()?, false)
    }

    pub fn read_secret_json(&self, name: &str) -> Option<Value> {
        serde_json::from_slice(&self.read_secret(name)?).ok()
    }

    pub fn write_secret(&self, name: &str, data: &[u8]) -> Result<(), String> {
        let sealed = dpapi(data, true).ok_or_else(|| crate::i18n::tr("err.dpapi"))?;
        self.write(name, &sealed)
    }

    pub fn write_secret_json(&self, name: &str, value: &Value) -> Result<(), String> {
        self.write_secret(name, value.to_string().as_bytes())
    }

    pub fn remove(&self, name: &str) {
        let _ = fs::remove_file(self.path(name));
    }

    // Written to a side file first, so a crash never leaves a half-written file.
    fn write(&self, name: &str, data: &[u8]) -> Result<(), String> {
        let attempt = || -> std::io::Result<()> {
            fs::create_dir_all(&self.dir)?;
            let temporary = self.path(&format!("{name}.new"));
            fs::write(&temporary, data)?;
            fs::rename(&temporary, self.path(name))
        };
        attempt().map_err(|e| crate::i18n::fmt2("err.save_file", name, &e.to_string()))
    }

    pub fn log(&self, line: &str) {
        let path = self.path("log.txt");
        if fs::metadata(&path).map(|m| m.len() > 300_000).unwrap_or(false) {
            let _ = fs::rename(&path, self.path("log.old.txt"));
        }
        let stamp = local_time();
        let _ = fs::create_dir_all(&self.dir);
        if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(file, "{stamp} {line}");
        }
    }

    /// Takes over the sign-in of the earlier CopyCopy (same Windows user, same DPAPI key, same
    /// redirect ports), so the owner does not have to sign in again. The old files stay in place.
    #[cfg(windows)]
    pub fn import_copycopy(&self) -> bool {
        if self.exists("session.bin") {
            return false;
        }
        let old = local_app_data().join("CopyCopyRust");
        let (client, session) = (old.join("client.json"), old.join("session.bin"));
        if !client.exists() || !session.exists() {
            return false;
        }
        let copied = fs::create_dir_all(&self.dir).is_ok()
            && fs::copy(&client, self.path("client.json")).is_ok()
            && fs::copy(&session, self.path("session.bin")).is_ok();
        if copied && self.read_secret_json("session.bin").is_some() {
            self.log("sign-in imported from CopyCopy");
            true
        } else {
            self.remove("client.json");
            self.remove("session.bin");
            false
        }
    }

    /// CopyCopy never ran on macOS.
    #[cfg(not(windows))]
    pub fn import_copycopy(&self) -> bool {
        false
    }
}

/// "2026-12-04 13:05:09.123" in local time, for the log.
#[cfg(windows)]
fn local_time() -> String {
    let mut now: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut now) };
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
        now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond, now.wMilliseconds)
}

#[cfg(unix)]
fn local_time() -> String {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let seconds = since.as_secs() as libc::time_t;
    let mut parts: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&seconds, &mut parts) };
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}", parts.tm_year + 1900, parts.tm_mon + 1, parts.tm_mday,
        parts.tm_hour, parts.tm_min, parts.tm_sec, since.subsec_millis())
}

#[cfg(windows)]
fn local_app_data() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

#[cfg(windows)]
fn dpapi(data: &[u8], protect: bool) -> Option<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
    unsafe {
        let ok = if protect {
            CryptProtectData(&input, null(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut output)
        } else {
            CryptUnprotectData(&input, null_mut(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut output)
        };
        if ok == 0 {
            return None;
        }
        let result = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData as _);
        Some(result)
    }
}

/// macOS: the files are sealed with a key from the Keychain instead of DPAPI.
#[cfg(target_os = "macos")]
fn dpapi(data: &[u8], protect: bool) -> Option<Vec<u8>> {
    if protect {
        crate::sys::mac::keychain::seal(data)
    } else {
        crate::sys::mac::keychain::open(data)
    }
}

/// Linux: the files are sealed with a key from the Secret Service (or a private key file)
/// instead of DPAPI (`sys::linux::seal`).
#[cfg(target_os = "linux")]
fn dpapi(data: &[u8], protect: bool) -> Option<Vec<u8>> {
    if protect {
        crate::sys::linux::seal::seal(data)
    } else {
        crate::sys::linux::seal::unseal(data)
    }
}

#[cfg(test)]
pub fn temp_store(tag: &str) -> Store {
    let dir = std::env::temp_dir().join(format!("deepl-rust-test-{tag}-{}-{}", std::process::id(), crate::util::random_hex(4)));
    Store::new(dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn secrets_are_not_readable_on_disk() {
        let store = temp_store("store");
        store.write_secret_json("s.bin", &json!({ "token": "very-secret-value" })).unwrap();
        let raw = fs::read(store.path("s.bin")).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("very-secret-value"));
        assert_eq!(store.read_secret_json("s.bin").unwrap()["token"], "very-secret-value");
        let _ = fs::remove_dir_all(store.dir());
    }
}
