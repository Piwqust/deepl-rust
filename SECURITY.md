# Security Policy

## Local Data & Encryption

DeepL Rust stores its local state in `%LOCALAPPDATA%\DeepLRust`:

- `session.bin` (OAuth access/refresh tokens), `history.bin` (translation history), and `proxy.bin` (optional proxy password) are encrypted using **Windows DPAPI** (`CryptProtectData` with `CRYPTPROTECT_UI_FORBIDDEN`) tied to the current Windows user account.
- `client.json`, `settings.json`, and `tools.json` contain no credentials or user texts.
- `log.txt` records only timestamps, event names, character counts, and timings — never translated text, passwords, or OAuth tokens.
- Clipboard contents marked with Windows' standard privacy formats (`ExcludeClipboardContentFromMonitorProcessing` or `Clipboard Viewer Ignore`, used by password managers) are never read or sent.
- All network traffic to DeepL uses **HTTPS** via WinHTTP; plain HTTP is strictly rejected except for the loopback OAuth callback listener (`127.0.0.1`).

## Reporting a Vulnerability

If you discover a security issue (such as credential leakage, unsafe WinHTTP/URL handling, or DPAPI bypass), please **do not** open a public issue with exploit details. Instead, contact the repository maintainer privately via GitHub Security Advisories (`Security` → `Report a vulnerability`).
