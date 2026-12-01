# Third-party notices

DeepL Rust is an unofficial client. It is not made, endorsed or supported by DeepL SE.
"DeepL" is a trademark of DeepL SE; it is used here only to say which service the app connects to.
Translations are made by the DeepL account of the person who signs in, through DeepL's official
MCP server (https://developers.deepl.com/docs/mcp).

| Component | Where | License |
|---|---|---|
| GPUI (`gpui-pre`, `gpui-pre-platform`, `gpui-pre-windows`) | crates.io; `vendor/gpui-pre-windows` is a modified copy, see `vendor/README.md` | Apache-2.0 |
| GPUI Kit (`gpui-kit`, `gpui-component`, `gpui-kit-assets`) | crates.io | Apache-2.0 |
| Lucide icons | `assets/icons/` (renamed copies) | ISC |
| Window button icons from GPUI Kit | `assets/icons/maximize.svg`, `minimize.svg`, `restore.svg` | Apache-2.0 |
| Application icon | `assets/deepl-rust.ico`, `assets/deepl-rust.png` | Rust-red recoloring of DeepL's icon (DeepL SE trademark) |
| Rust crates listed in `Cargo.lock` | crates.io | their own licenses (MIT and/or Apache-2.0 for the most part) |

The full texts of the licenses come with each crate's source; the Apache-2.0 text is in
`vendor/gpui-pre-windows/LICENSE-APACHE`.
