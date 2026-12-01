//! Everything the windows draw from files, built into the exe: GPUI Kit's own icons and the
//! app's, which are Lucide icons (ISC) under the names the code uses (assets/icons/LICENSE).

use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString};

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        const ICONS: &[(&str, &[u8])] = &[
            $((concat!("app/", $name, ".svg"), include_bytes!(concat!("../../assets/icons/", $name, ".svg")))),*
        ];
    };
}

icons!(
    "alert", "app-edit", "check", "chevron-up", "chevron", "clear", "clock", "close", "copy", "download", "file",
    "folder", "globe", "history", "images", "info", "keyboard", "maximize", "menu", "minimize", "open", "pencil",
    "photo", "plus", "power", "replace", "restore", "retry", "scan", "search", "settings", "shield", "sparkle",
    "spell", "star-filled", "star", "swap", "translate", "trash", "upload", "user-circle", "user", "warning", "write",
    "mic", "bookmark", "bookmark-filled", "export", "refresh", "list",
);

pub const LOGO: &[u8] = include_bytes!("../../assets/deepl-rust.png");

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, data)) = ICONS.iter().find(|(name, _)| *name == path) {
            return Ok(Some(Cow::Borrowed(data)));
        }
        if path == "app/logo.png" {
            return Ok(Some(Cow::Borrowed(LOGO)));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut out = gpui_kit::assets::Assets.list(path)?;
        out.extend(ICONS.iter().filter(|(name, _)| name.starts_with(path)).map(|(name, _)| SharedString::from(*name)));
        Ok(out)
    }
}

/// The path of one of DeepL Rust's icons, as `Icon::path` takes it.
pub fn icon(name: &str) -> SharedString {
    SharedString::from(format!("app/{name}.svg"))
}

#[cfg(test)]
mod tests {
    // Named imports: GPUI's glob brings its own `test` macro, which shadows Rust's.
    use super::{Assets, ICONS};
    use gpui_kit::AssetSource;

    #[test]
    fn every_icon_is_served() {
        for (name, _) in ICONS {
            assert!(Assets.load(name).unwrap().is_some(), "{name}");
        }
        assert!(Assets.load("app/logo.png").unwrap().is_some());
    }
}
