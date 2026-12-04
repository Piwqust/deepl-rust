//! The rest of the Linux desktop: start with the session (XDG autostart), pick a file (the
//! FileChooser portal, else zenity or kdialog), open a folder or a web page, one running copy only.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::linux::{instance, portal};
use super::neutral::HWND;

/// The app id: the `.desktop` file's name, which the GlobalShortcuts portal needs.
pub const APP_ID: &str = "io.github.piwqust.DeepLRust";

fn autostart_file() -> PathBuf {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home().join(".config"));
    config.join("autostart").join(format!("{APP_ID}.desktop"))
}

pub(crate) fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/tmp"))
}

/// Nothing to adopt: the app had no earlier name on Linux.
pub fn adopt_old_autostart() {}

pub fn autostart_enabled() -> bool {
    std::fs::read_to_string(autostart_file()).map(|t| !t.contains("Hidden=true")).unwrap_or(false)
}

/// The command that starts this copy: the AppImage file when run from one (its mount point
/// changes on every start), else the executable.
fn launch_command() -> Result<String, String> {
    let exe = match std::env::var_os("APPIMAGE") {
        Some(image) => PathBuf::from(image),
        None => std::env::current_exe().map_err(|e| e.to_string())?,
    };
    let text = exe.display().to_string();
    Ok(if text.contains([' ', '"', '\\']) { format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\"")) } else { text })
}

pub fn set_autostart(on: bool) -> Result<(), String> {
    let file = autostart_file();
    if !on {
        return match std::fs::remove_file(&file) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        };
    }
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=DeepL Rust\nExec={} --background\nIcon={APP_ID}\nX-GNOME-Autostart-enabled=true\nNoDisplay=true\n",
        launch_command()?
    );
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&file, entry).map_err(|e| crate::i18n::fmt2("err.save_file", &file.display().to_string(), &e.to_string()))
}

/// Waits up to `millis` for another process to end (the copy an update replaces).
pub fn wait_for_exit(pid: u32, millis: u32) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(millis as u64);
    while Path::new(&format!("/proc/{pid}")).exists() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// One running copy per user. Returns false if another copy already runs.
pub fn single_instance() -> bool {
    instance::acquire()
}

fn spawn(program: &str, args: &[&str]) -> bool {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|mut child| {
            // Reap it in the background so it does not stay a zombie.
            std::thread::spawn(move || child.wait());
        })
        .is_ok()
}

pub fn open_url(address: &str) -> bool {
    if !address.starts_with("https://") {
        return false;
    }
    spawn("xdg-open", &[address]) || spawn("gio", &["open", address])
}

pub fn open_path(path: &Path) -> bool {
    let text = path.display().to_string();
    spawn("xdg-open", &[&text]) || spawn("gio", &["open", &text])
}

