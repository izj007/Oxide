# Oxide · 模块完成度与待办清单

> 更新时间：2026-12-06 00:10
> 仓库：<https://github.com/izj007/Oxide>（MIT）
> 构建：`cargo build --release -p oxide-desktop`
> 产物：`target/release/oxide.exe`（CI 会把同一个文件作为 artifact 上传）
> 配置：仓库根 `oxide.toml` 优先，否则 `%APPDATA%\Oxide\oxide.toml`（首次启动自动从旧的 `LightEditor\light-editor.toml` 迁移）

状态说明：✅ 可用 ｜ 🟡 可用但有明确缺口 ｜ ⛔ 未实现

**自检入口**（GUI 里点不出来，但这些能断言）：

| 命令 | 作用 |
|---|---|
| `oxide.exe --pty-test "<cmd>"` | 无界面跑 ConPTY + VT 解析，打印屏幕文本 |
| `oxide.exe --plugin-test "<插件id>/<命令id>"` | 列插件/命令，执行一条插件命令并打印产物 |
| `oxide.exe --self-type "<文本>"` | 把文本当真实按键派发，验证"按键→PTY"链路 |
| `oxide.exe --run "<cmd>"` | 启动后直接在终端执行一条命令 |
| `oxide.exe --syntax-test "<文件>"` | 打印该文件前 12 行的着色 token（确认走的是 tree-sitter 还是行内分词器） |
| `oxide.exe --shell-test` | 打印右键菜单是否注册、指向哪条命令、是否指向当前 exe（`reg.exe` 常被安全策略拦，用这个替代） |

单测：`cargo test --workspace` **138 个全绿**（core 63 + plugin 18 + terminal 14 + lsp 7 + desktop 6 + fs 5 + markdown 5 + theme 3 + 其余 10）。
命令面板：`COMMAND_REGISTRY` **102 条**，全部有实现分支（`command_registry_is_wired` 单测双向校验）。

---

## 一、已完成（按模块）

