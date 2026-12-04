//! DeepL's languages with localized names, and the "Auto" rule that picks the target language.
//!
//! Auto works like DeepL's own app, for any pair: text written in your main language goes into
//! your second language, everything else goes into your main language. The first guess comes from
//! the script of the text; if DeepL then reports that the text already was in the target
//! language, the worker translates it once more into the other language of the pair.

/// (code for DeepL, English fallback name). Target codes; the source code is the part before the dash.
pub const LANGUAGES: &[(&str, &str)] = &[
    ("EN-US", "English (American)"),
    ("EN-GB", "English (British)"),
    ("DE", "German"),
    ("FR", "French"),
    ("ES", "Spanish"),
    ("ES-419", "Spanish (Latin American)"),
    ("IT", "Italian"),
    ("PT-BR", "Portuguese (Brazilian)"),
    ("PT-PT", "Portuguese (European)"),
    ("RU", "Russian"),
    ("UK", "Ukrainian"),
    ("PL", "Polish"),
    ("CS", "Czech"),
    ("SK", "Slovak"),
    ("BG", "Bulgarian"),
    ("NL", "Dutch"),
    ("SV", "Swedish"),
    ("DA", "Danish"),
    ("NB", "Norwegian"),
    ("FI", "Finnish"),
    ("ET", "Estonian"),
    ("LV", "Latvian"),
    ("LT", "Lithuanian"),
    ("SL", "Slovenian"),
    ("HU", "Hungarian"),
    ("RO", "Romanian"),
    ("EL", "Greek"),
    ("TR", "Turkish"),
    ("AR", "Arabic"),
    ("HE", "Hebrew"),
    ("ID", "Indonesian"),
    ("VI", "Vietnamese"),
    ("TH", "Thai"),
    ("ZH-HANS", "Chinese (Simplified)"),
    ("ZH-HANT", "Chinese (Traditional)"),
    ("JA", "Japanese"),
    ("KO", "Korean"),
];

/// Languages DeepL Write can improve and correct.
pub const WRITE_LANGUAGES: &[&str] = &["DE", "EN-GB", "EN-US", "ES", "FR", "IT", "JA", "KO", "PT-BR", "PT-PT", "ZH-HANS"];
/// Of those, the ones that take a writing style or tone.
pub const STYLE_LANGUAGES: &[&str] = &["DE", "EN-GB", "EN-US", "ES", "FR", "IT", "PT-BR", "PT-PT"];

pub fn name(code: &str) -> String {
    let upper = code.to_ascii_uppercase();
    if let Some(localized) = crate::i18n::tr_opt(&format!("lang.{upper}")) {
        return localized;
    }
    let base = upper.split('-').next().unwrap_or(&upper);
    if base != upper {
        if let Some(localized) = crate::i18n::tr_opt(&format!("lang.{base}")) {
            return localized;
        }
    }
    if let Some((_, name)) = LANGUAGES.iter().find(|(c, _)| *c == upper) {
        return name.to_string();
    }
    LANGUAGES
        .iter()
        .find(|(c, _)| c.split('-').next() == Some(base))
        .map(|(_, name)| name.split(" (").next().unwrap_or(name).to_string())
        .or_else(|| windows_name(&upper))
        .unwrap_or(upper)
}

/// The language's name as Windows knows it in the interface language ("хинди"), for the many
/// languages DeepL offers beyond the table above.
#[cfg(windows)]
fn windows_name(code: &str) -> Option<String> {
    use windows_sys::Win32::Globalization::{GetLocaleInfoEx, LOCALE_SLOCALIZEDLANGUAGENAME};
    let locale = crate::util::wide(&code.to_ascii_lowercase());
    let mut buffer = [0u16; 128];
    let length = unsafe { GetLocaleInfoEx(locale.as_ptr(), LOCALE_SLOCALIZEDLANGUAGENAME, buffer.as_mut_ptr(), buffer.len() as i32) };
    if length <= 1 {
        return None;
    }
    let name = String::from_utf16_lossy(&buffer[..length as usize - 1]);
    // Windows answers unknown codes with a placeholder such as "Unknown Locale (xx)".
    if name.contains(code) || name.contains(&code.to_ascii_lowercase()) || name.contains('(') {
        return None;
    }
    let mut chars = name.chars();
    let first = chars.next()?;
    Some(first.to_uppercase().chain(chars).collect())
}

/// The language's name as macOS knows it in the system's language.
#[cfg(target_os = "macos")]
fn windows_name(code: &str) -> Option<String> {
    crate::sys::mac::language_name(code)
}

/// Linux has no per-language display names to ask; the table above and the code serve.
#[cfg(target_os = "linux")]
fn windows_name(_code: &str) -> Option<String> {
    None
}

pub fn base(code: &str) -> String {
    code.split('-').next().unwrap_or(code).to_ascii_uppercase()
}

