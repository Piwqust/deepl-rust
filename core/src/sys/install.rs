//! DeepL Rust as an installed Windows program, without an installer: the downloaded exe copies
//! itself into `%LOCALAPPDATA%\Programs\DeepL Rust` (per user, no administrator rights), puts a
//! Start menu shortcut there with the app's AppUserModelID (so the taskbar, pins and toast
//! notifications all know it as one app), lists itself in Settings → Apps → Installed apps with an
//! uninstaller (`deepl-rust.exe --uninstall`), and can add "Translate with DeepL Rust" to File
//! Explorer's menu for documents and pictures.
//!
//! A copy with a file named `portable` (or `portable.txt`) next to it, or started with
//! `--portable`, stays where it is and touches none of this.

use std::path::{Path, PathBuf};
use std::ptr::null_mut;

use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};

use super::shell::DOCUMENT_TYPES;
use crate::util::wide;

/// The AppUserModelID the windows, the shortcut and the toasts share.
pub const APP_ID: &str = "DeepLRust";
const APP_NAME: &str = "DeepL Rust";
const EXE_NAME: &str = "deepl-rust.exe";
const UNINSTALL_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\DeepLRust";
const AUMID_KEY: &str = "Software\\Classes\\AppUserModelId\\DeepLRust";
const VERB: &str = "DeepLRust.Translate";
/// The start-with-Windows entry, as `shell::set_autostart` writes it.
const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_NAME: &str = "DeepL Rust";

/// Where the installed copy lives.
pub fn install_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("Programs").join(APP_NAME)
}

pub fn installed_exe() -> PathBuf {
    install_dir().join(EXE_NAME)
}

fn same_path(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase();
    norm(a) == norm(b)
}

/// True if `exe` is the installed copy.
pub fn is_installed_copy(exe: &Path) -> bool {
    same_path(exe, &installed_exe())
}

/// A copy that should stay where it is: marked portable, or a build in a Cargo `target` folder.
pub fn is_portable(exe: &Path, args: &[String]) -> bool {
    if args.iter().any(|a| a == "--portable") {
        return true;
    }
    let Some(dir) = exe.parent() else { return true };
    if dir.join("portable").exists() || dir.join("portable.txt").exists() {
        return true;
    }
    // target\release or target\debug: a developer's build never installs itself over the real one.
    let profile = dir.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
    let parent = dir.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
    (profile == "release" || profile == "debug") && parent == "target"
}

/// Copies `exe` into the install folder and registers it. Returns the installed path.
pub fn install_from(exe: &Path) -> Result<PathBuf, String> {
    let dir = install_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let target = installed_exe();
    if !same_path(exe, &target) {
        // A running installed copy cannot be overwritten; the caller makes sure none runs.
        std::fs::copy(exe, &target).map_err(|e| e.to_string())?;
    }
    let _ = register(&target, true);
    Ok(target)
}

