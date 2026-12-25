# OmniCRT Native · 极速原生终端

[English](README.md) | [简体中文](README.zh-CN.md) | [中文使用说明 (Markdown)](docs/使用说明.md) | [中文使用说明 (Word)](docs/OmniCRT-Native使用说明.docx)

Lightweight, low-memory, pure-native Rust desktop terminal for network engineering.
Designed as a small-binary replacement for an Electron-based SecureCRT-style client.

**OmniCRT Native** is a Windows x64 desktop application (`x86_64-pc-windows-msvc`).
It is not a web app: no Electron, no WebView2, no browser engine, no Node.js.

## Features

- **SSH2** via pure-Rust `russh` (password and RSA/Ed25519 key auth, optional passphrase, PTY resize, keepalive, legacy KEX/cipher/MAC for older gear). Key loading uses the `russh::keys` API, which is the in-crate successor of `russh-keys`.
- **Telnet** with RFC 854 IAC negotiation (`WILL`/`WONT`/`DO`/`DONT`, SGA, ECHO, TTYPE, NAWS)
- **Serial console** (COM ports, 110–921600 baud, 7/8 data bits, 1/2 stop bits, parity, flow control)
- VT100/ANSI emulator with 16 / 256 / 24-bit color, scrollback, mouse selection, clipboard, full keyboard map
- Streaming **UTF-8 / GBK (CP936) / GB2312 / Big5** decoding so split CJK packets never corrupt
- Win32 + GDI window. Terminal text uses `CreateFontW` (`Cascadia Mono`, then Consolas); controls use Microsoft YaHei UI. Glyphs come from the Windows font cache. The process does not load `.ttf` / `.ttc` files and does not create an OpenGL or Direct3D device. Per-monitor v2 DPI awareness keeps the window sharp on HiDPI displays.
- Session bookmarks compatible with legacy OmniCRT `data/` JSON (`sessions.json`, `folders.json`, `buttons.json`)
- Dual-mode logger (`raw` / `clean` ANSI stripper) under `<dataDir>/logs/YYYY-MM-DD/`
- Anti-idle, on-screen `[HH:mm:ss.SSS]` timestamps, five built-in themes, SecureCRT-style quick button bar
- Built-in script runner (`send`, `waitFor`, `readUntil`, `sleep`, `log`) with Cisco / Huawei / ping templates
- Built-in TFTP server (RFC 1350 plus `blksize` / `tsize` / `timeout`) for BusyBox `tftp -pl` uploads and `tftp -gr` downloads. Bind address, port, and root directory are stored in `config.json`. An empty `tftpRoot` uses `<dataDir>/tftp`.
- A disconnected or failed tab shows `[Disconnected — press Enter to reconnect]`. Enter reconnects that tab, including when focus is not already inside the terminal.

## Architecture and size

| | Electron OmniCRT-style client | OmniCRT Native |
|---|---|---|
| Runtime | Chromium + Node.js | Native Rust, Win32 + GDI |
| Typical idle RAM | 150–400 MB | Target under 30 MB Working Set on Windows. Confirm on the PC that will run it; this Linux build host cannot measure a Windows working set. |
| Binary | 80–200 MB unpacked | Measured 2.51 MiB (`x86_64-pc-windows-gnu` release `.exe`, 2,631,168 bytes) |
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

By default the client reads and writes a portable `data/` directory next to the executable.
Use **Data Source** in the toolbar to change the directory; the path is stored in `config.json`.

See [docs/data-format.md](docs/data-format.md) for the exact JSON schema.

TFTP settings in `config.json`: `tftpBind` (default `0.0.0.0`), `tftpPort` (default `69`), `tftpRoot` (empty means `<dataDir>/tftp`), `tftpAllowUpload`, `tftpAllowDownload`, and `tftpOverwrite`. Open **TFTP** on the toolbar or **Menu → Tools → TFTP Server**. Binding port 69 on Windows can require the app to be allowed through the firewall; if the port is already taken, the dialog shows the bind error and stays stopped.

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
