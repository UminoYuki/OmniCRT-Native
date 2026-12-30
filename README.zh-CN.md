# OmniCRT Native · 极速原生终端

[English](README.md) | [简体中文](README.zh-CN.md) | [更新日志](CHANGELOG.md) | [中文使用说明 (Markdown)](docs/使用说明.md) | [中文使用说明 (Word)](docs/OmniCRT-Native使用说明.docx)

面向网络工程与设备测试场景的轻量、低内存、纯原生 Rust 桌面终端客户端，定位为 Electron 版 SecureCRT 风格客户端的极小体积替代方案。

**OmniCRT Native** 是 Windows x64 原生桌面程序（`x86_64-pc-windows-msvc`），不包含 Electron、WebView2、浏览器内核或 Node.js。当前版本 `v0.5.12`，单文件可执行程序约 **2.76 MB**，免安装、开箱即用，左上角标题栏实时显示版本号。

## 核心特性

- **SSH2**：基于纯 Rust `russh`（`ring` 后端，无 OpenSSL 依赖），支持密码与 RSA/Ed25519 私钥认证（含口令）、PTY 自适应、保活及兼容老设备的传统加密套件。
- **Telnet**：标准 RFC 854 IAC 协商（`WILL`/`WONT`/`DO`/`DONT`、SGA、ECHO、TTYPE、NAWS）。
- **串口控制台（Serial / COM）**：支持 110–921600 波特率、7/8 数据位、1/2 停止位、校验位与流控。
- **终端仿真与编码**：VT100/ANSI（16/256/24 位真彩）、流式 **UTF-8 / GBK (CP936) / GB2312 / Big5** 解码不乱码、划选即复制、右键菜单（复制 / AI 解析选中内容 / 填入 AI 输入框，`Ctrl+Shift+A` 一键解析；无选中时右键直接粘贴）、历史滚动缓冲。
- **Win32 + GDI 原生界面**：内嵌 ComCtl32 v6 清单与原生深色控件/滚动条，高 DPI（Per-Monitor v2）清晰渲染，5 套全局内置主题，默认竖线光标（支持 `bar`/`block`/`underline`），断线后按 `Enter` 直接重连。
- **底部批量命令编辑区（Command Bar）**：多行批量命令粘贴与编辑，`Enter` 只换行不误发，点 `Send` 统一下发；支持拖动横向分隔条自由拉高/拉矮并自动记住高度。编辑区下方可设置间隔（默认秒）、循环及次数、行尾（CR / LF / CRLF / 不加）、发送所选；「发送」整批发送，「逐行发送」自动逐行发完，两者都支持循环和间隔。发送中启动它的按钮变为停止。命令框解析与快捷按钮相同的转义。间隔、单位、行尾和循环次数保存在 `config.json` 的 `sendBar`。
- **快捷按钮栏（Quick Buttons）**：SecureCRT 风格分组快捷按钮，`send` 模式支持 `\r`、`\n`、`\p`（后台停顿 1 秒不卡界面）、`\e`、`\b`、`\t`、`\0`、`\\`、`\xNN`。
- **统一侧栏与命令管理**：上方显示会话，下方显示「命令管理」（保存在 `<dataDir>/commands.json`），共用一个搜索框（`Alt+Y`）；双击或按 `Enter` 连接会话或发送命令，也可将命令发送到所有已连接会话。侧栏图标按钮支持发送命令 / 连接会话、新建命令、剪切、复制、粘贴、删除和打开属性。
- **ONU 密码管理（`Passwords`）**：对同一子网内的 IPv4 Telnet 设备（23 / 26 端口），首次登录成功后按设备 MAC + 端口保存凭据，再次连接时自动填充；每条记录可分别开关自动登录和自动提权。密码用 Windows DPAPI 加密保存在 `<dataDir>/onu-credentials.json`，支持 CSV / JSON 导入导出（导出文件含明文密码）。
- **命令笔记（Notes）**：独立可最小化窗口或一键吸附主窗口右侧停靠（支持拖动调整宽度），内置 OLT/ONT/Switch 及自定义分类、多标签与关键字筛选、仅复制剪贴板防误发、`Ctrl + 滚轮` / `A-`/`A+` 字体缩放与 JSON 批量导入导出（存储在 `data/notes.json`）。
- **外部工具启动器（Tools）**：手动浏览选择本机任意外部工具（如密码计算器、批处理脚本等），保存在 `data/tools.json`，点击工具栏 `Tools` 通过深色下拉菜单一键启动（自动切换至工具所在工作目录）。
- **AI 助手（AI）**：搜索命令、解析设备输出或自由提问，支持任意 OpenAI 兼容接口，内置智谱 GLM（免费）、Groq、Gemini、OpenRouter、硅基流动、Ollama 本机与 DeepSeek 预设；可选设备类型或手输具体型号（如 `华为 S7700 V200R010`），回答只给该型号语法。只发送输入框内容，发送前本地脱敏 IP/MAC/SN/邮箱/密码与账号并在回答中还原，私钥、证书、PuTTY 密钥文件与超长编码串直接拦截；可添加自定义脱敏词，弹窗预览实际发送内容、接收地址和数据去向，并提供「安全说明」；远程接口强制 https，API Key 按服务商 DPAPI 加密保存。回答可复制、填入命令框（不自动下发）或存为笔记；面板可浮动或像 Notes 一样右侧停靠，配置区折叠并带「测试连接」。
- **双模式会话日志与时间戳**：支持 `clean`（剥离 ANSI 控制符）、`raw`、`both` 三种日志模式（保存在 `<dataDir>/logs/YYYY-MM-DD/`），以及按行记录到达时刻的屏幕 `[HH:mm:ss.SSS]` 时间戳。
- **内置工具与工具栏状态指示**：顶部 `TFTP`、`Creds`、`Notes`、`Tools`、`AI` 五个按钮均支持打开态高亮（与 `Log: ON` 一致）：
  - **Creds（Telnet 密码提取器）**：非模态可最小化独立窗口，一键解析 `Fault diagnosis` 输出的 23/26 端口账号密码，支持整组或单字段复制。
  - **TFTP Server**：非模态可最小化窗口，内置 RFC 1350 + `blksize`/`tsize`/`timeout` 服务器，直接适配 BusyBox `tftp -pl` / `tftp -gr`。
  - **Script Runner**：支持 `send`、`waitFor`、`readUntil`、`sleep`、`log` 及内置模板。
  - 最小化 `TFTP`、`Creds`、`Tools` 或浮动的 `Notes`、`AI` 窗口会隐藏窗口并保留内容，工具栏按钮继续高亮，再次打开即可恢复；对话框和 `Creds` 窗口在主窗口中央打开。

