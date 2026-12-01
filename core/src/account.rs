//! The signed-in DeepL account: sign-in, keeping it, renewing it, and DeepL's operations on it.

use std::time::Duration;

use serde_json::{json, Value};

use crate::deepl::{self, DocumentStatus, Translation, UploadStart, WriteMode};
use crate::lang;
use crate::net::http::Http;
use crate::net::mcp::{Mcp, McpError};
use crate::net::oauth::{self, Client, Failure, Tokens, Wait};
use crate::store::Store;

pub const DEEPL_MCP_URL: &str = "https://mcp.deepl.com/v1/mcp";
const CLIENT_FILE: &str = "client.json";
const SESSION_FILE: &str = "session.bin";
const SIGN_IN_LIMIT: Duration = Duration::from_secs(10 * 60);

#[derive(Debug)]
pub enum Error {
    NeedSignIn(String),
    Cancelled,
    Message(String),
}

impl Error {
    pub fn message(&self) -> String {
        match self {
            Error::NeedSignIn(m) | Error::Message(m) => m.clone(),
            Error::Cancelled => "Вход отменён.".into(),
        }
    }

    pub fn needs_sign_in(&self) -> bool {
        matches!(self, Error::NeedSignIn(_))
    }
}

#[derive(Debug, Clone, Default)]
pub struct Info {
    /// Glossary tools are offered only on paid plans.
    pub pro: bool,
    pub targets: Vec<String>,
    pub write: bool,
    pub documents: bool,
}

/// A finished translation and the target it went into, which Auto may have corrected.
#[derive(Debug, Clone)]
pub struct Translated {
    pub translation: Translation,
    pub target: String,
}

pub struct Account {
    http: Http,
    mcp_url: String,
    pub store: Store,
    tokens: Option<Tokens>,
    mcp: Mcp,
}

impl Account {
    pub fn new(mcp_url: &str, store: Store) -> Result<Account, String> {
        let tokens = store.read_secret_json(SESSION_FILE).and_then(|v| Tokens::from_json(&v));
        Ok(Account { http: Http::new()?, mcp_url: mcp_url.to_string(), store, tokens, mcp: Mcp::new(mcp_url) })
    }

    pub fn is_signed_in(&self) -> bool {
        self.tokens.is_some()
    }

    fn saved_client(&self) -> Option<Client> {
        self.store.read_json(CLIENT_FILE).and_then(|v| Client::from_json(&v))
    }

    /// The registration of this program at DeepL. Made once and then reused.
    pub fn client(&mut self) -> Result<Client, Error> {
        if let Some(client) = self.saved_client() {
            return Ok(client);
        }
        let fail = |f: Failure| Error::Message(f.message());
        let server = oauth::discover(&self.http, &self.mcp_url).map_err(fail)?;
        let client = oauth::register(&self.http, server).map_err(fail)?;
        self.store.write_json(CLIENT_FILE, &client.to_json()).map_err(Error::Message)?;
        self.store.log("program registered at the sign-in server");
        Ok(client)
    }

    /// `open` shows the address in the owner's own browser; the password never passes here.
    pub fn sign_in(&mut self, open: &dyn Fn(&str), cancelled: &dyn Fn() -> bool) -> Result<(), Error> {
        let mut client = self.client()?;
        let (listener, port) = oauth::listen().map_err(Error::Message)?;
        let redirect = oauth::redirect_uri(port);
        let state = oauth::random_token().map_err(Error::Message)?;
        let verifier = oauth::random_token().map_err(Error::Message)?;
        let challenge = oauth::challenge(&verifier);
        let mut address = oauth::authorize_url(&client, &redirect, &state, &challenge);
        // A registration the server has forgotten would only show as an error page in the browser.
        if oauth::is_refused(&self.http, &address) {
            self.store.log("the saved registration was refused, registering again");
            self.store.remove(CLIENT_FILE);
            client = self.client()?;
            address = oauth::authorize_url(&client, &redirect, &state, &challenge);
        }
        open(&address);

        let code = match oauth::wait_for_code(listener, &state, cancelled, SIGN_IN_LIMIT) {
            Wait::Code(code) => code,
            Wait::Cancelled => return Err(Error::Cancelled),
            Wait::Failed(message) => return Err(Error::Message(message)),
        };
        let tokens = match oauth::exchange_code(&self.http, &client, &code, &redirect, &verifier) {
            Ok(tokens) => tokens,
            Err(failure) => {
                if matches!(&failure, Failure::Rejected { code, .. } if code == "invalid_client") {
                    self.store.remove(CLIENT_FILE);
                }
                return Err(Error::Message(failure.message()));
            }
        };
        self.store.log(&format!("signed in; refresh token received: {}", tokens.refresh.is_some()));
        self.keep(tokens)?;
        self.mcp.reset();
        Ok(())
    }

