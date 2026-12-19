//! DeepL Rust: a fast translator on Ctrl+C+C through the owner's own DeepL account. The windows are
//! drawn with GPUI Kit (Zed's GPU interface and Longbridge's components); everything below them
//! lives in deepl-rust-core.

#![windows_subsystem = "windows"]

// GPUI's derive macros name the crate `gpui`; the Kit answers to that name.
extern crate gpui_kit as gpui;

mod assets;
mod hub;
mod main_view;
mod platform;
mod quick;
#[cfg(windows)]
mod selftest;
mod theme;
mod widgets;

use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use futures::StreamExt;
use gpui_kit::component::TitleBar;
use gpui_kit::*;
#[cfg(windows)]
use serde_json::json;

use deepl_rust_core::account::{Account, DEEPL_MCP_URL};
use deepl_rust_core::settings::Settings;
use deepl_rust_core::store::Store;
use deepl_rust_core::sys::{hook, install, shell, window as win};
use deepl_rust_core::{util, worker};

use hub::{hub, hub_mut, Hub, Msg};
use main_view::MainView;
use quick::QuickView;

/// The GPUI Kit release the windows are built with, for the About page and the self-test report.
pub const KIT_VERSION: &str = "0.12";

fn fail(store: &Store, message: &str) {
    store.log(&format!("start failed: {message}"));
    platform::error_box(message);
}

/// What `--version` and `--help` print; `None` starts the app.
fn info(args: &[String]) -> Option<String> {
    let version = concat!("DeepL Rust ", env!("CARGO_PKG_VERSION"));
    match args.get(1).map(String::as_str) {
        Some("--version" | "-V") => Some(version.to_string()),
        Some("--help" | "-h") => {
            let mut text = format!("{version}: an unofficial desktop client for DeepL\n\nUsage: deepl-rust [option]\n\n");
            let mut option = |name: &str, what: &str| text.push_str(&format!("  {name:<22}{what}\n"));
            option("--background", "start in the tray, without a window");
            option("--translate <file>", "translate a document or picture");
            if cfg!(target_os = "linux") {
                option("--shortcut <name>", "tell the running copy: translate, write, replace or screen");
            }
            if cfg!(windows) {
                option("--action <name>", "clipboard, screen, write or settings");
                option("--portable", "run from where it is, without installing");
                option("--uninstall", "remove the installed copy");
            }
            option("--quit", "quit the running copy");
            option("--version, --help", "print this and exit");
            Some(text.trim_end().to_string())
        }
        _ => None,
    }
}

