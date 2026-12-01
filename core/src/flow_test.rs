//! The whole path from the account to DeepL's answers, against a fake MCP server on this
//! computer: token renewal after a 401, the MCP handshake, answers as JSON and as an event
//! stream, Auto with its correction, long texts in pieces, and DeepL Write.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use serde_json::{json, Value};

use crate::account::Account;
use crate::deepl::WriteMode;
use crate::store::temp_store;

#[derive(Default)]
struct Counters {
    refreshes: AtomicUsize,
    translate_calls: AtomicUsize,
}

fn detect(text: &str) -> &'static str {
    if text.chars().any(|c| ('\u{0400}'..='\u{04FF}').contains(&c)) {
        "RU"
    } else if text.contains("Guten") {
        "DE"
    } else {
        "EN"
    }
}

fn respond(stream: &mut TcpStream, status: &str, headers: &[(&str, &str)], body: &str) {
    let mut head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\n", body.len());
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body.as_bytes());
}

fn tool_result(name: &str, args: &Value) -> Value {
    match name {
        "translate-text" => {
            let text = args["text"][0].as_str().unwrap_or("");
            let target = args["targetLangs"][0].as_str().unwrap_or("");
            json!({ "structuredContent": { "translations": [{ "targetLang": target, "translations": [
                { "detectedSourceLanguage": detect(text), "text": format!("[{target}] {text}") }] }] } })
        }
        "correct-text" => {
            let text = args["text"][0].as_str().unwrap_or("");
            json!({ "content": [{ "type": "text", "text": json!({ "corrections": [{ "text": text.replace("tomorow", "tomorrow") }] }).to_string() }] })
        }
        "get-target-languages" => json!({ "structuredContent": { "languages": [{ "code": "RU" }, { "code": "EN-US" }, { "code": "EN-GB" }, { "code": "DE" }] } }),
        _ => json!({ "isError": true, "content": [{ "type": "text", "text": "unknown tool" }] }),
    }
}

fn serve(stream: TcpStream, counters: Arc<Counters>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut stream = stream;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }
        let path = line.split_whitespace().nth(1).unwrap_or("").to_string();
        let mut length = 0usize;
        let mut authorization = String::new();
        loop {
            let mut header = String::new();
            if reader.read_line(&mut header).unwrap_or(0) == 0 {
                return;
            }
            let header = header.trim_end().to_string();
            if header.is_empty() {
                break;
            }
            let (name, value) = header.split_once(':').unwrap_or((&header, ""));
            if name.eq_ignore_ascii_case("content-length") {
                length = value.trim().parse().unwrap_or(0);
            }
            if name.eq_ignore_ascii_case("authorization") {
                authorization = value.trim().to_string();
            }
        }
        let mut body = vec![0u8; length];
        if reader.read_exact(&mut body).is_err() {
            return;
        }
        let body = String::from_utf8_lossy(&body).to_string();

        if path == "/token" {
            counters.refreshes.fetch_add(1, Ordering::SeqCst);
            assert!(body.contains("grant_type=refresh_token") && body.contains("refresh_token=r1"));
            respond(&mut stream, "200 OK", &[("Content-Type", "application/json")],
                &json!({ "access_token": "fresh", "expires_in": 3600 }).to_string());
            continue;
        }
        if authorization != "Bearer fresh" {
            respond(&mut stream, "401 Unauthorized", &[], "");
            continue;
        }
        let message: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
        let id = message["id"].clone();
        let method = message["method"].as_str().unwrap_or("");
        let result = match method {
            "initialize" => json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "serverInfo": { "name": "fake" } }),
            "notifications/initialized" => {
                respond(&mut stream, "202 Accepted", &[], "");
                continue;
            }
            "ping" => json!({}),
            "tools/list" => json!({ "tools": [
                { "name": "translate-text", "inputSchema": {} },
                { "name": "rephrase-text", "inputSchema": {} },
                { "name": "correct-text", "inputSchema": {} },
                { "name": "get-target-languages", "inputSchema": {} },
            ] }),
            "tools/call" => {
                let name = message["params"]["name"].as_str().unwrap_or("");
                if name == "translate-text" {
                    counters.translate_calls.fetch_add(1, Ordering::SeqCst);
                }
                let result = tool_result(name, &message["params"]["arguments"]);
                // Tool answers come as an event stream, with a progress note first.
                let answer = json!({ "jsonrpc": "2.0", "id": id, "result": result });
                let events = format!(
                    "event: message\ndata: {}\n\nevent: message\ndata: {}\n\n",
                    json!({ "jsonrpc": "2.0", "method": "notifications/progress", "params": {} }), answer);
                respond(&mut stream, "200 OK", &[("Content-Type", "text/event-stream"), ("Mcp-Session-Id", "s1")], &events);
                continue;
            }
            _ => json!({}),
        };
        let answer = json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string();
        respond(&mut stream, "200 OK", &[("Content-Type", "application/json"), ("Mcp-Session-Id", "s1")], &answer);
    }
}

