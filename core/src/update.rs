//! "Check for updates": the latest release of the project on GitHub.

use crate::net::http::Http;

/// The repository from Cargo.toml, "owner/name".
pub fn repository() -> &'static str {
    env!("CARGO_PKG_REPOSITORY").trim_start_matches("https://github.com/").trim_end_matches('/')
}

pub fn releases_page() -> String {
    format!("https://github.com/{}/releases", repository())
}

/// The newest published version if it is newer than this one, None if this one is current.
pub fn newer_release() -> Result<Option<String>, String> {
    let http = Http::new()?;
    let url = format!("https://api.github.com/repos/{}/releases/latest", repository());
    let mut response = http.send("GET", &url, &[("Accept", "application/vnd.github+json")], &[])?;
    match response.status {
        200 => {}
        404 => return Ok(None),
        code => return Err(crate::i18n::fmt1("err.github_code", &code.to_string())),
    }
    let body: serde_json::Value = serde_json::from_str(&response.text()?).map_err(|e| e.to_string())?;
    let tag = body["tag_name"].as_str().unwrap_or_default().trim_start_matches('v').to_string();
    Ok(is_newer(&tag, env!("CARGO_PKG_VERSION")).then_some(tag))
}

fn parts(version: &str) -> Vec<u64> {
    version.split(['.', '-']).map_while(|p| p.parse().ok()).collect()
}

fn is_newer(candidate: &str, current: &str) -> bool {
    let (a, b) = (parts(candidate), parts(current));
    !a.is_empty() && a > b
}

#[cfg(test)]
mod tests {
    use super::is_newer;

    #[test]
    fn versions_compare_by_number() {
        assert!(is_newer("0.10.0", "0.9.3"));
        assert!(is_newer("1.0.0", "0.3.0"));
        assert!(!is_newer("0.3.0", "0.3.0"));
        assert!(!is_newer("0.2.9", "0.3.0"));
        assert!(!is_newer("", "0.3.0"));
    }
}
