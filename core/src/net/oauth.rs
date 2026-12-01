//! Sign-in by the standards DeepL's MCP server announces: metadata discovery (RFC 9728, RFC 8414),
//! dynamic client registration (RFC 7591), authorization code with PKCE (RFC 7636) and a one-time
//! listener on this computer for the browser's answer (RFC 8252). There is no client secret.

use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::time::{Duration, Instant};

use base64::Engine;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::http::{Http, Url};
use crate::util::now;

pub const CLIENT_NAME: &str = "DeepL Rust";
const SCOPE: &str = "offline_access";
/// Fixed ports, because the addresses are registered once with the server. They are the same as
/// CopyCopy's, so a registration imported from it keeps working.
pub const PORTS: [u16; 3] = [47629, 47630, 47631];

#[derive(Clone, Debug)]
pub struct Server {
    pub resource: String,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub registration_endpoint: String,
    pub revocation_endpoint: String,
}

#[derive(Clone, Debug)]
pub struct Client {
    pub id: String,
    pub server: Server,
}

impl Client {
    pub fn to_json(&self) -> Value {
        json!({
            "client_id": self.id,
            "resource": self.server.resource,
            "authorization_endpoint": self.server.authorization_endpoint,
            "token_endpoint": self.server.token_endpoint,
            "registration_endpoint": self.server.registration_endpoint,
            "revocation_endpoint": self.server.revocation_endpoint,
        })
    }

    pub fn from_json(value: &Value) -> Option<Client> {
        let text = |key: &str| value[key].as_str().map(str::to_string);
        Some(Client {
            id: text("client_id")?,
            server: Server {
                resource: text("resource")?,
                authorization_endpoint: text("authorization_endpoint")?,
                token_endpoint: text("token_endpoint")?,
                registration_endpoint: text("registration_endpoint")?,
                revocation_endpoint: text("revocation_endpoint").unwrap_or_default(),
            },
        })
    }
}

#[derive(Clone, Debug)]
pub struct Tokens {
    pub access: String,
    pub refresh: Option<String>,
    pub expires_at: u64,
}

impl Tokens {
    pub fn to_json(&self) -> Value {
        json!({ "access_token": self.access, "refresh_token": self.refresh, "expires_at": self.expires_at })
    }

    pub fn from_json(value: &Value) -> Option<Tokens> {
        Some(Tokens {
            access: value["access_token"].as_str()?.to_string(),
            refresh: value["refresh_token"].as_str().map(str::to_string),
            expires_at: value["expires_at"].as_u64()?,
        })
    }
}

#[derive(Debug)]
pub enum Failure {
    /// The server said no: the code, client or refresh token is not accepted.
    Rejected { code: String, message: String },
    Other(String),
}

impl Failure {
    pub fn message(&self) -> String {
        match self {
            Failure::Rejected { code, message } => format!("DeepL отклонил запрос: {code} {message}").trim().to_string(),
            Failure::Other(message) => message.clone(),
        }
    }
}

/// Percent-encodes everything except the unreserved characters.
pub fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => match (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                (Some(high), Some(low)) => {
                    out.push((high * 16 + low) as u8);
                    i += 3;
                    continue;
                }
                _ => out.push(b'%'),
            },
            b'+' => out.push(b' '),
            other => out.push(other),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn query(address: &str) -> Vec<(String, String)> {
    let Some((_, query)) = address.split_once('?') else { return Vec::new() };
    query
        .split('#')
        .next()
        .unwrap_or("")
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (decode(key), decode(value))
        })
        .collect()
}

fn form(pairs: &[(&str, &str)]) -> String {
    pairs.iter().map(|(k, v)| format!("{k}={}", encode(v))).collect::<Vec<_>>().join("&")
}

pub fn random_token() -> Result<String, String> {
    let mut bytes = [0u8; 48];
    getrandom::fill(&mut bytes).map_err(|e| format!("нет случайных чисел: {e}"))?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes))
}

pub fn challenge(verifier: &str) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

fn get_json(http: &Http, address: &str) -> Result<Value, Failure> {
    let mut response = http
        .send("GET", address, &[("Accept", "application/json")], &[])
        .map_err(Failure::Other)?;
    let body = response.text().map_err(Failure::Other)?;
    if response.status != 200 {
        return Err(Failure::Other(format!("DeepL ответил кодом {} на запрос настроек", response.status)));
    }
    serde_json::from_str(&body).map_err(|_| Failure::Other("настройки DeepL не в формате JSON".into()))
}

