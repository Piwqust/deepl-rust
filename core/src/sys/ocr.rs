//! Text recognition with the engine built into Windows (Windows.Media.Ocr), in the languages of the
//! owner's Windows profile. DeepL ships Tesseract for this; Windows' own engine costs nothing to add.

use std::path::Path;

use std::sync::Mutex;

use windows::core::HSTRING;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, BitmapTransform, ColorManagementMode,
    ExifOrientationMode, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::{FileAccessMode, StorageFile};
use windows::Storage::Streams::DataWriter;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

fn fail(what: &str, e: windows::core::Error) -> String {
    format!("{what}: {}", e.message())
}

/// The languages chosen in the settings (up to three, as DeepL allows); empty: the Windows profile's.
static LANGUAGES: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn set_languages(tags: &[String]) {
    *LANGUAGES.lock().unwrap_or_else(|e| e.into_inner()) = tags.iter().take(3).cloned().collect();
}

fn init() {
    unsafe {
        // Already initialised is fine.
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }
}

/// The recognition languages installed in Windows: (BCP-47 tag, name in the Windows language).
pub fn languages() -> Vec<(String, String)> {
    init();
    let Ok(list) = OcrEngine::AvailableRecognizerLanguages() else { return Vec::new() };
    list.into_iter()
        .filter_map(|l| Some((l.LanguageTag().ok()?.to_string(), l.DisplayName().ok()?.to_string())))
        .collect()
}

/// One engine per chosen language, or one for the profile's languages.
fn engines() -> Result<Vec<OcrEngine>, String> {
    init();
    let tags = LANGUAGES.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let mut out = Vec::new();
    for tag in &tags {
        if let Ok(engine) = Language::CreateLanguage(&HSTRING::from(tag.as_str())).and_then(|l| OcrEngine::TryCreateFromLanguage(&l)) {
            out.push(engine);
        }
    }
    if out.is_empty() {
        out.push(OcrEngine::TryCreateFromUserProfileLanguages().map_err(|e| fail(&crate::i18n::tr("err.ocr_unavailable"), e))?);
    }
    Ok(out)
}

/// With several languages each engine reads the picture and the fullest reading wins.
fn read_best(engines: &[OcrEngine], bitmap: &SoftwareBitmap) -> Result<Vec<String>, String> {
    let mut best: Option<(usize, Vec<String>)> = None;
    for engine in engines {
        let lines = read_lines(engine, bitmap)?;
        let score = lines.iter().map(|l| l.chars().filter(|c| c.is_alphanumeric()).count()).sum::<usize>();
        if best.as_ref().is_none_or(|(s, _)| score > *s) {
            best = Some((score, lines));
        }
    }
    Ok(best.map(|(_, lines)| lines).unwrap_or_default())
}

fn read_lines(engine: &OcrEngine, bitmap: &SoftwareBitmap) -> Result<Vec<String>, String> {
    let result = engine.RecognizeAsync(bitmap).map_err(|e| fail("recognition", e))?.join().map_err(|e| fail("recognition", e))?;
    let mut lines = Vec::new();
    for line in result.Lines().map_err(|e| fail("lines", e))? {
        lines.push(line.Text().map(|t| t.to_string()).unwrap_or_default());
    }
    Ok(lines)
}

/// The text of a picture file (PNG, JPEG, BMP, GIF, TIFF), read by Windows. A picture larger than
/// the engine takes is scaled down to fit. Lines of one paragraph are joined back together, so
/// that a translator gets sentences rather than broken lines.
pub fn recognize_file(path: &Path) -> Result<String, String> {
    let engines = engines()?;
    let max = OcrEngine::MaxImageDimension().unwrap_or(10_000);
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))
        .and_then(|op| op.join())
        .map_err(|e| fail(&crate::i18n::tr("err.ocr_open"), e))?;
    let stream = file.OpenAsync(FileAccessMode::Read).and_then(|op| op.join()).map_err(|e| fail(&crate::i18n::tr("err.ocr_read"), e))?;
    let decoder = BitmapDecoder::CreateAsync(&stream).and_then(|op| op.join()).map_err(|e| fail(&crate::i18n::tr("err.ocr_not_image"), e))?;
    let (width, height) = (decoder.PixelWidth().unwrap_or(0), decoder.PixelHeight().unwrap_or(0));
    let transform = BitmapTransform::new().map_err(|e| fail("image", e))?;
    let (mut w, mut h) = (width, height);
    if width > max || height > max {
        let ratio = max as f64 / width.max(height) as f64;
        (w, h) = (((width as f64 * ratio) as u32).max(1), ((height as f64 * ratio) as u32).max(1));
        let _ = transform.SetScaledWidth(w);
        let _ = transform.SetScaledHeight(h);
    }
    let pixels = decoder
        .GetPixelDataTransformedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Premultiplied, &transform,
            ExifOrientationMode::RespectExifOrientation, ColorManagementMode::DoNotColorManage)
        .and_then(|op| op.join())
        .and_then(|data| data.DetachPixelData())
        .map_err(|e| fail(&crate::i18n::tr("err.ocr_decode"), e))?
        .to_vec();
    // Windows reads plain print best. Large, decorative or light-on-dark lettering often comes out
    // empty as it is, so a plainer copy is tried next: smaller, grey, contrast stretched, dark on light.
    let first = read_best(&engines, &bitmap_of(&pixels, w, h)?)?;
    if first.iter().any(|l| !l.trim().is_empty()) {
        return Ok(join_paragraphs(&first));
    }
    for side in [1600, 900, 500, 300] {
        let (small, sw, sh) = shrink(&pixels, w, h, side);
        let plain = plain_copy(&small);
        let lines = read_best(&engines, &bitmap_of(&plain, sw, sh)?)?;
        if lines.iter().any(|l| !l.trim().is_empty()) {
            return Ok(join_paragraphs(&lines));
        }
    }
    Ok(String::new())
}

