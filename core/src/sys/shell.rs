//! The rest of the Windows shell: start with Windows, pick a file, open a folder or a web page,
//! one running copy only.

use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND};
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Controls::Dialogs::*;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::util::wide;

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_NAME: &str = "DeepL Rust";
/// The Run entry of the app's earlier name, Tolmach.
const OLD_RUN_NAME: &str = "Tolmach";

/// Moves a start-with-Windows entry left by the app's earlier name to the current one.
pub fn adopt_old_autostart() {
    let key = wide(RUN_KEY);
    let old = wide(OLD_RUN_NAME);
    let mut size = 0u32;
    let found = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), old.as_ptr(), RRF_RT_REG_SZ, null_mut(), null_mut(), &mut size)
    } == 0;
    if !found {
        return;
    }
    unsafe {
        let mut handle: HKEY = null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, key.as_ptr(), 0, KEY_SET_VALUE, &mut handle) == 0 {
            RegDeleteValueW(handle, old.as_ptr());
            RegCloseKey(handle);
        }
    }
    let _ = set_autostart(true);
}

pub fn autostart_enabled() -> bool {
    let key = wide(RUN_KEY);
    let name = wide(RUN_NAME);
    let mut size = 0u32;
    let status = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, null_mut(), null_mut(), &mut size)
    };
    status == 0 && size > 2
}

pub fn set_autostart(on: bool) -> Result<(), String> {
    let key = wide(RUN_KEY);
    let name = wide(RUN_NAME);
    unsafe {
        let mut handle: HKEY = null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, key.as_ptr(), 0, KEY_SET_VALUE, &mut handle) != 0 {
            return Err(crate::i18n::tr("err.autostart_access"));
        }
        let status = if on {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let command = wide(&format!("\"{}\" --background", exe.display()));
            RegSetValueExW(handle, name.as_ptr(), 0, REG_SZ, command.as_ptr() as *const u8, (command.len() * 2) as u32)
        } else {
            let status = RegDeleteValueW(handle, name.as_ptr());
            if status == 2 { 0 } else { status }
        };
        RegCloseKey(handle);
        if status != 0 {
            return Err(crate::i18n::fmt1("err.autostart_code", &status.to_string()));
        }
    }
    Ok(())
}

/// One running copy per Windows session. Returns false if another copy already runs.
/// Waits up to `millis` for another process to end (the copy an update replaces).
pub fn wait_for_exit(pid: u32, millis: u32) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
    unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if !process.is_null() {
            WaitForSingleObject(process, millis);
            CloseHandle(process);
        }
    }
}

pub fn single_instance() -> bool {
    let name = wide("Local\\DeepLRust.SingleInstance");
    unsafe {
        let mutex = CreateMutexW(null(), 0, name.as_ptr());
        // The handle stays open for the life of the process on purpose.
        !(mutex.is_null() || GetLastError() == ERROR_ALREADY_EXISTS)
    }
}

pub fn open_url(address: &str) -> bool {
    if !address.starts_with("https://") {
        return false;
    }
    shell_open(address, None)
}

pub fn open_path(path: &Path) -> bool {
    shell_open(&path.display().to_string(), None)
}

/// Opens Explorer with the file selected.
pub fn show_in_folder(path: &Path) -> bool {
    shell_open("explorer.exe", Some(&format!("/select,\"{}\"", path.display())))
}

fn shell_open(target: &str, parameters: Option<&str>) -> bool {
    let verb = wide("open");
    let target = wide(target);
    let parameters = parameters.map(wide);
    let result = unsafe {
        ShellExecuteW(null_mut(), verb.as_ptr(), target.as_ptr(),
            parameters.as_ref().map_or(null(), |p| p.as_ptr()), null(), SW_SHOWNORMAL)
    };
    result as usize > 32
}

/// The documents DeepL translates with their layout kept.
pub const DOCUMENT_TYPES: &[&str] = &["docx", "doc", "pptx", "ppt", "xlsx", "xls", "xlsm", "pdf", "htm", "html", "txt",
    "xlf", "xliff", "srt", "vtt", "md", "markdown", "yaml", "yml", "json", "xml", "properties", "strings", "resx",
    "rtf", "odt", "dita", "idml", "mif", "zip", "png", "jpg", "jpeg", "bmp", "gif", "tif", "tiff"];

pub fn is_document(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| DOCUMENT_TYPES.contains(&e.to_ascii_lowercase().as_str()))
}

/// Pictures: DeepL Rust reads their text itself (Windows OCR) and translates it as text.
pub const IMAGE_TYPES: &[&str] = &["png", "jpg", "jpeg", "bmp", "gif", "tif", "tiff"];

