//! Compile-only check of the macOS seams of docs/MACOS_PORT.md. Nothing here is run or shipped:
//! `cargo check --target aarch64-apple-darwin` from Windows proves that the crates, types and
//! method names exist with the features listed in Cargo.toml.
#![cfg(target_os = "macos")]
#![allow(non_snake_case)]

/// core/src/sys/clip.rs: NSPasteboard has a change count (the Windows sequence number) and the
/// nspasteboard.org convention marks passwords as concealed.
pub mod clip {
    use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
    use objc2_foundation::NSString;

    pub fn sequence() -> isize {
        NSPasteboard::generalPasteboard().changeCount()
    }

    pub fn is_private() -> bool {
        let board = NSPasteboard::generalPasteboard();
        let Some(types) = board.types() else { return false };
        types.iter().any(|t| {
            let name = t.to_string();
            name == "org.nspasteboard.ConcealedType" || name == "org.nspasteboard.TransientType"
        })
    }

    pub fn read() -> Option<String> {
        let board = NSPasteboard::generalPasteboard();
        unsafe { board.stringForType(NSPasteboardTypeString) }.map(|s| s.to_string())
    }

    pub fn write(text: &str) -> bool {
        let board = NSPasteboard::generalPasteboard();
        board.clearContents();
        unsafe { board.setString_forType(&NSString::from_str(text), NSPasteboardTypeString) }
    }
}

/// core/src/sys/ocr.rs: Vision's text recognition replaces Windows.Media.Ocr.
pub mod ocr {
    use objc2::rc::Retained;
    use objc2::AnyThread;
    use objc2_foundation::{NSArray, NSDictionary, NSString, NSURL};
    use objc2_vision::{VNImageRequestHandler, VNRecognizeTextRequest, VNRequest, VNRequestTextRecognitionLevel};

    pub fn recognize_file(path: &str, languages: &[&str]) -> Result<String, String> {
        unsafe {
            let url = NSURL::fileURLWithPath(&NSString::from_str(path));
            let handler = VNImageRequestHandler::initWithURL_options(VNImageRequestHandler::alloc(), &url, &NSDictionary::new());
            let request = VNRecognizeTextRequest::new();
            request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
            request.setUsesLanguageCorrection(true);
            let tags: Vec<Retained<NSString>> = languages.iter().map(|l| NSString::from_str(l)).collect();
            request.setRecognitionLanguages(&NSArray::from_retained_slice(&tags));
            let as_request: &VNRequest = &request;
            handler
                .performRequests_error(&NSArray::from_slice(&[as_request]))
                .map_err(|e| e.localizedDescription().to_string())?;
            let mut lines = Vec::new();
            if let Some(results) = request.results() {
                for observation in results.iter() {
                    if let Some(best) = observation.topCandidates(1).firstObject() {
                        lines.push(best.string().to_string());
                    }
                }
            }
            Ok(lines.join("\n"))
        }
    }
}

/// core/src/sys/hook.rs, tray: an NSStatusItem replaces Shell_NotifyIcon.
pub mod tray {
    use objc2::rc::Retained;
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSStatusBar, NSStatusItem, NSVariableStatusItemLength};

    pub fn status_item(_mtm: MainThreadMarker) -> Retained<NSStatusItem> {
        NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength)
    }
}

/// core/src/sys/window.rs: the program in front, for the block list (bundle id, not exe name).
pub mod front {
    use objc2_app_kit::NSWorkspace;

    pub fn bundle_id() -> Option<String> {
        NSWorkspace::sharedWorkspace()
            .frontmostApplication()
            .and_then(|app| app.bundleIdentifier())
            .map(|id| id.to_string())
    }
}

/// core/src/store.rs: the Keychain holds the key that seals the files (DPAPI's role).
pub mod secret {
    use security_framework::passwords::{delete_generic_password, generic_password, set_generic_password, PasswordOptions};

    const SERVICE: &str = "DeepL Rust";

    pub fn put(name: &str, data: &[u8]) -> Result<(), String> {
        set_generic_password(SERVICE, name, data).map_err(|e| e.to_string())
    }

    pub fn get(name: &str) -> Option<Vec<u8>> {
        generic_password(PasswordOptions::new_generic_password(SERVICE, name)).ok()
    }