/// Makes the Start menu shortcut, the Installed apps entry and the AppUserModelID match the
/// installed `exe`. Cheap when nothing changed: it only compares one registry value.
/// `fresh`: a new install, which also adds the File Explorer menu.
/// Returns what went wrong, for the log; the rest is done regardless.
pub fn register(exe: &Path, fresh: bool) -> Result<(), String> {
    let version = crate::update::current_version();
    let exe_text = exe.display().to_string();
    // The first registration of a copy that came by an update or tools/deploy.ps1 counts as new.
    let fresh = fresh || read_string(UNINSTALL_KEY, "DisplayVersion").is_none();
    // Anything out of place (another version, a moved exe, a deleted shortcut, an Explorer entry
    // that points elsewhere) makes the whole registration run again.
    let menu_command = read_string(&format!("{}\\command", verb_key("docx")), "");
    let up_to_date = read_string(UNINSTALL_KEY, "DisplayVersion").as_deref() == Some(version.as_str())
        && read_string(UNINSTALL_KEY, "DisplayIcon").as_deref() == Some(format!("{exe_text},0").as_str())
        && shortcut_path().exists()
        && menu_command.as_ref().is_none_or(|c| c.contains(&exe_text));
    if up_to_date && !fresh {
        return Ok(());
    }
    let dir = exe.parent().unwrap_or(Path::new(".")).display().to_string();
    let quoted = format!("\"{exe_text}\"");
    let _ = set_string(UNINSTALL_KEY, "DisplayName", APP_NAME);
    let _ = set_string(UNINSTALL_KEY, "DisplayVersion", &version);
    let _ = set_string(UNINSTALL_KEY, "Publisher", "DeepL Rust contributors");
    let _ = set_string(UNINSTALL_KEY, "DisplayIcon", &format!("{exe_text},0"));
    let _ = set_string(UNINSTALL_KEY, "InstallLocation", &dir);
    let _ = set_string(UNINSTALL_KEY, "UninstallString", &format!("{quoted} --uninstall"));
    let _ = set_string(UNINSTALL_KEY, "QuietUninstallString", &format!("{quoted} --uninstall --quiet"));
    let _ = set_string(UNINSTALL_KEY, "URLInfoAbout", &format!("https://github.com/{}", crate::update::repository()));
    let _ = set_string(UNINSTALL_KEY, "HelpLink", &format!("https://github.com/{}/issues", crate::update::repository()));
    let _ = set_string(UNINSTALL_KEY, "InstallDate", &today_compact());
    let _ = set_dword(UNINSTALL_KEY, "NoModify", 1);
    let _ = set_dword(UNINSTALL_KEY, "NoRepair", 1);
    let size_kb = std::fs::metadata(exe).map(|m| (m.len() / 1024) as u32).unwrap_or(0);
    let _ = set_dword(UNINSTALL_KEY, "EstimatedSize", size_kb);
    let _ = set_string(AUMID_KEY, "DisplayName", APP_NAME);
    let shortcut = make_shortcut(exe, &shortcut_path()).map_err(|e| format!("start menu shortcut: {e}"));
    // Start with Windows follows the exe to its new place (written here: `register` may run in
    // the portable copy that installs the other one, so the current exe is not the target).
    if super::shell::autostart_enabled() {
        let _ = set_string(RUN_KEY, RUN_NAME, &format!("{quoted} --background"));
    }
    if fresh || explorer_menu_enabled() {
        write_explorer_menu(exe, true, &crate::i18n::tr("shell.translate_with"));
    }
    let jump_list = make_jump_list(exe).map_err(|e| format!("jump list: {e}"));
    shortcut.and(jump_list)
}

/// Removes everything `register` made. The files are removed by `schedule_removal`.
pub fn unregister() {
    let _ = super::shell::set_autostart(false);
    set_explorer_menu(false, "");
    let _ = std::fs::remove_file(shortcut_path());
    clear_jump_list();
    delete_tree(UNINSTALL_KEY);
    delete_tree(AUMID_KEY);
}

/// Deletes the install folder once this process has ended: a running exe cannot delete itself.
pub fn schedule_removal(dir: &Path) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let dir = dir.display().to_string();
    if dir.len() < 10 || !dir.to_lowercase().contains("deepl rust") {
        return; // never a drive root or a folder that is not ours
    }
    let _ = std::process::Command::new("cmd.exe")
        .raw_arg(format!("/d /c ping 127.0.0.1 -n 3 >nul & rd /s /q \"{dir}\""))
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

fn today_compact() -> String {
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    let mut now: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut now) };
    format!("{:04}{:02}{:02}", now.wYear, now.wMonth, now.wDay)
}

fn shortcut_path() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("Microsoft\\Windows\\Start Menu\\Programs").join(format!("{APP_NAME}.lnk"))
}

/// The Start menu shortcut, with the AppUserModelID set on it: without it Windows shows the
/// pinned icon and the running windows as two apps, and toasts lose the app's name and icon.
fn make_shortcut(exe: &Path, link_path: &Path) -> windows::core::Result<()> {
    use windows::core::{Interface, HSTRING};
    use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

    unsafe {
        // Already initialised on this thread is fine; the shortcut is made either way.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(exe.as_os_str()))?;
        if let Some(dir) = exe.parent() {
            link.SetWorkingDirectory(&HSTRING::from(dir.as_os_str()))?;
        }
        link.SetDescription(&HSTRING::from("Translate with DeepL: Ctrl+C+C, Write, files"))?;
        link.SetIconLocation(&HSTRING::from(exe.as_os_str()), 0)?;

        let store: IPropertyStore = link.cast()?;
        set_text_property(&store, &PKEY_AppUserModel_ID, APP_ID)?;
        store.Commit()?;

        if let Some(dir) = link_path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let file: IPersistFile = link.cast()?;
        file.Save(&HSTRING::from(link_path.as_os_str()), true)?;
    }
    Ok(())
}