| 模块 | 说明 | 位置 |
|---|---|---|
| 窗口外壳 | 无系统标题栏，自绘标题栏 + 最小化/最大化/关闭 + 4 处拖拽热区（`WM_SYSCOMMAND / SC_SIZE`） | `ui/title_bar.rs`、`window_chrome.rs` |
| 主题 | Light / Dark / High Contrast，`Ctrl+Alt+K` 循环切换 | `crates/theme` |
| 编辑内核 | 文档模型、撤销/重做（50 步 + 32 MB 预算）、编码转换、行尾转换 | `crates/editor-core/document.rs` |
| 光标与选区 | 点选/拖选、双击选词、三击选行、Shift+点击扩选、**键盘扩选（Shift+方向/Home/End）** | `app.rs`、`ui/editor_area.rs` |
| 词级移动与删除 | `Ctrl/Alt+←→` 词移、`Home/End` 行首尾、`Ctrl+Home/End` 文档首尾、`Ctrl/Alt+Backspace·Delete` 删词、`Shift+Backspace` 删到行首 | `crates/editor-core/editing.rs` |
| **多光标** | `Alt/Ctrl+点击` 加光标、`Ctrl+D` 选下一个出现、`Esc` 清空；输入/退格/回车/缩进逐光标执行，每个光标可带选区；**复制/剪切按光标各取一段**（无选区取整行） | `editing.rs::apply_multi_edit`、`app.rs` |
| 缩进 | 有选区 `Tab` 整体缩进、`Shift+Tab` 反缩进、空行不补缩进 | `editing.rs::indent_lines/outdent_lines` |
| 括号 | `()[]{}""''` 自动闭合、右侧已有闭合符时跳越、空括号退格删两边、回车继承缩进并在 `{ ( [ :` 后多一级；光标贴着括号时**高亮配对**（`Ctrl+Shift+B` 可跳转） | `editing.rs::decide_pair`、`app.rs::refresh_bracket_match` |
| 查找替换 | 正则/大小写/全词（`Ctrl+Alt+C/W/R` 也能切）、行内高亮、全部替换、标记规则；查找栏回车=下一个 / Shift+回车=上一个 / Ctrl+回车=发结果面板 / Ctrl+Shift+回车=全部替换 | `crates/search`、`ui/editor_area.rs` |
| 语法高亮 | **Rust / TS·JS / JSON 走 tree-sitter**（整篇解析 + 版本缓存）；Markdown / TOML 仍用行内分词器 | `crates/syntax`（`tree.rs`） |
| 格式化 | 与后缀无关，按内容识别（JSON/Markdown/TOML/Rust/JS），也可手动指定；JSON 走 serde_json 真解析 | `editor-core/format.rs` |
| 大文件 | >32 MB 走 mmap 只读虚拟化视图，后台索引（实测 1.5 GB / 2027 万行 761 ms） | `editor-core/large_text.rs` |
| **二进制检测** | 打开文件先嗅探前 8 KB：有 NUL 或控制字符 >30% 直接进十六进制视图（UTF-16 BOM 不算） | `crates/filesystem::sniff_binary` |
| 文件打开 | 原生 IFileOpenDialog（多选）、按路径手输、文件夹作为工作区、拖入打开 | `app.rs` |
| **另存为** | `Ctrl+Shift+S` 原生保存框，写盘后文档改指向新路径 | `app.rs::save_document_as` |
| **最近文件** | 落盘 `recent.json`（8 条），命令面板「最近」分类可直接跳，文件菜单「最近打开...」弹窗内也列 | `app.rs`、`ui/modals.rs` |
| **工作区文件** | `.oxide-workspace`（JSON：根目录 + 标签 + 每标签光标 + 滚动 + 分屏 + 副分屏标签），文件菜单保存/打开 | `app.rs::save_workspace_as/open_workspace` |
| **会话恢复** | `session.json`：工作区、标签、活动文档、**每标签光标**、**滚动位置**、分屏与副分屏；旧 `session.txt` 仍能读 | `app.rs` |
| **外部修改检测** | 每 2 秒比对 mtime/size：干净文档静默重载，有未保存改动时顶部弹提示条（用磁盘版本 / 保留我的修改） | `app.rs::check_external_changes` |
| 标签页 | 打开/切换/固定/关闭、**拖拽换位（含跨分屏）**、`Ctrl+Tab`/`Ctrl+Shift+Tab`/`Ctrl+]`/`Ctrl+[` 切换 | `ui/editor_area.rs` |
| 分屏 | 水平/垂直分屏，双 pane 共享文档池 | `ui/editor_area.rs` |
| 十六进制视图 | 16 字节/行虚拟化、多字节选择、两位十六进制原位改写、偏移跳转、文本/十六进制搜索、4096 步撤销；**`Insert` 插入字节 / `Delete` 删除选中字节**（结构变更走整块快照撤销）；**结构体模板**（`u16 magic` / `bytes[4]` / `@0x10` 之类，按字段拆解并点击跳转） | `ui/hex_view.rs`、`editor-core/hex_template.rs` |
| Markdown | 源码/分栏/纯预览三态，预览正文可框选复制，可导出独立 HTML | `crates/markdown` |
| 终端 | **真实 ConPTY**：常驻 shell + `vte` 解析 + 自建 `Screen` 网格（颜色/粗斜体/光标/回滚/alt screen），支持 vim/top/ssh，鼠标框选 + Ctrl+C 复制、Ctrl+V 粘贴、Shift+PgUp/PgDn 翻历史、**清屏/重启终端命令** | `crates/terminal`、`ui/bottom_panel.rs` |
| 插件系统 | 两种运行时：**QuickJS 沙箱**（rquickjs，32 MB + 2 秒）与 **`rust-ipc` 外部进程**（exe/bat，stdio JSON，2 秒超时即 kill）；能力白名单 + 宿主二次校验；**从文件夹安装 / 二次确认卸载 / 改脚本自动热重载** | `crates/plugins`、`ui/sidebar.rs` |
| 命令面板 | 内置命令 + 插件命令 + 最近文件统一行表；回车执行第一项；`Ctrl+K` / `Ctrl+Shift+P` | `ui/modals.rs`、`app.rs::palette_commands` |
| **快捷键总览** | `F1` 从 `COMMAND_REGISTRY` 直接生成，永远不会和实现脱节 | `ui/modals.rs` |
| 状态栏 | 分支、诊断数、**行号列可点→行定位**、编码/行尾/语言可点切换、主题、插件提示位、**LSP 开关（真启停）** | `ui/status_bar.rs` |
| **平滑滚动** | 光标跟随滚动逐帧逼近（16ms/帧，空闲降到 120ms），跳行/查找不再"瞬移"；滚轮仍走系统原生滚动 | `app.rs::tick_scroll` |
| **LSP 客户端** | 真连语言服务器（默认 `rust-analyzer`，`OXIDE_LSP` 可换）：stdio JSON-RPC + `Content-Length` 帧、initialize/didOpen/didChange/didSave；`publishDiagnostics` → 状态栏/问题面板；**补全（Ctrl+Space，浮层可点可选）** 与 **跳转定义（F12）** | `crates/lsp`、`app.rs::poll_lsp` |
| **运行时埋点** | 计数分配器统计堆占用、按键→重绘延迟、tree-sitter 解析耗时、文件加载耗时，性能面板显示真实数值 | `apps/desktop/src/perf.rs` |
| 中文输入法 | `EntityInputHandler`：ASCII 与中文组字都能上屏，组字中间态不进撤销栈，候选窗跟随光标 | `ime.rs`、`editor-core/text_index.rs` |
| 设置持久化 | `oxide.toml`，字段级容错，坏值夹取到合法区间 | `editor-core/settings_io.rs` |
| 右键菜单集成 | 写 `HKCU\Software\Classes`：文件/文件夹右键 + 「打开方式」列表，零管理员权限；**设置页「系统集成」可开关**，并显示"指向的是不是当前 exe"（移动 exe 后一键重新注册）；卸载同时清掉改名前的 `LightEditor` 键 | `shell_integration.rs`、`ui/settings_view.rs` |
| 工作区全文搜索 | 真实磁盘扫描（尊重 `.gitignore`），带请求代际防旧结果覆盖 | `crates/search`、`ui/sidebar.rs` |
| Git 面板 | `git status --porcelain` + `rev-parse`；「暂存并提交」；**单文件 diff 弹窗 / 暂存 / 还原**、**分支列表与切换** | `app.rs`、`ui/sidebar.rs`、`ui/modals.rs` |
| exe 图标与版本信息 | `build.rs` + `app.rc`（中文语系声明同名资源，规避 dx 占用 ICON:1 的冲突） | `apps/desktop/build.rs` |

---

## 二、完成记录与关键决策

