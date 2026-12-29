# OmniCRT Native data format

OmniCRT Native reads and writes the same portable JSON files as legacy OmniCRT, plus `notes.json` and `tools.json`.
Unknown fields are preserved on load/save (`#[serde(flatten)]`).
Field names are camelCase.

Default location: `data/` next to `omnicrt-native.exe`.
The directory can be changed in **Data Source Settings**; the choice is stored in `config.json`.

## `config.json`

Written next to the executable (or the working directory during `cargo run`).
See `config.example.json`.

| Field | Type | Description |
|---|---|---|
| `dataDir` | string | Data directory. Relative paths resolve against the folder that contains `config.json`. |
| `theme` | string | `crt-green`, `amber`, `dark`, `dracula`, or `light`. |
| `fontSize` | number | Default terminal font size. |
| `sidebarCollapsed` | bool | Left sidebar visibility. |
| `quickButtonGroup` | string | Last selected quick-button group (`All`, `Cisco`, …). |
| `tftpBind` | string | TFTP listen address (default `0.0.0.0`). |
| `tftpPort` | number | TFTP UDP port (default `69`). |
| `tftpRoot` | string | TFTP root directory; empty uses `<dataDir>/tftp`. |
| `tftpAllowUpload` | bool | Allow TFTP WRQ uploads. |
| `tftpAllowDownload` | bool | Allow TFTP RRQ downloads. |
| `tftpOverwrite` | bool | Allow overwriting existing files on upload. |
| `logDir` | string | Custom log root; empty uses `<dataDir>/logs`. |
| `logMode` | string | `"clean"`, `"raw"`, or `"both"`. |
| `logTimestamps` | bool | Prefix log lines with timestamps. |
| `scrollbackLines` | number | Scrollback buffer lines (default `1500`, clamped `100`–`50000`). |
| `sidebarWidth` | number | Persisted left sidebar width (px). |
| `cmdBarHeight` | number | Persisted bottom Command Bar height (px). |
| `notesDockWidth` | number | Persisted right-docked Notes panel width (px). |
| `notesFontSize` | number | Persisted Notes content editor font size (pt, clamped `8`–`28`). |
| `aiBaseUrl` | string | AI endpoint base URL (OpenAI-compatible; `/chat/completions` is appended). Remote must be `https://`; `http://` only for localhost. |
| `aiModel` | string | AI model id, e.g. `glm-4.7-flash`, `deepseek-chat`, `qwen2.5:7b`. |
| `aiKeys` | object | Per-provider API keys keyed by `host:port`; each value is hex of the Windows DPAPI ciphertext (decryptable only by the same Windows user on the same PC). Pre-0.4.2 `aiKeyEnc` is migrated into this map automatically. |
| `aiDevice` | string | Target device/model used to constrain AI command syntax; empty = any vendor. |
| `aiDocked` | bool | Whether the AI panel opens docked on the right. |
| `aiMaxChars` | number | Max characters per AI request (default `2000`, clamped up to `8000`). |

## `sessions.json`

Array of session bookmarks. After every save the same array is also written to `sessions.backup.json`.

