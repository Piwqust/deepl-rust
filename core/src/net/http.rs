//! HTTP on WinHTTP: Windows' own proxy settings and certificates, HTTP/2, connections kept open
//! and reused, so a translation after the first one skips the TLS handshake.

use std::ffi::c_void;
use std::io::Write;
use std::path::Path;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::Networking::WinHttp::*;

use crate::util::wide;

const USER_AGENT: &str = concat!("DeepL-Rust/", env!("CARGO_PKG_VERSION"));
const MAX_BODY: usize = 8 * 1024 * 1024;
const MAX_DOWNLOAD: u64 = 512 * 1024 * 1024;

struct Handle(*mut c_void);

// WinHTTP handles may be used from any thread; each one here is used by one thread at a time.
unsafe impl Send for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Url {
    pub secure: bool,
    pub host: String,
    pub port: u16,
    pub path: String,
}

impl Url {
    pub fn parse(url: &str) -> Result<Url, String> {
        let (secure, rest) = if let Some(rest) = url.strip_prefix("https://") {
            (true, rest)
        } else if let Some(rest) = url.strip_prefix("http://") {
            (false, rest)
        } else {
            return Err(crate::i18n::tr("err.no_http"));
        };
        let split = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let (authority, tail) = rest.split_at(split);
        if authority.is_empty() || authority.contains(['@', '\\', ' ']) {
            return Err(crate::i18n::tr("err.bad_url"));
        }
        let (host, port) = match authority.rsplit_once(':') {
            Some((host, port)) => (host, port.parse().map_err(|_| crate::i18n::tr("err.bad_port"))?),
            None => (authority, if secure { 443 } else { 80 }),
        };
        let tail = tail.split('#').next().unwrap_or("");
        let path = if tail.starts_with('/') { tail.to_string() } else { format!("/{tail}") };
        Ok(Url { secure, host: host.to_string(), port, path })
    }

    pub fn is_loopback(&self) -> bool {
        self.host == "127.0.0.1"
    }

    pub fn origin(&self) -> String {
        let scheme = if self.secure { "https" } else { "http" };
        format!("{scheme}://{}:{}", self.host, self.port)
    }
}

pub struct Http {
    system: Handle,
    direct: Handle,
}

pub struct Response {
    request: Handle,
    _connection: Handle,
    pub status: u16,
}

pub enum Body<'a> {
    Empty,
    Bytes(&'a [u8]),
}

/// A proxy chosen in the settings: "host:port", user, password. None: the system's settings.
static PROXY: std::sync::Mutex<Option<(String, String, String)>> = std::sync::Mutex::new(None);

/// Sets the proxy for every later request to DeepL (loopback requests always go direct).
pub fn set_proxy(address: &str, user: &str, password: &str) {
    let value = (!address.trim().is_empty()).then(|| (address.trim().to_string(), user.to_string(), password.to_string()));
    *PROXY.lock().unwrap_or_else(|e| e.into_inner()) = value;
}

/// Points one request at the chosen proxy, with its credentials if any.
unsafe fn apply_proxy(request: *mut c_void) {
    let Some((address, user, password)) = PROXY.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return };
    let proxy = wide(&address);
    let info = WINHTTP_PROXY_INFO {
        dwAccessType: WINHTTP_ACCESS_TYPE_NAMED_PROXY,
        lpszProxy: proxy.as_ptr() as *mut u16,
        lpszProxyBypass: null_mut(),
    };
    WinHttpSetOption(request, WINHTTP_OPTION_PROXY, &info as *const WINHTTP_PROXY_INFO as *const c_void,
        std::mem::size_of::<WINHTTP_PROXY_INFO>() as u32);
    if !user.is_empty() {
        let user = wide(&user);
        let password = wide(&password);
        WinHttpSetOption(request, WINHTTP_OPTION_PROXY_USERNAME, user.as_ptr() as *const c_void, (user.len() - 1) as u32);
        WinHttpSetOption(request, WINHTTP_OPTION_PROXY_PASSWORD, password.as_ptr() as *const c_void, (password.len() - 1) as u32);
    }
}

fn open_session(access: u32) -> Result<Handle, String> {
    let agent = wide(USER_AGENT);
    let handle = Handle(unsafe { WinHttpOpen(agent.as_ptr(), access as _, null(), null(), 0) });
    if handle.0.is_null() {
        return Err(describe_error());
    }
    unsafe {
        // resolve, connect, send, receive
        WinHttpSetTimeouts(handle.0, 8_000, 8_000, 30_000, 45_000);
        let protocols: u32 = WINHTTP_PROTOCOL_FLAG_HTTP2;
        WinHttpSetOption(handle.0, WINHTTP_OPTION_ENABLE_HTTP_PROTOCOL,
            &protocols as *const u32 as *const c_void, 4);
    }
    Ok(handle)
}

fn describe_error() -> String {
    let code = unsafe { GetLastError() };
    let key = match code {
        12002 => "err.net_timeout",
        12007 => "err.net_dns",
        12029 | 12030 => "err.net_conn",
        12017 => "err.net_cancel",
        12175 | 12045 | 12038 | 12037 => "err.net_tls",
        _ => "err.net_other",
    };
    crate::i18n::fmt2("err.http_detail", &crate::i18n::tr(key), &code.to_string())
}

impl Http {
    pub fn new() -> Result<Http, String> {
        Ok(Http {
            system: open_session(WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY)?,
            direct: open_session(WINHTTP_ACCESS_TYPE_NO_PROXY)?,
        })
    }