fn fake_server() -> (String, Arc<Counters>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let counters = Arc::new(Counters::default());
    let shared = counters.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let counters = shared.clone();
            std::thread::spawn(move || serve(stream, counters));
        }
    });
    (format!("http://127.0.0.1:{port}"), counters)
}

#[test]
fn the_whole_path_against_a_fake_server() {
    let (origin, counters) = fake_server();
    let store = temp_store("flow");
    store.write_json("client.json", &json!({
        "client_id": "c1",
        "resource": format!("{origin}/mcp"),
        "authorization_endpoint": format!("{origin}/authorize"),
        "token_endpoint": format!("{origin}/token"),
        "registration_endpoint": format!("{origin}/register"),
        "revocation_endpoint": format!("{origin}/revoke"),
    })).unwrap();
    // A token the server no longer accepts, as after a long sleep.
    store.write_secret_json("session.bin", &json!({ "access_token": "stale", "refresh_token": "r1", "expires_at": u64::MAX / 2 })).unwrap();

    let mut account = Account::new(&format!("{origin}/mcp"), store.clone()).unwrap();
    assert!(account.is_signed_in());

    let info = account.connect().unwrap();
    assert_eq!(counters.refreshes.load(Ordering::SeqCst), 1, "a 401 renews the token once");
    assert_eq!(info.targets, vec!["RU", "EN-US", "EN-GB", "DE"]);
    assert!(info.write && !info.pro);
    let saved = store.read_secret_json("session.bin").unwrap();
    assert_eq!(saved["access_token"], "fresh");

    let done = account.translate("Hello world", "auto", "auto", ("RU", "EN-US"), "default").unwrap();
    assert_eq!((done.target.as_str(), done.translation.text.as_str()), ("RU", "[RU] Hello world"));
    assert_eq!(done.translation.detected.as_deref(), Some("EN"));

    let done = account.translate("Привет, мир", "auto", "auto", ("RU", "EN-US"), "default").unwrap();
    assert_eq!(done.translation.text, "[EN-US] Привет, мир");

    // Same script for both languages: the first guess is wrong, DeepL's detection fixes it.
    let before = counters.translate_calls.load(Ordering::SeqCst);
    let done = account.translate("Guten Tag", "auto", "auto", ("DE", "EN-GB"), "default").unwrap();
    assert_eq!(done.target, "EN-GB");
    assert_eq!(done.translation.text, "[EN-GB] Guten Tag");
    assert_eq!(counters.translate_calls.load(Ordering::SeqCst) - before, 2);

    // A text over one request's limit goes in pieces and comes back whole, in order.
    let paragraph = "This is a sentence that repeats. ".repeat(60);
    let long = format!("{paragraph}\n\n{paragraph}\n\n{paragraph}\n\n{paragraph}");
    let before = counters.translate_calls.load(Ordering::SeqCst);
    let done = account.translate(&long, "DE", "auto", ("RU", "EN-US"), "default").unwrap();
    assert!(counters.translate_calls.load(Ordering::SeqCst) - before >= 2);
    assert_eq!(done.translation.text.matches("This is a sentence that repeats.").count(), 240);
    assert!(done.translation.text.starts_with("[DE] This"));
    assert_eq!(done.translation.text.matches("\n\n").count(), 3, "paragraph breaks survive the split");

    let fixed = account.write(WriteMode::Correct, "See you tomorow", "auto", "default", "default").unwrap();
    assert_eq!(fixed.text, "See you tomorrow");

    account.ping().unwrap();
    assert_eq!(counters.refreshes.load(Ordering::SeqCst), 1);
    let _ = std::fs::remove_dir_all(store.dir());
}
