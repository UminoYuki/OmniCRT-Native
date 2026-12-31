# OmniCRT Native · 极速原生终端

[English](README.md) | [简体中文](README.zh-CN.md) | [Changelog](CHANGELOG.md) | [中文使用说明 (Markdown)](docs/使用说明.md) | [中文使用说明 (Word)](docs/OmniCRT-Native使用说明.docx)

Lightweight, low-memory, pure-native Rust desktop terminal for network engineering.
Designed as a small-binary replacement for an Electron-based SecureCRT-style client.

**OmniCRT Native** is a Windows x64 desktop application (`x86_64-pc-windows-msvc`).
It is not a web app: no Electron, no WebView2, no browser engine, no Node.js.
The current version (`v0.5.13`) is shown in the top-left window title bar.

## Features

- **SSH2** via pure-Rust `russh` (password and RSA/Ed25519 key auth, optional passphrase, PTY resize, keepalive, legacy KEX/cipher/MAC for older gear). Key loading uses the `russh::keys` API, which is the in-crate successor of `russh-keys`.
- **Telnet** with RFC 854 IAC negotiation (`WILL`/`WONT`/`DO`/`DONT`, SGA, ECHO, TTYPE, NAWS)
- **Serial console** (COM ports, 110–921600 baud, 7/8 data bits, 1/2 stop bits, parity, flow control)
- VT100/ANSI emulator with 16 / 256 / 24-bit color, scrollback, mouse selection (auto-copy), right-click menu with **AI parse of the selection** (`Ctrl+Shift+A`), clipboard, full keyboard map
- Streaming **UTF-8 / GBK (CP936) / GB2312 / Big5** decoding so split CJK packets never corrupt
- Win32 + GDI window with embedded ComCtl32 v6 manifest and native dark controls/scrollbars. Terminal text uses `CreateFontW` (`Cascadia Mono`, then Consolas); controls use Microsoft YaHei UI. Per-monitor v2 DPI awareness keeps the window sharp on HiDPI displays.
- Session bookmarks compatible with legacy OmniCRT `data/` JSON (`sessions.json`, `folders.json`, `buttons.json`)
- Resizable multi-line **Command Bar** (`Enter` inserts newline, `Send` dispatches) with line interval (seconds by default), loop, line ending (CR / LF / CRLF / None), send selected, batch Send and automatic Send line by line, plus SecureCRT-style **Quick Buttons** (`\r`, `\n`, `\p` 1s non-blocking pause, `\e`, `\b`, `\t`, `\0`, `\\`, `\xNN`)
- **Unified sidebar & Command Manager** stored in `<dataDir>/commands.json`: sessions above, commands and scripts below. One search box (`Alt+Y`) filters both; double-click or press `Enter` to connect a session or send a command. The sidebar icons send, create commands, cut, copy, paste, delete and open properties for the selected entry.
- **ONU Password Manager (`Passwords`)**: for IPv4 Telnet devices on the same subnet (ports 23 and 26), saves credentials after a successful login, keyed by device MAC and port, and fills them in on later connections. Auto-login and auto-enable can be switched per record. Passwords are encrypted with Windows DPAPI in `<dataDir>/onu-credentials.json`; CSV and JSON import/export are supported (exports contain plaintext passwords).
- **Command Notes (`Notes`)** stored in `<dataDir>/notes.json`: modeless floating or right-side docked panel with draggable splitter, default + custom categories, multi-tag filtering & search, clipboard-only copy (never auto-sends to terminal), font zoom (`Ctrl + wheel`, `Ctrl + +/-`, `Ctrl + 0`, `A-`/`A+`), and JSON bulk import/export.
- **External Tools Launcher (`Tools`)** stored in `<dataDir>/tools.json`: pick any local executable/script via file dialog, launch with one click from a dark dropdown menu (with the tool's folder as working directory), or manage entries in a modeless manager window.
- **Built-in network tools & active toolbar indicators**: `TFTP`, `Creds`, `Notes`, `Tools`, and `AI` buttons highlight when open/running (matching `Log: ON`). Both **TFTP Server** (RFC 1350 + `blksize`/`tsize`/`timeout`) and **Telnet Creds** (`Fault diagnosis` parser) are modeless and minimizable. Minimizing TFTP, Creds, Tools, or a floating Notes or AI window hides it without losing its contents; its toolbar button stays highlighted and restores the window. Dialogs and the Creds window open centered on the main window.
- **AI Assistant (`AI`)**: search commands, parse device output, or ask freely through any OpenAI-compatible API (built-in presets for Zhipu GLM, Groq, Gemini, OpenRouter, SiliconFlow, local Ollama and DeepSeek). A device picker (or free-text model such as `Huawei S7700 V200R010`) keeps answers to that model's syntax. Only the input box is sent, after local redaction of IPs, MACs, serials, emails, secrets and account values (restored locally in the answer), a hard block on private keys, certificates, PuTTY key files and long blobs, and a send preview. Custom redaction words (for example customer or site names) replace user-defined text; the send preview also shows the receiving endpoint and where the data goes, and a safety notice explains the rules. Remote endpoints must be `https://`. API keys are DPAPI-encrypted per provider. Answers can be copied, filled into the Command Bar (never auto-sent) or saved as a note. The panel floats or docks right like Notes; settings collapse behind a one-line summary with a connection test.
- Dual-mode logger (`raw` / `clean` / `both`) under `<dataDir>/logs/YYYY-MM-DD/`, anti-idle, on-screen per-line `[HH:mm:ss.SSS]` arrival timestamps, five built-in app-wide themes, live Simplified Chinese / English UI switching (`Menu → View → 语言 / Language`, persisted in `config.json` as `language`), and built-in script runner (`send`, `waitFor`, `readUntil`, `sleep`, `log`).
- A disconnected or failed tab shows `[Disconnected — press Enter to reconnect]`. Enter reconnects that tab, including when focus is not already inside the terminal.

## Architecture and size

| | Electron OmniCRT-style client | OmniCRT Native |
|---|---|---|
| Runtime | Chromium + Node.js | Native Rust, Win32 + GDI |
| Typical idle RAM | 150–400 MB | Low-memory native Working Set (~5–20 MB) |
| Binary | 80–200 MB unpacked | ~2.85 MB (`x86_64-pc-windows-msvc` release `.exe`, v0.5.13) |
| SSH | Native addon or JS | `russh` with the `ring` backend (no OpenSSL, no aws-lc) |

Release profile: `opt-level = "z"`, fat LTO, one codegen unit, stripped symbols, `panic = "abort"`. SSH and Telnet share one lazily started Tokio thread (`net-io`). `scrollbackLines` in `config.json` defaults to 1500 and is clamped to 100–50000.

## Build (Windows x64)

Requirements: [Rust](https://rustup.rs/) stable, MSVC build tools.

```bat
cargo build --release
```

The binary is `target\release\omnicrt-native.exe`. Copy it next to a `data\` folder (created on first launch) for a portable layout.

Linux (library tests only; the window is Windows-only):

```bash
sudo apt-get install pkg-config libudev-dev
cargo test
```

## Data files

By default the client reads and writes a portable `data/` directory next to the executable (`sessions.json`, `folders.json`, `buttons.json`, `commands.json`, `onu-credentials.json`, `notes.json`, `tools.json`).
Use **Data** in the toolbar to change the directory; the path is stored in `config.json`.

See [docs/data-format.md](docs/data-format.md) for the exact JSON schema.

ONU password saving and autofill are controlled by `onuPasswordVault` (default `true`); AI custom redaction words are stored in plaintext in `aiRedactWords` (default `[]`). Keep the ONU vault and any password exports out of version control.

TFTP settings in `config.json`: `tftpBind` (default `0.0.0.0`), `tftpPort` (default `69`), `tftpRoot` (empty means `<dataDir>/tftp`), `tftpAllowUpload`, `tftpAllowDownload`, and `tftpOverwrite`. Open **TFTP** on the toolbar or **Menu → Tools → TFTP Server**. Binding port 69 on Windows can require the app to be allowed through the firewall; if the port is already taken, the dialog shows the bind error and stays stopped.

Per-module diagnostic logs under `<dataDir>/diag/` (`app.log`, `connection.log`, `onu.log`, `usage.log`, `tools.log`; on by default, `appLog` in `config.json`) record startup and exit, connections, load/save errors, crashes, ONU auto-login progress, feature usage and tool results, without passwords or typed input. Each file rotates at 1 MB and keeps two backups. **Menu → Tools → Open Diagnostic Log Folder** opens the folder, **Export diagnostic logs…** packs selected logs into a zip, and **Diagnostic Log** turns logging on or off.

Session logging is **Log** on the toolbar or **Menu → Session → Log...**. `logDir` (empty means `<dataDir>/logs`), `logMode` (`clean`, `raw`, or `both`), and `logTimestamps` are stored in `config.json`. `both` writes the readable log to the chosen file and the raw stream to `<file>.raw`.

## Script runner

```text
send show version\r
waitFor # 10
readUntil -- wait is also accepted as waitFor
sleep 0.5
log done
```

`waitFor` accepts one or more patterns and an optional timeout in seconds.
The Stop button cancels a running script.

## License

MIT