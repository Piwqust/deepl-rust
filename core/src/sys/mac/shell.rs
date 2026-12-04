//! The rest of the macOS shell: start at login, open a folder or a web page, one running copy only.
//!
//! The file pickers are not here: AppKit's panels must not be run as a nested modal loop inside a
//! GPUI callback, so the app uses GPUI's own asynchronous pickers on macOS (`app/src/platform.rs`).

use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSArray, NSString, NSURL};

use super::neutral::HWND;

/// The login item: a launch agent inside the app bundle (Contents/Library/LaunchAgents) that
/// starts the app with `--background`, registered with ServiceManagement.
const AGENT_PLIST: &str = "io.github.piwqust.deepl-rust.agent.plist";

/// Nothing to move on macOS: the app never had another name there.
pub fn adopt_old_autostart() {}

fn agent() -> objc2::rc::Retained<objc2_service_management::SMAppService> {
    unsafe { objc2_service_management::SMAppService::agentServiceWithPlistName(&NSString::from_str(AGENT_PLIST)) }
}

pub fn autostart_enabled() -> bool {
    unsafe { agent().status() == objc2_service_management::SMAppServiceStatus::Enabled }
}

pub fn set_autostart(on: bool) -> Result<(), String> {
    let service = agent();
    let result = unsafe { if on { service.registerAndReturnError() } else { service.unregisterAndReturnError() } };
    match result {
        Ok(()) => Ok(()),
        // Turning off what is already off is fine.
        Err(_) if !on && !autostart_enabled() => Ok(()),
        Err(e) => Err(crate::i18n::fmt1("err.autostart_code", &e.localizedDescription().to_string())),
    }
}

/// Waits up to `millis` for another process to end (the copy an update replaces).
pub fn wait_for_exit(pid: u32, millis: u32) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(millis as u64);
    while std::time::Instant::now() < deadline {
        if unsafe { libc::kill(pid as libc::pid_t, 0) } != 0 {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// One running copy per user. Returns false if another copy already runs. The lock is a file
/// lock that the system drops when the process ends, however it ends.
pub fn single_instance() -> bool {
    static LOCK: OnceLock<Option<std::fs::File>> = OnceLock::new();
    LOCK.get_or_init(|| {
        let dir = crate::store::Store::default_dir();
        let _ = std::fs::create_dir_all(&dir);
        let file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("instance.lock")).ok()?;
        let locked = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0;
        locked.then_some(file)
    })
    .is_some()
}

fn open_ns_url(url: &NSURL) -> bool {
    NSWorkspace::sharedWorkspace().openURL(url)
}

pub fn open_url(address: &str) -> bool {
    if !address.starts_with("https://") {
        return false;
    }
    NSURL::URLWithString(&NSString::from_str(address)).is_some_and(|url| open_ns_url(&url))
}

/// Opens a System Settings pane (`x-apple.systempreferences:` addresses only).
pub fn open_system_url(address: &str) -> bool {
    if !address.starts_with("x-apple.systempreferences:") {
        return false;
    }
    NSURL::URLWithString(&NSString::from_str(address)).is_some_and(|url| open_ns_url(&url))
}

fn file_url(path: &Path) -> objc2::rc::Retained<NSURL> {
    NSURL::fileURLWithPath(&NSString::from_str(&path.display().to_string()))
}

pub fn open_path(path: &Path) -> bool {
    open_ns_url(&file_url(path))
}

/// Opens Finder with the file selected.
pub fn show_in_folder(path: &Path) -> bool {
    let urls = NSArray::from_retained_slice(&[file_url(path)]);
    NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&urls);
    true
}

/// The documents DeepL translates with their layout kept.
pub const DOCUMENT_TYPES: &[&str] = &["docx", "doc", "pptx", "ppt", "xlsx", "xls", "xlsm", "pdf", "htm", "html", "txt",
    "xlf", "xliff", "srt", "vtt", "md", "markdown", "yaml", "yml", "json", "xml", "properties", "strings", "resx",
    "rtf", "odt", "dita", "idml", "mif", "zip", "png", "jpg", "jpeg", "bmp", "gif", "tif", "tiff"];

pub fn is_document(path: &Path) -> bool {
    has_extension(path, DOCUMENT_TYPES)
}

/// Pictures: DeepL Rust reads their text itself (Apple Vision) and translates it as text.
pub const IMAGE_TYPES: &[&str] = &["png", "jpg", "jpeg", "bmp", "gif", "tif", "tiff"];

/// Plain text files: translated as text, line breaks kept.
pub const TEXT_TYPES: &[&str] = &["txt"];

pub fn is_text_file(path: &Path) -> bool {
    has_extension(path, TEXT_TYPES)
}

pub fn is_image(path: &Path) -> bool {
    has_extension(path, IMAGE_TYPES)
}

fn has_extension(path: &Path, types: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| types.contains(&e.to_ascii_lowercase().as_str()))
}

// The synchronous pickers of the Windows build; on macOS the app asks GPUI instead. They stay so
// that shared code compiles, and answer "cancelled".
pub fn pick_document(_owner: HWND) -> Option<PathBuf> {
    None
}

pub fn pick_image(_owner: HWND) -> Option<PathBuf> {
    None
}

pub fn pick_save(_owner: HWND, _suggested: &Path) -> Option<PathBuf> {
    None
}

pub fn pick_folder(_owner: HWND) -> Option<PathBuf> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn document_types() {
        assert!(is_document(Path::new("a/b/Report.DOCX")));
        assert!(is_document(Path::new("x.srt")));
        assert!(!is_document(Path::new("x.exe")));
        assert!(!is_document(Path::new("noext")));
    }
}
