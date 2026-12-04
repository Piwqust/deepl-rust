//! Text recognition on Linux with Tesseract, the engine DeepL itself ships. The app calls the
//! `tesseract` program of the distribution (package `tesseract-ocr`, one more package per
//! language) instead of linking the library: nothing to build in, and the languages are whatever
//! the owner installed. Without it, recognition says how to install it.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

/// The languages chosen in the settings (up to three, as DeepL allows), as Tesseract codes.
static LANGUAGES: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn set_languages(tags: &[String]) {
    *LANGUAGES.lock().unwrap_or_else(|e| e.into_inner()) = tags.iter().take(3).cloned().collect();
}

/// (Tesseract code, ISO 639-1 code, English name) for the languages DeepL translates.
const NAMES: &[(&str, &str, &str)] = &[
    ("eng", "en", "English"), ("deu", "de", "Deutsch"), ("fra", "fr", "Français"), ("spa", "es", "Español"),
    ("ita", "it", "Italiano"), ("nld", "nl", "Nederlands"), ("pol", "pl", "Polski"), ("por", "pt", "Português"),
    ("rus", "ru", "Русский"), ("ukr", "uk", "Українська"), ("tur", "tr", "Türkçe"), ("jpn", "ja", "日本語"),
    ("kor", "ko", "한국어"), ("chi_sim", "zh", "简体中文"), ("chi_tra", "zh-hant", "繁體中文"), ("ces", "cs", "Čeština"),
    ("dan", "da", "Dansk"), ("ell", "el", "Ελληνικά"), ("est", "et", "Eesti"), ("fin", "fi", "Suomi"),
    ("hun", "hu", "Magyar"), ("ind", "id", "Bahasa Indonesia"), ("lav", "lv", "Latviešu"), ("lit", "lt", "Lietuvių"),
    ("nor", "nb", "Norsk"), ("ron", "ro", "Română"), ("slk", "sk", "Slovenčina"), ("slv", "sl", "Slovenščina"),
    ("swe", "sv", "Svenska"), ("bul", "bg", "Български"), ("ara", "ar", "العربية"), ("heb", "he", "עברית"),
    ("tha", "th", "ไทย"), ("vie", "vi", "Tiếng Việt"),
];

fn installed() -> Result<Vec<String>, String> {
    let output = Command::new("tesseract")
        .arg("--list-langs")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|_| crate::i18n::tr("err.ocr_tesseract"))?;
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .skip(1)
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty() && l != "osd" && l != "equ")
        .collect())
}

/// The recognition languages installed for Tesseract: (Tesseract code, name).
pub fn languages() -> Vec<(String, String)> {
    let mut list: Vec<(String, String)> = installed()
        .unwrap_or_default()
        .into_iter()
        .map(|code| {
            let name = NAMES.iter().find(|(c, _, _)| *c == code).map(|(_, _, n)| n.to_string()).unwrap_or_else(|| code.clone());
            (code, name)
        })
        .collect();
    list.sort_by(|a, b| a.1.cmp(&b.1));
    list
}

/// The languages to read with: the chosen ones that are installed, else English and the
/// language of the session's locale.
fn chosen() -> Result<String, String> {
    let installed = installed()?;
    if installed.is_empty() {
        return Err(crate::i18n::tr("err.ocr_tesseract"));
    }
    let picked: Vec<String> = LANGUAGES.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|l| installed.contains(l)).cloned().collect();
    if !picked.is_empty() {
        return Ok(picked.join("+"));
    }
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty())).unwrap_or_default();
    let iso = locale.split(['_', '.', '@']).next().unwrap_or("").to_ascii_lowercase();
    let mut codes: Vec<String> = Vec::new();
    for code in NAMES.iter().filter(|(_, i, _)| *i == iso || *i == "en").map(|(c, _, _)| c.to_string()) {
        if installed.contains(&code) {
            codes.push(code);
        }
    }
    if codes.is_empty() {
        codes.push(installed[0].clone());
    }
    Ok(codes.join("+"))
}