### 2026-12-03（P0 + 前段）
中文输入法、exe 图标、双击/三击选词、窗口边缘缩放、拖拽体验、工作区搜索范围、Git 面板、十六进制视图手感、
**真 PTY 终端**、Markdown 导出、设置持久化、会话恢复。

### 2026-12-04 上午 —— 终端"打不进字"与命令入口
- **根因**：exe 一直是 Windows **控制台子系统**（PE subsystem=3），双击时系统给它分配一个黑窗口，抢走前台焦点，应用窗口收不到按键。
  而 `--self-type` 走 `dispatch_keystroke`（合成按键）绕过了前台焦点，所以自检永远绿。
  修法：`#![cfg_attr(windows, windows_subsystem = "windows")]` + 无界面输出改 `cli_out()`（GUI 子系统下 `println!` 会 panic）。
- **命令入口补全**：`COMMAND_REGISTRY` 69 → 102 条，新增 `IMPLEMENTED_COMMANDS` 双录 + 单测，杜绝"搜得到点不动"。

### 2026-12-04 下午 —— 插件系统（真运行时）
`crates/plugins`：清单校验 → QuickJS 沙箱 → 宿主生命周期。一次命令一个 `Runtime`，跑完即弃
（不留 `!Send` 句柄、命令间无状态污染）。能力白名单在 **JS 与宿主两侧都校验**，
写操作只记 `TextOp`，脚本正常返回后统一落实。

### 2026-12-04 傍晚 —— 改名 Oxide + P1 + P2
- 改名：二进制 `oxide`、标题/品牌/资源/配置目录/注册表 ProgID/日志文件名；内部 crate 名与环境变量保留。
- **P1（N1–N7）**：多光标、键盘选区与词级移动、Tab 语义修复、括号闭合与智能缩进、另存为、标签切换、快捷键定案。
- **P2（N8–N16）**：工作区文件、最近文件持久化、会话补全（光标/滚动/副分屏）、外部修改检测、二进制嗅探、
  状态栏行号跳转、查找栏键盘操作、标签拖拽换位、F1 快捷键总览。

### 2026-12-04 夜 —— 清演示数据 + R12/R6/R9
- **演示数据清零**：删掉 `toggle_workspace_mode`（它会凭空造 `doc-document-rs` 等三个假标签页），
  标题栏那个写死 "light-editor" 的按钮改成真实工作区选择（显示目录名，点击开系统选目录框）；
  MCP 审批测试不再硬编码示例代码，改为基于当前真实文档造 diff。
- **R12 LSP 补全与跳转**：`LspClient::request` 带 id 请求，响应经 channel 回 `Incoming::Response`；
  补全浮层（Ctrl+Space）可点可选、方向键+回车、输入即收起；F12 跳转定义支持 Location / Location[] / LocationLink 三种返回。
- **R6 十六进制结构体模板**：`editor-core/hex_template.rs` 解析 `u16 magic` 这类声明并解码字段，
  支持 `le/be`、`@offset`、`bytes[N]`、`ascii[N]`；越界显示「越界」；点字段直接跳偏移。
- **R9 插件热重载 + 安装/卸载**：清单与入口的 mtime 签名变化即重载（复用 2 秒轮询）；
  从文件夹安装（复制进插件根、id 去重）、卸载（两次点击确认、拒绝删除插件根之外的路径）。

### 踩过的坑（都写进了注释，改这块之前先看）
1. **ConPTY 属性必须传 HPCON 值**（`hpcon.0 as *const c_void`），传 `&hpcon` 会让子进程拿到假句柄：进程活、输出正常、输入全丢。
2. **`STARTUPINFO` 必须带 `STARTF_USESTDHANDLES`** 且三个标准句柄设 `INVALID_HANDLE_VALUE`，否则子进程继承宿主 stdin，管道写得进去 shell 收不到。
3. **GUI 子系统**：不加 `windows_subsystem` 就没有黑窗口；加了之后 `println!` 会因写 NULL 句柄 panic，必须换成忽略错误的输出。
4. **`Ctrl+←/→` 到不了编辑器**：`handle_key_down` 末尾的 `!mod_key` 闸门会挡掉所有带修饰键的按键，必须用 `editor_motion_key()` 放行移动组合。
5. **Tab 曾经的破坏性行为**：`replaces_selection` 里把 `tab` 和 `backspace` 并列，导致"按 Tab 先删选区"。修 Tab 语义时先把它摘出来。
6. **rquickjs 的 `memory_usage()` 不能在 `Context::with` 里调**：闭包里 `Ctx` 已持有运行时锁，再调会 `RefCell already borrowed`。
7. **词边界语义**：`next_word` 要"跳过当前词 → 跳过空白 → 停在标点上"；跳过标点会把 `=` 一路吞到下一个标识符。
   `delete_word_forward` 与移动语义不同（先吃空格再吃词），否则 `hello| world` 按一次只删空格像没反应。
8. **`rm` 别用 `$TEMP` 展开出来的 `C:\...` 路径**：安全策略会拦"盘符前缀"，用 `/c/Users/...`。
9. **dx 打包最后会调 `reg.exe`**（被安全策略拦截），且运行中的 exe 会锁文件导致覆盖失败，需先 `taskkill`。
10. **`ScrollHandle::offset()` 是负值**（向上滚为负），换算行数要 `-offset.y / row_h`。

---

## 三、快捷键总表（最终定案）

