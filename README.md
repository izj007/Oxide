# Oxide

**A native, keyboard-first code editor built with Rust and GPUI.**
用 Rust + GPUI 写的原生轻量代码编辑器 —— 启动快、内存省、该有的都有。

[![CI](https://github.com/izj007/Oxide/actions/workflows/ci.yml/badge.svg)](https://github.com/izj007/Oxide/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-2024%20edition-orange.svg)](rust-toolchain.toml)

> 中文说明在前，English follows. / Chinese first, English below.

---

## 中文

### 这是什么

Oxide 不是又一个基于 Electron 的编辑器。整个界面由 GPUI（Zed 的 GPU 渲染 UI 框架）直接绘制，
渲染路径上没有 WebView、没有 JS。空载内存约 70 MB 量级，冷启动秒开，
但保留了现代编辑器该有的东西：多光标、LSP 补全、tree-sitter 高亮、真终端、插件系统。

设计取舍很明确：**优先 Windows 原生体验**（ConPTY 终端、资源管理器右键菜单、中文输入法），
不做"跨平台妥协后的半成品"。macOS / Linux 现在也能编译并出包（CI 三端构建），
但**终端与非 Windows 平台的部分系统集成还是占位实现**，日常用请优先选择 Windows 版本。

![Oxide 主界面](docs/images/screenshot-main.png)

三套主题随时切换（`Ctrl+Alt+K`）：

| Light | Dark | High Contrast |
|---|---|---|
| ![](docs/images/screenshot-main.png) | ![](docs/images/screenshot-dark.png) | ![](docs/images/screenshot-contrast.png) |

### 功能

**编辑**

- 多光标：`Alt/Ctrl+点击` 加光标、`Ctrl+D` 选中下一个出现、`Esc` 清空；输入/删除/缩进逐光标执行，复制剪切按光标各取一段
- 键盘选区与词级移动：`Shift+方向/Home/End` 扩选、`Ctrl/Alt+←→` 词移、`Ctrl/Alt+Backspace·Delete` 删词
- 括号自动闭合、闭合符跳越、空括号退格删两边、光标相邻时**高亮配对括号**、回车继承缩进并在 `{ ( [ :` 后多一级
- `Tab` 缩进选区、`Shift+Tab` 反缩进（不会像早期版本那样把选区删掉）
- 撤销/重做（50 步 + 32 MB 预算）、复制行、上下移行、注释切换
- 双击选词、三击选行、拖选、平滑滚动

**文件与工作区**

- 多标签 + 水平/垂直分屏（共享文档池），标签拖拽换位，可拖到另一个分屏
- 会话恢复：工作区、标签、**每个标签各自的光标与滚动位置**、分屏布局
- **未保存内容不丢**：`未命名-*.txt` 与有改动的文件每 2 秒写一份到配置目录的 `backup/`，
  下次启动自动恢复（带"已修改"标记，保存后缓存自动清掉）
- **关掉的标签不会再回来**：手工关闭标签即视为丢弃，对应的缓存当场删除——
  未命名标签不会一次比一次攒得多
- **Tab 缩进**：光标处插入一个缩进单元（写首行缩进直接按 Tab），`Shift+Tab` 反缩进当前行，
  选中多行时整体缩进/反缩进
- **自动换行**（默认开，视图 → 自动换行）：长行按字符列折行显示，CJK 按两列算；
  关掉换行时正文可横向滚动，行号槽固定在左侧不跟着跑
- **拖选自动滚动**：拖到视口上下边缘之外会持续滚动，能一次性选到屏幕外的内容
- 工作区文件 `.oxide-workspace`：把一套标签 + 光标 + 滚动存成文件，随时还原
- 最近打开（落盘 8 条，命令面板里直接搜）
- 自动编码与行尾检测（UTF-8/BOM/GB18030/GBK/UTF-16/Big5/Shift_JIS，无损切换）、`Ctrl+Shift+S` 另存为
- 外部修改检测：干净文档静默重载，有未保存改动时弹提示条让你选
- 大文件模式：> 32 MB 走 mmap 只读虚拟化视图，后台索引（1.5 GB / 2027 万行实测 761 ms）

**搜索与导航**

- 查找替换：正则 / 大小写 / 全词三个开关，行内高亮，结果面板（`F7`）
- 工作区全文搜索（尊重 `.gitignore`），结果可点跳转
- 命令面板（`Ctrl+K` / `Ctrl+Shift+P`）：内置命令 + 插件命令 + 最近文件统一一份列表
- `F1` 快捷键总览——直接从命令注册表生成，不会和实现脱节
- 行定位、匹配括号跳转、状态栏点行号直接跳行

**语义与语言**

- tree-sitter 语法高亮：Rust / TypeScript·TSX / JSON（整篇解析 + 版本缓存）
- LSP 客户端：诊断、**补全（`Ctrl+Space`）**、**跳转定义（`F12`）**，默认接 `rust-analyzer`
- Markdown：源码 / 分栏 / 纯预览三态，可导出独立 HTML

**二进制**

- 打开文件先嗅探前 8 KB：有 NUL 或控制字符占比过高直接进十六进制视图，不当文本硬解
- 十六进制编辑器：16 字节/行虚拟化、原位改写、多字节选择、`Insert` 插字节 / `Delete` 删字节、偏移跳转、文本与十六进制搜索
- **结构体模板**：写 `u16 magic` / `bytes[4] tag` / `@0x10 u8 flags` 就能按字段拆解，点字段跳到对应偏移

**终端**

- 真实 ConPTY，不是模拟：常驻 shell + `vte` 解析 + 自建屏幕网格（颜色、粗斜体、光标、回滚、alt screen）
- vim / top / ssh 都能正常跑；鼠标框选复制、`Ctrl+V` 粘贴、`Shift+PgUp/PgDn` 翻历史
- ⚠️ 终端后端目前**只有 Windows**（ConPTY）；macOS / Linux 的构建里终端是占位实现，其余功能正常

**Git**

- 状态面板、单文件 diff 弹窗（`+`/`-`/`@@` 着色）、单文件暂存与还原、分支列表与切换、暂存并提交

**插件**

- 两种运行时：
  - **QuickJS 沙箱**（rquickjs）：`plugin.json` + `index.js`，32 MB 堆 + 2 秒墙钟，无 `require`/`fetch`/文件系统
  - **外部进程**（`runtime: rust-ipc`）：任何语言写的 exe / bat，通过 stdio 单行 JSON 通信，超时即 kill
- 能力白名单（`selection.read` / `document.read` / `selection.write` / `clipboard.write` / `notify`），JS 与宿主两侧都校验；
  写操作只记录成操作队列，脚本正常返回后由宿主统一落实——脚本跑到一半崩掉不会留半个改动
- 从文件夹安装、卸载（二次确认）、改脚本自动热重载

**字体**

- 等宽字体按 `JetBrains Mono` → `Cascadia Mono` → `Consolas` → … → `monospace` 的顺序自动挑选
  实际存在的那一个；渲染、点击换算、IME 候选框三处共用同一结果
- 这一步不是装饰：字体缺失时如果静默退化成比例字体，字符就不是等宽格子，
  点哪儿光标都会跳到相邻字符，看起来像"位置偏了一个字"

**更新与分发**

- **自动更新**：启动 3 秒后查 GitHub Releases，发现新版本会在状态栏提示；设置 → 更新里可一键下载、
  替换当前 exe 并重启（替换前会把未保存内容和会话落盘）。exe 被占用（杀软/另一个实例）时自动重试，
  仍不行就先暂存，下次启动时自动完成替换
- **镜像支持**：设置里可填下载镜像前缀（如 `https://ghfast.top/`）与 API 代理地址，国内网络也能更新

**系统集成**

- 无系统标题栏的自绘窗口（四边四角拖拽缩放）
- 资源管理器右键菜单（文件 / 文件夹 / "打开方式"），只写 `HKCU`，**零管理员权限**；
  设置页「系统集成」里可开关，并会提示"注册项指向的还是不是当前这个 exe"
- 中文输入法（`EntityInputHandler`），组字中间态不进撤销栈

### 快速开始

前置：

- Rust stable（edition 2024，建议 1.85+）
- **Windows**：MSVC 工具链 + Windows SDK（`rc.exe` 用于编译图标资源）
- 可选：`rust-analyzer`（LSP 补全/诊断），放进 `PATH` 或用 `OXIDE_LSP` 指定路径

```bash
git clone git@github.com:izj007/Oxide.git
cd Oxide
cargo build --release -p oxide-desktop
./target/release/oxide.exe
```

首次启动会在配置目录生成 `oxide.toml`、示例插件 `plugins/hello-text` 与插件说明 `plugins/README.md`。

不想自己编译的话，直接到 [Releases](https://github.com/izj007/Oxide/releases) 下对应平台的绿色包
（Windows x64 / Linux x64 随 tag 发布；macOS arm64 由独立工作流在跑者可用时补进同一个 Release）。

```bash
cargo test --workspace          # 159 个单测
cargo fmt --all -- --check      # 格式检查
```

### 命令行自检

GUI 里点不出来的链路，这些入口能断言（输出同时写入 `%TEMP%\oxide-cli.log`）：

| 命令 | 作用 |
|---|---|
| `oxide.exe --pty-test "<cmd>"` | 无界面跑 ConPTY + VT 解析，打印屏幕文本 |
| `oxide.exe --plugin-test "<插件id>/<命令id>"` | 列插件与命令，执行一条并打印产物 |
| `oxide.exe --syntax-test "<文件>"` | 打印前 12 行的着色 token（确认走 tree-sitter 还是行内分词器） |
| `oxide.exe --self-type "<文本>"` | 把文本当真实按键派发，验证"按键 → PTY"链路 |
| `oxide.exe --run "<cmd>"` | 启动后直接在终端执行一条命令 |
| `oxide.exe --shell-test` | 打印右键菜单注册状态与指向 |
| `oxide.exe --update-test` | 查一次 GitHub 最新 Release，打印版本比较与挑中的安装包（网络不通也会打印原因） |
| `oxide.exe --apply-update` | 无界面执行更新：下载 → 解包 → 原地替换（不重启，下次启动即新版本），给脚本/排查用 |
| `oxide.exe --register-shell-menu` / `--unregister-shell-menu` | 无界面注册 / 移除右键菜单 |

### 快捷键（节选）

| 分类 | 快捷键 | 动作 |
|---|---|---|
| 文件 | `Ctrl+N` / `Ctrl+O` / `Ctrl+Shift+O` | 新建 / 打开文件 / 打开文件夹 |
| | `Ctrl+S` / `Ctrl+Shift+S` / `Ctrl+Alt+S` | 保存 / 另存为 / 保存全部 |
| 编辑 | `Ctrl+Z` / `Ctrl+Y` / `Ctrl+Shift+Z` | 撤销 / 重做 / 重做 |
| | `Ctrl+D` / `Ctrl+Shift+D` | 选中下一个出现 / 复制当前行 |
| | `Alt+Up` / `Alt+Down` | 上移 / 下移当前行 |
| 多光标 | `Alt/Ctrl+点击` / `Esc` | 加光标 / 清空多光标 |
| 导航 | `Ctrl+F` / `Ctrl+H` / `F3` / `Shift+F3` | 查找 / 替换 / 下一个 / 上一个 |
| | `Ctrl+Shift+F` / `F7` | 工作区搜索 / 结果面板 |
| | `Ctrl+G` / `Ctrl+M` / `Ctrl+Shift+B` | 行定位 / 标记 / 匹配括号 |
| LSP | `Ctrl+Space` / `F12` | 补全 / 跳转定义 |
| 标签 | `Ctrl+Tab` / `Ctrl+Shift+Tab` / `Ctrl+]` / `Ctrl+[` | 切换标签 |
| 视图 | `` Ctrl+` `` / `Ctrl+\` / `Ctrl+B` / `Ctrl+L` | 终端 / 分屏 / 侧栏 / AI 面板 |
| | `Alt+Z` / `F11` / `Ctrl+Alt+K` / `Ctrl+,` | 自动换行 / 专注 / 主题循环 / 设置 |
| 面板 | `Ctrl+K` 或 `Ctrl+Shift+P` | 命令面板 |
| 帮助 | `F1` | 快捷键总览 |

完整列表按 `F1` 看（从注册表生成，102 条命令）。

### 写一个插件

`plugins/hello-text/plugin.json`：

```json
{
  "id": "com.oxide.hello-text",
  "name": "文本工具",
  "version": "1.0.0",
  "runtime": "javascript",
  "main": "index.js",
  "capabilities": ["selection.read", "selection.write", "notify"]
}
```

`index.js`：

```js
light.registerCommand("upper", "选中文本转大写", function () {
  var text = light.getSelection();
  if (!text) { light.notify("先选中一段文字"); return; }
  light.replaceSelection(text.toUpperCase());
  light.notify("已转大写");
});
```

改完保存，2 秒内自动热重载；命令会出现在命令面板的「插件」分类里。
不想写 JS 就把插件做成任意可执行文件，`runtime` 写 `rust-ipc`，协议见 `plugins/README.md`。

### 项目结构

```text
Oxide/
├── apps/desktop/          # 窗口、布局、键位、IME、平台集成（GPUI）
│   └── src/ui/            # 标题栏 / 编辑区 / 侧栏 / 底部面板 / 弹窗 / 十六进制
├── crates/
│   ├── theme/             # Light / Dark / High Contrast 色板与语法配色
│   ├── editor-core/       # 文档模型、撤销栈、编辑原语、格式化、大文件、十六进制
│   ├── filesystem/        # 编码转换、原子写入、二进制嗅探
│   ├── search/            # 单文件查找替换 + 工作区扫描
│   ├── syntax/            # tree-sitter 接入 + 行内分词器
│   ├── markdown/          # CommonMark + GFM 解析
│   ├── terminal/          # ConPTY + vte + 屏幕网格
│   ├── ai-mcp/            # AI 模型网关、MCP 工具审批
│   ├── plugins/           # 插件宿主：清单校验、QuickJS 沙箱、外部进程、生命周期
│   └── lsp/               # JSON-RPC 客户端（Content-Length 帧）
├── plugins/               # 运行时插件目录（自带示例）
├── docs/TODO.md           # 模块完成度、决策记录、已知限制、待办
└── scripts/               # 图标生成、本地构建脚本
```

### 路线图

已经能日常用，但还不是 1.0。按优先级：

- [ ] macOS / Linux 的 PTY 后端（现在非 Windows 平台终端是占位实现）
- [ ] LSP 悬停 / 重命名 / 引用（补全与跳转已通）
- [ ] 绿色版打包（exe + assets + 示例插件打成 zip，解压即用）
- [ ] 十六进制模板进阶：数组循环、嵌套结构、按长度字段动态取值（目标是能解析 PE / ZIP）
- [ ] 大文件可编辑模式（现在 > 32 MB 只读）
- [ ] 插件在线市场（本地安装 / 卸载 / 热重载已完成，缺在线索引与签名校验）
- [ ] 真正意义上的 GUI 自动化测试（现在是源码级 lint + 6 个 CLI 自检）

详细状态、每一处取舍的理由、以及踩过的坑都在 [`docs/TODO.md`](docs/TODO.md)。

### 参与

欢迎 issue 和 PR。提交前请跑：

```bash
cargo fmt --all
cargo test --workspace
```

代码里大量注释是在解释"为什么这么写"（尤其是 ConPTY 句柄、`ScrollHandle` 负偏移、词边界语义这几处），
改之前建议先看 `docs/TODO.md` 的「踩过的坑」。

文档里的截图用 `python scripts/screenshot.py --title Oxide --out docs/images/xxx.png` 生成
（纯 Win32 GDI + zlib 手写 PNG，不需要 Pillow）。

### 许可

[MIT](LICENSE)。

---

## English

### What is Oxide

Oxide is not another Electron editor. The whole UI is drawn by **GPUI** (Zed's GPU-accelerated UI
framework) — no WebView, no JS in the render path. It idles around ~70 MB and opens instantly,
while still shipping what a modern editor needs: multi-cursor, LSP completion, tree-sitter
highlighting, a real terminal, and a plugin system.

The bias is deliberate: **first-class Windows** (ConPTY terminal, Explorer context menu, IME),
rather than a compromise that is mediocre everywhere. macOS and Linux now build and ship too
(the CI matrix produces artifacts for all three), but **the terminal and some OS integrations are
still stubs off Windows** — prefer the Windows build for daily use.

![Oxide main window](docs/images/screenshot-main.png)

Three themes, switchable with `Ctrl+Alt+K`:

| Light | Dark | High Contrast |
|---|---|---|
| ![](docs/images/screenshot-main.png) | ![](docs/images/screenshot-dark.png) | ![](docs/images/screenshot-contrast.png) |

### Features

**Editing**

- Multi-cursor: `Alt/Ctrl+Click` to add, `Ctrl+D` to select next occurrence, `Esc` to clear;
  every keystroke, delete and indent applies per cursor, copy/cut takes one slice per cursor
- Keyboard selection & word motion: `Shift+Arrows/Home/End`, `Ctrl/Alt+←→`, `Ctrl/Alt+Backspace·Delete`
- Bracket auto-close, skip-over, paired bracket **highlight** when the caret is adjacent,
  smart indent on Enter inside `{ ( [ :`
- `Tab` indents the selection, `Shift+Tab` outdents (no longer destroys the selection)
- Undo/redo with a 50-step + 32 MB budget, duplicate line, move line up/down, toggle comment
- Double-click word / triple-click line selection, smooth caret-follow scrolling

**Files & workspace**

- Tabs + horizontal/vertical split (shared document pool), drag to reorder, drag across splits
- Session restore: workspace, tabs, **per-tab cursor and scroll position**, split layout
- **Nothing unsaved is lost**: untitled buffers and dirty files are cached to `backup/` every two
  seconds and restored on next launch (still flagged as modified; the cache is dropped after saving)
- **Closing a tab is final**: the buffer's cache is deleted the moment you close it, so untitled
  tabs no longer pile up across restarts
- **Tab indents**: inserts one indent unit at the caret (Tab at line start is first-line indent);
  `Shift+Tab` outdents the current line, and a multi-line selection indents as a block
- **Word wrap** (on by default, View → Word Wrap): long lines fold at a column count, CJK counts as
  two; with wrap off the text scrolls horizontally and the gutter stays pinned
- **Drag auto-scroll**: dragging past the top/bottom edge keeps scrolling, so you can select well
  beyond the viewport
- Workspace files (`.oxide-workspace`): snapshot tabs + cursors + scroll into a file and restore later
- Recent files (8 entries, persisted), encoding/line-ending detection
  (UTF-8/BOM/GB18030/GBK/UTF-16/Big5/Shift_JIS), Save As
- External change detection: clean buffers reload silently, dirty ones show a banner and let you choose
- Large-file mode: > 32 MB opens an mmap-backed read-only virtual view with background indexing
  (1.5 GB / 20.27M lines indexed in 761 ms)

**Search & navigation**

- Find/replace with regex, case-sensitive and whole-word toggles, inline highlight, results panel (`F7`)
- Workspace-wide search honoring `.gitignore`
- Command palette (`Ctrl+K` / `Ctrl+Shift+P`) merging built-ins, plugin commands and recent files
- `F1` shortcut overview, generated straight from the command registry

**Language intelligence**

- tree-sitter highlighting for Rust / TypeScript·TSX / JSON (whole-document parse with version cache)
- LSP client: diagnostics, **completion (`Ctrl+Space`)**, **go-to-definition (`F12`)**; `rust-analyzer` by default
- Markdown: source / split / preview, export to standalone HTML

**Binary**

- Binary sniffing on open: NUL bytes or too many control characters route straight to the hex view
- Hex editor: virtualized 16 bytes/row, in-place overwrite, multi-byte selection, insert/delete byte,
  offset jump, text and hex search
- **Struct templates**: describe `u16 magic` / `bytes[4] tag` / `@0x10 u8 flags` and inspect fields

**Terminal**

- Real ConPTY (not a fake): persistent shell, `vte` parser, custom screen grid with colors,
  bold/italic, cursor, scrollback and alt screen. `vim`, `top` and `ssh` all work.
- ⚠️ The PTY backend is **Windows-only** for now; macOS/Linux builds carry a stub terminal.

**Git**

- Status panel, per-file diff viewer, stage / restore a single file, branch list and checkout

**Plugins**

- Two runtimes: **QuickJS sandbox** (`plugin.json` + `index.js`, 32 MB heap, 2 s wall clock,
  no `require`/`fetch`/filesystem) and **external process** (`runtime: rust-ipc`, any language,
  single-line JSON over stdio, killed on timeout)
- Capability allow-list checked on both the JS and host side; writes are queued as operations and
  applied only after the script returns cleanly
- Install from folder, uninstall with confirmation, hot reload on file change

**Fonts**

- The monospace family is resolved at startup (`JetBrains Mono` → `Cascadia Mono` → `Consolas` →
  … → `monospace`) and shared by rendering, click-to-caret mapping and the IME candidate box
- This matters: silently falling back to a proportional font makes character cells uneven, so the
  caret appears to jump to a neighbouring character wherever you click

**Updates**

- **Auto-update**: checks GitHub Releases shortly after launch and offers an update in the status bar;
  Settings → Updates downloads the archive, swaps the running binary and restarts (session and
  unsaved buffers are flushed first)
- **Mirror support**: configurable download prefix (e.g. `https://ghfast.top/`) and API base

### Quick start

Prerequisites: Rust stable (edition 2024), and on Windows an MSVC toolchain plus the Windows SDK
(for `rc.exe`). Optionally `rust-analyzer` on `PATH` (or point `OXIDE_LSP` at it) for LSP features.

```bash
git clone git@github.com:izj007/Oxide.git
cd Oxide
cargo build --release -p oxide-desktop
./target/release/oxide.exe
```

```bash
cargo test --workspace          # 159 unit tests
cargo fmt --all -- --check
```

Headless self-checks (`--pty-test`, `--plugin-test`, `--syntax-test`, `--self-type`, `--run`,
`--shell-test`) cover the paths you cannot click in a GUI; see the table in the Chinese section.

### Plugin example

```json
{ "id": "com.oxide.hello-text", "name": "Text tools", "version": "1.0.0",
  "runtime": "javascript", "main": "index.js",
  "capabilities": ["selection.read", "selection.write", "notify"] }
```

```js
light.registerCommand("upper", "Uppercase selection", function () {
  var text = light.getSelection();
  if (!text) { light.notify("Select some text first"); return; }
  light.replaceSelection(text.toUpperCase());
});
```

Save the file and it hot-reloads within two seconds; the command shows up under the "Plugins"
category in the palette. Non-JS plugins use `runtime: "rust-ipc"` — see `plugins/README.md` for the protocol.

### Roadmap

- [ ] PTY backend for macOS / Linux (terminal is a stub off Windows today)
- [ ] LSP hover / rename / references
- [ ] Portable zip distribution
- [ ] Struct-template loops, nesting and length-driven fields (PE / ZIP parsing)
- [ ] Editable mode for large files (read-only above 32 MB today)
- [ ] Online plugin marketplace (local install / uninstall / hot reload already work)
- [ ] Real GUI automation tests (currently source-level lints + 6 CLI self-checks)

### Contributing

Issues and PRs are welcome. Please run `cargo fmt --all` and `cargo test --workspace` before pushing.
Many comments explain *why* a thing is written that way (ConPTY handles, `ScrollHandle`'s negative
offsets, word-boundary semantics) — read them before refactoring.

### License

[MIT](LICENSE).
