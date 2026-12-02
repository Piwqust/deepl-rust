//! The Model Context Protocol over "Streamable HTTP": JSON-RPC messages sent by POST and answered
//! either as plain JSON or as an event stream. This layer knows nothing about translation: it
//! connects, lists the tools and calls one, returning the tool's structured result.

use serde_json::{json, Value};

use super::http::{Http, Response};

const PROTOCOL_VERSION: &str = "2025-06-18";
const MAX_ANSWER: usize = 8 * 1024 * 1024;

#[derive(Debug)]
pub enum McpError {
    Unauthorized,
    SessionExpired,
    Network(String),
    /// `retryable` comes from the tool's own error report when it has one.
    Server { message: String, retryable: bool },
}

impl McpError {
    pub fn server(message: impl Into<String>) -> McpError {
        McpError::Server { message: message.into(), retryable: false }
    }
}

pub struct Mcp {
    url: String,
    session: Option<String>,
    next_id: u64,
    /// The protocol version the server chose in the handshake.
    version: String,
    tools: Vec<Value>,
}

impl Mcp {
    pub fn new(url: &str) -> Mcp {
        Mcp { url: url.to_string(), session: None, next_id: 0, version: PROTOCOL_VERSION.to_string(), tools: Vec::new() }
    }

    pub fn is_ready(&self) -> bool {
        !self.tools.is_empty()
    }

    pub fn reset(&mut self) {
        self.session = None;
        self.tools.clear();
    }

    pub fn tools(&self) -> &[Value] {
        &self.tools
    }

    pub fn has_tool(&self, name: &str) -> bool {
        self.tools.iter().any(|t| t["name"] == name)
    }

    /// Handshake and tool list.
    pub fn connect(&mut self, http: &Http, token: &str) -> Result<(), McpError> {
        self.reset();
        let greeting = self.request(http, token, "initialize", Some(json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": { "name": "DeepL Rust", "version": env!("CARGO_PKG_VERSION") },
        })))?;
        self.version = greeting["protocolVersion"].as_str().unwrap_or(PROTOCOL_VERSION).to_string();
        self.notify(http, token, "notifications/initialized")?;

        let mut tools = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..8 {
            let params = cursor.take().map(|c| json!({ "cursor": c })).unwrap_or_else(|| json!({}));
            let page = self.request(http, token, "tools/list", Some(params))?;
            tools.extend(page["tools"].as_array().cloned().unwrap_or_default());
            match page["nextCursor"].as_str() {
                Some(next) => cursor = Some(next.to_string()),
                None => break,
            }
        }
        if tools.is_empty() {
            return Err(McpError::server(crate::i18n::tr("err.deepl_no_tools")));
        }
        self.tools = tools;
        Ok(())
    }

    /// Keeps the connection warm: a ping costs one small round trip and no characters.
    pub fn ping(&mut self, http: &Http, token: &str) -> Result<(), McpError> {
        self.request(http, token, "ping", None).map(|_| ())
    }

    /// Calls a tool and returns its payload: the structured content if there is one, otherwise
    /// the text content, parsed as JSON when it is JSON.
    pub fn call(&mut self, http: &Http, token: &str, name: &str, arguments: Value) -> Result<Value, McpError> {
        let result = self.request(http, token, "tools/call", Some(json!({ "name": name, "arguments": arguments })))?;
        payload(&result)
    }

    fn post(&mut self, http: &Http, token: &str, message: &Value, initializing: bool)
        -> Result<Response, McpError> {
        let authorization = format!("Bearer {token}");
        let mut headers = vec![
            ("Authorization", authorization.as_str()),
            ("Content-Type", "application/json"),
            ("Accept", "application/json, text/event-stream"),
        ];
        let version = self.version.clone();
        if !initializing {
            headers.push(("MCP-Protocol-Version", version.as_str()));
        }
        let session = self.session.clone();
        if let Some(session) = &session {
            headers.push(("Mcp-Session-Id", session.as_str()));
        }
        let mut response = http
            .send("POST", &self.url, &headers, message.to_string().as_bytes())
            .map_err(McpError::Network)?;
        match response.status {
            200..=299 => {
                if let Some(id) = response.header("Mcp-Session-Id") {
                    self.session = Some(id);
                }
                Ok(response)
            }
            401 => Err(McpError::Unauthorized),
            404 if session.is_some() => Err(McpError::SessionExpired),
            429 => Err(McpError::Server { message: crate::i18n::tr("err.deepl_rate_limit"), retryable: true }),
            456 => Err(McpError::server(crate::i18n::tr("err.deepl_char_limit"))),
            status => {
                let body = response.text().unwrap_or_default();
                let detail: String = body.chars().take(200).collect();
                Err(McpError::Server { message: crate::i18n::fmt2("err.deepl_status", &status.to_string(), &detail).trim().into(), retryable: status >= 500 })
            }
        }
    }

    fn request(&mut self, http: &Http, token: &str, method: &str, params: Option<Value>)
        -> Result<Value, McpError> {
        self.next_id += 1;
        let id = self.next_id;
        let mut message = json!({ "jsonrpc": "2.0", "id": id, "method": method });
        if let Some(params) = params {
            message["params"] = params;
        }
        let mut response = self.post(http, token, &message, method == "initialize")?;
        let stream = response
            .header("Content-Type")
            .is_some_and(|t| t.contains("text/event-stream"));
        let answer = if stream {
            read_event_stream(&mut response, id)?
        } else {
            let body = response.text().map_err(McpError::Network)?;
            serde_json::from_str(&body).map_err(|_| McpError::server(crate::i18n::tr("err.deepl_bad_json")))?
        };
        if let Some(error) = answer.get("error") {
            let fallback = crate::i18n::tr("err.unknown");
            let text = error["message"].as_str().unwrap_or(&fallback);
            return Err(McpError::server(format!("DeepL: {text}")));
        }
        Ok(answer["result"].clone())
    }

    fn notify(&mut self, http: &Http, token: &str, method: &str) -> Result<(), McpError> {
        let message = json!({ "jsonrpc": "2.0", "method": method });
        self.post(http, token, &message, false).map(|_| ())
    }
}

