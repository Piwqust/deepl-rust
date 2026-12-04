//! HTTP on macOS: reqwest's blocking client on the system TLS stack (Security.framework, the
//! Keychain's trust settings), the system proxy from System Settings, HTTP/2 and connections kept
//! open and reused. The same public surface as the WinHTTP version: `Http`, `Response`, `Body`,
//! `set_proxy`, and the same rules: plain HTTP only to this computer, redirects never carry the
//! sign-in token, a proxy chosen in the settings for everything except loopback.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use reqwest::blocking::Client;
use reqwest::redirect::Policy;

pub use super::url::Url;

const USER_AGENT: &str = concat!("DeepL-Rust/", env!("CARGO_PKG_VERSION"));
const MAX_BODY: usize = 8 * 1024 * 1024;
const MAX_DOWNLOAD: u64 = 512 * 1024 * 1024;

pub struct Http {
    /// Clients by (proxy, follow redirects); a client holds its own pool of open connections.
    clients: Mutex<HashMap<(Route, bool), Client>>,
}

#[derive(Clone, PartialEq, Eq, Hash)]
enum Route {
    /// This computer: never through a proxy.
    Direct,
    /// The system's proxy settings.
    System,
    /// The proxy chosen in the settings: address, user, password.
    Chosen(String, String, String),
}

pub struct Response {
    inner: reqwest::blocking::Response,
    pub status: u16,
}

pub enum Body<'a> {
    Empty,
    Bytes(&'a [u8]),
}

/// A proxy chosen in the settings: "host:port", user, password. None: the system's settings.
static PROXY: Mutex<Option<(String, String, String)>> = Mutex::new(None);

/// Sets the proxy for every later request to DeepL (loopback requests always go direct).
pub fn set_proxy(address: &str, user: &str, password: &str) {
    let value = (!address.trim().is_empty()).then(|| (address.trim().to_string(), user.to_string(), password.to_string()));
    *PROXY.lock().unwrap_or_else(|e| e.into_inner()) = value;
}

fn describe(error: &reqwest::Error) -> String {
    let key = if error.is_timeout() {
        "err.net_timeout"
    } else if error.is_connect() {
        "err.net_conn"
    } else {
        "err.net_other"
    };
    // The innermost cause says what actually failed (DNS, TLS, refused).
    let mut cause: &dyn std::error::Error = error;
    while let Some(next) = cause.source() {
        cause = next;
    }
    crate::i18n::fmt2("err.http_detail", &crate::i18n::tr(key), &cause.to_string())
}

fn build(route: &Route, follow: bool) -> Result<Client, String> {
    let policy = if follow {
        // Like WinHTTP's DISALLOW_HTTPS_TO_HTTP: a redirect to plain HTTP ends the request.
        Policy::custom(|attempt| {
            if attempt.previous().len() >= 10 {
                attempt.error("too many redirects")
            } else if attempt.url().scheme() != "https" {
                attempt.stop()
            } else {
                attempt.follow()
            }
        })
    } else {
        Policy::none()
    };
    let mut builder = Client::builder()
        .user_agent(USER_AGENT)
        .redirect(policy)
        .connect_timeout(Duration::from_secs(8))
        // Event streams stay open as long as an answer is being written: no overall limit.
        .timeout(None::<Duration>)
        .tcp_keepalive(Duration::from_secs(30))
        .pool_idle_timeout(Duration::from_secs(90));
    match route {
        Route::Direct => builder = builder.no_proxy(),
        Route::System => {}
        Route::Chosen(address, user, password) => {
            let url = if address.contains("://") { address.clone() } else { format!("http://{address}") };
            let mut proxy = reqwest::Proxy::all(&url).map_err(|e| describe(&e))?;
            if !user.is_empty() {
                proxy = proxy.basic_auth(user, password);
            }
            builder = builder.proxy(proxy);
        }
    }
    builder.build().map_err(|e| describe(&e))
}

impl Http {
    pub fn new() -> Result<Http, String> {
        let http = Http { clients: Mutex::new(HashMap::new()) };
        // Fail now, as WinHttpOpen would, if the TLS stack cannot start.
        http.client(&Route::System, false)?;
        Ok(http)
    }

    fn client(&self, route: &Route, follow: bool) -> Result<Client, String> {
        let mut clients = self.clients.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(client) = clients.get(&(route.clone(), follow)) {
            return Ok(client.clone());
        }
        let client = build(route, follow)?;
        // A changed proxy leaves its old clients behind; drop them with their connections.
        clients.retain(|(r, _), _| !matches!(r, Route::Chosen(..)) || r == route);
        clients.insert((route.clone(), follow), client.clone());
        Ok(client)
    }

    pub fn send(&self, method: &str, url: &str, headers: &[(&str, &str)], body: &[u8]) -> Result<Response, String> {
        let body = if body.is_empty() { Body::Empty } else { Body::Bytes(body) };
        self.send_with(method, url, headers, body, false)
    }