pub fn discover(http: &Http, mcp_url: &str) -> Result<Server, Failure> {
    let base = Url::parse(mcp_url).map_err(Failure::Other)?;
    let origin = base.origin();

    let resource = get_json(http, &format!("{origin}/.well-known/oauth-protected-resource"))?;
    let issuer = resource["authorization_servers"][0]
        .as_str()
        .ok_or_else(|| Failure::Other("сервер не назвал, где входить".into()))?
        .trim_end_matches('/');
    let metadata = get_json(http, &format!("{issuer}/.well-known/oauth-authorization-server"))?;

    // A real server must keep every step on HTTPS; only the local test server may use HTTP.
    let endpoint = |key: &str, required: bool| -> Result<String, Failure> {
        let Some(address) = metadata[key].as_str() else {
            return if required { Err(Failure::Other(format!("в настройках входа нет {key}"))) } else { Ok(String::new()) };
        };
        let parsed = Url::parse(address).map_err(Failure::Other)?;
        if !parsed.secure && !(base.is_loopback() && parsed.is_loopback()) {
            return Err(Failure::Other(format!("{key} без HTTPS")));
        }
        Ok(address.to_string())
    };

    Ok(Server {
        resource: resource["resource"].as_str().unwrap_or(mcp_url).to_string(),
        authorization_endpoint: endpoint("authorization_endpoint", true)?,
        token_endpoint: endpoint("token_endpoint", true)?,
        registration_endpoint: endpoint("registration_endpoint", true)?,
        revocation_endpoint: endpoint("revocation_endpoint", false)?,
    })
}

pub fn redirect_uri(port: u16) -> String {
    format!("http://127.0.0.1:{port}/callback")
}

pub fn register(http: &Http, server: Server) -> Result<Client, Failure> {
    let body = json!({
        "client_name": CLIENT_NAME,
        "redirect_uris": PORTS.map(redirect_uri),
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
        "scope": SCOPE,
    })
    .to_string();
    let mut response = http
        .send("POST", &server.registration_endpoint,
            &[("Content-Type", "application/json"), ("Accept", "application/json")], body.as_bytes())
        .map_err(Failure::Other)?;
    let text = response.text().map_err(Failure::Other)?;
    let value: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    match value["client_id"].as_str() {
        Some(id) if response.status < 300 => Ok(Client { id: id.to_string(), server }),
        _ => Err(Failure::Rejected {
            code: value["error"].as_str().unwrap_or("registration").to_string(),
            message: format!("{} (HTTP {})", value["error_description"].as_str().unwrap_or(""), response.status),
        }),
    }
}

pub fn authorize_url(client: &Client, redirect: &str, state: &str, code_challenge: &str) -> String {
    let endpoint = &client.server.authorization_endpoint;
    let separator = if endpoint.contains('?') { '&' } else { '?' };
    let parameters = form(&[
        ("response_type", "code"),
        ("client_id", &client.id),
        ("redirect_uri", redirect),
        ("code_challenge", code_challenge),
        ("code_challenge_method", "S256"),
        ("state", state),
        ("scope", SCOPE),
        ("resource", &client.server.resource),
    ]);
    format!("{endpoint}{separator}{parameters}")
}

/// Asks for the sign-in address without following it. No answer at all is not a refusal.
pub fn is_refused(http: &Http, address: &str) -> bool {
    http.send("GET", address, &[("Accept", "text/html")], &[])
        .is_ok_and(|response| matches!(response.status, 400 | 401))
}

fn token_request(http: &Http, client: &Client, pairs: &[(&str, &str)]) -> Result<Tokens, Failure> {
    let body = form(pairs);
    let mut response = http
        .send("POST", &client.server.token_endpoint,
            &[("Content-Type", "application/x-www-form-urlencoded"), ("Accept", "application/json")],
            body.as_bytes())
        .map_err(Failure::Other)?;
    let text = response.text().map_err(Failure::Other)?;
    let value: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    if response.status == 200 {
        if let Some(access) = value["access_token"].as_str() {
            return Ok(Tokens {
                access: access.to_string(),
                refresh: value["refresh_token"].as_str().map(str::to_string),
                expires_at: now() + value["expires_in"].as_u64().unwrap_or(3600),
            });
        }
    }
    if response.status == 400 || response.status == 401 {
        return Err(Failure::Rejected {
            code: value["error"].as_str().unwrap_or("invalid_request").to_string(),
            message: value["error_description"].as_str().unwrap_or("").to_string(),
        });
    }
    Err(Failure::Other(format!("сервер входа ответил кодом {}", response.status)))
}

pub fn exchange_code(http: &Http, client: &Client, code: &str, redirect: &str, verifier: &str)
    -> Result<Tokens, Failure> {
    token_request(http, client, &[
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", redirect),
        ("client_id", &client.id),
        ("code_verifier", verifier),
        ("resource", &client.server.resource),
    ])
}

pub fn refresh(http: &Http, client: &Client, refresh_token: &str) -> Result<Tokens, Failure> {
    let mut tokens = token_request(http, client, &[
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token),
        ("client_id", &client.id),
        ("resource", &client.server.resource),
    ])?;
    // A server may keep the old refresh token and send none.
    if tokens.refresh.is_none() {
        tokens.refresh = Some(refresh_token.to_string());
    }
    Ok(tokens)
}

