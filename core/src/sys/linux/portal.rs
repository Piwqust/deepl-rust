//! The XDG desktop portals the app uses: global shortcuts on Wayland, screenshots, and the file
//! dialogs. Each call blocks its thread until the desktop answers; the portal's own window asks
//! the owner where consent is needed.

use std::path::{Path, PathBuf};

use ashpd::desktop::file_chooser::{FileFilter, SelectedFiles};
use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
use ashpd::desktop::screenshot::Screenshot;

pub fn block_on<T>(future: impl std::future::Future<Output = T>) -> T {
    async_io::block_on(future)
}

/// A `file://` URI as a path: the portals answer with URIs.
pub fn path_of_uri(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(byte) = u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?, 16) {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    use std::os::unix::ffi::OsStringExt;
    Some(PathBuf::from(std::ffi::OsString::from_vec(out)))
}

/// A screenshot of an area the owner picks in the desktop's own screenshot tool. Returns the
/// picture file the portal wrote.
pub fn screenshot() -> Result<PathBuf, String> {
    block_on(async {
        let request = Screenshot::request().interactive(true).modal(true).send().await.map_err(|e| e.to_string())?;
        let shot = request.response().map_err(|e| e.to_string())?;
        path_of_uri(shot.uri().as_str()).ok_or_else(|| format!("screenshot: {}", shot.uri().as_str()))
    })
}

fn filter_of(label: &str, extensions: &[&str]) -> FileFilter {
    extensions.iter().fold(FileFilter::new(label), |filter, e| filter.glob(&format!("*.{e}")))
}

pub fn open_file(title: &str, label: &str, extensions: &[&str]) -> Result<Option<PathBuf>, String> {
    block_on(async {
        let request = SelectedFiles::open_file()
            .title(title)
            .modal(true)
            .multiple(false)
            .filter(filter_of(label, extensions))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        Ok(chosen(request.response()))
    })
}

pub fn open_folder(title: &str) -> Result<Option<PathBuf>, String> {
    block_on(async {
        let request = SelectedFiles::open_file()
            .title(title)
            .modal(true)
            .directory(true)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        Ok(chosen(request.response()))
    })
}

pub fn save_file(title: &str, suggested: &Path) -> Result<Option<PathBuf>, String> {
    let name = suggested.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let folder = suggested.parent().filter(|p| p.is_dir()).map(Path::to_path_buf);
    block_on(async {
        let mut builder = SelectedFiles::save_file().title(title).modal(true).current_name(name.as_str());
        if let Some(folder) = &folder {
            builder = builder.current_folder(folder).map_err(|e| e.to_string())?;
        }
        let request = builder.send().await.map_err(|e| e.to_string())?;
        Ok(chosen(request.response()))
    })
}

/// A cancelled dialog is an answer, not an error.
fn chosen(response: Result<SelectedFiles, ashpd::Error>) -> Option<PathBuf> {
    response.ok()?.uris().first().and_then(|u| path_of_uri(u.as_str()))
}

/// The shortcuts to bind: (id, description, trigger in the XDG format).
pub type Binding = (&'static str, String, String);

/// Binds the shortcuts through the GlobalShortcuts portal and calls `on_activated` with the id of
/// each one pressed, until the session ends. Returns an error if the portal is missing or refuses;
/// the desktop may bind other keys than the ones preferred, and says which in `on_bound`.
pub fn run_shortcuts(bindings: Vec<Binding>, on_bound: impl Fn(&str, &str), on_activated: impl Fn(&str)) -> Result<(), String> {
    use futures_lite::StreamExt;
    block_on(async {
        // Outside Flatpak the portal learns the app id only from the host registry (portal 1.19+),
        // and GlobalShortcuts refuses a session without one. Older portals lack the registry.
        if let Ok(id) = ashpd::AppID::try_from(crate::sys::shell::APP_ID) {
            let _ = ashpd::register_host_app(id).await;
        }
        let portal = GlobalShortcuts::new().await.map_err(|e| e.to_string())?;
        let session = portal.create_session(Default::default()).await.map_err(|e| e.to_string())?;
        let shortcuts: Vec<NewShortcut> = bindings
            .iter()
            .map(|(id, description, trigger)| NewShortcut::new(*id, description.as_str()).preferred_trigger(trigger.as_str()))
            .collect();
        let request = portal.bind_shortcuts(&session, &shortcuts, None, Default::default()).await.map_err(|e| e.to_string())?;
        let bound = request.response().map_err(|e| e.to_string())?;
        for shortcut in bound.shortcuts() {
            on_bound(shortcut.id(), shortcut.trigger_description());
        }
        let mut activated = portal.receive_activated().await.map_err(|e| e.to_string())?;
        while let Some(event) = activated.next().await {
            on_activated(event.shortcut_id());
        }
        let _ = session.close().await;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uri_to_path() {
        assert_eq!(path_of_uri("file:///tmp/Screenshot%20from%202026.png"), Some(PathBuf::from("/tmp/Screenshot from 2026.png")));
        assert_eq!(path_of_uri("file:///home/a/%D1%84.png"), Some(PathBuf::from("/home/a/ф.png")));
        assert_eq!(path_of_uri("https://example.com"), None);
    }
}