    /// `follow`: redirects are followed only for requests that carry no sign-in token.
    pub fn send_with(&self, method: &str, url: &str, headers: &[(&str, &str)], body: Body, follow: bool) -> Result<Response, String> {
        let parsed = Url::parse(url)?;
        // Plain HTTP exists only for the local test server.
        if !parsed.secure && !parsed.is_loopback() {
            return Err(crate::i18n::tr("err.insecure_url"));
        }
        if follow && headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("Authorization")) {
            return Err(crate::i18n::tr("err.auth_redirect"));
        }
        for (name, value) in headers {
            if value.contains(['\r', '\n']) || name.contains(['\r', '\n', ':']) {
                return Err(crate::i18n::tr("err.invalid_header"));
            }
        }
        let route = if parsed.is_loopback() {
            Route::Direct
        } else {
            match PROXY.lock().unwrap_or_else(|e| e.into_inner()).clone() {
                Some((address, user, password)) => Route::Chosen(address, user, password),
                None => Route::System,
            }
        };
        let client = self.client(&route, follow)?;
        let method = reqwest::Method::from_bytes(method.as_bytes()).map_err(|_| crate::i18n::tr("err.invalid_header"))?;
        let mut request = client.request(method, url);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        if let Body::Bytes(bytes) = body {
            request = request.body(bytes.to_vec());
        }
        let inner = request.send().map_err(|e| describe(&e))?;
        let status = inner.status().as_u16();
        Ok(Response { inner, status })
    }

    /// One file in a multipart form, as the document upload of DeepL expects it.
    pub fn put_file(&self, url: &str, field: &str, path: &Path) -> Result<Response, String> {
        let data = std::fs::read(path).map_err(|e| crate::i18n::fmt1("err.file_read", &e.to_string()))?;
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file").replace(['"', '\r', '\n'], "_");
        let boundary = format!("----deeplrust{}", crate::util::random_hex(16));
        let mut body = Vec::with_capacity(data.len() + 512);
        let _ = write!(body, "--{boundary}\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"{name}\"\r\n\
            Content-Type: application/octet-stream\r\n\r\n");
        body.extend_from_slice(&data);
        let _ = write!(body, "\r\n--{boundary}--\r\n");
        let content_type = format!("multipart/form-data; boundary={boundary}");
        self.send_with("PUT", url, &[("Content-Type", &content_type)], Body::Bytes(&body), true)
    }

    /// Fetches a link that carries its own token and writes it to `target`.
    pub fn download(&self, url: &str, target: &Path) -> Result<u64, String> {
        let mut response = self.send_with("GET", url, &[], Body::Empty, true)?;
        if response.status != 200 {
            return Err(crate::i18n::fmt1("err.download_code", &response.status.to_string()));
        }
        let mut tmp = target.as_os_str().to_os_string();
        tmp.push(".part");
        let temporary = std::path::PathBuf::from(tmp);
        let mut file = std::fs::File::create(&temporary).map_err(|e| crate::i18n::fmt1("err.file_create", &e.to_string()))?;
        let mut total = 0u64;
        let mut chunk = vec![0u8; 64 * 1024];
        loop {
            let n = response.read(&mut chunk)?;
            if n == 0 {
                break;
            }
            total += n as u64;
            if total > MAX_DOWNLOAD {
                let _ = std::fs::remove_file(&temporary);
                return Err(crate::i18n::tr("err.download_too_large"));
            }
            file.write_all(&chunk[..n]).map_err(|e| crate::i18n::fmt1("toast.file_write_err", &e.to_string()))?;
        }
        drop(file);
        std::fs::rename(&temporary, target).map_err(|e| crate::i18n::fmt1("err.file_save", &e.to_string()))?;
        Ok(total)
    }
}

impl Response {
    pub fn header(&self, name: &str) -> Option<String> {
        self.inner.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string)
    }

    /// Next piece of the body, as soon as any of it has arrived; zero means the end.
    pub fn read(&mut self, buffer: &mut [u8]) -> Result<usize, String> {
        // The blocking reader hands over each chunk as it arrives, so an open event stream
        // does not stall waiting for a full buffer.
        self.inner.read(buffer).map_err(|e| {
            let key = if e.kind() == std::io::ErrorKind::TimedOut { "err.net_timeout" } else { "err.net_other" };
            crate::i18n::fmt2("err.http_detail", &crate::i18n::tr(key), &e.to_string())
        })
    }

    pub fn text(&mut self) -> Result<String, String> {
        let mut body = Vec::new();
        let mut chunk = [0u8; 16 * 1024];
        loop {
            let n = self.read(&mut chunk)?;
            if n == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..n]);
            if body.len() > MAX_BODY {
                return Err(crate::i18n::tr("err.resp_too_large"));
            }
        }
        Ok(String::from_utf8_lossy(&body).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_plain_http_outside_this_computer() {
        let http = Http::new().unwrap();
        assert!(http.send("GET", "http://example.com/", &[], &[]).is_err());
        let refused = http.send_with("GET", "https://example.com/", &[("Authorization", "Bearer x")], Body::Empty, true);
        assert!(refused.is_err());
    }
}
