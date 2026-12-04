// HTTP: WinHTTP on Windows, reqwest on macOS; both export the same `Http`, `Response`, `Body`.
#[cfg(windows)]
pub mod http;
#[cfg(target_os = "macos")]
#[path = "http_reqwest.rs"]
pub mod http;
pub mod mcp;
pub mod oauth;
pub mod url;