## 架构与体量对比

| 项目 | Electron 类 SecureCRT 客户端 | OmniCRT Native |
|---|---|---|
| 运行时 | Chromium + Node.js | 纯原生 Rust + Win32 / GDI |
| 常规空闲内存 | 150–400 MB | 极低原生内存占用（约 5–20 MB） |
| 产物体积 | 80–200 MB（解压后） | 约 2.76 MB（`v0.5.12` MSVC Release 单文件 `.exe`） |
| SSH 实现 | 原生插件或 JS | `russh` + `ring`（无 OpenSSL / aws-lc） |

## 构建（Windows x64）

环境要求：[Rust](https://rustup.rs/) stable、MSVC 编译工具链。

```bat
cargo build --release
```

产物位于 `target\release\omnicrt-native.exe`。将其放到任意空目录双击运行，首次启动会自动生成便携式 `config.json` 与 `data\` 目录。

Linux 下可运行核心库单元测试（窗口层仅限 Windows）：

```bash
sudo apt-get install pkg-config libudev-dev
cargo test
```

## 数据与配置

界面支持简体中文 / English 实时切换（`Menu → 视图 / View → 语言 / Language`，默认跟随系统，保存在 `config.json` 的 `language`）。默认读写可执行文件同级的 `data\` 目录（含 `sessions.json`、`folders.json`、`buttons.json`、`commands.json`、`onu-credentials.json`、`notes.json`、`tools.json`），可通过工具栏 **Data** 自定义数据目录（路径保存在 `config.json`），兼容旧版 OmniCRT 的会话与按钮数据。详细字段见 [docs/data-format.md](docs/data-format.md)。诊断日志 `<dataDir>/diag/` (app.log, connection.log, onu.log, usage.log, tools.log) 默认开启（`config.json` 中的 `appLog`），记录启动与退出、连接情况、读写错误、崩溃和 ONU 自动登录过程，不记录密码和输入内容；达到 1 MB 时轮转，保留 `app.1.log` 和 `app.2.log`。`Menu → Tools → 打开诊断日志文件夹` 打开 diag 目录，`Menu → Tools → 记录诊断日志` 开启或关闭。

## 许可证

MIT