/// `psm` is Tesseract's page segmentation: 3 finds the layout itself, 6 takes the picture as one
/// block of text (it reads a single word or line that 3 skips).
fn run(path: &Path, languages: &str, psm: &str) -> Result<Vec<String>, String> {
    let output = Command::new("tesseract")
        .arg(path)
        .arg("stdout")
        .args(["-l", languages, "--psm", psm])
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|_| crate::i18n::tr("err.ocr_tesseract"))?;
    if !output.status.success() {
        let reason = String::from_utf8_lossy(&output.stderr).lines().last().unwrap_or_default().to_string();
        return Err(format!("{}: {reason}", crate::i18n::tr("err.ocr_read")));
    }
    Ok(String::from_utf8_lossy(&output.stdout).lines().map(str::to_string).collect())
}

fn readable(lines: &[String]) -> bool {
    lines.iter().any(|l| l.chars().any(char::is_alphanumeric))
}

/// The text of a picture file (PNG, JPEG, BMP, GIF, TIFF). Lines of one paragraph are joined
/// back together, so that a translator gets sentences rather than broken lines.
pub fn recognize_file(path: &Path) -> Result<String, String> {
    let languages = chosen()?;
    let lines = run(path, &languages, "3")?;
    if readable(&lines) {
        return Ok(join_paragraphs(&lines));
    }
    Ok(join_paragraphs(&run(path, &languages, "6")?))
}

/// A scratch file for one picture, only this user can read it.
fn scratch_file() -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_dir()).unwrap_or_else(std::env::temp_dir);
    dir.join(format!("deepl-rust-ocr-{}-{}.ppm", std::process::id(), crate::util::random_hex(4)))
}

/// Writes BGRA pixels as a binary PPM, which Tesseract reads without any image library here.
fn write_ppm(path: &Path, bgra: &[u8], width: u32, height: u32) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut data = Vec::with_capacity((width * height * 3) as usize + 32);
    data.extend_from_slice(format!("P6\n{width} {height}\n255\n").as_bytes());
    for pixel in bgra.as_chunks::<4>().0 {
        data.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
    }
    let mut file = std::fs::OpenOptions::new().create(true).truncate(true).write(true).mode(0o600).open(path).map_err(|e| e.to_string())?;
    file.write_all(&data).map_err(|e| e.to_string())
}

fn recognize_pixels(bgra: &[u8], width: u32, height: u32, languages: &str, psm: &str) -> Result<Vec<String>, String> {
    let path = scratch_file();
    write_ppm(&path, bgra, width, height)?;
    let result = run(&path, languages, psm);
    let _ = std::fs::remove_file(&path);
    result
}

/// Runs on any thread except the UI thread: the recognition waits for its result.
pub fn recognize(bgra: &[u8], width: u32, height: u32) -> Result<String, String> {
    let languages = chosen()?;
    // Tesseract wants letters about 20 pixels high or more: small captures are enlarged.
    let scale = if height < 40 { 3 } else if height < 120 { 2 } else { 1 };
    let (pixels, width, height) = if scale > 1 { upscale(bgra, width, height, scale) } else { (bgra.to_vec(), width, height) };
    // The layout found by Tesseract, then the picture as one block (a lone word or line), then
    // a plain grey copy, dark on light, for light-on-dark or decorative lettering.
    let plain = plain_copy(&pixels);
    let mut lines = Vec::new();
    for (picture, psm) in [(&pixels, "3"), (&pixels, "6"), (&plain, "6")] {
        lines = recognize_pixels(picture, width, height, &languages, psm)?;
        if readable(&lines) {
            break;
        }
    }
    Ok(join_paragraphs(&lines))
}

/// Grey, contrast stretched to the full range, dark text on a light ground.
fn plain_copy(bgra: &[u8]) -> Vec<u8> {
    let grey: Vec<u8> = bgra.chunks(4).map(|p| ((p[2] as u32 * 299 + p[1] as u32 * 587 + p[0] as u32 * 114) / 1000) as u8).collect();
    let (low, high) = grey.iter().fold((255u8, 0u8), |(lo, hi), &g| (lo.min(g), hi.max(g)));
    let range = (high.saturating_sub(low)).max(1) as u32;
    let mean = grey.iter().map(|&g| g as u64).sum::<u64>() / grey.len().max(1) as u64;
    let dark_ground = mean < 128;
    let mut out = Vec::with_capacity(bgra.len());
    for g in grey {
        let mut v = ((g - low) as u32 * 255 / range) as u8;
        if dark_ground {
            v = 255 - v;
        }
        out.extend_from_slice(&[v, v, v, 255]);
    }
    out
}