    fn keep(&mut self, tokens: Tokens) -> Result<(), Error> {
        let saved = self.store.write_secret_json(SESSION_FILE, &tokens.to_json());
        self.tokens = Some(tokens);
        saved.map_err(Error::Message)
    }

    fn forget(&mut self) {
        self.tokens = None;
        self.mcp.reset();
        self.store.remove(SESSION_FILE);
    }

    pub fn sign_out(&mut self) {
        if let (Some(client), Some(tokens)) = (self.saved_client(), self.tokens.clone()) {
            oauth::revoke(&self.http, &client, tokens.refresh.as_deref().unwrap_or(&tokens.access));
        }
        self.forget();
        self.store.log("signed out");
    }

    fn access_token(&mut self, renew: bool) -> Result<String, Error> {
        let tokens = self.tokens.clone().ok_or_else(|| Error::NeedSignIn("Войдите в аккаунт DeepL.".into()))?;
        if !renew && tokens.expires_at > crate::util::now() + 60 {
            return Ok(tokens.access);
        }
        let (Some(refresh), Some(client)) = (tokens.refresh, self.saved_client()) else {
            self.forget();
            return Err(Error::NeedSignIn("Вход устарел, войдите ещё раз.".into()));
        };
        match oauth::refresh(&self.http, &client, &refresh) {
            Ok(renewed) => {
                let access = renewed.access.clone();
                self.keep(renewed)?;
                self.store.log("sign-in renewed");
                Ok(access)
            }
            Err(Failure::Rejected { code, .. }) => {
                self.store.log(&format!("renewal rejected: {code}"));
                self.forget();
                Err(Error::NeedSignIn("DeepL больше не принимает этот вход, войдите ещё раз.".into()))
            }
            // No network is not a reason to lose the sign-in.
            Err(Failure::Other(message)) => Err(Error::Message(format!("Нет связи с DeepL: {message}"))),
        }
    }

    /// Runs an operation on a connected session, repairing what can be repaired once.
    fn run<T>(&mut self, mut operation: impl FnMut(&mut Mcp, &Http, &str) -> Result<T, McpError>) -> Result<T, Error> {
        let mut token = self.access_token(false)?;
        let (mut renewed, mut reconnected, mut resent) = (false, false, false);
        loop {
            let outcome = match self.ensure_connected(&token) {
                Ok(()) => operation(&mut self.mcp, &self.http, &token),
                Err(e) => Err(e),
            };
            match outcome {
                Ok(value) => return Ok(value),
                Err(McpError::Unauthorized) if !renewed => {
                    renewed = true;
                    self.mcp.reset();
                    token = self.access_token(true)?;
                }
                Err(McpError::Unauthorized) => {
                    self.forget();
                    return Err(Error::NeedSignIn("DeepL не принял вход, войдите ещё раз.".into()));
                }
                Err(McpError::SessionExpired) if !reconnected => {
                    reconnected = true;
                    self.mcp.reset();
                }
                // A connection that went stale while idle is worth one more try.
                Err(McpError::Network(_)) if !resent => {
                    resent = true;
                    self.mcp.reset();
                }
                Err(McpError::Server { retryable: true, .. }) if !resent => {
                    resent = true;
                    std::thread::sleep(Duration::from_millis(700));
                }
                Err(McpError::SessionExpired) => return Err(Error::Message("DeepL сбрасывает соединение.".into())),
                Err(McpError::Network(m)) => return Err(Error::Message(format!("Нет связи с DeepL: {m}"))),
                Err(McpError::Server { message, .. }) => return Err(Error::Message(message)),
            }
        }
    }

    fn ensure_connected(&mut self, token: &str) -> Result<(), McpError> {
        if self.mcp.is_ready() {
            return Ok(());
        }
        self.mcp.connect(&self.http, token)?;
        // Tool descriptions hold no personal data; they help if DeepL changes something.
        let _ = self.store.write_json("tools.json", &json!(self.mcp.tools()));
        Ok(())
    }

    pub fn connect(&mut self) -> Result<Info, Error> {
        self.run(|_, _, _| Ok(()))?;
        let mut info = Info {
            pro: self.mcp.has_tool("list-glossaries"),
            targets: Vec::new(),
            write: self.mcp.has_tool(deepl::TOOL_REPHRASE),
            documents: self.mcp.has_tool(deepl::TOOL_UPLOAD),
        };
        if self.mcp.has_tool(deepl::TOOL_TARGETS) {
            if let Ok(value) = self.run(|mcp, http, token| mcp.call(http, token, deepl::TOOL_TARGETS, json!({}))) {
                info.targets = deepl::read_languages(&value);
            }
        }
        Ok(info)
    }

