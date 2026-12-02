//! DeepL's operations as typed calls on top of MCP: what to send and how to read the answers.
//! The answer readers accept the documented shapes first and fall back to a tolerant search, so a
//! small change on DeepL's side does not break translation.

use serde_json::{json, Map, Value};

/// Per-request limits of the free plan; longer texts are sent in pieces of at most this size.
pub const TRANSLATE_CHUNK: usize = 4_800;
pub const WRITE_CHUNK: usize = 1_900;

pub const TOOL_TRANSLATE: &str = "translate-text";
pub const TOOL_REPHRASE: &str = "rephrase-text";
pub const TOOL_CORRECT: &str = "correct-text";
pub const TOOL_TARGETS: &str = "get-target-languages";
pub const TOOL_UPLOAD: &str = "upload-document";
pub const TOOL_STATUS: &str = "get-document-status";
pub const TOOL_DOWNLOAD: &str = "download-document";

#[derive(Debug, Clone, PartialEq)]
pub struct Translation {
    pub text: String,
    pub detected: Option<String>,
    /// Parameters the plan does not support, which DeepL dropped (formality on Free, for example).
    pub ignored: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteMode {
    Correct,
    Rephrase,
}

pub fn translate_args(text: &str, target: &str, source: Option<&str>, formality: Option<&str>) -> Value {
    let mut args = Map::new();
    args.insert("text".into(), json!([text]));
    args.insert("targetLangs".into(), json!([target]));
    if let Some(source) = source.filter(|s| !s.is_empty() && *s != "auto") {
        args.insert("sourceLang".into(), json!(source));
    }
    if let Some(formality) = formality.filter(|f| !f.is_empty() && *f != "default") {
        args.insert("formality".into(), json!(formality));
    }
    Value::Object(args)
}

pub fn read_translation(value: &Value) -> Result<Translation, String> {
    let ignored = value["ignoredParameters"]
        .as_array()
        .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    // Documented shape: translations[] per target language, each with translations[] per text.
    if let Some(languages) = value["translations"].as_array() {
        let documented: Vec<&Value> = languages.iter().filter(|l| l["translations"].is_array()).collect();
        if let Some(first) = documented.first() {
            let items = first["translations"].as_array().map(Vec::as_slice).unwrap_or_default();
            let text = items.iter().filter_map(|i| i["text"].as_str()).collect::<Vec<_>>().join("\n");
            let detected = items.iter().find_map(|i| i["detectedSourceLanguage"].as_str()).map(str::to_string);
            if !items.is_empty() {
                return Ok(Translation { text, detected, ignored });
            }
        }
    }
    if let Some(failure) = value["failures"].as_array().and_then(|f| f.first()) {
        let fallback = crate::i18n::tr("err.unsupported_lang");
        let error = failure["error"].as_str().unwrap_or(&fallback);
        return Err(crate::i18n::fmt1("err.deepl_translate_err", error));
    }
    let mut texts = Vec::new();
    let mut detected = None;
    collect(value, &mut texts, &mut detected);
    if texts.is_empty() {
        return Err(crate::i18n::fmt1("err.deepl_bad_shape", &crate::net::mcp::shape(value)));
    }
    Ok(Translation { text: texts.join("\n"), detected, ignored })
}

pub fn write_args(mode: WriteMode, text: &str, lang: Option<&str>, style: Option<&str>, tone: Option<&str>) -> (&'static str, Value) {
    let mut args = Map::new();
    args.insert("text".into(), json!([text]));
    if let Some(lang) = lang.filter(|l| !l.is_empty() && *l != "auto") {
        args.insert("targetLang".into(), json!(lang));
    }
    if mode == WriteMode::Rephrase {
        // DeepL takes a style or a tone, not both; the style wins when both are chosen.
        match (style.filter(|s| !s.is_empty() && *s != "default"), tone.filter(|t| !t.is_empty() && *t != "default")) {
            (Some(style), _) => {
                args.insert("writingStyle".into(), json!(style));
            }
            (None, Some(tone)) => {
                args.insert("tone".into(), json!(tone));
            }
            _ => {}
        }
    }
    let tool = if mode == WriteMode::Correct { TOOL_CORRECT } else { TOOL_REPHRASE };
    (tool, Value::Object(args))
}

/// The rewritten text; DeepL Write answers in the same family of shapes as translation.
pub fn read_write(value: &Value) -> Result<Translation, String> {
    for key in ["improvements", "corrections", "results", "texts"] {
        if let Some(items) = value[key].as_array() {
            let texts: Vec<&str> = items.iter().filter_map(|i| i["text"].as_str().or(i.as_str())).collect();
            if !texts.is_empty() {
                let detected = items.iter().find_map(|i| i["detectedSourceLanguage"].as_str()).map(str::to_string);
                return Ok(Translation { text: texts.join("\n"), detected, ignored: Vec::new() });
            }
        }
    }
    read_translation(value)
}

fn plain(name: &str) -> String {
    name.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase()
}

fn collect(value: &Value, texts: &mut Vec<String>, detected: &mut Option<String>) {
    match value {
        Value::String(s) if !s.is_empty() => texts.push(s.clone()),
        Value::Array(items) => items.iter().for_each(|item| collect(item, texts, detected)),
        Value::Object(object) => {
            if detected.is_none() {
                *detected = object
                    .iter()
                    .find(|(key, _)| plain(key).starts_with("detectedsource"))
                    .and_then(|(_, v)| v.as_str().map(str::to_string));
            }
            if let Some(inner) = ["translations", "improvements", "corrections", "results", "result"]
                .iter()
                .find_map(|k| object.get(*k))
            {
                collect(inner, texts, detected);
            } else if let Some(text) = ["text", "translatedText", "translated_text", "translation", "output"]
                .iter()
                .find_map(|k| object.get(*k).and_then(Value::as_str))
            {
                texts.push(text.to_string());
            }
        }
        _ => {}
    }
}

/// Language codes from get-target-languages, whatever wrapping DeepL puts around them.
pub fn read_languages(value: &Value) -> Vec<String> {
    let mut codes = Vec::new();
    fn walk(value: &Value, codes: &mut Vec<String>) {
        match value {
            Value::String(s) if looks_like_code(s) => codes.push(s.to_ascii_uppercase()),
            Value::Array(items) => items.iter().for_each(|i| walk(i, codes)),
            Value::Object(object) => {
                if let Some(code) = ["code", "language", "languageCode", "lang"]
                    .iter()
                    .find_map(|k| object.get(*k).and_then(Value::as_str))
                    .filter(|c| looks_like_code(c))
                {
                    codes.push(code.to_ascii_uppercase());
                } else {
                    object.values().for_each(|v| walk(v, codes));
                }
            }
            _ => {}
        }
    }
    walk(value, &mut codes);
    codes.dedup();
    codes
}

fn looks_like_code(s: &str) -> bool {
    let mut parts = s.split('-');
    let base = parts.next().unwrap_or("");
    (2..=3).contains(&base.len())
        && base.chars().all(|c| c.is_ascii_alphabetic())
        && parts.all(|p| (2..=4).contains(&p.len()) && p.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// Splits a long text into pieces no longer than `limit` characters, at paragraph, line or sentence
/// boundaries where possible, so each piece fits one request.
pub fn split_text(text: &str, limit: usize) -> Vec<String> {
    if text.chars().count() <= limit {
        return vec![text.to_string()];
    }
    let mut pieces = Vec::new();
    let mut rest = text;
    while rest.chars().count() > limit {
        let window_end = rest.char_indices().nth(limit).map(|(i, _)| i).unwrap_or(rest.len());
        let window = &rest[..window_end];
        let floor = window.len() / 3;
        let cut = ["\n\n", "\n", ". ", "! ", "? ", "; ", ", ", " "]
            .iter()
            .find_map(|sep| window.rfind(sep).filter(|&i| i > floor).map(|i| i + sep.len()))
            .unwrap_or(window_end);
        pieces.push(rest[..cut].to_string());
        rest = &rest[cut..];
    }
    if !rest.is_empty() {
        pieces.push(rest.to_string());
    }
    pieces
}

pub struct UploadStart {
    pub session: String,
    pub upload_url: String,
}

pub fn upload_args(file_name: &str, target: &str, formality: Option<&str>) -> Value {
    let mut args = translate_args("", target, None, formality);
    let object = args.as_object_mut().expect("object");
    object.remove("text");
    object.insert("filename".into(), json!(file_name));
    args
}

pub fn read_upload(value: &Value) -> Result<UploadStart, String> {
    if let Some(failure) = value["failures"].as_array().and_then(|f| f.first()) {
        if value["sessionId"].is_null() {
            let fallback = crate::i18n::tr("err.unknown");
            return Err(crate::i18n::fmt1("err.upload_refused_msg", failure["error"].as_str().unwrap_or(&fallback)));
        }
    }
    match (value["sessionId"].as_str(), value["uploadUrl"].as_str()) {
        (Some(session), Some(url)) if url.starts_with("https://") => {
            Ok(UploadStart { session: session.to_string(), upload_url: url.to_string() })
        }
        (Some(_), Some(_)) => Err(crate::i18n::tr("err.upload_unsafe")),
        _ => Err(crate::i18n::fmt1("err.upload_bad_shape", &crate::net::mcp::shape(value))),
    }
}

#[derive(Debug, PartialEq)]
pub enum DocumentStatus {
    Working { seconds_left: Option<u64>, label: String },
    Done { billed: Option<u64> },
    Failed(String),
}

pub fn read_status(value: &Value) -> DocumentStatus {
    let status = value["status"].as_str().unwrap_or("");
    match status {
        "done" => DocumentStatus::Done { billed: value["billedCharacters"].as_u64() },
        "error" => DocumentStatus::Failed(
            value["errorMessage"]
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| crate::i18n::tr("err.doc_failed")),
        ),
        other => DocumentStatus::Working {
            seconds_left: value["secondsRemaining"].as_u64(),
            label: crate::i18n::tr(match other {
                "awaiting_upload" => "status.awaiting_upload",
                "queued" => "status.queued",
                "translating" => "status.translating",
                _ => "status.processing",
            }),
        },
    }
}

/// Download links, newest shape first: one `downloadUrl` or a list of them per language.
pub fn read_download(value: &Value) -> Vec<String> {
    let mut links = Vec::new();
    fn walk(value: &Value, links: &mut Vec<String>) {
        match value {
            Value::Object(object) => {
                if let Some(url) = object.get("downloadUrl").and_then(Value::as_str) {
                    links.push(url.to_string());
                }
                object.iter().filter(|(k, _)| *k != "downloadUrl").for_each(|(_, v)| walk(v, links));
            }
            Value::Array(items) => items.iter().for_each(|i| walk(i, links)),
            _ => {}
        }
    }
    walk(value, &mut links);
    links.retain(|l| l.starts_with("https://"));
    links
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_documented_translation_shape() {
        let answer = json!({ "translations": [{ "targetLang": "RU", "translations": [
            { "detectedSourceLanguage": "EN", "text": "Привет" }] }], "ignoredParameters": ["formality"] });
        let t = read_translation(&answer).unwrap();
        assert_eq!(t.text, "Привет");
        assert_eq!(t.detected.as_deref(), Some("EN"));
        assert_eq!(t.ignored, vec!["formality"]);
    }

    #[test]
    fn reads_older_and_plain_shapes() {
        let t = read_translation(&json!({ "translations": [{ "text": "привет", "detected_source_language": "EN" }] })).unwrap();
        assert_eq!(t.text, "привет");
        assert_eq!(t.detected.as_deref(), Some("EN"));
        assert_eq!(read_translation(&json!("2024")).unwrap().text, "2024");
        assert!(read_translation(&json!({ "unknown": 1 })).is_err());
        assert!(read_translation(&json!({ "translations": [], "failures": [{ "targetLang": "XX", "error": "nope" }] })).is_err());
    }

    #[test]
    fn reads_write_answers() {
        assert_eq!(read_write(&json!({ "improvements": [{ "text": "Better.", "detectedSourceLanguage": "en" }] })).unwrap().text, "Better.");
        assert_eq!(read_write(&json!({ "corrections": ["Fixed."] })).unwrap().text, "Fixed.");
        assert_eq!(read_write(&json!("Plain")).unwrap().text, "Plain");
    }

    #[test]
    fn builds_arguments() {
        let args = translate_args("hi", "RU", Some("auto"), Some("default"));
        assert_eq!(args, json!({ "text": ["hi"], "targetLangs": ["RU"] }));
        let args = translate_args("hi", "DE", Some("EN"), Some("more"));
        assert_eq!(args["sourceLang"], "EN");
        assert_eq!(args["formality"], "more");
        let (tool, args) = write_args(WriteMode::Rephrase, "x", Some("EN-US"), Some("business"), Some("friendly"));
        assert_eq!(tool, TOOL_REPHRASE);
        assert_eq!(args, json!({ "text": ["x"], "targetLang": "EN-US", "writingStyle": "business" }));
        let (tool, args) = write_args(WriteMode::Correct, "x", None, Some("business"), None);
        assert_eq!(tool, TOOL_CORRECT);
        assert_eq!(args, json!({ "text": ["x"] }));
        let upload = upload_args("a.docx", "DE", None);
        assert_eq!(upload, json!({ "targetLangs": ["DE"], "filename": "a.docx" }));
    }

    #[test]
    fn reads_language_lists_in_any_wrapping() {
        let codes = read_languages(&json!({ "languages": [{ "code": "EN-US", "name": "English" }, { "language": "ru", "name": "Russian" }] }));
        assert_eq!(codes, vec!["EN-US", "RU"]);
        assert_eq!(read_languages(&json!(["DE", "ZH-HANS", "not a code"])), vec!["DE", "ZH-HANS"]);
    }

    #[test]
    fn splits_long_texts_at_boundaries() {
        let paragraph = "Предложение номер один. ".repeat(40);
        let text = format!("{paragraph}\n\n{paragraph}\n\n{paragraph}");
        let pieces = split_text(&text, 1200);
        assert!(pieces.len() >= 3);
        assert!(pieces.iter().all(|p| p.chars().count() <= 1200));
        assert_eq!(pieces.concat(), text);
        assert_eq!(split_text("short", 10), vec!["short"]);
        let unbroken = "x".repeat(25);
        let pieces = split_text(&unbroken, 10);
        assert_eq!(pieces.concat(), unbroken);
        assert!(pieces.iter().all(|p| p.chars().count() <= 10));
    }

    #[test]
    fn reads_document_answers() {
        let start = read_upload(&json!({ "sessionId": "s", "uploadUrl": "https://u.example/x", "expiresInMinutes": 10 })).unwrap();
        assert_eq!(start.session, "s");
        assert!(read_upload(&json!({ "sessionId": "s", "uploadUrl": "http://u.example/x" })).is_err());
        assert_eq!(read_status(&json!({ "status": "done", "billedCharacters": 50000 })), DocumentStatus::Done { billed: Some(50000) });
        assert!(matches!(read_status(&json!({ "status": "translating", "secondsRemaining": 4 })),
            DocumentStatus::Working { seconds_left: Some(4), .. }));
        assert!(matches!(read_status(&json!({ "status": "error", "errorMessage": "bad" })), DocumentStatus::Failed(_)));
        assert_eq!(read_download(&json!({ "downloads": [{ "targetLang": "DE", "downloadUrl": "https://d/1" }] })), vec!["https://d/1"]);
        assert_eq!(read_download(&json!({ "downloadUrl": "https://d/2" })), vec!["https://d/2"]);
    }
}
