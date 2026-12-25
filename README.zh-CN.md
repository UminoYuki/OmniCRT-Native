# OmniCRT Native · 极速原生终端

[English](README.md) | [简体中文](README.zh-CN.md) | [中文使用说明 (Markdown)](docs/使用说明.md) | [中文使用说明 (Word)](docs/OmniCRT-Native使用说明.docx)

面向网络工程与设备测试场景的轻量、低内存、纯原生 Rust 桌面终端客户端，定位为 Electron 版 SecureCRT 风格客户端的极小体积替代方案。

**OmniCRT Native** 是 Windows x64 原生桌面程序（`x86_64-pc-windows-msvc`），不包含 Electron、WebView2、浏览器内核或 Node.js。单文件可执行程序约 **2.38 MB**，免安装、开箱即用。

## 核心特性

- **SSH2**：基于纯 Rust `russh`（`ring` 后端，无 OpenSSL 依赖），支持密码与 RSA/Ed25519 私钥认证（含口令）、PTY 自适应、保活及兼容老设备的传统加密套件。
- **Telnet**：标准 RFC 854 IAC 协商（`WILL`/`WONT`/`DO`/`DONT`、SGA、ECHO、TTYPE、NAWS）。
- **串口控制台（Serial / COM）**：支持 110–921600 波特率、7/8 数据位、1/2 停止位、校验位与流控。
- **终端仿真与编码**：VT100/ANSI（16/256/24 位真彩）、流式 **UTF-8 / GBK (CP936) / GB2312 / Big5** 解码不乱码、划选即复制、右键智能复制/粘贴、历史滚动缓冲。
- **Win32 + GDI 原生界面**：高 DPI（Per-Monitor v2）清晰渲染，5 套内置主题，默认竖线光标（支持 `bar`/`block`/`underline`），断线后按 `Enter` 直接重连。
- **底部批量命令编辑区（Command Bar）**：多行批量命令粘贴与编辑，`Enter` 只换行不误发，点 `Send` 统一下发；支持拖动横向分隔条自由拉高/拉矮并自动记住高度。
- **快捷按钮栏（Quick Buttons）**：SecureCRT 风格分组快捷按钮，`send` 模式支持 `\r`、`\n`、`\p`（后台停顿 1 秒不卡界面）、`\e`、`\b`、`\t`、`\0`、`\\`、`\xNN`。
- **双模式会话日志与时间戳**：支持 `clean`（剥离 ANSI 控制符）、`raw`、`both` 三种日志模式（保存在 `<dataDir>/logs/YYYY-MM-DD/`），以及屏幕实时 `[HH:mm:ss.SSS]` 时间戳。
- **内置工具**：
  - **Creds（Telnet 密码提取器）**：非模态独立浮动窗口，一键解析 `Fault diagnosis` 输出的 23/26 端口账号密码，支持整组或单字段复制。
  - **TFTP Server**：内置 RFC 1350 + `blksize`/`tsize`/`timeout` 服务器，直接适配 BusyBox `tftp -pl` / `tftp -gr`。
  - **Script Runner**：支持 `send`、`waitFor`、`readUntil`、`sleep`、`log` 及内置模板。

## 架构与体量对比

| 指标 | Electron 方案 | OmniCRT Native |
| --- | --- | --- |
| 运行时 | Chromium + Node.js | 原生 Rust，Win32 + GDI |
| 空闲内存 | 150–400 MB | 目标低于 30 MB Working Set |
| 可执行体积 | 解压后 80–200 MB | 单文件约 2.38 MB（MSVC release） |
| SSH 实现 | 原生插件 / JS | `russh` + `ring` |

## 使用文档

- 详细操作指南（Markdown）：[docs/使用说明.md](docs/使用说明.md)
- 详细操作指南（Word，可直接发给同事）：[docs/OmniCRT-Native使用说明.docx](docs/OmniCRT-Native使用说明.docx)
- 数据文件 JSON 格式说明：[docs/data-format.md](docs/data-format.md)

## 编译方式（Windows x64）

环境要求：[Rust](https://rustup.rs/) stable + MSVC 构建工具。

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

默认读写可执行文件同级的 `data\` 目录，可通过工具栏 **Data** 自定义数据目录（路径保存在 `config.json`），兼容旧版 OmniCRT 的 `sessions.json`、`folders.json`、`buttons.json`。

## 许可证

MIT