/// Source languages: one entry per base language.
pub fn sources() -> Vec<(String, String)> {
    let mut list: Vec<(String, String)> = Vec::new();
    for (code, _) in LANGUAGES {
        let b = base(code);
        if !list.iter().any(|(c, _)| *c == b) {
            list.push((b.clone(), name(&b)));
        }
    }
    list
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Script {
    Latin,
    Cyrillic,
    Greek,
    Arabic,
    Hebrew,
    Thai,
    Han,
    Kana,
    Hangul,
    Other,
}

fn script_of(c: char) -> Script {
    match c as u32 {
        0x0041..=0x024F | 0x1E00..=0x1EFF => Script::Latin,
        0x0400..=0x052F => Script::Cyrillic,
        0x0370..=0x03FF => Script::Greek,
        0x0600..=0x06FF | 0x0750..=0x077F => Script::Arabic,
        0x0590..=0x05FF => Script::Hebrew,
        0x0E00..=0x0E7F => Script::Thai,
        0x3040..=0x30FF => Script::Kana,
        0xAC00..=0xD7AF | 0x1100..=0x11FF => Script::Hangul,
        0x4E00..=0x9FFF | 0x3400..=0x4DBF => Script::Han,
        _ => Script::Other,
    }
}

fn script_of_language(code: &str) -> Script {
    match base(code).as_str() {
        "RU" | "UK" | "BG" => Script::Cyrillic,
        "EL" => Script::Greek,
        "AR" => Script::Arabic,
        "HE" => Script::Hebrew,
        "TH" => Script::Thai,
        "ZH" => Script::Han,
        "JA" => Script::Kana,
        "KO" => Script::Hangul,
        _ => Script::Latin,
    }
}

fn dominant_script(text: &str) -> Option<Script> {
    let mut counts = [0usize; 10];
    let mut kana = false;
    for c in text.chars().filter(|c| c.is_alphabetic()) {
        let script = script_of(c);
        kana |= script == Script::Kana;
        counts[script as usize] += 1;
    }
    // Japanese mixes kana with Han characters; any kana means Japanese.
    if kana {
        return Some(Script::Kana);
    }
    let (index, count) = counts.iter().enumerate().max_by_key(|(_, c)| **c)?;
    (*count > 0).then(|| [Script::Latin, Script::Cyrillic, Script::Greek, Script::Arabic, Script::Hebrew,
        Script::Thai, Script::Han, Script::Kana, Script::Hangul, Script::Other][index])
}

/// The target for a text: the chosen one, or by the Auto rule for the pair (main, second).
pub fn resolve_target(choice: &str, text: &str, main: &str, second: &str) -> String {
    if choice != "auto" {
        return choice.to_string();
    }
    match dominant_script(text) {
        Some(script) if script == script_of_language(main) && script_of_language(main) != script_of_language(second) => {
            second.to_string()
        }
        // Both languages share a script (say German and English): DeepL's answer decides later.
        _ => main.to_string(),
    }
}

/// After DeepL names the source language: did Auto send the text into its own language?
/// Returns the better target, if there is one.
pub fn correct_target(choice: &str, target: &str, detected: Option<&str>, main: &str, second: &str) -> Option<String> {
    if choice != "auto" {
        return None;
    }
    let detected = base(detected?);
    if detected != base(target) {
        return None;
    }
    let other = if base(target) == base(main) { second } else { main };
    (base(other) != detected).then(|| other.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_goes_both_ways_for_russian_and_english() {
        assert_eq!(resolve_target("auto", "Привет, как дела? OK", "RU", "EN-US"), "EN-US");
        assert_eq!(resolve_target("auto", "Hello there", "RU", "EN-US"), "RU");
        assert_eq!(resolve_target("auto", "12345 !!!", "RU", "EN-US"), "RU");
        assert_eq!(resolve_target("DE", "Привет", "RU", "EN-US"), "DE");
    }

    #[test]
    fn auto_works_for_other_pairs() {
        assert_eq!(resolve_target("auto", "こんにちは世界", "JA", "EN-US"), "EN-US");
        assert_eq!(resolve_target("auto", "你好世界", "JA", "EN-US"), "JA");
        assert_eq!(resolve_target("auto", "Guten Tag", "DE", "EN-GB"), "DE");
        assert_eq!(correct_target("auto", "DE", Some("DE"), "DE", "EN-GB").as_deref(), Some("EN-GB"));
        assert_eq!(correct_target("auto", "RU", Some("EN"), "RU", "EN-US"), None);
        assert_eq!(correct_target("auto", "EN-US", Some("EN"), "RU", "EN-US").as_deref(), Some("RU"));
        assert_eq!(correct_target("FR", "FR", Some("FR"), "RU", "EN-US"), None);
    }

    #[test]
    fn names() {
        assert_eq!(name("ru"), "Russian");
        assert_eq!(name("EN"), "English");
        assert_eq!(name("XX"), "XX");
        // Beyond the table Windows names the language (e.g. Hindi in Windows' locale).
        // Linux has no system table of language names; the app's own table covers DeepL's main ones.
        #[cfg(not(target_os = "linux"))]
        assert_ne!(name("HI"), "HI");
        let sources = sources();
        assert!(sources.iter().any(|(c, n)| c == "PT" && n == "Portuguese"));
        assert_eq!(sources.iter().filter(|(c, _)| c == "EN").count(), 1);
    }
}