fn main() {
    // First of all: these two only answer. No window, no file, no network.
    if let Some(text) = info(&std::env::args().collect::<Vec<_>>()) {
        // A windowed program has no console of its own: borrow the one it was started from.
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
        let _ = writeln!(std::io::stdout(), "{text}");
        return;
    }
    // Before any thread starts: on a Wayland desktop the windows go through XWayland, where the
    // app can place, hide and focus them (core/src/sys/linux/session.rs).
    #[cfg(target_os = "linux")]
    deepl_rust_core::sys::linux::session::prepare();
    let args: Vec<String> = std::env::args().collect();
    // The self-test and the bench photograph windows with Win32 calls: Windows only.
    #[cfg(windows)]
    if let Some(index) = args.iter().position(|a| a == "--selftest") {
        let dir = args.get(index + 1).map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("deepl-rust-selftest"));
        let data = selftest_data(&dir);
        choose_renderer(&Settings::default());
        run(Store::new(data), Mode::SelfTest(dir));
        return;
    }
    #[cfg(windows)]
    if let Some(index) = args.iter().position(|a| a == "--bench") {
        let dir = args.get(index + 1).map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("deepl-rust-bench"));
        let data = selftest_data(&dir);
        choose_renderer(&Settings::default());
        run(Store::new(data), Mode::Bench(dir));
        return;
    }
    if args.iter().any(|a| a == "--quit") {
        hook::signal_quit();
        return;
    }
    // Linux: --shortcut translate|write|replace|screen, for a shortcut of the desktop's own where
    // no portal binds one (README, Linux).
    #[cfg(target_os = "linux")]
    if let Some(command) = args.windows(2).find(|pair| pair[0] == "--shortcut").map(|pair| pair[1].clone()) {
        if !hook::signal_command(&command) {
            eprintln!("DeepL Rust is not running");
            std::process::exit(1);
        }
        return;
    }
    // Windows' Installed apps entry; a Mac app goes to the Bin instead.
    #[cfg(windows)]
    if args.iter().any(|a| a == "--uninstall") {
        uninstall(&args);
        return;
    }
    // Started by an update: the copy it replaces is still quitting and holds the single-instance lock.
    let updated = match args.iter().position(|a| a == "--wait-pid").and_then(|i| args.get(i + 1)).and_then(|p| p.parse().ok()) {
        Some(pid) => {
            shell::wait_for_exit(pid, 15_000);
            // `--installed`: the portable copy handed over to the installed one, not an update.
            !args.iter().any(|a| a == "--installed")
        }
        None => false,
    };
    // File Explorer's "Translate with DeepL Rust": `--translate <file>`, once per file.
    let files: Vec<PathBuf> = args.windows(2).filter(|pair| pair[0] == "--translate").map(|pair| PathBuf::from(&pair[1])).collect();
    // The taskbar jump list: `--action clipboard|screen|write|settings`.
    let action = args.windows(2).find(|pair| pair[0] == "--action").and_then(|pair| hook::TrayCommand::from_action(&pair[1]).map(|_| pair[1].clone()));
    let hand_over = || {
        (files.is_empty() || hook::send_files(&files)) && action.as_deref().is_none_or(hook::send_action)
    };
    if (!files.is_empty() || action.is_some()) && hook::running() && hand_over() {
        return;
    }
    // The downloaded exe installs itself for this user and starts from there, unless it is a
    // portable copy or one is already running.
    if let Ok(exe) = std::env::current_exe() {
        if !install::is_installed_copy(&exe) && !install::is_portable(&exe, &args) && !hook::running() {
            if let Ok(installed) = install::install_from(&exe) {
                let rest: Vec<&String> = args.iter().skip(1).collect();
                if std::process::Command::new(&installed).args(rest).spawn().is_ok() {
                    return;
                }
            }
        }
    }
    let background = args.iter().any(|a| a == "--background");
    choose_renderer(&Settings::load(&Store::new(Store::default_dir())));
    if !shell::single_instance() {
        // Explorer starts one copy per selected file, all at once: the first may still be making
        // its system window, so the others wait for it rather than drop their file.
        if !files.is_empty() || action.is_some() {
            for _ in 0..50 {
                if hook::running() && hand_over() {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            return;
        }
        // Starting it again brings up the running copy.
        hook::signal_running_instance();
        return;
    }
    let store = Store::new(Store::default_dir());
    if let Ok(exe) = std::env::current_exe() {
        deepl_rust_core::update::clean_up(&exe, &hub::update_folder(&store));
    }
    let action = action.and_then(|name| hook::TrayCommand::from_action(&name));
    run(store, Mode::Normal { background, files, updated, action });
}

/// `--uninstall` (Settings → Apps → Installed apps, or `--uninstall --quiet`): closes the running
/// copy, removes the Start menu shortcut, the Installed apps entry, the File Explorer menu and
/// start with Windows, optionally the owner's data, then the program folder once this process ends.
#[cfg(windows)]
fn uninstall(args: &[String]) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, IDCANCEL, IDYES, MB_DEFBUTTON2, MB_ICONQUESTION, MB_YESNOCANCEL};
    let store = Store::new(Store::default_dir());
    deepl_rust_core::i18n::set(&Settings::load(&store).ui_lang);
    let mut delete_data = false;
    if !args.iter().any(|a| a == "--quiet") {
        let text = util::wide(&deepl_rust_core::i18n::tr("uninstall.ask"));
        let title = util::wide("DeepL Rust");
        let answer = unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_YESNOCANCEL | MB_ICONQUESTION | MB_DEFBUTTON2) };
        if answer == IDCANCEL || answer == 0 {
            return;
        }
        delete_data = answer == IDYES;
    }
    if hook::signal_quit() {
        let deadline = Instant::now() + std::time::Duration::from_secs(10);
        while hook::running() && Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
    install::unregister();
    if delete_data {
        let _ = std::fs::remove_dir_all(store.dir());
    }
    if let Ok(exe) = std::env::current_exe() {
        if install::is_installed_copy(&exe) {
            if let Some(dir) = exe.parent() {
                install::schedule_removal(dir);
            }
        }
    }
}