| Field | Type | Description |
|---|---|---|
| `id` | string | Stable unique id. |
| `name` | string | Display name. |
| `protocol` | string | `"ssh"`, `"telnet"`, or `"serial"`. |
| `group` | string | Optional group label. |
| `parentId` | string | Folder id, or empty for root. |
| `host` | string | Hostname or IP (SSH / Telnet). |
| `port` | number | TCP port (`22` SSH, `23` Telnet). |
| `username` | string | SSH username. |
| `password` | string | SSH password (stored as in the legacy client). |
| `authType` | string | `"password"` or `"key"`. |
| `privateKey` | string | Path to a private key, or PEM/OpenSSH key text. |
| `passphrase` | string | Optional key passphrase. |
| `serialPort` | string | COM port name, e.g. `COM3`. |
| `baudRate` | number | 110 … 921600. |
| `dataBits` | number | `7` or `8`. |
| `stopBits` | number | `1` or `2`. |
| `parity` | string | `none`, `even`, `odd`. |
| `flowControl` | string | `none`, `software`, `hardware`. |
| `encoding` | string | `utf-8`, `gbk`, `gb2312`, `big5`. |
| `terminalType` | string | TTYPE / PTY TERM, e.g. `xterm` or `vt100`. |
| `keepAliveInterval` | number | SSH keepalive seconds (`0` disables). |
| `antiIdleEnabled` | bool | Send `antiIdleString` while idle. |
| `antiIdleInterval` | number | Idle period in seconds. |
| `antiIdleString` | string | `NOP`, `NOOP`, `IAC NOP`, or empty is a protocol keepalive (Telnet `IAC NOP`, SSH keepalive, serial no-op). Any other value is unescaped (`\r`, `\n`, `\xNN`, `\0`) and sent as data. |
| `autoLog` | bool | Start logging on connect. |
| `logDirectory` | string | Custom log root; empty uses `<dataDir>/logs`. |
| `logMode` | string | `"raw"` or `"clean"`. |
| `logTimestampEnabled` | bool | Prefix log lines with `[YYYY-MM-DD HH:mm:ss.SSS]`. |
| `logTimestampFormat` | string | Legacy format string (informational). |
| `timestampEnabled` | bool | On-screen `[HH:mm:ss.SSS]` prefixes. |
| `theme` | string | Per-session theme id. |
| `fontSize` | number | Per-session font size. |
| `cursorStyle` | string | `block`, `underline`, or `bar`. |
| `cursorBlink` | bool | Cursor blink. |

## `folders.json`

| Field | Type | Description |
|---|---|---|
| `id` | string | Folder id. |
| `name` | string | Display name. |
| `parentId` | string | Parent folder id, or empty for root. |

## `buttons.json`

| Field | Type | Description |
|---|---|---|
| `id` | string | Button id. |
| `label` | string | Caption. |
| `action` | string | `"send"`, `"hex"`, or `"script"`. |
| `content` | string | Payload. `send` unescapes `\r` `\n` `\p` `\e` `\b` `\t` `\0` `\\` `\xNN`; `hex` parses hex bytes; `script` is runner source. |
| `color` | string | `#RRGGBB`. |
| `group` | string | Filter group (`Cisco`, `Huawei`, `Common`, …). |
| `description` | string | Optional note, stored with the button. |
| `sendEnter` | bool | When `action` is `send`, append a carriage return if the payload does not already end with one. |

## `notes.json`

Array of Command Notes entries. Export files use `{ "version": 1, "notes": [ ... ] }`; import accepts both the bundle wrapper and a raw JSON array.

| Field | Type | Description |
|---|---|---|
| `id` | string | Stable unique id. |
| `category` | string | Category name (`OLT`, `ONT`, `Switch`, or any custom category). |
| `title` | string | Short note title. |
| `content` | string | Multi-line command snippet or note body. |
| `tags` | string[] | Normalized, deduplicated tag list. |
| `updatedAt` | string | Last-updated timestamp string. |

## `tools.json`

Array of External Tools entries shown in the toolbar **Tools** dropdown menu.

| Field | Type | Description |
|---|---|---|
| `id` | string | Stable unique id. |
| `name` | string | Display name in the Tools menu. |
| `path` | string | Absolute path to executable, script, or document. |
| `args` | string | Optional command-line arguments passed on launch. |

## `ai-audit.log`

`<dataDir>/ai-audit.log` records every AI request (time, endpoint, model, mode, redaction count and the exact redacted text sent) plus the outcome. It rotates at 1 MB. Keys are never written.

## Logs

`<dataDir>/logs/YYYY-MM-DD/<session>_<HHmmss>.log`

or `<logDirectory>/YYYY-MM-DD/<session>_<HHmmss>.log` when `logDirectory` is set.