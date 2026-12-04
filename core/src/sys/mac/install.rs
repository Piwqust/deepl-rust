//! Installing on macOS is the owner's own move: drag DeepL Rust.app from the disk image into
//! Applications, and drag it to the Bin to remove it. So the start never installs anything; the
//! About page's "Install" copies a bundle that runs from elsewhere (the disk image, Downloads)
//! into Applications. There is no File Explorer menu: Finder's "Open With" comes from the bundle's
//! document types (Info.plist) and arrives as `hook::deliver_files`.

use std::path::{Path, PathBuf};

/// The identity the windows and the notifications share.
pub const APP_ID: &str = "DeepLRust";
const BUNDLE: &str = "DeepL Rust.app";

/// The app bundle that holds `exe` (…/DeepL Rust.app/Contents/MacOS/deepl-rust), if any.
fn bundle_of(exe: &Path) -> Option<PathBuf> {
    exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")).map(Path::to_path_buf)
}

fn applications_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![PathBuf::from("/Applications")];
    if let Some(home) = std::env::var_os("HOME") {
        dirs.push(PathBuf::from(home).join("Applications"));
    }
    dirs
}

/// Where the installed bundle lives: the current one if it is in an Applications folder,
/// otherwise /Applications.
pub fn install_dir() -> PathBuf {
    if let Some(bundle) = std::env::current_exe().ok().as_deref().and_then(bundle_of) {
        if is_in_applications(&bundle) {
            return bundle;
        }
    }
    PathBuf::from("/Applications").join(BUNDLE)
}

pub fn installed_exe() -> PathBuf {
    install_dir().join("Contents").join("MacOS").join("deepl-rust")
}

fn is_in_applications(bundle: &Path) -> bool {
    bundle.parent().is_some_and(|parent| applications_dirs().iter().any(|d| d == parent))
}

/// True if `exe` runs from a bundle in an Applications folder.
pub fn is_installed_copy(exe: &Path) -> bool {
    bundle_of(exe).is_some_and(|b| is_in_applications(&b))
}

/// Always: a Mac app never moves itself at start.
pub fn is_portable(_exe: &Path, _args: &[String]) -> bool {
    true
}

/// Copies the bundle that holds `exe` into /Applications (or ~/Applications when /Applications
/// is not writable) and returns the executable inside the copy.
pub fn install_from(exe: &Path) -> Result<PathBuf, String> {
    let bundle = bundle_of(exe).ok_or_else(|| crate::i18n::tr("err.not_bundle"))?;
    if is_in_applications(&bundle) {
        return Ok(exe.to_path_buf());
    }
    let mut last = String::new();
    for dir in applications_dirs() {
        let _ = std::fs::create_dir_all(&dir);
        let target = dir.join(BUNDLE);
        if target.exists() && std::fs::remove_dir_all(&target).is_err() {
            continue;
        }
        // ditto keeps the bundle's symbolic links, permissions and signature intact.
        match std::process::Command::new("/usr/bin/ditto").arg(&bundle).arg(&target).status() {
            Ok(status) if status.success() => return Ok(target.join("Contents").join("MacOS").join("deepl-rust")),
            Ok(status) => last = status.to_string(),
            Err(e) => last = e.to_string(),
        }
    }
    Err(last)
}

/// Nothing to register: Launch Services finds the bundle by itself.
pub fn register(_exe: &Path, _fresh: bool) -> Result<(), String> {
    Ok(())
}

/// Removes what DeepL Rust set up outside its bundle: the login item.
pub fn unregister() {
    let _ = super::shell::set_autostart(false);
}

/// The bundle goes to the Bin by the owner's hand.
pub fn schedule_removal(_dir: &Path) {}

/// Finder has no per-app context menu to add; "Open With" is always there.
pub fn explorer_menu_enabled() -> bool {
    false
}

pub fn set_explorer_menu(_on: bool, _label: &str) {}

pub fn relabel_explorer_menu(_label: &str) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundles_are_found_and_placed() {
        let exe = Path::new("/Applications/DeepL Rust.app/Contents/MacOS/deepl-rust");
        assert_eq!(bundle_of(exe).unwrap(), Path::new("/Applications/DeepL Rust.app"));
        assert!(is_installed_copy(exe));
        assert!(!is_installed_copy(Path::new("/Volumes/DeepL Rust/DeepL Rust.app/Contents/MacOS/deepl-rust")));
        assert!(!is_installed_copy(Path::new("/Users/me/code/target/release/deepl-rust")));
        assert!(bundle_of(Path::new("/usr/local/bin/deepl-rust")).is_none());
    }
}

/// The Windows jump list and menu labels follow the interface language; nothing to relabel here.
pub fn relabel(_label: &str) {}