pub fn revoke(http: &Http, client: &Client, token: &str) {
    if client.server.revocation_endpoint.is_empty() {
        return;
    }
    let body = form(&[("token", token), ("client_id", &client.id)]);
    let _ = http.send("POST", &client.server.revocation_endpoint,
        &[("Content-Type", "application/x-www-form-urlencoded")], body.as_bytes());
}

pub fn listen() -> Result<(TcpListener, u16), String> {
    for port in PORTS {
        if let Ok(listener) = TcpListener::bind((Ipv4Addr::LOCALHOST, port)) {
            return Ok((listener, port));
        }
    }
    Err("порты 47629–47631 заняты: закройте другую копию DeepL Rust, если она ждёт входа, и повторите".into())
}

pub enum Wait {
    Code(String),
    Cancelled,
    Failed(String),
}

/// Waits for the browser to come back with the answer.
pub fn wait_for_code(listener: TcpListener, state: &str, cancelled: &dyn Fn() -> bool, limit: Duration) -> Wait {
    if let Err(e) = listener.set_nonblocking(true) {
        return Wait::Failed(e.to_string());
    }
    let started = Instant::now();
    loop {
        if cancelled() {
            return Wait::Cancelled;
        }
        if started.elapsed() > limit {
            return Wait::Failed("вход не завершён за отведённое время".into());
        }
        match listener.accept() {
            Ok((stream, _)) => {
                if let Some(result) = answer(stream, state) {
                    return result;
                }
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(40)),
            Err(e) => return Wait::Failed(e.to_string()),
        }
    }
}

// Returns None for anything that is not the expected answer, and keeps waiting.
fn answer(mut stream: TcpStream, state: &str) -> Option<Wait> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    let mut request = Vec::new();
    let mut chunk = [0u8; 2048];
    while !request.windows(4).any(|w| w == b"\r\n\r\n") && request.len() < 16_384 {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => request.extend_from_slice(&chunk[..n]),
        }
    }
    let text = String::from_utf8_lossy(&request);
    let target = text.lines().next()?.split_whitespace().nth(1)?;
    if !target.starts_with("/callback?") {
        page(&mut stream, "404 Not Found", "Здесь ничего нет.", false);
        return None;
    }
    let parameters = query(target);
    let value = |key: &str| parameters.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone());
    if value("state").as_deref() != Some(state) {
        page(&mut stream, "400 Bad Request", "Это не тот запрос на вход.", false);
        return None;
    }
    if let Some(code) = value("code") {
        page(&mut stream, "200 OK", "Вход выполнен. Вкладку можно закрыть: DeepL Rust готов к Ctrl+C+C.", true);
        return Some(Wait::Code(code));
    }
    page(&mut stream, "200 OK", "Вход не выполнен. Вернитесь в DeepL Rust и попробуйте ещё раз.", false);
    let reason = value("error_description").or_else(|| value("error")).unwrap_or_default();
    Some(Wait::Failed(format!("DeepL не подтвердил вход: {reason}")))
}

fn page(stream: &mut TcpStream, status: &str, message: &str, ok: bool) {
    let mark = if ok { "✓" } else { "!" };
    let tone = if ok { "#007f59" } else { "#c4321d" };
    let body = format!(
        "<!doctype html><meta charset=\"utf-8\"><title>DeepL Rust</title>\
         <style>:root{{color-scheme:light dark;--bg:#f5f5f4;--fg:#1c1917}}\
         @media(prefers-color-scheme:dark){{:root{{--bg:#1c1917;--fg:#f5f5f4}}}}\
         body{{font:18px/1.5 'Segoe UI',sans-serif;margin:0;min-height:100vh;display:grid;place-items:center;\
         background:var(--bg);color:var(--fg)}}</style>\
         <div style=\"text-align:center;max-width:30em;padding:2em\">\
         <div style=\"width:64px;height:64px;border-radius:32px;margin:0 auto 20px;background:{tone};color:#fff;\
         font-size:34px;line-height:64px\">{mark}</div>{message}</div>"
    );
    let _ = write!(stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_matches_the_rfc_example() {
        assert_eq!(challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn encoding_round_trip() {
        let text = "a b&c=d/привет?";
        assert_eq!(decode(&encode(text)), text);
        assert_eq!(query("/callback?code=a%2Fb&state=x+y"),
            vec![("code".into(), "a/b".into()), ("state".into(), "x y".into())]);
    }

    #[test]
    fn client_round_trip_tolerates_missing_revocation() {
        let mut value = Client {
            id: "id".into(),
            server: Server {
                resource: "r".into(),
                authorization_endpoint: "a".into(),
                token_endpoint: "t".into(),
                registration_endpoint: "g".into(),
                revocation_endpoint: "v".into(),
            },
        }
        .to_json();
        value.as_object_mut().unwrap().remove("revocation_endpoint");
        let client = Client::from_json(&value).unwrap();
        assert_eq!(client.id, "id");
        assert!(client.server.revocation_endpoint.is_empty());
    }
}