    pub fn remove(name: &str) {
        let _ = delete_generic_password(SERVICE, name);
    }
}

/// core/src/sys/hook.rs: Raw Input becomes a listen-only CGEventTap (Input Monitoring), and the
/// injected Ctrl+C becomes a posted Cmd+C (Accessibility / PostEvent).
pub mod keys {
    use core_foundation::runloop::{kCFRunLoopCommonModes, CFRunLoop};
    use core_graphics::event::{
        CGEvent, CGEventFlags, CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventType, EventField,
    };
    use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        pub fn CGPreflightListenEventAccess() -> bool;
        pub fn CGRequestListenEventAccess() -> bool;
        pub fn CGPreflightPostEventAccess() -> bool;
        pub fn CGRequestPostEventAccess() -> bool;
        pub fn CGPreflightScreenCaptureAccess() -> bool;
        pub fn CGRequestScreenCaptureAccess() -> bool;
    }

    pub const KVK_ANSI_C: u16 = 8;

    /// Calls `on_key(virtual key, down, command held)` for every key event, on the current thread's run loop.
    pub fn listen(on_key: impl Fn(u16, bool, bool) + 'static) -> Result<(), ()> {
        let tap = CGEventTap::new(
            CGEventTapLocation::Session,
            CGEventTapPlacement::HeadInsertEventTap,
            CGEventTapOptions::ListenOnly,
            vec![CGEventType::KeyDown, CGEventType::KeyUp, CGEventType::FlagsChanged],
            move |_proxy, kind, event| {
                let key = event.get_integer_value_field(EventField::KEYBOARD_EVENT_KEYCODE) as u16;
                let command = event.get_flags().contains(CGEventFlags::CGEventFlagCommand);
                on_key(key, matches!(kind, CGEventType::KeyDown), command);
                None
            },
        )?;
        let source = tap.mach_port.create_runloop_source(0)?;
        CFRunLoop::get_current().add_source(&source, unsafe { kCFRunLoopCommonModes });
        tap.enable();
        std::mem::forget(tap);
        Ok(())
    }

    /// Cmd+C on the owner's behalf, the counterpart of `send_copy`.
    pub fn send_copy() -> Result<(), ()> {
        let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState)?;
        for down in [true, false] {
            let event = CGEvent::new_keyboard_event(source.clone(), KVK_ANSI_C, down)?;
            event.set_flags(CGEventFlags::CGEventFlagCommand);
            event.post(CGEventTapLocation::HID);
        }
        Ok(())
    }
}

/// core/src/sys/hook.rs: RegisterHotKey becomes Carbon's RegisterEventHotKey through global-hotkey.
pub mod hotkeys {
    use global_hotkey::hotkey::{Code, HotKey, Modifiers};
    use global_hotkey::GlobalHotKeyManager;

    pub fn register_write() -> Result<GlobalHotKeyManager, String> {
        let manager = GlobalHotKeyManager::new().map_err(|e| e.to_string())?;
        manager
            .register(HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyW))
            .map_err(|e| e.to_string())?;
        Ok(manager)
    }
}

/// core/src/sys/shell.rs: start with the Mac (a login item, macOS 13+).
pub mod autostart {
    use objc2_service_management::SMAppService;

    pub fn set(on: bool) -> Result<(), String> {
        unsafe {
            let service = SMAppService::mainAppService();
            let result = if on { service.registerAndReturnError() } else { service.unregisterAndReturnError() };
            result.map_err(|e| e.localizedDescription().to_string())
        }
    }
}

/// core/src/net/http.rs: WinHTTP becomes reqwest's blocking client on the system TLS stack.
pub mod http {
    use std::io::Read;

    pub fn get(url: &str) -> Result<(u16, String), String> {
        let client = reqwest::blocking::Client::builder()
            .user_agent(concat!("DeepL-Rust/", "0.0.0"))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| e.to_string())?;
        let mut response = client.get(url).send().map_err(|e| e.to_string())?;
        let status = response.status().as_u16();
        let mut body = String::new();
        response.read_to_string(&mut body).map_err(|e| e.to_string())?;
        Ok((status, body))
    }
}