/// A `VT_LPWSTR` value on a shell property store, the type the AppUserModel and Title keys expect.
unsafe fn set_text_property(
    store: &windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore,
    key: &windows::Win32::Foundation::PROPERTYKEY,
    text: &str,
) -> windows::core::Result<()> {
    use windows::core::PWSTR;
    use windows::Win32::System::Com::CoTaskMemAlloc;
    use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PROPVARIANT};
    use windows::Win32::System::Variant::VT_LPWSTR;

    let units: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    let memory = CoTaskMemAlloc(units.len() * 2) as *mut u16;
    if memory.is_null() {
        return Err(windows::core::Error::from_hresult(windows::Win32::Foundation::E_OUTOFMEMORY));
    }
    std::ptr::copy_nonoverlapping(units.as_ptr(), memory, units.len());
    let mut value = PROPVARIANT::default();
    (*value.Anonymous.Anonymous).vt = VT_LPWSTR;
    (*value.Anonymous.Anonymous).Anonymous.pwszVal = PWSTR(memory);
    let set = store.SetValue(key, &value);
    let _ = PropVariantClear(&mut value);
    set
}

/// The tasks on the taskbar and Start menu jump list (right-click on DeepL Rust): translate the
/// clipboard, translate a screen area, Write, Settings. Each starts `exe --action <name>`, which
/// hands the action to the running copy or starts one to do it.
pub fn make_jump_list(exe: &Path) -> windows::core::Result<()> {
    use windows::core::{Interface, HSTRING};
    use windows::Win32::Storage::EnhancedStorage::PKEY_Title;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::Common::{IObjectArray, IObjectCollection};
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
    use windows::Win32::UI::Shell::{DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW, ShellLink};

    let tasks = [
        ("clipboard", crate::i18n::tr("tray.clipboard")),
        ("screen", crate::i18n::tr("tray.screen")),
        ("write", crate::i18n::tr("tab.write")),
        ("settings", crate::i18n::tr("menu.settings")),
    ];
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let list: ICustomDestinationList = CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)?;
        list.SetAppID(&HSTRING::from(APP_ID))?;
        let mut slots = 0u32;
        let _removed: IObjectArray = list.BeginList(&mut slots)?;
        let collection: IObjectCollection = CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;
        for (action, title) in tasks {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&HSTRING::from(exe.as_os_str()))?;
            link.SetArguments(&HSTRING::from(format!("--action {action}")))?;
            link.SetIconLocation(&HSTRING::from(exe.as_os_str()), 0)?;
            link.SetDescription(&HSTRING::from(title.as_str()))?;
            let store: IPropertyStore = link.cast()?;
            set_text_property(&store, &PKEY_Title, &title)?;
            store.Commit()?;
            collection.AddObject(&link)?;
        }
        let array: IObjectArray = collection.cast()?;
        list.AddUserTasks(&array)?;
        list.CommitList()?;
    }
    Ok(())
}

fn clear_jump_list() {
    use windows::core::HSTRING;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::{DestinationList, ICustomDestinationList};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if let Ok(list) = CoCreateInstance::<_, ICustomDestinationList>(&DestinationList, None, CLSCTX_INPROC_SERVER) {
            let _ = list.DeleteList(&HSTRING::from(APP_ID));
        }
    }
}

/// After the interface language changed: the Explorer entry and the jump list in the new language.
pub fn relabel(label: &str) {
    relabel_explorer_menu(label);
    if let Ok(exe) = std::env::current_exe() {
        if is_installed_copy(&exe) {
            let _ = make_jump_list(&exe);
        }
    }
}

fn verb_key(ext: &str) -> String {
    format!("Software\\Classes\\SystemFileAssociations\\.{ext}\\shell\\{VERB}")
}

