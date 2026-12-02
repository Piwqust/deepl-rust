//! Interface localization across all 16 languages of the official DeepL desktop app.
//!
//! English (`"en"`) is always the primary default. Every locale bundle is embedded directly
//! at compile time via `include_str!` and resolved cleanly with zero external runtime files.

use std::collections::HashMap;
use std::sync::{LazyLock, RwLock};

/// All supported UI languages: `(BCP-47 code, native display name)`.
pub const UI_LANGS: &[(&str, &str)] = &[
    ("en", "English"),
    ("de", "Deutsch"),
    ("es", "Español"),
    ("fr", "Français"),
    ("it", "Italiano"),
    ("ja", "日本語"),
    ("ko", "한국어"),
    ("nl", "Nederlands"),
    ("pl", "Polski"),
    ("pt-BR", "Português (Brasil)"),
    ("pt-PT", "Português (Portugal)"),
    ("ru", "Русский"),
    ("tr", "Türkçe"),
    ("uk", "Українська"),
    ("zh-Hans", "中文（简体）"),
    ("zh-Hant", "中文（繁體）"),
];

type Bundle = HashMap<String, String>;

fn parse_bundle(raw: &str) -> Bundle {
    serde_json::from_str(raw).expect("valid locale JSON")
}

static BUNDLES: LazyLock<HashMap<&'static str, Bundle>> = LazyLock::new(|| {
    HashMap::from([
        ("en", parse_bundle(include_str!("../locales/en.json"))),
        ("de", parse_bundle(include_str!("../locales/de.json"))),
        ("es", parse_bundle(include_str!("../locales/es.json"))),
        ("fr", parse_bundle(include_str!("../locales/fr.json"))),
        ("it", parse_bundle(include_str!("../locales/it.json"))),
        ("ja", parse_bundle(include_str!("../locales/ja.json"))),
        ("ko", parse_bundle(include_str!("../locales/ko.json"))),
        ("nl", parse_bundle(include_str!("../locales/nl.json"))),
        ("pl", parse_bundle(include_str!("../locales/pl.json"))),
        ("pt-BR", parse_bundle(include_str!("../locales/pt-BR.json"))),
        ("pt-PT", parse_bundle(include_str!("../locales/pt-PT.json"))),
        ("ru", parse_bundle(include_str!("../locales/ru.json"))),
        ("tr", parse_bundle(include_str!("../locales/tr.json"))),
        ("uk", parse_bundle(include_str!("../locales/uk.json"))),
        ("zh-Hans", parse_bundle(include_str!("../locales/zh-Hans.json"))),
        ("zh-Hant", parse_bundle(include_str!("../locales/zh-Hant.json"))),
    ])
});

static CURRENT: LazyLock<RwLock<&'static str>> = LazyLock::new(|| RwLock::new("en"));

/// Canonicalizes a language tag (e.g. `"pt_br"`, `"zh-CN"`, `"EN-US"`) to one of `UI_LANGS`.
pub fn normalize(code: &str) -> &'static str {
    let trimmed = code.trim();
    if let Some((canonical, _)) = UI_LANGS.iter().find(|(c, _)| c.eq_ignore_ascii_case(trimmed)) {
        return canonical;
    }
    let lower = trimmed.to_ascii_lowercase().replace('_', "-");
    if lower.starts_with("zh-tw") || lower.starts_with("zh-hk") || lower.starts_with("zh-hant") {
        return "zh-Hant";
    }
    if lower.starts_with("zh") {
        return "zh-Hans";
    }
    if lower.starts_with("pt-pt") {
        return "pt-PT";
    }
    if lower.starts_with("pt") {
        return "pt-BR";
    }
    let base = lower.split('-').next().unwrap_or("en");
    UI_LANGS
        .iter()
        .find(|(c, _)| *c == base)
        .map(|(c, _)| *c)
        .unwrap_or("en")
}

pub fn is_valid(code: &str) -> bool {
    let trimmed = code.trim();
    UI_LANGS.iter().any(|(c, _)| c.eq_ignore_ascii_case(trimmed))
}

/// Switches the active interface language and returns the canonical code selected.
pub fn set(code: &str) -> &'static str {
    let canonical = normalize(code);
    if let Ok(mut guard) = CURRENT.write() {
        *guard = canonical;
    }
    canonical
}

pub fn current_code() -> &'static str {
    CURRENT.read().map(|g| *g).unwrap_or("en")
}

/// Returns the translated string for `key` in the current UI language, falling back to English.
pub fn tr(key: &str) -> String {
    tr_opt(key).unwrap_or_else(|| key.to_string())
}

/// Returns `Some(text)` if `key` exists in the active bundle or the English fallback bundle.
pub fn tr_opt(key: &str) -> Option<String> {
    let code = current_code();
    BUNDLES
        .get(code)
        .and_then(|b| b.get(key))
        .or_else(|| BUNDLES.get("en").and_then(|b| b.get(key)))
        .cloned()
}

pub fn fmt1(key: &str, a0: &str) -> String {
    tr(key).replace("{0}", a0)
}

pub fn fmt2(key: &str, a0: &str, a1: &str) -> String {
    tr(key).replace("{0}", a0).replace("{1}", a1)
}

fn slavic_form(n: usize) -> usize {
    let m100 = n % 100;
    let m10 = n % 10;
    if (11..=14).contains(&m100) || m10 == 0 || m10 >= 5 {
        2
    } else if m10 == 1 {
        0
    } else {
        1
    }
}

fn count_with_forms(n: usize, one: &str, few: &str, many: &str) -> String {
    let key = match current_code() {
        "ru" | "uk" => match slavic_form(n) {
            0 => one,
            1 => few,
            _ => many,
        },
        "pl" => {
            let m100 = n % 100;
            let m10 = n % 10;
            if n == 1 {
                one
            } else if (2..=4).contains(&m10) && !(12..=14).contains(&m100) {
                few
            } else {
                many
            }
        }
        _ => {
            if n == 1 {
                one
            } else {
                many
            }
        }
    };
    fmt1(key, &n.to_string())
}

pub fn count_words(n: usize) -> String {
    count_with_forms(n, "count.word_one", "count.word_few", "count.word_many")
}

pub fn count_entries(n: usize) -> String {
    count_with_forms(n, "count.entry_one", "count.entry_few", "count.entry_many")
}

pub fn count_saved(n: usize) -> String {
    count_with_forms(n, "count.saved_one", "count.saved_few", "count.saved_many")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_locale_files_have_identical_keys() {
        let en = BUNDLES.get("en").expect("en bundle");
        assert!(en.len() > 200);
        for (code, _) in UI_LANGS {
            let bundle = BUNDLES.get(code).unwrap_or_else(|| panic!("missing bundle {code}"));
            let mut missing: Vec<&String> = en.keys().filter(|k| !bundle.contains_key(*k)).collect();
            missing.sort();
            assert!(missing.is_empty(), "{code} missing keys: {missing:?}");
            let mut extra: Vec<&String> = bundle.keys().filter(|k| !en.contains_key(*k)).collect();
            extra.sort();
            assert!(extra.is_empty(), "{code} extra keys: {extra:?}");
        }
    }

    #[test]
    fn normalize_maps_aliases_to_official_codes() {
        assert_eq!(normalize("en"), "en");
        assert_eq!(normalize("EN-US"), "en");
        assert_eq!(normalize("pt_br"), "pt-BR");
        assert_eq!(normalize("zh-CN"), "zh-Hans");
        assert_eq!(normalize("zh-TW"), "zh-Hant");
        assert_eq!(normalize("unknown"), "en");
    }
}
