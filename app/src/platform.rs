//! The few places where the windows meet the operating system directly. Window handles travel
//! through the app as `isize` and become the system's handle type only at the `sys::window` calls;
//! these are the types those calls take on each system.

#[cfg(windows)]
pub use windows_sys::Win32::Foundation::{HWND, RECT};

#[cfg(not(windows))]
pub use deepl_rust_core::sys::neutral::{HWND, RECT};

/// The modifier of the copy gesture as the key caps show it.
#[cfg(not(target_os = "macos"))]
pub const COPY_MODIFIER: &str = "Ctrl";
#[cfg(target_os = "macos")]
pub const COPY_MODIFIER: &str = "⌘";

/// The interface font: the system's own.
#[cfg(not(target_os = "macos"))]
pub const UI_FONT: &str = "Segoe UI";
#[cfg(target_os = "macos")]
pub const UI_FONT: &str = ".SystemUIFont";

/// Where the main window's title bar content starts: after the traffic lights on macOS.
#[cfg(not(target_os = "macos"))]
pub const TITLE_BAR_START: f32 = 8.;
#[cfg(target_os = "macos")]
pub const TITLE_BAR_START: f32 = 84.;

/// The main window's title bar options: the Kit's own, with the traffic lights centred in the
/// 48 px bar on macOS.
pub fn main_titlebar() -> Option<gpui_kit::TitlebarOptions> {
    let options = gpui_kit::component::TitleBar::window_options().titlebar;
    #[cfg(target_os = "macos")]
    let options = options.map(|o| gpui_kit::TitlebarOptions {
        traffic_light_position: Some(gpui_kit::point(gpui_kit::px(18.), gpui_kit::px(17.))),
        ..o
    });
    options
}

#[cfg(not(target_os = "macos"))]
pub fn app_menus(_cx: &mut gpui_kit::App) {}

#[cfg(target_os = "macos")]
gpui_kit::actions!(app_menu, [AboutApp, OpenSettings, HideApp, HideOthers, ShowAll, QuitApp, CloseWindow, Minimize]);

/// The Mac menu bar while the main window is in front (the app has no Dock icon otherwise), its
/// Cmd shortcuts.
#[cfg(target_os = "macos")]
pub fn app_menus(cx: &mut gpui_kit::App) {
    use deepl_rust_core::i18n;
    use deepl_rust_core::sys::hook::{SysEvent, TrayCommand};
    use gpui_kit::{KeyBinding, Menu, MenuItem};

    fn tray(command: TrayCommand, cx: &mut gpui_kit::App) {
        crate::hub::dispatch(crate::hub::Msg::Sys(SysEvent::Tray(command)), cx);
    }
    cx.on_action(|_: &AboutApp, cx| crate::hub::open_settings(6, cx));
    cx.on_action(|_: &OpenSettings, cx| tray(TrayCommand::Settings, cx));
    cx.on_action(|_: &QuitApp, cx| tray(TrayCommand::Quit, cx));
    cx.on_action(|_: &HideApp, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &CloseWindow, cx| {
        crate::hub::with_main(cx, |view, _, cx| view.close_requested(cx));
    });
    cx.on_action(|_: &Minimize, cx| {
        crate::hub::with_main(cx, |_, window, _| window.minimize_window());
    });
    cx.bind_keys([
        KeyBinding::new("cmd-,", OpenSettings, None),
        KeyBinding::new("cmd-q", QuitApp, None),
        KeyBinding::new("cmd-h", HideApp, None),
        KeyBinding::new("alt-cmd-h", HideOthers, None),
        KeyBinding::new("cmd-w", CloseWindow, None),
        KeyBinding::new("cmd-m", Minimize, None),
    ]);
    cx.set_menus([
        Menu::new("DeepL Rust").items([
            MenuItem::action(i18n::tr("settings.about"), AboutApp),
            MenuItem::separator(),
            MenuItem::action(i18n::tr("menu.settings"), OpenSettings),
            MenuItem::separator(),
            MenuItem::action(i18n::tr("mac.hide"), HideApp),
            MenuItem::action(i18n::tr("mac.hide_others"), HideOthers),
            MenuItem::action(i18n::tr("mac.show_all"), ShowAll),
            MenuItem::separator(),
            MenuItem::action(i18n::tr("btn.quit"), QuitApp),
        ]),
        Menu::new(i18n::tr("mac.window")).items([
            MenuItem::action(i18n::tr("mac.minimize"), Minimize),
            MenuItem::action(i18n::tr("mac.close"), CloseWindow),
        ]),
    ]);
}

/// A second launch from Finder or Launchpad while DeepL Rust runs brings up the main window;
/// files opened with DeepL Rust in Finder are translated.
#[cfg(target_os = "macos")]
pub fn on_reopen(app: &gpui_kit::Application) {
    use deepl_rust_core::sys::hook::{SysEvent, TrayCommand};
    app.on_reopen(|cx| crate::hub::dispatch(crate::hub::Msg::Sys(SysEvent::Tray(TrayCommand::Open)), cx));
    // Finder's "Open With" and drops on the Dock icon (the document types in Info.plist).
    app.on_open_urls(|urls| {
        let files = urls
            .iter()
            .filter_map(|url| url.strip_prefix("file://"))
            .map(|path| std::path::PathBuf::from(percent_decode(path)))
            .collect();
        deepl_rust_core::sys::hook::deliver_files(files);
    });
}

/// "%20" and friends in a file URL back to bytes.
#[cfg(target_os = "macos")]
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(value) = u8::from_str_radix(&text[i + 1..i + 3], 16) {
                out.push(value);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(not(target_os = "macos"))]
pub fn on_reopen(_app: &gpui_kit::Application) {}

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

/// A modal error box for a start that cannot go on: zenity (GNOME) or kdialog (KDE) where
/// installed, else the terminal it was started from.
#[cfg(target_os = "linux")]
pub fn error_box(message: &str) {
    use std::process::{Command, Stdio};
    let tools = [("zenity", vec!["--error", "--title=DeepL Rust", "--no-markup", "--text", message]),
        ("kdialog", vec!["--title", "DeepL Rust", "--error", message])];
    let shown = tools.into_iter().any(|(program, args)| Command::new(program).args(args).stdin(Stdio::null()).status().is_ok_and(|s| s.code().is_some()));
    if !shown {
        eprintln!("DeepL Rust: {message}");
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
// Windows and Linux: the dialog runs at once (on Linux the FileChooser portal, else zenity or
// kdialog; see sys::shell).
#[cfg(not(target_os = "macos"))]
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
#[cfg(not(target_os = "macos"))]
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

/// Starts DeepL Rust again and quits this copy: macOS applies a new Input Monitoring or Screen
/// Recording grant only to a fresh process. Inside the app bundle the new copy starts through
/// LaunchServices, so macOS sees DeepL Rust itself rather than a child process.
#[cfg(target_os = "macos")]
pub fn restart(cx: &mut gpui_kit::App) {
    use std::process::Command;
    let Ok(exe) = std::env::current_exe() else { return };
    let pid = std::process::id().to_string();
    let bundle = exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app"));
    let started = match bundle {
        Some(app) => Command::new("/usr/bin/open").arg("-n").arg(app).args(["--args", "--wait-pid", &pid, "--installed"]).spawn(),
        // `--installed`: a plain hand-over, so the new copy does not announce an update.
        None => Command::new(&exe).args(["--wait-pid", &pid, "--installed"]).spawn(),
    };
    match started {
        Ok(_) => crate::hub::quit(cx),
        Err(e) => crate::hub::hub(cx).store.log(&format!("restart failed: {e}")),
    }
}