fn bitmap_of(bgra: &[u8], width: u32, height: u32) -> Result<SoftwareBitmap, String> {
    let writer = DataWriter::new().map_err(|e| fail("buffer", e))?;
    writer.WriteBytes(bgra).map_err(|e| fail("buffer", e))?;
    let buffer = writer.DetachBuffer().map_err(|e| fail("buffer", e))?;
    SoftwareBitmap::CreateCopyWithAlphaFromBuffer(&buffer, BitmapPixelFormat::Bgra8, width as i32, height as i32, BitmapAlphaMode::Premultiplied)
        .map_err(|e| fail("image", e))
}

/// Shrinks a picture so that its longer side is at most `side`, averaging the pixels it merges.
fn shrink(bgra: &[u8], width: u32, height: u32, side: u32) -> (Vec<u8>, u32, u32) {
    let step = width.max(height).div_ceil(side).max(1);
    if step == 1 {
        return (bgra.to_vec(), width, height);
    }
    let (w, h) = (width / step, height / step);
    let mut out = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0u32; 4];
            for dy in 0..step {
                for dx in 0..step {
                    let i = (((y * step + dy) * width + x * step + dx) * 4) as usize;
                    for c in 0..4 {
                        sum[c] += bgra[i + c] as u32;
                    }
                }
            }
            let o = ((y * w + x) * 4) as usize;
            for c in 0..4 {
                out[o + c] = (sum[c] / (step * step)) as u8;
            }
        }
    }
    (out, w, h)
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
                // A word broken across two lines.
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

/// Runs on any thread except the UI thread: the recognition waits for its result.
pub fn recognize(bgra: &[u8], width: u32, height: u32) -> Result<String, String> {
    let engines = engines()?;
    let max = OcrEngine::MaxImageDimension().unwrap_or(10_000);
    // Small text is read better when the picture is larger; large pictures must fit the engine.
    let scale = if height < 40 { 2 } else { 1 };
    let (pixels, width, height) = if scale > 1 { upscale(bgra, width, height, scale) } else { (bgra.to_vec(), width, height) };
    if width > max || height > max {
        return Err(crate::i18n::fmt1("err.ocr_too_big", &max.to_string()));
    }
    let writer = DataWriter::new().map_err(|e| fail("buffer", e))?;
    writer.WriteBytes(&pixels).map_err(|e| fail("buffer", e))?;
    let buffer = writer.DetachBuffer().map_err(|e| fail("buffer", e))?;
    let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(&buffer, BitmapPixelFormat::Bgra8, width as i32, height as i32,
        BitmapAlphaMode::Premultiplied)
        .map_err(|e| fail("image", e))?;
    let first = read_best(&engines, &bitmap)?;
    if first.iter().any(|l| !l.trim().is_empty()) {
        return Ok(join_paragraphs(&first));
    }
    let plain = plain_copy(&pixels);
    let lines = read_best(&engines, &bitmap_of(&plain, width, height)?)?;
    Ok(join_paragraphs(&lines))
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

#[cfg(test)]
mod tests {
    use super::{join_paragraphs, upscale};

    /// `DEEPL_RUST_OCR_FILE=<picture> cargo test -p deepl-rust-core -- --ignored ocr_reads_a_file --nocapture`
    #[test]
    #[ignore]
    fn ocr_reads_a_file() {
        let path = std::env::var("DEEPL_RUST_OCR_FILE").expect("DEEPL_RUST_OCR_FILE");
        let text = super::recognize_file(std::path::Path::new(&path)).unwrap();
        println!("recognised: {text:?}");
        assert!(!text.trim().is_empty());
    }

    #[test]
    fn lines_of_a_paragraph_join() {
        let lines: Vec<String> = ["The meeting was moved", "to Monday morning.", "Please send the re-", "port before Friday", "Thanks"]
            .iter().map(|s| s.to_string()).collect();
        assert_eq!(join_paragraphs(&lines), "The meeting was moved to Monday morning.\nPlease send the report before Friday\nThanks");
    }

    #[test]
    fn upscale_repeats_pixels() {
        let (out, w, h) = upscale(&[1, 2, 3, 4, 5, 6, 7, 8], 2, 1, 2);
        assert_eq!((w, h), (4, 2));
        assert_eq!(&out[..16], &[1, 2, 3, 4, 1, 2, 3, 4, 5, 6, 7, 8, 5, 6, 7, 8]);
    }
}
