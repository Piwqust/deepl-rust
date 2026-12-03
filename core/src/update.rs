//! Updates from the project's GitHub releases: find the newest release, download its
//! `deepl-rust.exe`, check it against the published SHA-256, and put it in place of the running
//! file. Windows lets a running program be renamed but not overwritten, so the old file moves
//! aside (`deepl-rust.old.exe`) and is deleted by the next start.

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::net::http::Http;

/// The asset every release carries (see .github/workflows/release.yml).
const EXE_ASSET: &str = "deepl-rust.exe";
const SHA_ASSET: &str = "deepl-rust.exe.sha256";

/// The repository from Cargo.toml, "owner/name".
pub fn repository() -> &'static str {
    env!("CARGO_PKG_REPOSITORY").trim_start_matches("https://github.com/").trim_end_matches('/')
}

pub fn releases_page() -> String {
    format!("https://github.com/{}/releases", repository())
}

/// This build's version. `DEEPL_RUST_PRETEND_VERSION` stands in for it, so an update can be
/// tried end to end on a build that is already current.
pub fn current_version() -> String {
    std::env::var("DEEPL_RUST_PRETEND_VERSION").ok().filter(|v| !v.trim().is_empty()).unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string())
}

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: String,
    pub exe_url: String,
    pub sha_url: Option<String>,
}

/// The newest published release if it is newer than this build, None if this one is current.
pub fn newer_release() -> Result<Option<Release>, String> {
    let http = Http::new()?;
    let url = format!("https://api.github.com/repos/{}/releases/latest", repository());
    let mut response = http.send("GET", &url, &[("Accept", "application/vnd.github+json")], &[])?;
    match response.status {
        200 => {}
        404 => return Ok(None),
        code => return Err(crate::i18n::fmt1("err.github_code", &code.to_string())),
    }
    let body: serde_json::Value = serde_json::from_str(&response.text()?).map_err(|e| e.to_string())?;
    Ok(parse_release(&body).filter(|r| is_newer(&r.version, &current_version())))
}

fn parse_release(body: &serde_json::Value) -> Option<Release> {
    let version = body["tag_name"].as_str()?.trim_start_matches('v').to_string();
    let assets = body["assets"].as_array()?;
    let url_of = |name: &str| {
        assets
            .iter()
            .find(|a| a["name"].as_str() == Some(name))
            .and_then(|a| a["browser_download_url"].as_str())
            .map(str::to_string)
    };
    Some(Release { version, exe_url: url_of(EXE_ASSET)?, sha_url: url_of(SHA_ASSET) })
}

/// Downloads the release into `folder` and checks its hash. Returns the verified file.
pub fn download(release: &Release, folder: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let http = Http::new()?;
    let target = folder.join(format!("deepl-rust-{}.exe", release.version));
    http.download(&release.exe_url, &target)?;
    let expected = match &release.sha_url {
        Some(url) => {
            let mut response = http.send_with("GET", url, &[], crate::net::http::Body::Empty, true)?;
            if response.status != 200 {
                let _ = std::fs::remove_file(&target);
                return Err(crate::i18n::fmt1("err.download_code", &response.status.to_string()));
            }
            Some(response.text()?)
        }
        None => None,
    };
    let actual = sha256_of(&target)?;
    if let Some(expected) = expected {
        let expected = expected.split_whitespace().next().unwrap_or_default().to_ascii_lowercase();
        if expected != actual {
            let _ = std::fs::remove_file(&target);
            return Err(format!("SHA-256 mismatch: expected {expected}, got {actual}"));
        }
    }
    Ok(target)
}

fn sha256_of(path: &Path) -> Result<String, String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut chunk = vec![0u8; 256 * 1024];
    loop {
        let n = file.read(&mut chunk).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&chunk[..n]);
    }
    Ok(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Where the running file moves when a new one takes its place.
pub fn old_path(exe: &Path) -> PathBuf {
    exe.with_file_name(format!("{}.old.exe", exe.file_stem().and_then(|s| s.to_str()).unwrap_or("deepl-rust")))
}

/// Puts `new_file` where `exe` is. The old file is kept beside it until the next start; if the
/// copy fails it goes back, so a failed update never leaves the program missing.
pub fn install(new_file: &Path, exe: &Path) -> Result<(), String> {
    let old = old_path(exe);
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old).map_err(|e| format!("rename: {e}"))?;
    if let Err(e) = std::fs::copy(new_file, exe) {
        let _ = std::fs::remove_file(exe);
        let _ = std::fs::rename(&old, exe);
        return Err(format!("copy: {e}"));
    }
    let _ = std::fs::remove_file(new_file);
    Ok(())
}

/// After a start: removes what the last update left behind.
pub fn clean_up(exe: &Path, folder: &Path) {
    let _ = std::fs::remove_file(old_path(exe));
    if let Ok(entries) = std::fs::read_dir(folder) {
        for entry in entries.flatten() {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn parts(version: &str) -> Vec<u64> {
    version.split(['.', '-']).map_while(|p| p.parse().ok()).collect()
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    let (a, b) = (parts(candidate), parts(current));
    !a.is_empty() && a > b
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn versions_compare_by_number() {
        assert!(is_newer("0.10.0", "0.9.3"));
        assert!(is_newer("1.0.0", "0.3.0"));
        assert!(!is_newer("0.3.0", "0.3.0"));
        assert!(!is_newer("0.2.9", "0.3.0"));
        assert!(!is_newer("", "0.3.0"));
    }

    #[test]
    fn release_assets_are_found() {
        let body = json!({
            "tag_name": "v0.7.1",
            "assets": [
                { "name": "deepl-rust-v0.7.1-windows-x64.zip", "browser_download_url": "https://x/zip" },
                { "name": "deepl-rust.exe", "browser_download_url": "https://x/exe" },
                { "name": "deepl-rust.exe.sha256", "browser_download_url": "https://x/sha" },
            ]
        });
        let release = parse_release(&body).unwrap();
        assert_eq!(release, Release { version: "0.7.1".into(), exe_url: "https://x/exe".into(), sha_url: Some("https://x/sha".into()) });
        assert!(parse_release(&json!({ "tag_name": "v1.0.0", "assets": [] })).is_none(), "no exe, no update");
    }

    #[test]
    fn install_swaps_and_cleans_up() {
        let dir = std::env::temp_dir().join(format!("deepl-rust-update-{}", std::process::id()));
        let staging = dir.join("staging");
        std::fs::create_dir_all(&staging).unwrap();
        let exe = dir.join("deepl-rust.exe");
        let new_file = staging.join("deepl-rust-9.9.9.exe");
        std::fs::write(&exe, b"old").unwrap();
        std::fs::write(&new_file, b"new").unwrap();
        install(&new_file, &exe).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        assert_eq!(std::fs::read(old_path(&exe)).unwrap(), b"old");
        assert!(!new_file.exists());
        clean_up(&exe, &staging);
        assert!(!old_path(&exe).exists());
        assert_eq!(sha256_of(&exe).unwrap(), "11507a0e2f5e69d5dfa40a62a1bd7b6ee57e6bcd85c67c9b8431b36fff21c437");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