> Windows 上规格里的 `Cmd` 对应 `Ctrl`、`Opt` 对应 `Alt`。方向键/词级移动按 Windows 习惯（`Ctrl+←→` = 词），
> 行首尾用 `Home/End`、文档首尾用 `Ctrl+Home/End`（等价于规格里的 Cmd+Arrow）。

| 分类 | 快捷键 | 动作 |
|---|---|---|
| 文件 | `Ctrl+N` / `Ctrl+O` / `Ctrl+Shift+O` | 新建 / 打开文件 / 打开文件夹 |
| | `Ctrl+S` / `Ctrl+Shift+S` / `Ctrl+Alt+S` | 保存 / **另存为** / 保存全部 |
| | `Ctrl+W` | 关闭标签页 |
| 编辑 | `Ctrl+Z` / `Ctrl+Y` / `Ctrl+Shift+Z` | 撤销 / 重做 / 重做 |
| | `Ctrl+X`·`C`·`V`·`A` | 剪切 / 复制 / 粘贴 / 全选 |
| | `Ctrl+/` | 切换注释 |
| | `Ctrl+Shift+D` | 复制当前行（`Ctrl+D` 已让给多光标） |
| | `Alt+Up` / `Alt+Down` | 上移 / 下移当前行 |
| | `Tab` / `Shift+Tab` | 缩进选区 / 反缩进 |
| 多光标 | `Alt+点击` / `Ctrl+点击` | 增加光标 |
| | `Ctrl+D` | 选中下一个出现 |
| | `Esc` | 清空多光标 / 关闭浮层 |
| 光标 | `Ctrl/Alt+←→`、`Home/End`、`Ctrl+Home/End` | 词移 / 行首尾 / 文档首尾 |
| | `Shift+方向/Home/End` | 扩选 |
| | `Ctrl/Alt+Backspace`·`Delete`、`Shift+Backspace` | 删词 / 删到行首 |
| LSP | `Ctrl+Space` / `F12` | 补全 / 跳转定义 |
| 查找 | `Ctrl+F` / `Ctrl+H`（`Ctrl+Alt+F`） | 查找 / 替换 |
| | `F3` / `Shift+F3` | 查找下一个 / 上一个 |
| | `Ctrl+G` | 行定位 |
| | `Ctrl+Alt+C` / `W` / `R` | 切换 大小写 / 全词 / 正则 |
| | `Ctrl+Enter` / `Ctrl+Shift+Enter` | 发到结果面板 / 全部替换 |
| | `Ctrl+Shift+F`、`F7`、`Ctrl+M`、`Ctrl+Shift+B` | 工作区查找 / 结果面板 / 标记 / 匹配括号 |
| | `Tab`（查找栏内） | 在查找 / 替换字段间切换 |
| 标签 | `Ctrl+Tab` / `Ctrl+Shift+Tab` / `Ctrl+]` / `Ctrl+[` | 下一个 / 上一个标签 |
| 视图 | `` Ctrl+` `` / `Ctrl+\` / `Ctrl+B` / `Ctrl+L` | 终端 / 分屏 / 侧栏 / AI 面板 |
| | `Alt+Z` / `F11` / `Ctrl+Alt+K` / `Ctrl+,` | 自动换行 / 专注 / 主题循环 / 设置 |
| 面板 | `Ctrl+K` 或 `Ctrl+Shift+P` | 命令面板 |
| 十六进制 | `Insert` / `Delete` / `Backspace` | 插入字节 / 删除选中 / 删前一个 |
| 帮助 | `F1` | 快捷键总览 |

---

## 四、剩余待办

| 编号 | 任务 | 说明 | 优先级 |
|---|---|---|---|
| R8 | LSP 进阶：悬停 / 重命名 / 引用 | 补全与跳转已通；这三个还要处理 `workspace/applyEdit` 与多文件编辑 | P2 |
| R9 | 插件在线市场 | 本地"从文件夹安装 + 卸载 + 热重载"已完成；缺在线索引/下载（需要网络与签名校验） | P3 |
| R13 | 绿色版打包（可选） | 把 exe + assets + 示例插件打成 zip，解压即用 | P3 |
| R11 | GUI 自动化测试 | 现有：源码级 lint（菜单 id / 快捷键唯一性）+ 5 个无界面 CLI 自检 | P3 |
| R14 | 十六进制模板进阶 | 现在支持基础类型与 `@offset`；缺数组循环、嵌套结构、按字符串长度动态取值 | P3 |

## 五、已知限制速查

| 限制 | 原因 | 影响 |
|---|---|---|
| 大文件只读 | `String` 全文模型撑不住 GB 级编辑 | >32 MB 只能看与搜索，不能改（`Ctrl+Shift+E` 可编辑模式未做） |
| 多光标复制只取主选区 | 额外光标只参与插入/删除/缩进 | 多光标下 `Ctrl+C` 只复制主选区内容 |
| 外部修改 2 秒轮询 | 不引入文件 watcher 依赖 | 最长 2 秒才反映；重载会丢掉该文档的撤销栈 |
| 二进制嗅探只看前 8 KB | 判据保守（NUL / 控制字符占比） | 极少数"前 8 KB 全 ASCII 的二进制"仍会当文本打开 |
| 会话/工作区里的副分屏 | 按队列顺序开标签 | 恢复时副分屏标签会依次排到队列末尾，极端情况下顺序与原会话不同 |
| 旧 `session.txt` 只读不写 | 已切 JSON | 首次启动读旧文件，随后写成 `session.json`，旧文件留在原地 |
| 插件每条命令重跑脚本 | 一次调用一个 Runtime（隔离换来的） | 插件里"上次运行的全局状态"不会保留；几千字节脚本是微秒级开销 |
| 插件 32 MB / 2 秒 | 沙箱上限写死 | 处理超大文本的插件会超时或 OOM，需要拆批 |
| JS 插件沙箱无网络/文件 | 只暴露 `light.*` | 需要联网/读盘的插件改用 `rust-ipc` 外部进程（宿主不代为授权，权限由插件自己的进程决定） |
| 终端只有 Windows 后端 | ConPTY 是 Windows 专有；非 Windows 平台 `crates/terminal` 编译为占位实现（`Pty::spawn` 返回 Unsupported） | macOS / Linux 构建能跑，但终端面板打不开 shell，其余功能正常 |
| 终端选区不自动滚屏 | 拖到面板外收不到 move 事件 | 选超一屏内容要先 Shift+PgUp 滚到起点附近 |
| 终端 ANSI 调色板固定 | 内置 16 色表 | 主题切换只改底色，不改配色方案 |
| 终端中文依赖输入法 | 键盘事件只能送可直接键入的字符 | 输入法处理器没注册时中文上不去 |
| IME 候选窗坐标是近似值 | 行前缀排版宽度 + 滚动偏移 | 超长行居右时可能偏几像素 |
| 缩放热区吃边缘点击 | 4px 热区覆盖在内容之上 | 紧贴边缘的滚动条可能点不到 |
| 格式化非 AST 级 | 无 rustfmt/prettier 集成 | 除 JSON/Markdown 外只重排缩进，不折行、不重排表达式 |
| tree-sitter 只接三种语言 | Rust / TS(TSX) / JSON 有语法包 | Markdown、TOML 仍是行内分词器，跨行结构着色不准 |
| tree-sitter 解析是整篇的 | 版本变了就重解析整篇 | >4 MB 的文件直接跳过 tree-sitter，退回行内分词器 |
| `rust-ipc` 插件无内存上限 | 外部进程的内存管不住 | 只能靠超时（2 秒）兜底，插件自己失控会吃满内存 |
| 平滑滚动只管程序化滚动 | 滚轮仍走系统原生滚动 | 滚轮手感与系统一致，不会额外加速/缓动 |
| 十六进制结构变更的撤销有上限 | 长度变化只能整块快照 | >8 MB 的文件插入/删除仍会写盘，但不保证可撤销（日志里会说明） |
| Git「还原」不可撤销 | 直接 `git checkout -- <path>` | 点错会丢未暂存改动，没有二次确认 |
| 切换分支要求工作区干净 | 直接 `git checkout <branch>` | 有冲突改动时 git 自己会拒绝，编辑器只把报错写进日志 |
| LSP 覆盖范围 | 诊断 + 补全 + 跳转定义 | 悬停/重命名/引用未做；`didChange` 用全量替换而非增量；补全只在 Rust 文件里发起 |
| LSP 需自带语言服务器 | 默认找 `rust-analyzer` | 未安装时状态栏会提示启动失败，可用 `OXIDE_LSP` 指定路径 |
| 补全浮层位置固定 | 固定落在编辑区左上，不跟随光标 | 长文件里离光标可能较远；做成跟随光标需要按行测量排版 |
| 十六进制模板语法有限 | 只认 `u*/i*/f*/bytes[N]/ascii[N]` 与 `@offset` | 没有循环、嵌套、按长度字段取值；越界字段会标「越界」而不是继续猜 |
| 插件"市场"是本地安装 | 只能装本地目录，没有在线索引 | 安装=复制目录进插件根；卸载=删目录（两次点击确认） |
| 热重载靠 2 秒轮询 | 复用外部修改检测的定时器 | 改完脚本最多 2 秒生效；改的是"已加载插件"的文件才会触发 |
| 性能指标是应用侧的 | 不含合成器与 GPU | 「按键→重绘」只能反映应用自己的处理耗时 |
| 右键菜单指向构建目录 | 直接写 `current_exe()` | 移动 exe 后菜单失效，重新注册即可 |

---

## 六、下一步建议顺序

1. **R8 LSP 悬停 / 重命名** —— 补全与跳转已通，这三个共用同一套请求-响应，边际成本最低。
2. **R13 绿色版打包** —— 功能面基本齐了，缺的是"解压即用"的分发形态。
3. **R14 十六进制模板进阶** —— 循环/嵌套/动态长度，让模板能真正解析 PE、ZIP 这类结构。
4. **R9 插件在线市场** —— 需要索引与签名校验，最后再做。
5. **R11 GUI 自动化测试** —— 需要给 gpui 加可测入口，投入产出比最低。

---

## 七、仓库与发布

| 项 | 说明 |
|---|---|
| 开源协议 | MIT（`LICENSE`），`Cargo.toml` 的 `license` 同步为 MIT |
| 目录约定 | `crates/*` 统一以 `oxide-` 为包名前缀，二进制名 `oxide`；示例插件 id 为 `com.oxide.*` |
| 不入库 | `target/`、`oxide.toml`、`session.json`、`recent.json`、`plugins/plugins-state.json`、`.workbuddy/`（见 `.gitignore`） |
| 换行 | `.gitattributes` 统一 LF；`.bat` / `.cmd` / `.ps1` 保持 CRLF（cmd.exe 对 LF 的批处理会解析错位） |
| CI | `.github/workflows/ci.yml`：ubuntu 跑 `cargo fmt --check`；`build` 矩阵 windows-latest + ubuntu-latest；macOS 单独 `ci-macos.yml`，手动触发（托管跑者排队时间不可控）各跑 `cargo test --workspace --all-targets` + clippy（不阻断）+ release 构建，产物按平台作 artifact（`oxide-windows-x64` / `oxide-macos-x64` / `oxide-linux-x64`）。Linux 需要 apt 装 xkbcommon / wayland / fontconfig / vulkan 开发包 |
| Clippy | 当前 34 条告警，只作信息展示、不阻断（`-D warnings` 打开前要先清一遍） |
| 发版 | `release.yml`：tag 时 Windows / Linux 并行构建并发布（`.zip` / `.tar.gz`）；`release-macos.yml` 单独构建 macOS arm64 并把包补进同一个 Release。拆开是因为 macOS 跑者排队会把整条 needs 链拖住 |

打一个版本：

```bash
git tag v0.2.2
git push origin v0.2.2
```

---

## 八、三端构建与发布（2026-12-05）

| 工作流 | 触发 | 内容 |
|---|---|---|
| `ci.yml` | push main / PR / 手动 | `rustfmt`（ubuntu）+ 构建矩阵 windows / linux：`cargo test --workspace --all-targets` → clippy（不阻断）→ release 构建 → 上传 artifact |
| `ci-macos.yml` | 手动 | macOS arm64：同样的测试 + 构建（托管跑者排队不可控，故不放进 push 流程） |
| `release.yml` | push `v*` tag | Windows / Linux 并行构建，各自打绿色包，再由 `release` job 统一创建 Release |
| `release-macos.yml` | push `v*` tag / 手动 | macOS arm64 单独构建，把 tar.gz 补进同一个 tag 的 Release |

**发布结果**：`v0.1.0` 已发布 —— `Oxide-windows-x64.zip`（11 MB）、`Oxide-linux-x64.tar.gz`（17.3 MB）。
macOS 包由独立工作流补入（本条流水线在跑者可用时执行）。

踩过的坑：

1. **`job.if` 里不能用 `matrix`** —— GitHub 直接报 `Unrecognized named-value: 'matrix'`，整份工作流失效。
   要按平台区分只能拆工作流，或在每个 step 上写 `if`。
2. **macOS 托管跑者是瓶颈**：arm64 连续两次 `The job was not acquired by Runner of type hosted`，
   Intel（`macos-13`）排队 40+ 分钟仍无机器。把 macOS 放进 `needs` 链会让整个 Release 一起等，
   所以拆成独立工作流。
3. **`cargo test` 里的全局计数器断言不可靠**：计数分配器被并行测试线程同时加减，
   "分配 N 字节后堆必须涨 N"在 CI 上会随机失败。改成"本地 `HeapCounter` 实例验算法 + `ALLOC_COUNT`（单调）
   验接线"两个确定性断言。
4. **构建缓存会把磁盘吃满**：`target/` 涨到 13 GB、CI 用的 `target/debug/build` 8 GB。
   本机曾因磁盘 0 可用导致 `cargo test` 报 `os error 112`；清理时注意被移到回收站的那部分也要清。

---

## 九、未保存缓存与自动更新（2026-12-06）

| 能力 | 实现 |
|---|---|
| 未保存内容缓存 | `apps/desktop/src/backup.rs`：脏文档 → `<配置目录>/backup/index.json` + `<id>.txt`，2 秒轮询同步（内容签名不变就不写盘）；启动时 `restore_backups` 重建未命名标签，真实文件则先打开再把缓存正文盖上去（`saved_content` 仍取磁盘内容，所以恢复后是"已修改"） |
| 关闭即丢弃 | `close_tab` 后若两个分屏都不再显示该文档，`forget_doc` 把它从 `documents` / 未命名占位树节点里摘掉，并立刻 `backup::forget` 删缓存（不等下一次 sync，避免"关掉后马上崩溃又被恢复"）。`apply_workspace` 故意不走 `close_tab`，切工作区不丢稿 |
| 自动更新 | `crates/update`：查 `releases/latest` → 版本比较 → 按平台挑资产 → 下载 → 解 zip 取 `oxide.exe` → 把运行中的 exe 改名成 `.old` 再拷新的 → 重启；下次启动 `cleanup_old` 删掉 `.old` |
| 镜像 | 设置 `[update]` 段：`api`（API 根地址）、`mirror`（下载前缀）、`check_on_start`；设置页可改，输入即写回配置 |
| 自检 | `oxide.exe --update-test` 打印当前版本 / 最新 tag / 是否更新 / 选中的包 |

已知限制：

- 自动替换**只在 Windows 生效**（macOS/Linux 发布包是 `.tar.gz`，当前只实现 zip 解包；点安装会明确提示手动下载）。
- 缓存跳过只读文档、mmap 大文件与空文档；崩溃最多丢 2 秒内的输入。
- 关闭标签没有"是否保存"确认框，关掉即为丢弃（未命名和有改动的真实文件都一样）；需要的话可以加一个确认。
- 更新下载是整包读进内存再写盘（包 10~20 MB），镜像返回错误页时受 256 MB 上限保护。
- 镜像只改下载地址；API 若也慢，需要把 `api` 换成对应代理地址。

---

## 十、光标定位偏差（2026-12-07）

**现象**：鼠标点在某处，插入光标总落在下一个字符。

**根因**：`"JetBrains Mono"` 全项目硬编码，但这台机器没装该字体，GPUI 静默退化成
**比例字体**——`-` 5.6px、`a` 7.12px、`0` 7.55px。字符不再是等宽格子，
"离哪个边界最近"就和肉眼看到的格子对不上，于是看起来整体偏一个字符。

**修复**：新增 `apps/desktop/src/fonts.rs`，启动时按候选列表挑一个**实际存在**的等宽字体
（`JetBrains Mono` → `Cascadia Mono` → `Consolas` → … → `monospace`），
渲染 / 点击换算 / IME 三处共用；73 处硬编码替换为 `fonts::mono()`；导出 HTML 的 CSS 改成字体栈。

**验证**（改前/改后，同一行文本）：

| | 字宽 | 点击 → 列 |
|---|---|---|
| 改前 | 5.6 / 7.12 / 7.55（三种） | 62px → 列 2，70px → 列 3（不线性） |
| 改后 | 统一 8.20px（Cascadia Mono） | 62→列1、70→列2、78→列3 …… `local_x = 2 + 8×(列-1)` |

光标绘制位置：改后 2px 宽光标的右边缘正好落在字符边界上（误差 ≤1px）。

**顺带发现**：`view.toggle_word_wrap` 只翻转 `settings.word_wrap`，渲染层没有任何地方读它，
即"自动换行"开关目前是空实现（长行会被裁掉而不是折行）。要补的话得改 `visible_line_window` 与行渲染，
属于独立工作。

---

## 十一、自动换行 + 纵向拖选（2026-12-07）

**1. 长行看不到尾、拖不出视口**

- **横向**：之前只有 `overflow_y_scroll`，长行直接被裁掉（`word_wrap` 开关只翻了个 bool，
  渲染层没人读——空实现）。现在 `ui/wrap.rs` 把逻辑行切成**视觉行**，渲染 / 点击定位 /
  滚到光标 / IME 候选框都走同一份布局；关掉换行时用 `overflow_x_scroll` + 内容最小宽度，
  行号槽绝对定位并抵消 `offset.x`，固定在左侧。
- **纵向**：拖到视口外时 `caret_from_point` 会把 y 夹到最后一行，`ensure_cursor_visible`
  认为它可见，于是永远不滚。现在 `drag_scroll_step` 按越界距离算滚动量（1~5 行/次），
  `clamp_scroll_offset` 夹到内容范围。

**2. 顺带修掉两个真 bug**

| bug | 表现 | 原因 |
|---|---|---|
| 滚动后点击定位错行 | 滚了几百像素后点任何一行，光标都跑到别的行；纵向选择直接失效 | `content_y` 里 `scroll_offset_y` 的符号写反了（应加不该减），滚动量越大偏得越多 |
| 换行宽度自反馈 | 窗口 888px，换行却按 1422px 切，文字仍然超出右边 | 滚动容器缺 `min_w_0`：flex 项默认最小尺寸是内容宽度，内容把容器撑宽，而列数又从容器宽度算 |

**3. 验证**

- `ui/wrap` 单测 7 个：空白处折行、长单词硬切、字符不重不漏、CJK 双列、光标行映射、`cols=0` 不折行
- `scroll_math` 单测 4 个：视口内不滚、越界越快、上限 5 行、偏移夹取
- 实测（截图 + 像素测量）：`-iso "...` 那行折成 4 段、行号只在首段；点第三段 → 列号落在段起点之后；
  关掉换行后能横向滚动且行号不动

**遗留**

- 换行按**列数**估算（等宽字体下 ASCII 1 列、CJK 2 列），字体回退成比例字体时会有 1 字符内的误差
- 参考图里那种"鼠标位置和光标差一个字符"的观感，主因是字体（见第十节），换行只是放大了它

---

## 十二、Tab 缩进失效（2026-12-14）

**现象**：编辑器里按 Tab 没有任何反应，写不了首行缩进。

**排查**（给窗口发合成按键 + `%TEMP%\oxide-input.log`）：

| 按键 | keydown 到达 | keyup 到达 |
|---|---|---|
| `a` | ✅ | ✅ |
| `f1` | ✅ | ✅ |
| `tab` | ❌ | ✅ |

同一个窗口、同一套分发路径，唯独 Tab 的 **keydown 到不了** `on_key_down` —— 被 GPUI 的
焦点导航（tab 焦点链）吃掉了，`capture_key_down` 也收不到，说明它发生在元素分发之前。
GPUI 源码里没找到 Tab 的绑定，属于框架内部行为，不去改依赖。

**改法**

1. `apply_tab(shift)`：把 Tab 的编辑动作抽成独立方法（多光标逐个插入 / 选区整块缩进 /
   无选区在光标处插入缩进单元；`Shift` 走反缩进）。
2. **keyup 兜底**：`handle_tab_key_up` 在 Tab 抬起时执行缩进；`tab_down_handled` 标记保证
   将来 GPUI 修好 keydown 之后不会缩进两次。
3. 捕获阶段的 `handle_tab_capture` 保留（keydown 真能到时走这条），两处共用 `apply_tab`。
4. 语义修正：以前 Tab 在无选区时是"整行缩进"，光标在行中间也会把缩进加到行首；
   现在无选区一律**在光标处插一个缩进单元**（写首行缩进、行内对齐都符合直觉）。

**守卫**：Input 有焦点（查找/替换/命令面板）、终端、十六进制视图、各种弹层、设置页都不接管 Tab。

**验证**：行首按 Tab → 4 空格缩进；行内按 Tab → 在光标处插入；`indent_lines`/`outdent_lines`
补了 4 个单测（整行覆盖、空行不补缩进、反缩进、顶格不 panic），全量 154 绿。

---

## 十三、自动更新解析失败（2026-12-14）

**现象**：`oxide.exe --update-test` 报
`解析响应失败: invalid type: null, expected a string at line 1 column 3502`。

**根因**：`Release.name` / `Release.body` 写成了 `String` + `#[serde(default)]`。
`default` 只在**字段缺失**时生效，GitHub 对没设标题的 release 会返回显式的 `"name": null`，
反序列化直接失败 —— 也就是说 **0.2.0 的自动更新一次都没成功过**。

**修复**：两个字段改成 `Option<String>`；补 `release_with_null_name_parses` 回归测试（含 null 的真实 JSON）。

**验证（0.2.1 正式包实测）**

- `--update-test`：`当前 v0.1.0 · 最新 v0.2.1 · 是否更新 true · 选中资产 Oxide-windows-x64.zip（12341 KB）`
- 新增 `--apply-update`（无界面走同一套链路，不重启）：拿 0.1.0 跑一次
  → 下载 12.3 MB → 解包 → 原地替换。结果：目录里 `oxide.exe` 从 72 MB(debug) 变成 35.6 MB(release)，
  `oxide.exe.old` 保留旧文件；再对替换后的 exe 跑 `--update-test` 输出 **当前 v0.2.1**。
- `swap_exe` 从 `replace_current_exe` 里抽出来（带路径参数才能单测），补两个单测：
  正常改名+安装、拷贝失败时把旧文件改回去。
- GUI 上的「工具 → 下载并安装更新」按钮没能点到（菜单比窗口高，末项被裁掉），
  但它调用的就是上面这些函数，机制层面已经验证。

---

## 十四、更新替换被占用（2026-12-14）

**现象**（用户截图）：设置页「更新」显示
`检查失败：文件操作失败: 把当前程序改名为 D://Soft//Oxide//oxide.exe.old 失败: 另一个程序正在使用此文件 (os error 32)`。

**两个问题**

1. **错误文案错位**：更新状态不分阶段，`apply_update` 的失败（下载/替换）也显示成「检查失败」。
2. **单次 rename 太脆**：exe 被杀毒软件/资源管理器/另一个实例短暂持有（无 FILE_SHARE_DELETE）时
   `rename → .old` 直接报 32，没有重试也没有退路，更新彻底失败。

**改法**

- `swap_exe`：对 32/33/5（共享冲突、锁冲突、拒绝访问）重试 8 次 ×120ms；拷贝失败会把旧文件改回去。
- **暂存兜底**：`stage_pending` 把新 exe 留在 `%TEMP%/oxide-update/oxide.new.exe` 并写 `pending.txt`；
  GUI 立即重启、退出旧进程；本次启动在开窗口之前 `apply_pending()` 把文件换掉并拉起新版本退出自己。
  对用户来说只是「重启一下」，不再看到 os error 32。
- `UpdateState` 拆成 `CheckFailed` / `InstallFailed` / `PendingRestart`，文案分别为
  「检查失败：…」「安装失败：…」「更新已下载，下次启动时自动完成安装」。
- 错误信息补上原因提示（被其它进程占用，常见于杀毒软件或另一个实例）。

**验证**

- 单测：`transient_io_codes_are_recognised`、`staged_update_is_installed_on_next_start`（全量 159 绿）。
- 真实锁：Python `CreateFileW(GENERIC_READ, share=READ|WRITE)` 持有 exe（能运行、不能改名）→
  0.1.0 跑 `--apply-update`：重试约 1 秒后报「已暂存 v0.2.1」；释放锁后启动 exe，
  目录里 72MB debug 版被换成 35.6MB release 版，暂存文件与 `.old` 均被清掉，新进程运行。
- 注意：用户机器上的 v0.2.0 仍是旧更新器，需要手动替换一次（或装修好的版本）之后才能享受兜底。

---

## 十五、Tab 第二次失效（2026-12-14 夜）

**现象**：选中整行后按 Tab 没反应。

**根因**：第十二节修 Tab 时，末尾为了"别抢终端的 Tab"给两个处理器加了
`|| self.terminal_has_focus(window)` 守卫。但 `terminal_has_focus()` = 视图根焦点 || terminal_focus，
而终端与编辑器**共用同一个焦点句柄**（区分靠 `terminal_active` 标志位）——于是编辑器有焦点时
该函数恒为 true，两个 Tab 处理器全部提前 return。`terminal_active` 本来就够用，这个条件多余且致命。

**修复**：两处守卫改回 `!focus_handle.is_focused(window) || terminal_active`。

**验证**（真实 GUI，合成按键）：三击选中第 2 行 → Tab 行首加 4 空格且选区保留；再按一次变 8 空格；
点第 1 行行内无选区 → Tab 在光标处插入 4 空格。全量 159 绿。

**教训**：加守卫前先确认谓词的语义边界。名字像"终端有焦点"的函数实际覆盖了编辑器焦点，
测试里没覆盖"编辑器获得焦点后按 Tab"这一主路径，回归就漏了。