/// Opens the file manager with the file selected (org.freedesktop.FileManager1), or its folder.
pub fn show_in_folder(path: &Path) -> bool {
    let uri = format!("file://{}", percent_encode(&path.display().to_string()));
    let shown = Command::new("dbus-send")
        .args(["--session", "--print-reply", "--dest=org.freedesktop.FileManager1", "--type=method_call",
            "/org/freedesktop/FileManager1", "org.freedesktop.FileManager1.ShowItems", &format!("array:string:{uri}"), "string:"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    shown || path.parent().is_some_and(open_path)
}

fn percent_encode(path: &str) -> String {
    path.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

/// The documents DeepL translates with their layout kept.
pub const DOCUMENT_TYPES: &[&str] = &["docx", "doc", "pptx", "ppt", "xlsx", "xls", "xlsm", "pdf", "htm", "html", "txt",
    "xlf", "xliff", "srt", "vtt", "md", "markdown", "yaml", "yml", "json", "xml", "properties", "strings", "resx",
    "rtf", "odt", "dita", "idml", "mif", "zip", "png", "jpg", "jpeg", "bmp", "gif", "tif", "tiff"];

fn has_extension(path: &Path, list: &[&str]) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| list.contains(&e.to_ascii_lowercase().as_str()))
}

pub fn is_document(path: &Path) -> bool {
    has_extension(path, DOCUMENT_TYPES)
}

/// Pictures: DeepL Rust reads their text itself (Tesseract) and translates it as text.
pub const IMAGE_TYPES: &[&str] = &["png", "jpg", "jpeg", "bmp", "gif", "tif", "tiff"];

/// Plain text files: translated as text, line breaks kept.
pub const TEXT_TYPES: &[&str] = &["txt"];

pub fn is_text_file(path: &Path) -> bool {
    has_extension(path, TEXT_TYPES)
}

pub fn is_image(path: &Path) -> bool {
    has_extension(path, IMAGE_TYPES)
}

/// zenity (GNOME) or kdialog (KDE), for desktops without a FileChooser portal.
fn dialog_tool(zenity: &[String], kdialog: &[String]) -> Option<PathBuf> {
    for (program, args) in [("zenity", zenity), ("kdialog", kdialog)] {
        let Ok(output) = Command::new(program).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output() else { continue };
        let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
        return (output.status.success() && !text.is_empty()).then(|| PathBuf::from(text));
    }
    None
}

fn pick_file(title: &str, label: &str, extensions: &[&str]) -> Option<PathBuf> {
    match portal::open_file(title, label, extensions) {
        Ok(chosen) => chosen,
        Err(_) => {
            let globs = extensions.iter().map(|e| format!("*.{e}")).collect::<Vec<_>>().join(" ");
            dialog_tool(
                &["--file-selection".into(), format!("--title={title}"), format!("--file-filter={label} | {globs}")],
                &["--getopenfilename".into(), home().display().to_string(), format!("{label} ({globs})"), "--title".into(), title.into()],
            )
        }
    }
}

pub fn pick_document(_owner: HWND) -> Option<PathBuf> {
    pick_file(&crate::i18n::tr("dlg.pick_doc"), &crate::i18n::tr("dlg.docs"), DOCUMENT_TYPES)
}

pub fn pick_image(_owner: HWND) -> Option<PathBuf> {
    pick_file(&crate::i18n::tr("dlg.pick_img"), &crate::i18n::tr("dlg.imgs"), IMAGE_TYPES)
}

/// The desktop's "Save as" dialog, for the download location "ask every time".
pub fn pick_save(_owner: HWND, suggested: &Path) -> Option<PathBuf> {
    let title = crate::i18n::tr("dlg.save_title");
    // A bare file name starts in the home folder, as the Windows dialog starts in the last one.
    let suggested = if suggested.is_absolute() { suggested.to_path_buf() } else { home().join(suggested) };
    match portal::save_file(&title, &suggested) {
        Ok(chosen) => chosen,
        Err(_) => dialog_tool(
            &["--file-selection".into(), "--save".into(), "--confirm-overwrite".into(), format!("--title={title}"),
                format!("--filename={}", suggested.display())],
            &["--getsavefilename".into(), suggested.display().to_string(), "--title".into(), title.clone()],
        ),
    }
}

/// The folder chooser, for the download location "another folder".
pub fn pick_folder(_owner: HWND) -> Option<PathBuf> {
    let title = crate::i18n::tr("dlg.pick_folder");
    match portal::open_folder(&title) {
        Ok(chosen) => chosen,
        Err(_) => dialog_tool(
            &["--file-selection".into(), "--directory".into(), format!("--title={title}")],
            &["--getexistingdirectory".into(), home().display().to_string(), "--title".into(), title.clone()],
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_kinds() {
        assert!(is_document(Path::new("/a/b.DOCX")));
        assert!(is_image(Path::new("x.png")) && !is_image(Path::new("x.txt")));
        assert!(is_text_file(Path::new("notes.txt")));
        assert_eq!(percent_encode("/home/a b/ф.txt"), "/home/a%20b/%D1%84.txt");
    }
}