/// A fresh data folder for the self-test inside the folder it was given. Only a folder that an
/// earlier self-test made (it carries a marker file) is wiped; anything else there is left alone
/// and the test takes a new name next to it.
#[cfg(windows)]
fn selftest_data(dir: &std::path::Path) -> PathBuf {
    const MARK: &str = ".deepl-rust-selftest";
    let mut data = dir.join("selftest-data");
    if data.join(MARK).exists() {
        let _ = std::fs::remove_dir_all(&data);
    } else if data.exists() {
        data = dir.join(format!("selftest-data-{}", std::process::id()));
    }
    let _ = std::fs::create_dir_all(&data);
    let _ = std::fs::write(data.join(MARK), "");
    data
}

/// GPUI picks its graphics device when it starts, so the choice is made before that. The
/// patched backend (vendor/gpui-pre-windows) reads GPUI_RENDERER; a value set from outside wins.
fn choose_renderer(settings: &Settings) {
    if std::env::var_os("GPUI_RENDERER").is_none() {
        std::env::set_var("GPUI_RENDERER", if settings.renderer == "gpu" { "gpu" } else { "software" });
    }
}

enum Mode {
    /// `files`: to translate at once; `updated`: started by an update, which a toast reports.
    /// `action`: a jump list task to carry out once started.
    Normal { background: bool, files: Vec<PathBuf>, updated: bool, action: Option<hook::TrayCommand> },
    #[cfg_attr(not(windows), allow(dead_code))]
    SelfTest(PathBuf),
    /// `--bench <folder>`: a start into the tray, measured; off screen like the self-test.
    #[cfg_attr(not(windows), allow(dead_code))]
    Bench(PathBuf),
}

