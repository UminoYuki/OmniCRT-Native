# OmniCRT Native data format

OmniCRT Native reads and writes the same portable JSON files as legacy OmniCRT, plus `commands.json`, `onu-credentials.json`, `notes.json` and `tools.json`.
Unknown fields are preserved on load/save (`#[serde(flatten)]`), except in `onu-credentials.json`.
Field names are camelCase.

Default location: `data/` next to `omnicrt-native.exe`.
The directory can be changed in **Data Source Settings**; the choice is stored in `config.json`.

## `config.json`

Written next to the executable (or the working directory during `cargo run`).
See `config.example.json`.

| Field | Type | Description |
|---|---|---|
| `dataDir` | string | Data directory. Relative paths resolve against the folder that contains `config.json`. |
| `theme` | string | App-wide theme: `crt-green`, `amber`, `dark` (default), `dracula`, or `light`. Saved immediately when changed in the toolbar. |
| `language` | string | UI language preference: `"auto"` (default, follows Windows UI language — Chinese uses Simplified Chinese, otherwise English), `"zh"` (Simplified Chinese), or `"en"` (English). Switched live from **Menu → View → 语言 / Language**. |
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
| `sendBar` | object | Bottom command bar send options. `interval` (string, default `"0"`), `unit` (`"ms"` or `"s"`, default `"s"`), `ending` (`"cr"`, `"lf"`, `"crlf"` or `"none"`, default `"cr"`), `loopCount` (string, empty or 0 means infinite). The Loop and Send selected checkboxes are not saved and start unchecked. A config without `ending` is migrated once: old `cr`/`lf` become `ending` (both false becomes CR), and unit `ms` becomes `s` while keeping the number when the interval is at most 60. |
| `notesDockWidth` | number | Persisted right-docked Notes panel width (px). |
| `notesFontSize` | number | Persisted Notes content editor font size (pt, clamped `8`–`28`). |
| `aiBaseUrl` | string | AI endpoint base URL (OpenAI-compatible; `/chat/completions` is appended). Remote must be `https://`; `http://` only for localhost. |
| `aiModel` | string | AI model id, e.g. `glm-4.7-flash`, `deepseek-chat`, `qwen2.5:7b`. |
| `aiKeys` | object | Per-provider API keys keyed by `host:port`; each value is hex of the Windows DPAPI ciphertext (decryptable only by the same Windows user on the same PC). Pre-0.4.2 `aiKeyEnc` is migrated into this map automatically. |
| `aiDevice` | string | Target device/model used to constrain AI command syntax; empty = any vendor. |
| `aiDocked` | bool | Whether the AI panel opens docked on the right. |
| `aiRedactWords` | string[] | Custom AI redaction words (default `[]`), stored as plain text and replaced by `<KW_n>` before sending. Matching is case-insensitive. Words saved from the UI are deduplicated; ASCII words need at least 3 characters and other words at least 2. The editor keeps at most 64 characters per word and 200 words. |
| `onuPasswordVault` | bool | Automatically save and fill ONU credentials for same-subnet Telnet connections on ports 23 and 26 (default `true`). Disabling keeps saved records. |
| `appLog` | bool | Write the diagnostic logs under `<dataDir>/diag/` (default `true`). Toggled by **Menu → Tools → Diagnostic Log**. |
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
| `theme` | string | Ignored since v0.5.13; the app-wide `theme` in `config.json` is used. The field remains for compatibility, and saving a session in the session dialog writes the current app-wide theme into it. |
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

## `commands.json`

Commands and scripts in the sidebar **命令管理** section. Written whenever the command tree changes.

```json
{
  "version": 1,
  "items": [
    {
      "type": "folder",
      "id": "fld-example",
      "name": "OLT",
      "expanded": true,
      "children": [
        {
          "type": "command",
          "id": "cmd-example",
          "name": "Show version",
          "action": "send",
          "content": "display version\\r",
          "description": "Show device version"
        }
      ]
    }
  ]
}
```

| Field | Applies to | Description |
|---|---|---|
| `version` | file | Schema version, written as `1`. |
| `items` | file | Ordered root nodes. Folders and commands can be mixed. |
| `type` | all nodes | `"folder"` or `"command"`. |
| `id` | all nodes | Unique id; generated on load if empty or missing. |
| `name` | all nodes | Display name. The sidebar searches command and folder names. |
| `expanded` | folder | Whether the folder is expanded (default `true`). |
| `children` | folder | Nested folders and commands (default `[]`). |
| `action` | command | `"send"` (default) or `"script"`. |
| `content` | command | Command text or script source (default empty). `send` converts line breaks to CR, and applies the same escapes as quick buttons. No final CR is appended; end the content with `\r` or a line break to execute it. |
| `description` | command | Optional tooltip text (default empty). |

On load, a bare array of nodes is also accepted; the next save writes the object form. Command content is stored as plain text.

## `onu-credentials.json`

ONU password vault. Only `password` and `enablePassword` are encrypted.

| Field | Type | Description |
|---|---|---|
| `version` | number | Required. Must be `1`. |
| `records` | object[] | Required. Credential records. |
| `records[].mac` | string | Device MAC, normalized to uppercase colon-separated form. |
| `records[].port` | number | TCP port. `mac` + `port` is the record key. Automatic saving and filling only apply to Telnet ports 23 and 26. |
| `records[].username` | string | Login username, stored as plain text. |
| `records[].password` | string | Hex of a Windows DPAPI ciphertext. |
| `records[].enablePassword` | string | Optional encrypted enable password; omitted when absent. |
| `records[].note` | string | Optional note, stored as plain text; omitted when absent. |
| `records[].updated` | number | Last update time, Unix seconds. |
| `records[].autoLogin` | bool | Send the saved username and password automatically (default `true`). |
| `records[].autoEnable` | bool | Allow automatic enable and filling of the enable password (default `true`). |

