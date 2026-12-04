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
    #[allow(unused_mut)]
    let mut bundles = HashMap::from([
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
    ]);
    // Linux says what differs there: the tray, the proxy, the keyring, Tesseract.
    #[cfg(target_os = "linux")]
    for (code, raw) in LINUX {
        if let Some(bundle) = bundles.get_mut(code) {
            bundle.extend(parse_bundle(raw));
        }
    }
    bundles
});

/// The Linux wording, over the shared bundles (`locales/linux`).
#[cfg(any(target_os = "linux", test))]
const LINUX: &[(&str, &str)] = &[
    ("en", include_str!("../locales/linux/en.json")),
    ("de", include_str!("../locales/linux/de.json")),
    ("es", include_str!("../locales/linux/es.json")),
    ("fr", include_str!("../locales/linux/fr.json")),
    ("it", include_str!("../locales/linux/it.json")),
    ("ja", include_str!("../locales/linux/ja.json")),
    ("ko", include_str!("../locales/linux/ko.json")),
    ("nl", include_str!("../locales/linux/nl.json")),
    ("pl", include_str!("../locales/linux/pl.json")),
    ("pt-BR", include_str!("../locales/linux/pt-BR.json")),
    ("pt-PT", include_str!("../locales/linux/pt-PT.json")),
    ("ru", include_str!("../locales/linux/ru.json")),
    ("tr", include_str!("../locales/linux/tr.json")),
    ("uk", include_str!("../locales/linux/uk.json")),
    ("zh-Hans", include_str!("../locales/linux/zh-Hans.json")),
    ("zh-Hant", include_str!("../locales/linux/zh-Hant.json")),
];

/// macOS wording: the keys whose text names Ctrl, Windows, the tray or DPAPI, said the Mac way
/// (Cmd, macOS, the menu bar, the Keychain), plus the Mac-only texts (menus, permissions). A key
/// found here wins over the same key in the main bundle of the same language.
#[cfg(any(target_os = "macos", test))]
fn mac_bundles() -> HashMap<&'static str, Bundle> {
    HashMap::from([
        ("en", parse_bundle(include_str!("../locales/macos/en.json"))),
        ("de", parse_bundle(include_str!("../locales/macos/de.json"))),
        ("es", parse_bundle(include_str!("../locales/macos/es.json"))),
        ("fr", parse_bundle(include_str!("../locales/macos/fr.json"))),
        ("it", parse_bundle(include_str!("../locales/macos/it.json"))),
        ("ja", parse_bundle(include_str!("../locales/macos/ja.json"))),
        ("ko", parse_bundle(include_str!("../locales/macos/ko.json"))),
        ("nl", parse_bundle(include_str!("../locales/macos/nl.json"))),
        ("pl", parse_bundle(include_str!("../locales/macos/pl.json"))),
        ("pt-BR", parse_bundle(include_str!("../locales/macos/pt-BR.json"))),
        ("pt-PT", parse_bundle(include_str!("../locales/macos/pt-PT.json"))),
        ("ru", parse_bundle(include_str!("../locales/macos/ru.json"))),
        ("tr", parse_bundle(include_str!("../locales/macos/tr.json"))),
        ("uk", parse_bundle(include_str!("../locales/macos/uk.json"))),
        ("zh-Hans", parse_bundle(include_str!("../locales/macos/zh-Hans.json"))),
        ("zh-Hant", parse_bundle(include_str!("../locales/macos/zh-Hant.json"))),
    ])
}

#[cfg(target_os = "macos")]
static MAC_BUNDLES: LazyLock<HashMap<&'static str, Bundle>> = LazyLock::new(mac_bundles);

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
    #[cfg(target_os = "macos")]
    {
        let mac = MAC_BUNDLES.get(code).and_then(|b| b.get(key));
        let shared = BUNDLES.get(code).and_then(|b| b.get(key));
        if let Some(text) = mac.or(shared).or_else(|| MAC_BUNDLES.get("en").and_then(|b| b.get(key))) {
            return Some(text.clone());
        }
    }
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
    fn mac_locale_files_have_identical_keys() {
        let mac = mac_bundles();
        let en = mac.get("en").expect("mac en bundle");
        for (code, _) in UI_LANGS {
            let bundle = mac.get(code).unwrap_or_else(|| panic!("missing mac bundle {code}"));
            let mut keys: Vec<&String> = bundle.keys().collect();
            let mut want: Vec<&String> = en.keys().collect();
            keys.sort();
            want.sort();
            assert_eq!(keys, want, "macos/{code}.json keys differ from macos/en.json");
            for (key, text) in bundle {
                assert!(!text.trim().is_empty(), "macos/{code}.json: {key} is empty");
                let shared = BUNDLES.get(code).and_then(|b| b.get(key));
                // A reworded shared text keeps its placeholders.
                if let Some(shared) = shared {
                    for mark in ["{0}", "{1}"] {
                        assert_eq!(shared.contains(mark), text.contains(mark), "macos/{code}.json: {key} placeholders");
                    }
                }
            }
        }
    }

    #[test]
    fn linux_wording_has_identical_keys_in_every_language() {
        let en = parse_bundle(LINUX[0].1);
        assert_eq!(LINUX.len(), UI_LANGS.len());
        for (code, raw) in LINUX {
            let bundle = parse_bundle(raw);
            let mut keys: Vec<&String> = bundle.keys().collect();
            let mut expected: Vec<&String> = en.keys().collect();
            keys.sort();
            expected.sort();
            assert_eq!(keys, expected, "linux/{code}.json");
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