fn run(store: Store, mode: Mode) {
    let started = Instant::now();
    let offscreen = matches!(mode, Mode::SelfTest(_) | Mode::Bench(_));
    let with_main = matches!(mode, Mode::SelfTest(_));
    let app = application().with_assets(assets::Assets);
    platform::on_reopen(&app);
    app.run(move |cx| {
        let mark = |name: &'static str| (name, started.elapsed().as_secs_f64() * 1000.0);
        let mut marks = vec![mark("platform")];
        // One AppUserModelID for the windows, the Start menu shortcut and the toasts.
        cx.set_app_identity(install::APP_ID, "DeepL Rust");
        cx.on_system_notification_response(hub::notification_response);
        gpui_kit::init(cx);
        quick::bind_keys(cx);
        platform::app_menus(cx);
        marks.push(mark("kit_init"));

        let (tx, mut rx) = futures::channel::mpsc::unbounded::<Msg>();
        let account = match Account::new(DEEPL_MCP_URL, store.clone()) {
            Ok(account) => account,
            Err(e) => {
                fail(&store, &e);
                cx.quit();
                return;
            }
        };
        let signed_in = account.is_signed_in();
        let net = tx.clone();
        let emit: worker::Emit = Arc::new(move |event| {
            let _ = net.unbounded_send(Msg::Net(event));
        });
        let log = store.clone();
        let worker = worker::start(account, emit, move |address| {
            if !shell::open_url(address) {
                log.log("the browser could not be opened");
            }
        });
        cx.set_global(Hub::new(store.clone(), worker, tx.clone(), signed_in, offscreen));
        deepl_rust_core::i18n::set(&hub(cx).settings.ui_lang);
        marks.push(mark("account_worker"));
        hub::apply_theme(cx);
        marks.push(mark("theme"));

        // News from the keyboard and network threads, handled on the UI thread.
        cx.spawn(async move |cx: &mut AsyncApp| {
            while let Some(msg) = rx.next().await {
                cx.update(|cx| hub::dispatch(msg, cx));
            }
        })
        .detach();

        if offscreen {
            // The self-test must never react to the owner's keyboard: no gesture, no shortcuts.
            hook::GESTURE_ON.store(false, std::sync::atomic::Ordering::SeqCst);
            hook::configure(hook::Config { inject_copy: false, ..hook::Config::default() });
        } else {
            hub::push_hook_config(cx);
        }
        let sys = tx.clone();
        let system_thread = hook::start(!offscreen, move |event| {
            let _ = sys.unbounded_send(Msg::Sys(event));
        });
        if offscreen {
            hook::GESTURE_ON.store(false, std::sync::atomic::Ordering::SeqCst);
        }
        if let Err(e) = &system_thread {
            if !offscreen {
                fail(&store, e);
                cx.quit();
                return;
            }
        }
        if signed_in {
            hub::send(worker::Job::Connect, cx);
        }

        #[cfg_attr(not(windows), allow(unused_variables))]
        let created_at = started.elapsed().as_secs_f64() * 1000.0;
        if let Err(e) = open_windows(with_main, cx) {
            fail(&store, &deepl_rust_core::i18n::fmt1("err.windows_create", &e));
            cx.quit();
            return;
        }
        let windows_ms = started.elapsed().as_secs_f64() * 1000.0;

        match &mode {
            #[cfg(not(windows))]
            Mode::SelfTest(_) | Mode::Bench(_) => {}
            #[cfg(windows)]
            Mode::SelfTest(dir) => {
                let report = json!({
                    "framework": format!("GPUI Kit {KIT_VERSION}"),
                    "core_ready_ms": created_at,
                    "windows_ready_ms": windows_ms,
                    "system_thread": system_thread.err().unwrap_or_else(|| "started".into()),
                    "snapshots": [],
                    "startup_marks_ms": marks.iter().map(|(n, ms)| format!("{n}: {ms:.0}")).collect::<Vec<_>>(),
                });
                selftest::run_steps(dir.clone(), report, cx);
            }
            #[cfg(windows)]
            Mode::Bench(dir) => selftest::bench(dir.clone(), windows_ms, cx),
            Mode::Normal { background, files, updated, action } => {
                let welcomed = hub(cx).settings.welcomed;
                if let Some(command) = *action {
                    let command_tx = tx.clone();
                    let _ = command_tx.unbounded_send(Msg::Sys(hook::SysEvent::Tray(command)));
                } else if !files.is_empty() {
                    hub::open_files(files.clone(), cx);
                } else if !background || !signed_in {
                    // The first start, or no sign-in yet: show the window so the owner sees what to do.
                    if signed_in && welcomed {
                        hub::open_main(0, cx);
                    } else {
                        hub::open_settings(5, cx);
                    }
                }
                if !welcomed {
                    hub_mut(cx).settings.welcomed = true;
                    hub(cx).save_settings();
                }
                store.log(&format!("started in {} ms (GPUI); version {}; signed in: {signed_in}; background: {background}", windows_ms as u64, deepl_rust_core::update::current_version()));
                if *updated {
                    hub::notify_updated(cx);
                }
                if let Ok(exe) = std::env::current_exe() {
                    if install::is_installed_copy(&exe) {
                        // Keeps the Start menu shortcut and the Installed apps entry on this version.
                        let log = store.clone();
                        std::thread::spawn(move || {
                            if let Err(e) = install::register(&exe, false) {
                                log.log(&e);
                            }
                        });
                    }
                }
                hub::start_auto_update(cx);
                if hub(cx).main.is_none() {
                    // Started into the tray: once start-up settles, hand back what it touched.
                    cx.spawn(async move |cx: &mut AsyncApp| {
                        cx.background_executor().timer(std::time::Duration::from_secs(3)).await;
                        util::trim_memory();
                        cx.update(|cx| hub::update_efficiency(cx));
                    })
                    .detach();
                }
            }
        }
    });
}