/// True if File Explorer shows "Translate with DeepL Rust".
pub fn explorer_menu_enabled() -> bool {
    read_string(&format!("{}\\command", verb_key("docx")), "").is_some()
}

/// Adds or removes "Translate with DeepL Rust" for every file type DeepL Rust translates.
/// On Windows 11 the entry sits under "Show more options" (the classic menu), as for any
/// program without a packaged shell extension.
pub fn set_explorer_menu(on: bool, label: &str) {
    let exe = std::env::current_exe().unwrap_or_default();
    write_explorer_menu(&exe, on, label);
}

fn write_explorer_menu(exe: &Path, on: bool, label: &str) {
    let exe = exe.display().to_string();
    for ext in DOCUMENT_TYPES {
        let key = verb_key(ext);
        if on && !exe.is_empty() {
            let _ = set_string(&key, "MUIVerb", label);
            let _ = set_string(&key, "Icon", &format!("\"{exe}\",0"));
            let _ = set_string(&format!("{key}\\command"), "", &format!("\"{exe}\" --translate \"%1\""));
        } else {
            delete_tree(&key);
        }
    }
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, null_mut(), null_mut()) };
}

/// Relabels the Explorer entry after the interface language changed.
pub fn relabel_explorer_menu(label: &str) {
    if explorer_menu_enabled() {
        set_explorer_menu(true, label);
    }
}

fn open_key(path: &str, create: bool) -> Option<HKEY> {
    let path = wide(path);
    let mut key: HKEY = null_mut();
    let status = unsafe {
        if create {
            RegCreateKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, null_mut(), 0, KEY_SET_VALUE | KEY_QUERY_VALUE, null_mut(), &mut key, null_mut())
        } else {
            RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, KEY_QUERY_VALUE, &mut key)
        }
    };
    (status == 0).then_some(key)
}

fn set_string(path: &str, name: &str, value: &str) -> Result<(), u32> {
    let key = open_key(path, true).ok_or(1u32)?;
    let name = wide(name);
    let value = wide(value);
    let status = unsafe { RegSetValueExW(key, name.as_ptr(), 0, REG_SZ, value.as_ptr() as *const u8, (value.len() * 2) as u32) };
    unsafe { RegCloseKey(key) };
    if status == 0 { Ok(()) } else { Err(status) }
}

fn set_dword(path: &str, name: &str, value: u32) -> Result<(), u32> {
    let key = open_key(path, true).ok_or(1u32)?;
    let name = wide(name);
    let status = unsafe { RegSetValueExW(key, name.as_ptr(), 0, REG_DWORD, &value as *const u32 as *const u8, 4) };
    unsafe { RegCloseKey(key) };
    if status == 0 { Ok(()) } else { Err(status) }
}

fn read_string(path: &str, name: &str) -> Option<String> {
    let path = wide(path);
    let name = wide(name);
    let mut buffer = [0u16; 1024];
    let mut size = (buffer.len() * 2) as u32;
    let status = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, path.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, null_mut(), buffer.as_mut_ptr() as *mut _, &mut size)
    };
    if status != 0 {
        return None;
    }
    let len = (size as usize / 2).saturating_sub(1).min(buffer.len());
    Some(String::from_utf16_lossy(&buffer[..len]))
}

fn delete_tree(path: &str) {
    let path = wide(path);
    unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, path.as_ptr()) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cargo_builds_and_marked_copies_stay_portable() {
        assert!(is_portable(Path::new(r"C:\src\tolmach\target\release\deepl-rust.exe"), &[]));
        assert!(is_portable(Path::new(r"C:\src\tolmach\target\debug\deepl-rust.exe"), &[]));
        assert!(is_portable(Path::new(r"C:\Users\me\Downloads\deepl-rust.exe"), &["x".into(), "--portable".into()]));
        assert!(!is_portable(Path::new(r"C:\Users\me\Downloads\deepl-rust.exe"), &[]));
    }

    #[test]
    fn install_location_is_compared_without_case() {
        let installed = installed_exe();
        let upper = PathBuf::from(installed.display().to_string().to_uppercase());
        assert!(is_installed_copy(&upper));
        assert!(!is_installed_copy(Path::new(r"C:\Users\me\Downloads\deepl-rust.exe")));
    }
}