/// Plain text files: translated as text, line breaks kept.
pub const TEXT_TYPES: &[&str] = &["txt"];

pub fn is_text_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| TEXT_TYPES.contains(&e.to_ascii_lowercase().as_str()))
}

pub fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| IMAGE_TYPES.contains(&e.to_ascii_lowercase().as_str()))
}

pub fn pick_document(owner: HWND) -> Option<PathBuf> {
    pick_file(owner, &crate::i18n::tr("dlg.pick_doc"), &crate::i18n::tr("dlg.docs"), DOCUMENT_TYPES)
}

pub fn pick_image(owner: HWND) -> Option<PathBuf> {
    pick_file(owner, &crate::i18n::tr("dlg.pick_img"), &crate::i18n::tr("dlg.imgs"), IMAGE_TYPES)
}

/// The standard "Save as" dialog, for the download location "ask every time".
pub fn pick_save(owner: HWND, suggested: &Path) -> Option<PathBuf> {
    let title = wide(&crate::i18n::tr("dlg.save_title"));
    let extension = suggested.extension().and_then(|e| e.to_str()).unwrap_or("").to_string();
    let label = crate::i18n::fmt1("dlg.file_ext", &extension);
    let all = crate::i18n::tr("dlg.all_files");
    let filter: Vec<u16> = format!("{label}\0*.{extension}\0{all}\0*.*\0\0").encode_utf16().collect();
    let mut buffer = vec![0u16; 4096];
    let start: Vec<u16> = suggested.display().to_string().encode_utf16().collect();
    buffer[..start.len().min(4000)].copy_from_slice(&start[..start.len().min(4000)]);
    let mut dialog: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    dialog.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    dialog.hwndOwner = owner;
    dialog.lpstrFilter = filter.as_ptr();
    dialog.lpstrFile = buffer.as_mut_ptr();
    dialog.nMaxFile = buffer.len() as u32;
    dialog.lpstrTitle = title.as_ptr();
    dialog.Flags = OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_EXPLORER | OFN_NOCHANGEDIR;
    if unsafe { GetSaveFileNameW(&mut dialog) } == 0 {
        return None;
    }
    let end = buffer.iter().position(|c| *c == 0).unwrap_or(0);
    Some(PathBuf::from(String::from_utf16_lossy(&buffer[..end])))
}

/// The folder chooser of the shell, for the download location "another folder".
pub fn pick_folder(owner: HWND) -> Option<PathBuf> {
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{SHBrowseForFolderW, SHGetPathFromIDListW, BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW};
    let title = wide(&crate::i18n::tr("dlg.pick_folder"));
    let mut info: BROWSEINFOW = unsafe { std::mem::zeroed() };
    info.hwndOwner = owner;
    info.lpszTitle = title.as_ptr();
    info.ulFlags = BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE;
    unsafe {
        let list = SHBrowseForFolderW(&info);
        if list.is_null() {
            return None;
        }
        let mut buffer = vec![0u16; 1024];
        let ok = SHGetPathFromIDListW(list, buffer.as_mut_ptr());
        CoTaskMemFree(list as *const _);
        if ok == 0 {
            return None;
        }
        let end = buffer.iter().position(|c| *c == 0).unwrap_or(0);
        Some(PathBuf::from(String::from_utf16_lossy(&buffer[..end])))
    }
}

/// The standard "Open file" dialog. Runs its own message loop; returns None when cancelled.
fn pick_file(owner: HWND, title: &str, kind: &str, types: &[&str]) -> Option<PathBuf> {
    let patterns = types.iter().map(|e| format!("*.{e}")).collect::<Vec<_>>().join(";");
    let all = crate::i18n::tr("dlg.all_files");
    let filter: Vec<u16> = format!("{kind}\0{patterns}\0{all}\0*.*\0\0").encode_utf16().collect();
    let title = wide(title);
    let mut buffer = vec![0u16; 4096];
    let mut dialog: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    dialog.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    dialog.hwndOwner = owner;
    dialog.lpstrFilter = filter.as_ptr();
    dialog.lpstrFile = buffer.as_mut_ptr();
    dialog.nMaxFile = buffer.len() as u32;
    dialog.lpstrTitle = title.as_ptr();
    dialog.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_EXPLORER | OFN_NOCHANGEDIR;
    if unsafe { GetOpenFileNameW(&mut dialog) } == 0 {
        return None;
    }
    let end = buffer.iter().position(|c| *c == 0).unwrap_or(0);
    Some(PathBuf::from(String::from_utf16_lossy(&buffer[..end])))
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