    pub fn send(&self, method: &str, url: &str, headers: &[(&str, &str)], body: &[u8])
        -> Result<Response, String> {
        let body = if body.is_empty() { Body::Empty } else { Body::Bytes(body) };
        self.send_with(method, url, headers, body, false)
    }

    /// `follow`: redirects are followed only for requests that carry no sign-in token.
    pub fn send_with(&self, method: &str, url: &str, headers: &[(&str, &str)], body: Body, follow: bool)
        -> Result<Response, String> {
        let url = Url::parse(url)?;
        // Plain HTTP exists only for the local test server.
        if !url.secure && !url.is_loopback() {
            return Err(crate::i18n::tr("err.insecure_url"));
        }
        if follow && headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("Authorization")) {
            return Err(crate::i18n::tr("err.auth_redirect"));
        }
        let session = if url.is_loopback() { &self.direct } else { &self.system };

        let mut header_text = String::new();
        for (name, value) in headers {
            if value.contains(['\r', '\n']) || name.contains(['\r', '\n', ':']) {
                return Err(crate::i18n::tr("err.invalid_header"));
            }
            header_text.push_str(&format!("{name}: {value}\r\n"));
        }
        let header_wide = wide(&header_text);
        let host = wide(&url.host);
        let verb = wide(method);
        let path = wide(&url.path);

        unsafe {
            let connection = Handle(WinHttpConnect(session.0, host.as_ptr(), url.port, 0));
            if connection.0.is_null() {
                return Err(describe_error());
            }
            let flags = if url.secure { WINHTTP_FLAG_SECURE } else { 0 };
            let request = Handle(WinHttpOpenRequest(connection.0, verb.as_ptr(), path.as_ptr(),
                null(), null(), null(), flags));
            if request.0.is_null() {
                return Err(describe_error());
            }
            if !url.is_loopback() {
                apply_proxy(request.0);
            }
            // The sign-in token must never travel to another address.
            let policy: u32 = if follow {
                WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP
            } else {
                WINHTTP_OPTION_REDIRECT_POLICY_NEVER
            };
            WinHttpSetOption(request.0, WINHTTP_OPTION_REDIRECT_POLICY,
                &policy as *const u32 as *const c_void, 4);

            let (header_ptr, header_len) = if header_text.is_empty() {
                (null(), 0)
            } else {
                (header_wide.as_ptr(), u32::MAX)
            };
            let bytes: &[u8] = match body {
                Body::Empty => &[],
                Body::Bytes(bytes) => bytes,
            };
            let body_ptr = if bytes.is_empty() { null() } else { bytes.as_ptr() as *const c_void };
            let length = bytes.len() as u32;
            if WinHttpSendRequest(request.0, header_ptr, header_len, body_ptr, length, length, 0) == 0
                || WinHttpReceiveResponse(request.0, null_mut()) == 0
            {
                return Err(describe_error());
            }

            let mut status: u32 = 0;
            let mut size = 4u32;
            if WinHttpQueryHeaders(request.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(), &mut status as *mut u32 as *mut c_void, &mut size, null_mut()) == 0
            {
                return Err(describe_error());
            }
            Ok(Response { request, _connection: connection, status: status as u16 })
        }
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
        let name = wide(name);
        let mut buffer = vec![0u16; 4096];
        let mut size = (buffer.len() * 2) as u32;
        let ok = unsafe {
            WinHttpQueryHeaders(self.request.0, WINHTTP_QUERY_CUSTOM, name.as_ptr(),
                buffer.as_mut_ptr() as *mut c_void, &mut size, null_mut())
        };
        (ok != 0).then(|| String::from_utf16_lossy(&buffer[..size as usize / 2]))
    }

    /// Next piece of the body, as soon as any of it has arrived; zero means the end.
    pub fn read(&mut self, buffer: &mut [u8]) -> Result<usize, String> {
        // WinHttpReadData alone waits until the whole buffer is full or the answer ends, which
        // would stall on an event stream that stays open. So ask first how much is there.
        let mut available = 0u32;
        if unsafe { WinHttpQueryDataAvailable(self.request.0, &mut available) } == 0 {
            return Err(describe_error());
        }
        if available == 0 {
            return Ok(0);
        }
        let wanted = (available as usize).min(buffer.len()) as u32;
        let mut read = 0u32;
        let ok = unsafe {
            WinHttpReadData(self.request.0, buffer.as_mut_ptr() as *mut c_void, wanted, &mut read)
        };
        if ok == 0 {
            return Err(describe_error());
        }
        Ok(read as usize)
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
    fn parses_addresses() {
        let url = Url::parse("https://mcp.deepl.com/v1/mcp").unwrap();
        assert!(url.secure && url.host == "mcp.deepl.com" && url.port == 443 && url.path == "/v1/mcp");
        assert_eq!(url.origin(), "https://mcp.deepl.com:443");
        let url = Url::parse("http://127.0.0.1:5000?a=1#x").unwrap();
        assert!(!url.secure && url.is_loopback() && url.port == 5000 && url.path == "/?a=1");
        assert!(Url::parse("file:///c:/x").is_err());
        assert!(Url::parse("https://mcp.deepl.com@evil.example/").is_err());
    }

    #[test]
    fn refuses_plain_http_outside_this_computer() {
        let http = Http::new().unwrap();
        assert!(http.send("GET", "http://example.com/", &[], &[]).is_err());
        let refused = http.send_with("GET", "https://example.com/", &[("Authorization", "Bearer x")],
            Body::Empty, true);
        assert!(refused.is_err());
    }
}