fn upscale(bgra: &[u8], width: u32, height: u32, scale: u32) -> (Vec<u8>, u32, u32) {
    let (w, h) = (width * scale, height * scale);
    let mut out = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let source = (((y / scale) * width + x / scale) * 4) as usize;
            let target = ((y * w + x) * 4) as usize;
            out[target..target + 4].copy_from_slice(&bgra[source..source + 4]);
        }
    }
    (out, w, h)
}

/// OCR gives one line per printed line. A line that does not end a sentence and is followed by
/// one that starts in lower case belongs to the same paragraph.
pub fn join_paragraphs(lines: &[String]) -> String {
    let mut out = String::new();
    for line in lines.iter().map(|l| l.trim()).filter(|l| !l.is_empty()) {
        if out.is_empty() {
            out.push_str(line);
            continue;
        }
        let ends_sentence = out.ends_with(['.', '!', '?', ':', ';', '…', '。', '！', '？']);
        let continues = line.chars().next().is_some_and(|c| c.is_lowercase());
        if !ends_sentence && continues {
            if out.ends_with('-') && !out.ends_with(" -") {
                out.pop();
            } else {
                out.push(' ');
            }
        } else {
            out.push('\n');
        }
        out.push_str(line);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paragraphs_are_joined() {
        let lines: Vec<String> = ["The quick brown", "fox jumps over the", "lazy dog.", "Next one-", "word here"].iter().map(|s| s.to_string()).collect();
        assert_eq!(join_paragraphs(&lines), "The quick brown fox jumps over the lazy dog.\nNext oneword here");
    }

    #[test]
    fn ppm_header_and_pixels() {
        let path = scratch_file();
        write_ppm(&path, &[1, 2, 3, 255, 4, 5, 6, 255], 2, 1).unwrap();
        let data = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(data, b"P6\n2 1\n255\n\x03\x02\x01\x06\x05\x04");
    }

    /// Runs where Tesseract is installed (the Linux CI job installs it); skipped elsewhere.
    #[test]
    fn reads_rendered_text_when_tesseract_exists() {
        if installed().map(|l| !l.contains(&"eng".to_string())).unwrap_or(true) {
            return;
        }
        // A 5x7 bitmap font, enlarged: enough for Tesseract. A lone short word needs the
        // one-block retry, which the layout mode alone would read as nothing.
        let font = |c: char| -> [&str; 7] {
            match c {
                'H' => ["10001", "10001", "10001", "11111", "10001", "10001", "10001"],
                'E' => ["11111", "10000", "10000", "11110", "10000", "10000", "11111"],
                'L' => ["10000", "10000", "10000", "10000", "10000", "10000", "11111"],
                'O' => ["01110", "10001", "10001", "10001", "10001", "10001", "01110"],
                _ => ["11111", "00100", "00100", "00100", "00100", "00100", "11111"],
            }
        };
        let render = |text: &str, scale: u32| -> (Vec<u8>, u32, u32) {
            let (width, height) = ((text.len() as u32 * 6 + 4) * scale, 13 * scale);
            let mut bgra = vec![255u8; (width * height * 4) as usize];
            for (i, c) in text.chars().enumerate() {
                for (row, bits) in font(c).iter().enumerate() {
                    for (col, bit) in bits.chars().enumerate() {
                        if bit != '1' {
                            continue;
                        }
                        for dy in 0..scale {
                            for dx in 0..scale {
                                let x = (2 + i as u32 * 6 + col as u32) * scale + dx;
                                let y = (3 + row as u32) * scale + dy;
                                let at = ((y * width + x) * 4) as usize;
                                bgra[at..at + 3].copy_from_slice(&[0, 0, 0]);
                            }
                        }
                    }
                }
            }
            (bgra, width, height)
        };
        set_languages(&["eng".to_string()]);
        let (bgra, width, height) = render("HELLO", 4);
        let text = recognize(&bgra, width, height).unwrap();
        assert!(text.contains("HELLO"), "read {text:?}");
        let (bgra, width, height) = render("HI", 4);
        let text = recognize(&bgra, width, height).unwrap();
        assert!(text.contains("HI"), "read {text:?}");
    }
}