Each encrypted value also contains the record's MAC, port and field name, so ciphertexts cannot be swapped between records or fields. Only the same Windows user on the same PC can decrypt them.
The file is written through `onu-credentials.json.tmp` and then renamed. Unlike the other data files, the vault rejects unknown fields. If the file is damaged or cannot be decrypted, the app leaves it unchanged.
Do not commit this file, its backups, or exported copies.

## ONU password import/export

**导出…** writes all records with **plaintext passwords** after a warning. The save dialog initially suggests `onu-passwords.csv`. To export JSON, change the file name to end in `.json` (for example `onu-passwords.json`); the extension determines the format. If the file name has no extension, it is added according to the selected file type.

- **CSV**: UTF-8 with BOM, CRLF line endings, header `mac,port,username,password,enablePassword,note,autoLogin,autoEnable`.
- **JSON**:

```json
{
  "format": "omnicrt-onu-passwords",
  "version": 1,
  "records": [
    {
      "mac": "02:00:00:00:00:01",
      "port": 23,
      "username": "example-user",
      "password": "example-password",
      "enablePassword": null,
      "note": "Example device",
      "autoLogin": true,
      "autoEnable": true
    }
  ]
}
```

| Column | Required | Description |
|---|---|---|
| `mac` | yes | Unicast MAC. Accepts colon, hyphen, Cisco dotted and compact 12-digit forms; the all-zero MAC is rejected. |
| `port` | yes in CSV | Integer `1`–`65535`. An empty or missing value defaults to `23`; use `23` or `26` for automatic filling. |
| `username` | yes | Non-empty login username; surrounding whitespace is trimmed on import. |
| `password` | yes | Non-empty plaintext login password. |
| `enablePassword` | no | Plaintext enable password. Exported as an empty CSV field or JSON `null` when absent. |
| `note` | no | Free text. Exported as an empty CSV field or JSON `null` when absent. |
| `autoLogin` | no | Boolean; CSV exports `true` / `false`. |
| `autoEnable` | no | Boolean; CSV exports `true` / `false`. |

Import detects JSON when the content starts with `{` or `[`, otherwise it reads CSV. It accepts the JSON object above or a bare JSON array; the encrypted `onu-credentials.json` cannot be imported directly. Files may be UTF-8 (with or without BOM), UTF-16 (with BOM), or GBK.

CSV columns may be in any order. Header matching ignores case, surrounding whitespace, spaces, underscores and hyphens; common aliases are accepted, including Chinese headers such as `MAC地址`, `端口`, `用户名`, `密码`, `二级密码`, `备注`, `自动登录` and `自动提权`. CSV import requires the `mac`, `port`, `username` and `password` columns; unknown columns are ignored.

`username`, `password` and `enablePassword` may each be at most 1024 UTF-8 bytes and must not contain control characters. Flags accept booleans, or `true`/`false`, `1`/`0`, `yes`/`no`, `on`/`off`, `是`/`否`, `开`/`关`. Invalid rows are skipped and reported (up to 10 issues shown).

Imported records are merged by MAC + port and never delete existing records. A changed imported record replaces the existing username, passwords and note, so an empty enable password or note clears that field. An empty or missing flag keeps the existing value, or defaults to `true` for a new record. After import the passwords are encrypted in the vault.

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

## Diagnostic logs (`diag/`)

Diagnostic logs are written under `<dataDir>/diag/` (enabled by default via `appLog`). A `<dataDir>/app.log` left by an unreleased build is neither written nor deleted. Files: `app.log` (startup, exit, config/data read and write errors, panics), `connection.log` (connect, disconnect, failures), `onu.log` (MAC lookup, auto login, vault), `usage.log` (feature usage), `tools.log` (TFTP, scripts, AI outcome, external tools, creds extraction). Each line is `YYYY-MM-DD HH:MM:SS.mmm [LEVEL] message` with CRLF line endings, using local time. Levels are `INFO`, `WARN` and `ERROR`.

It records startup (with the version) and exit, connection attempts, successes, failures and disconnect reasons (protocol, host, port), config/data/ONU vault load or save failures, panics, and ONU auto-login progress: MAC lookup result, whether a record exists and its auto-login / auto-enable toggles, recognized prompts and state transitions, the kind of auto-sent input (`username`, `password`, `enable`, `enable password`), save/update outcomes and stop reasons. If the login flow waits more than about 5 seconds, stops, or the connection drops mid-flow, the pending prompt line and a few preceding output lines are recorded.

Passwords and user-typed input are never written. On login/password lines everything after the colon is replaced by `<已隐去>`; known credentials and recently typed input are replaced by `***`; control characters are escaped and lines are truncated.

Each diagnostic file rotates at 1 MB and keeps two backups. When the data directory changes, the logs continue in the new directory's `diag/`. **Menu → Tools → Open Diagnostic Log Folder** opens `diag/`. **Menu → Tools → Export diagnostic logs…** exports selected logs to a zip.

## Logs

`<dataDir>/logs/YYYY-MM-DD/<session>_<HHmmss>.log`

or `<logDirectory>/YYYY-MM-DD/<session>_<HHmmss>.log` when `logDirectory` is set.