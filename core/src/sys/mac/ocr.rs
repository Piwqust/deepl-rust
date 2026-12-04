//! Text recognition with Apple Vision (`VNRecognizeTextRequest`, accurate level), the macOS
//! counterpart of Windows.Media.Ocr. Vision reads Latin, Cyrillic, Chinese, Japanese, Korean and
//! more without any download; the languages chosen in the settings are passed as its preference.

use std::path::Path;
use std::sync::Mutex;

use objc2::rc::Retained;
use objc2::AnyThread;
use objc2_foundation::{NSArray, NSData, NSDictionary, NSLocale, NSString, NSURL};
use objc2_vision::{VNImageRequestHandler, VNRecognizeTextRequest, VNRequest, VNRequestTextRecognitionLevel};

/// The languages chosen in the settings (up to three, as DeepL allows); empty: Vision decides.
static LANGUAGES: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn set_languages(tags: &[String]) {
    *LANGUAGES.lock().unwrap_or_else(|e| e.into_inner()) = tags.iter().take(3).cloned().collect();
}

fn request() -> Retained<VNRecognizeTextRequest> {
    let request = VNRecognizeTextRequest::new();
    request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
    request.setUsesLanguageCorrection(true);
    let tags = LANGUAGES.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if tags.is_empty() {
        request.setAutomaticallyDetectsLanguage(true);
    } else {
        let tags: Vec<Retained<NSString>> = tags.iter().map(|t| NSString::from_str(t)).collect();
        request.setRecognitionLanguages(&NSArray::from_retained_slice(&tags));
    }
    request
}

/// The recognition languages Vision offers: (BCP-47 tag, name in the system's language).
pub fn languages() -> Vec<(String, String)> {
    let request = VNRecognizeTextRequest::new();
    request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
    let Ok(list) = (unsafe { request.supportedRecognitionLanguagesAndReturnError() }) else { return Vec::new() };
    let locale = NSLocale::currentLocale();
    list.iter()
        .map(|tag| {
            let tag = tag.to_string();
            let name = locale.localizedStringForLocaleIdentifier(&NSString::from_str(&tag)).to_string();
            let name = if name.is_empty() { tag.clone() } else { name };
            (tag, name)
        })
        .collect()
}

fn perform(handler: &VNImageRequestHandler) -> Result<String, String> {
    let request = request();
    let as_request: &VNRequest = &request;
    handler
        .performRequests_error(&NSArray::from_slice(&[as_request]))
        .map_err(|e| crate::i18n::fmt1("err.ocr_read", &e.localizedDescription().to_string()))?;
    let mut lines = Vec::new();
    if let Some(results) = request.results() {
        for observation in results.iter() {
            if let Some(best) = observation.topCandidates(1).firstObject() {
                lines.push(best.string().to_string());
            }
        }
    }
    Ok(join_paragraphs(&lines))
}

/// The text of a picture file, read by Vision. Lines of one paragraph are joined back together,
/// so that a translator gets sentences rather than broken lines.
pub fn recognize_file(path: &Path) -> Result<String, String> {
    if !path.is_file() {
        return Err(crate::i18n::tr("err.ocr_open"));
    }
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.display().to_string()));
    let handler = unsafe { VNImageRequestHandler::initWithURL_options(VNImageRequestHandler::alloc(), &url, &NSDictionary::new()) };
    perform(&handler)
}

/// OCR gives one line per printed line. A line that does not end a sentence and is followed by
/// one that starts in lower case belongs to the same paragraph. (The same rule as on Windows.)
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

/// The text of pixels (BGRA, top row first). With width and height 0, `bgra` is an encoded
/// picture instead (the PNG that `screencapture` writes, see `capture.rs`).
pub fn recognize(bgra: &[u8], width: u32, height: u32) -> Result<String, String> {
    let encoded = if width == 0 && height == 0 { bgra.to_vec() } else { bmp(bgra, width, height) };
    let data = NSData::with_bytes(&encoded);
    let handler = VNImageRequestHandler::initWithData_options(VNImageRequestHandler::alloc(), &data, &NSDictionary::new());
    perform(&handler)
}

/// A 32-bit top-down BMP around BGRA pixels, the simplest container ImageIO decodes.
fn bmp(bgra: &[u8], width: u32, height: u32) -> Vec<u8> {
    let size = (width * height * 4) as usize;
    let pixels = &bgra[..size.min(bgra.len())];
    let mut out = Vec::with_capacity(54 + pixels.len());
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&((54 + pixels.len()) as u32).to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(width as i32).to_le_bytes());
    // Negative height: the first row is the top one.
    out.extend_from_slice(&(-(height as i32)).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&[0u8; 24]);
    out.extend_from_slice(pixels);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_of_a_paragraph_join() {
        let lines: Vec<String> = ["The meeting was moved", "to Monday morning.", "Please send the re-", "port before Friday", "Thanks"]
            .iter().map(|s| s.to_string()).collect();
        assert_eq!(join_paragraphs(&lines), "The meeting was moved to Monday morning.\nPlease send the report before Friday\nThanks");
    }

    #[test]
    fn bmp_header_describes_the_pixels() {
        let out = bmp(&[0u8; 2 * 3 * 4], 2, 3);
        assert_eq!(out.len(), 54 + 24);
        assert_eq!(&out[..2], b"BM");
        assert_eq!(i32::from_le_bytes(out[22..26].try_into().unwrap()), -3);
    }
}