/// The mini window is made at start, hidden, so that Ctrl+C+C only has to show it.
fn open_windows(with_main: bool, cx: &mut App) -> Result<(), String> {
    #[cfg_attr(not(windows), allow(unused_variables))]
    let offscreen = hub(cx).offscreen;
    let Settings { popup_width, popup_height, .. } = hub(cx).settings.clone();
    let quick_options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(px(0.), px(0.)), size(px(popup_width as f32), px(popup_height as f32))))),
        focus: false,
        show: false,
        kind: WindowKind::PopUp,
        titlebar: None,
        is_resizable: true,
        is_minimizable: false,
        window_min_size: Some(size(px(520.), px(240.))),
        app_id: Some("DeepLRust".into()),
        ..Default::default()
    };
    let (quick_handle, quick) = gpui_kit::open_window(quick_options, cx, |window, cx| cx.new(|cx| QuickView::new(window, cx))).map_err(|e| e.to_string())?;
    let _ = quick_handle.update(cx, |_, window, _| window.set_window_title("DeepL Rust"));
    type Hwnd = platform::HWND;
    let quick_hwnd = quick.read(cx).hwnd;
    // GPUI's Linux backend maps every new window whatever `show` says; this one waits hidden.
    #[cfg(target_os = "linux")]
    win::hide(quick_hwnd as Hwnd);
    hub::later(cx, move || {
        win::round_corners(quick_hwnd as Hwnd);
        #[cfg(windows)]
        if offscreen {
            let scale = win::dpi(quick_hwnd as Hwnd) as f32 / 96.0;
            selftest::park(quick_hwnd as Hwnd, (popup_width as f32 * scale) as i32, (popup_height as f32 * scale) as i32);
        }
    });
    hub_mut(cx).quick = Some((quick_handle, quick));
    // The self-test photographs the main window from the start; a normal start makes it on first use.
    if with_main {
        create_main(cx)?;
    }
    Ok(())
}

/// The main window, hidden until `MainView::open` places and shows it.
pub fn create_main(cx: &mut App) -> Result<(), String> {
    #[cfg_attr(not(windows), allow(unused_variables))]
    let offscreen = hub(cx).offscreen;
    let Settings { window_width, window_height, .. } = hub(cx).settings.clone();
    let main_options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(px(0.), px(0.)), size(px(window_width as f32), px(window_height as f32))))),
        focus: false,
        show: false,
        kind: WindowKind::Normal,
        window_background: hub::main_backdrop(cx),
        is_resizable: true,
        window_min_size: Some(size(px(820.), px(520.))),
        app_id: Some("DeepLRust".into()),
        titlebar: platform::main_titlebar(),
        ..TitleBar::window_options()
    };
    let (main_handle, main) = gpui_kit::open_window(main_options, cx, |window, cx| cx.new(|cx| MainView::new(window, cx))).map_err(|e| e.to_string())?;

    let closing = main.clone();
    let _ = main_handle.update(cx, |_, window, cx| {
        window.set_window_title("DeepL Rust");
        window.on_window_should_close(cx, move |_, cx| {
            closing.update(cx, |v, cx| v.close_requested(cx));
            false
        });
    });
    // GPUI's Linux backend maps every new window; `MainView::open` shows this one where it goes.
    #[cfg(target_os = "linux")]
    win::hide(main.read(cx).hwnd_value() as platform::HWND);
    #[cfg(windows)]
    if offscreen {
        type Hwnd = platform::HWND;
        let main_hwnd = main.read(cx).hwnd_value();
        hub::later(cx, move || {
            let scale = win::dpi(main_hwnd as Hwnd) as f32 / 96.0;
            selftest::park(main_hwnd as Hwnd, (1100. * scale) as i32, (680. * scale) as i32);
        });
    }
    hub_mut(cx).main = Some((main_handle, main));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::info;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|a| a.to_string()).collect()
    }

    #[test]
    fn version_and_help_answer_instead_of_starting() {
        let version = info(&args(&["deepl-rust", "--version"])).unwrap();
        assert_eq!(version, format!("DeepL Rust {}", env!("CARGO_PKG_VERSION")));
        assert_eq!(info(&args(&["deepl-rust", "-V"])).unwrap(), version);
        let help = info(&args(&["deepl-rust", "--help"])).unwrap();
        assert!(help.starts_with(&version) && help.contains("--background") && help.contains("--quit"), "{help}");
    }

    #[test]
    fn any_other_start_is_a_start() {
        assert!(info(&args(&["deepl-rust"])).is_none());
        assert!(info(&args(&["deepl-rust", "--background"])).is_none());
        // a file of that name, handed over by the file manager
        assert!(info(&args(&["deepl-rust", "--translate", "--help"])).is_none());
    }
}