    pub fn ping(&mut self) -> Result<(), Error> {
        self.run(|mcp, http, token| mcp.ping(http, token))
    }

    fn call(&mut self, tool: &str, args: Value) -> Result<Value, Error> {
        self.run(|mcp, http, token| mcp.call(http, token, tool, args.clone()))
    }

    fn translate_once(&mut self, text: &str, target: &str, source: Option<&str>, formality: Option<&str>) -> Result<Translation, Error> {
        let mut parts = Vec::new();
        let mut detected = None;
        let mut ignored = Vec::new();
        for piece in deepl::split_text(text, deepl::TRANSLATE_CHUNK) {
            if piece.trim().is_empty() {
                parts.push(piece);
                continue;
            }
            // Whitespace around a piece is kept as it was; DeepL trims it.
            let (lead, core, trail) = trim_parts(&piece);
            let value = self.call(deepl::TOOL_TRANSLATE, deepl::translate_args(core, target, source, formality))?;
            let translation = deepl::read_translation(&value).map_err(Error::Message)?;
            detected = detected.or(translation.detected);
            ignored.extend(translation.ignored);
            parts.push(format!("{lead}{}{trail}", translation.text));
        }
        ignored.sort();
        ignored.dedup();
        Ok(Translation { text: parts.concat(), detected, ignored })
    }

    /// Translates with the Auto rule: if DeepL reports the text was already in the target
    /// language, it goes once more into the other language of the pair.
    pub fn translate(&mut self, text: &str, choice: &str, source: &str, pair: (&str, &str), formality: &str) -> Result<Translated, Error> {
        let target = lang::resolve_target(choice, text, pair.0, pair.1);
        let source = (source != "auto").then_some(source);
        let first = self.translate_once(text, &target, source, Some(formality))?;
        if let Some(better) = lang::correct_target(choice, &target, first.detected.as_deref(), pair.0, pair.1) {
            let second = self.translate_once(text, &better, source, Some(formality))?;
            return Ok(Translated { translation: second, target: better });
        }
        Ok(Translated { translation: first, target })
    }

    pub fn write(&mut self, mode: WriteMode, text: &str, lang: &str, style: &str, tone: &str) -> Result<Translation, Error> {
        let lang = (lang != "auto").then_some(lang);
        let mut parts = Vec::new();
        let mut detected = None;
        for piece in deepl::split_text(text, deepl::WRITE_CHUNK) {
            if piece.trim().is_empty() {
                parts.push(piece);
                continue;
            }
            let (lead, core, trail) = trim_parts(&piece);
            // A style or tone needs the language; without one DeepL would refuse.
            let (style, tone) = if lang.is_some() { (Some(style), Some(tone)) } else { (None, None) };
            let (tool, args) = deepl::write_args(mode, core, lang, style, tone);
            let value = self.call(tool, args)?;
            let result = deepl::read_write(&value).map_err(Error::Message)?;
            detected = detected.or(result.detected);
            parts.push(format!("{lead}{}{trail}", result.text));
        }
        Ok(Translation { text: parts.concat(), detected, ignored: Vec::new() })
    }

    pub fn upload_start(&mut self, file_name: &str, target: &str, formality: &str) -> Result<UploadStart, Error> {
        let value = self.call(deepl::TOOL_UPLOAD, deepl::upload_args(file_name, target, Some(formality)))?;
        deepl::read_upload(&value).map_err(Error::Message)
    }

    pub fn document_status(&mut self, session: &str) -> Result<DocumentStatus, Error> {
        let value = self.call(deepl::TOOL_STATUS, json!({ "sessionId": session }))?;
        Ok(deepl::read_status(&value))
    }

    pub fn document_links(&mut self, session: &str) -> Result<Vec<String>, Error> {
        let value = self.call(deepl::TOOL_DOWNLOAD, json!({ "sessionId": session }))?;
        let links = deepl::read_download(&value);
        if links.is_empty() {
            return Err(Error::Message("DeepL не дал ссылку на готовый файл".into()));
        }
        Ok(links)
    }
}

fn trim_parts(text: &str) -> (&str, &str, &str) {
    let core = text.trim();
    let start = text.len() - text.trim_start().len();
    let end = start + core.len();
    (&text[..start], core, &text[end..])
}

#[cfg(test)]
mod tests {
    use super::trim_parts;

    #[test]
    fn whitespace_around_pieces_is_kept() {
        assert_eq!(trim_parts("\n\n Hello. \n"), ("\n\n ", "Hello.", " \n"));
        assert_eq!(trim_parts("x"), ("", "x", ""));
    }
}
