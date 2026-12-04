//! The few places where the windows meet the operating system directly. Window handles travel
//! through the app as `isize` and become the system's handle type only at the `sys::window` calls;
//! these are the types those calls take on each system.

#[cfg(windows)]
pub use windows_sys::Win32::Foundation::{HWND, RECT};

#[cfg(not(windows))]
pub use deepl_rust_core::sys::neutral::{HWND, RECT};

/// A modal error box for a start that cannot go on.
#[cfg(windows)]
pub fn error_box(message: &str) {
    let text = deepl_rust_core::util::wide(message);
    let title = deepl_rust_core::util::wide("DeepL Rust");
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(),
            windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONERROR);
    }
}

/// A modal error box for a start that cannot go on (an `NSAlert`).
#[cfg(target_os = "macos")]
pub fn error_box(message: &str) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSAlert, NSAlertStyle};
    use objc2_foundation::NSString;
    let Some(mtm) = MainThreadMarker::new() else { return };
    let alert = NSAlert::new(mtm);
    alert.setAlertStyle(NSAlertStyle::Critical);
    alert.setMessageText(&NSString::from_str("DeepL Rust"));
    alert.setInformativeText(&NSString::from_str(message));
    alert.runModal();
}

/// What to ask the owner for with a file panel.
pub enum Pick {
    Document,
    Image,
    /// Where to save, starting from this suggested file.
    Save(std::path::PathBuf),
    Folder,
}

/// Asks for a path and hands it to `then` with the view; nothing happens when the owner cancels.
/// Windows: the system dialog runs at once and `then` is called before this returns. macOS: the
/// panel opens through GPUI (an AppKit panel must not run as a nested modal loop inside a GPUI
/// callback) and `then` runs when the owner has chosen.
#[cfg(windows)]
pub fn pick<V: 'static>(
    kind: Pick,
    owner: isize,
    view: &mut V,
    cx: &mut gpui_kit::Context<V>,
    then: impl FnOnce(&mut V, std::path::PathBuf, &mut gpui_kit::Context<V>) + 'static,
) {
    use deepl_rust_core::sys::shell;
    let owner = owner as HWND;
    let picked = match &kind {
        Pick::Document => shell::pick_document(owner),
        Pick::Image => shell::pick_image(owner),
        Pick::Save(suggested) => shell::pick_save(owner, suggested),
        Pick::Folder => shell::pick_folder(owner),
    };
    if let Some(path) = picked {
        then(view, path, cx);
    }
}

/// `pick` for a continuation that needs the window too.
#[cfg(windows)]
pub fn pick_in<V: 'static>(
    kind: Pick,
    owner: isize,
    view: &mut V,
    window: &mut gpui_kit::Window,
    cx: &mut gpui_kit::Context<V>,
    then: impl FnOnce(&mut V, std::path::PathBuf, &mut gpui_kit::Window, &mut gpui_kit::Context<V>) + 'static,
) {
    use deepl_rust_core::sys::shell;
    let owner = owner as HWND;
    let picked = match &kind {
        Pick::Document => shell::pick_document(owner),
        Pick::Image => shell::pick_image(owner),
        Pick::Save(suggested) => shell::pick_save(owner, suggested),
        Pick::Folder => shell::pick_folder(owner),
    };
    if let Some(path) = picked {
        then(view, path, window, cx);
    }
}

#[cfg(target_os = "macos")]
pub fn pick_in<V: 'static>(
    kind: Pick,
    _owner: isize,
    _view: &mut V,
    window: &mut gpui_kit::Window,
    cx: &mut gpui_kit::Context<V>,
    then: impl FnOnce(&mut V, std::path::PathBuf, &mut gpui_kit::Window, &mut gpui_kit::Context<V>) + 'static,
) {
    use gpui_kit::{AsyncWindowContext, PathPromptOptions, WeakEntity};
    let folder = matches!(kind, Pick::Folder);
    let answer = cx.prompt_for_paths(PathPromptOptions { files: !folder, directories: folder, multiple: false, prompt: None });
    cx.spawn_in(window, async move |this: WeakEntity<V>, cx: &mut AsyncWindowContext| {
        if let Ok(Ok(Some(paths))) = answer.await {
            if let Some(path) = paths.into_iter().next() {
                let _ = this.update_in(cx, |view, window, cx| then(view, path, window, cx));
            }
        }
    })
    .detach();
}

#[cfg(target_os = "macos")]
pub fn pick<V: 'static>(
    kind: Pick,
    _owner: isize,
    _view: &mut V,
    cx: &mut gpui_kit::Context<V>,
    then: impl FnOnce(&mut V, std::path::PathBuf, &mut gpui_kit::Context<V>) + 'static,
) {
    use gpui_kit::{AsyncApp, PathPromptOptions, WeakEntity};
    match kind {
        Pick::Save(suggested) => {
            let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
            let dir = suggested
                .parent()
                .filter(|d| !d.as_os_str().is_empty() && d.is_dir())
                .map(|d| d.to_path_buf())
                .unwrap_or_else(|| home.join("Downloads"));
            let name = suggested.file_name().map(|n| n.to_string_lossy().into_owned());
            let answer = cx.prompt_for_new_path(&dir, name.as_deref());
            cx.spawn(async move |this: WeakEntity<V>, cx: &mut AsyncApp| {
                if let Ok(Ok(Some(path))) = answer.await {
                    let _ = this.update(cx, |view, cx| then(view, path, cx));
                }
            })
            .detach();
        }
        other => {
            let folder = matches!(other, Pick::Folder);
            let answer = cx.prompt_for_paths(PathPromptOptions { files: !folder, directories: folder, multiple: false, prompt: None });
            cx.spawn(async move |this: WeakEntity<V>, cx: &mut AsyncApp| {
                if let Ok(Ok(Some(paths))) = answer.await {
                    if let Some(path) = paths.into_iter().next() {
                        let _ = this.update(cx, |view, cx| then(view, path, cx));
                    }
                }
            })
            .detach();
        }
    }
}