// Returns as soon as the awaited answer has arrived, without waiting for the stream to close.
fn read_event_stream(response: &mut Response, id: u64) -> Result<Value, McpError> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 8 * 1024];
    loop {
        let n = response.read(&mut chunk).map_err(McpError::Network)?;
        buffer.extend_from_slice(&chunk[..n]);
        if let Some(message) = find_answer(&String::from_utf8_lossy(&buffer), id, n == 0) {
            return Ok(message);
        }
        if n == 0 || buffer.len() > MAX_ANSWER {
            return Err(McpError::server(crate::i18n::tr("err.deepl_stream_end")));
        }
    }
}

/// Looks for the answer among the complete events; at the end of the stream the last one counts too.
pub(crate) fn find_answer(stream: &str, id: u64, ended: bool) -> Option<Value> {
    let normalized = stream.replace("\r\n", "\n");
    let mut events: Vec<&str> = normalized.split("\n\n").collect();
    if !ended {
        events.pop();
    }
    events.iter().find_map(|event| {
        let data: Vec<&str> = event
            .lines()
            .filter_map(|line| line.strip_prefix("data:"))
            .map(|line| line.strip_prefix(' ').unwrap_or(line))
            .collect();
        let message: Value = serde_json::from_str(&data.join("\n")).ok()?;
        (message["id"].as_u64() == Some(id) && message.get("method").is_none()).then_some(message)
    })
}

/// The useful part of a tools/call result, or the error the tool reported.
pub(crate) fn payload(result: &Value) -> Result<Value, McpError> {
    let texts: Vec<&str> = result["content"]
        .as_array()
        .map(|parts| parts.iter().filter(|p| p["type"] == "text").filter_map(|p| p["text"].as_str()).collect())
        .unwrap_or_default();
    let joined = texts.join("\n");
    let value = match result.get("structuredContent").filter(|v| !v.is_null()) {
        Some(structured) => structured.clone(),
        None => serde_json::from_str::<Value>(&joined)
            .ok()
            .filter(|v| v.is_object() || v.is_array())
            .unwrap_or(Value::String(joined.clone())),
    };
    // DeepL reports failures as {"error": {"message", "retryable"}}, with or without isError.
    if let Some(error) = value.get("error").filter(|e| e.is_object()) {
        let fallback = crate::i18n::tr("err.deepl_failed");
        let message = error["message"].as_str().unwrap_or(&fallback);
        return Err(McpError::Server {
            message: format!("DeepL: {message}"),
            retryable: error["retryable"].as_bool().unwrap_or(false),
        });
    }
    if result["isError"] == true {
        let message = if joined.trim().is_empty() { crate::i18n::tr("err.deepl_failed") } else { format!("DeepL: {}", joined.trim()) };
        return Err(McpError::server(message));
    }
    Ok(value)
}

/// Field names and types only, never values: safe to put in the log.
pub fn shape(value: &Value) -> String {
    match value {
        Value::Null => "null".into(),
        Value::Bool(_) => "bool".into(),
        Value::Number(_) => "number".into(),
        Value::String(_) => "string".into(),
        Value::Array(items) => format!("[{}]", items.first().map(shape).unwrap_or_default()),
        Value::Object(object) => format!("{{{}}}",
            object.iter().map(|(k, v)| format!("{k}:{}", shape(v))).collect::<Vec<_>>().join(",")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_answer_in_an_event_stream() {
        let stream = "event: message\r\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}\r\n\r\n\
                      event: message\r\ndata: {\"jsonrpc\":\"2.0\",\"id\":7,\"result\":{}}\r\n";
        assert!(find_answer(stream, 7, false).is_none(), "the event is not finished yet");
        assert!(find_answer(&format!("{stream}\r\n"), 7, false).is_some());
        assert!(find_answer(stream, 7, true).is_some());
        assert!(find_answer(stream, 8, true).is_none());
    }

    #[test]
    fn payload_prefers_structured_content_and_reports_errors() {
        let ok = payload(&json!({ "structuredContent": { "a": 1 }, "content": [{ "type": "text", "text": "x" }] })).unwrap();
        assert_eq!(ok["a"], 1);
        let parsed = payload(&json!({ "content": [{ "type": "text", "text": "{\"b\":2}" }] })).unwrap();
        assert_eq!(parsed["b"], 2);
        let plain = payload(&json!({ "content": [{ "type": "text", "text": "привет" }] })).unwrap();
        assert_eq!(plain, "привет");
        let error = payload(&json!({ "structuredContent": { "error": { "message": "quota", "retryable": true, "outcome": "x" } } }));
        assert!(matches!(error, Err(McpError::Server { retryable: true, .. })));
        assert!(payload(&json!({ "isError": true, "content": [{ "type": "text", "text": "bad" }] })).is_err());
    }
}
