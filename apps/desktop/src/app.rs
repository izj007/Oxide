use crate::backup;
use crate::theme_ext::sync_gpui_kit_theme;
use crate::ui::{
    activity_bar::render_activity_bar, ai_panel::render_ai_panel,
    bottom_panel::render_bottom_panel, editor_area::render_editor_area,
    modals::render_active_modals, sidebar::render_sidebar, status_bar::render_status_bar,
    title_bar::render_title_bar,
};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Entity, FocusHandle, Focusable as _, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, PathPromptOptions, Render, ScrollHandle,
    SharedString, Styled, Window, div, px,
};
use oxide_ai_mcp::{
    AI_PROVIDERS, AgentState, AiChatMessage, CONTEXT_MODES, ChatRole, DiagnosticItem,
    McpServerConfig, McpStatus, McpToolApprovalRequest, PluginItem, PluginLifecycle, PluginRuntime,
    ProposedEditStatus, generate_ai_reply, initial_diagnostics, initial_documents,
    initial_mcp_servers, initial_workspace_tree,
};
use oxide_core::{
    ActivityView, BottomPanelTab, EditOp, EditorDocument, EditorPaneState, EditorSettings,
    FileEncoding, FileTreeNode, FindBarMode, LanguageId, LargeText, LineEnding, MarkColor,
    MarkRule, MarkdownViewMode, PairAction, PaneId, SplitDirection, TextPos, TextTransformKind,
    apply_multi_edit, auto_indent_for_newline, byte_to_pos, decide_pair, delete_range,
    delete_to_line_start, delete_word_backward, delete_word_forward, doc_end, empty_pair_at,
    filter_commands, find_next_occurrence, indent_lines, insert_text, line_end_offset,
    line_start_offset, next_word_offset, outdent_lines, pos_to_byte, prev_word_offset,
    selection_text,
    transforms::{
        TransformContext, apply_text_transform, compute_cursor_from_offset,
        extract_bookmarked_text, find_matching_bracket_offset,
        remove_bookmarked_lines_from_content, toggle_bookmark_line,
    },
    word_at,
};
use oxide_fs::{apply_document_encoding, atomic_save_file, load_file};
use oxide_plugin::{EditorSnapshot, PluginHost, PluginState, TextOp};
use oxide_search::{
    SearchMatch, SearchOptions, find_matches_in_text, replace_in_document_content,
    replace_next_match, search_disk_workspace, search_workspace_documents,
};
use oxide_terminal::{
    TerminalState,
    pty::{self, Pty},
};
use oxide_theme::{LeThemePalette, ThemeMode};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// `execute_command` 里真正接线的命令 id。
///
/// 与 `oxide_core::COMMAND_REGISTRY` 是**双录**关系：注册表决定"面板里能不能搜到"，
/// 这份清单决定"点下去有没有反应"。`command_registry_is_wired` 单测保证两边严格一致，
/// 这样就不会再出现"面板里搜得到、点下去没反应"的死命令（本次补的正是这一类入口）。
pub const IMPLEMENTED_COMMANDS: &[&str] = &[
    "file.new_blank",
    "file.open_path",
    "file.export_html",
    "shell.register_context_menu",
    "shell.unregister_context_menu",
    "file.open_path_manual",
    "file.open_hex",
    "file.open_folder",
    "file.save",
    "file.save_as",
    "file.clear_recent",
    "workspace.save",
    "workspace.open",
    "file.change_encoding",
    "file.save_all",
    "file.close_tab",
    "file.close_other_tabs",
    "file.close_all_tabs",
    "file.cancel_loading",
    "editor.format_document",
    "edit.copy",
    "edit.cut",
    "edit.paste",
    "edit.select_next_occurrence",
    "edit.select_all",
    "editor.find",
    "editor.replace",
    "editor.replace_all",
    "search.find_next",
    "search.find_prev",
    "editor.mark",
    "editor.undo",
    "editor.redo",
    "editor.toggle_comment",
    "editor.duplicate_line",
    "editor.delete_line",
    "editor.move_line_up",
    "editor.move_line_down",
    "editor.sort_lines_asc",
    "editor.sort_lines_desc",
    "editor.remove_empty_lines",
    "editor.join_lines",
    "editor.uppercase",
    "editor.lowercase",
    "editor.titlecase",
    "editor.invertcase",
    "editor.trim_trailing",
    "editor.trim_leading",
    "editor.tabs_to_spaces",
    "editor.spaces_to_tabs",
    "editor.toggle_readonly",
    "editor.copy_filepath",
    "search.goto_line",
    "search.matching_bracket",
    "search.find_in_workspace",
    "sidebar.search",
    "search.open_results",
    "search.toggle_bookmark",
    "search.next_bookmark",
    "search.prev_bookmark",
    "search.copy_bookmarked_lines",
    "search.remove_bookmarked_lines",
    "search.clear_bookmarks",
    "search.clear_marks",
    "view.toggle_split",
    "markdown.toggle_split_preview",
    "markdown.toggle_pure_preview",
    "markdown.show_source",
    "view.toggle_sync_scroll",
    "view.toggle_whitespace",
    "view.toggle_word_wrap",
    "view.zoom_in",
    "view.zoom_out",
    "view.zoom_reset",
    "view.toggle_zen",
    "view.document_summary",
    "view.toggle_sidebar",
    "view.toggle_activity_bar",
    "view.toggle_terminal",
    "terminal.clear",
    "terminal.restart",
    "hex.close",
    "hex.insert_byte",
    "hex.template",
    "hex.delete_bytes",
    "hex.reload",
    "view.toggle_ai",
    "view.toggle_minimap",
    "view.open_performance",
    "view.open_settings",
    "palette.open",
    "sidebar.symbols",
    "sidebar.plugins",
    "sidebar.mcp",
    "sidebar.git",
    "theme.cycle",
    "theme.dark",
    "theme.light",
    "theme.high_contrast",
    "ai.explain",
    "ai.refactor",
    "git.diff",
    "lsp.completion",
    "lsp.goto_definition",
    "git.refresh",
    "plugin.rescan",
    "plugin.install",
    "help.shortcuts",
    "help.check_update",
    "help.apply_update",
    "plugin.open_folder",
    "mcp.simulate_approval",
];

pub const SETTINGS_DOC_ID: &str = "__oxide_settings__";

/// 终端单元格行高（px）。列宽由渲染时实测字宽得到，行高固定。
pub const TERMINAL_ROW_HEIGHT: f32 = 16.0;

/// 编辑器选区：`anchor` 是按下鼠标时的起点，`head` 是拖动后的活动端。
#[derive(Clone, Debug)]
pub struct Selection {
    pub doc_id: String,
    pub anchor: TextPos,
    pub head: TextPos,
}

/// 多光标里的"额外光标"。`anchor == head` 表示纯插入点，否则是一段选区。
///
/// 主光标仍由 `EditorPaneState.cursor_line/col` + `selection` 表示（大量既有逻辑依赖它），
/// 额外光标只在这里存，编辑时统一交给 `oxide_core::apply_multi_edit` 批量处理。
#[derive(Debug, Clone, PartialEq)]
pub struct ExtraCursor {
    pub anchor: TextPos,
    pub head: TextPos,
}

impl Selection {
    pub fn ordered(&self) -> (TextPos, TextPos) {
        oxide_core::normalize(self.anchor, self.head)
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }
}

/// 后台加载任务的进度快照（UI 侧只读）。
pub struct LoadingJob {
    pub name: String,
    pub total_bytes: u64,
    pub scanned_bytes: u64,
    /// true = 走 mmap 大文件模式，false = 读入内存
    pub mapped: bool,
    pub started: Instant,
    pub cancel: Arc<AtomicBool>,
}

impl LoadingJob {
    pub fn progress(&self) -> f32 {
        if self.total_bytes == 0 {
            return 0.0;
        }
        (self.scanned_bytes as f32 / self.total_bytes as f32).clamp(0.0, 1.0)
    }
}

/// 后台加载完成后的内容。
enum LoadedContent {
    InMemory {
        content: String,
        encoding: FileEncoding,
        eol: LineEnding,
    },
    Mapped(Arc<LargeText>),
}

/// 把 `git diff` 的输出拆成 (前缀, 文本)，供弹窗按行着色。
fn parse_unified_diff(text: &str) -> Vec<(char, String)> {
    text.lines()
        .map(|line| {
            let prefix = match line.chars().next() {
                Some('+') => '+',
                Some('-') => '-',
                Some('@') => '@',
                Some('d') if line.starts_with("diff ") => 'd',
                _ => ' ',
            };
            (prefix, line.to_string())
        })
        .collect()
}

/// 最近打开列表（JSON 字符串数组）。坏了就当空表，不影响启动。
pub fn read_recent(path: &Path) -> Vec<String> {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut paths: Vec<String> = serde_json::from_str(&raw).unwrap_or_default();
    // 只留还存在的文件，避免菜单里一堆打不开的死路径
    paths.retain(|p| Path::new(p).is_file());
    paths.truncate(8);
    paths
}

/// 配置文件路径：`LIGHT_EDITOR_CONFIG` > 当前目录的 `oxide.toml`（开发时即仓库根）
/// > `%APPDATA%\Oxide\oxide.toml`（避免把配置写进被打开文件的目录）。
///
/// 改名成 Oxide 之前的老路径（`%APPDATA%\LightEditor\light-editor.toml`）在首次启动时
/// 自动复制过来，老用户不用重新配置。抽成函数是因为无界面入口（`--plugin-test`）也要用同一套路径。
pub fn default_settings_path() -> PathBuf {
    // 新名字优先；改名前的 LIGHT_EDITOR_CONFIG 继续认，老脚本不用改。
    // （之前只有 new() 里读了 OXIDE_CONFIG，路径解析这里漏了，导致指定了配置目录也不生效）
    if let Some(custom) =
        std::env::var_os("OXIDE_CONFIG").or_else(|| std::env::var_os("LIGHT_EDITOR_CONFIG"))
    {
        return PathBuf::from(custom);
    }
    // 开发时仓库根就有一份配置，优先用它（改名后文件名是 oxide.toml，老文件也认）
    for name in ["oxide.toml", "light-editor.toml"] {
        let cwd_config = PathBuf::from(name);
        if cwd_config.exists() {
            return cwd_config;
        }
    }
    let Some(appdata) = std::env::var_os("APPDATA") else {
        return PathBuf::from("oxide.toml");
    };
    let base = PathBuf::from(&appdata).join("Oxide");
    let settings = base.join("oxide.toml");
    let legacy = PathBuf::from(&appdata)
        .join("LightEditor")
        .join("light-editor.toml");
    if !settings.exists() && legacy.exists() {
        let _ = std::fs::create_dir_all(&base);
        let _ = std::fs::copy(&legacy, &settings);
    }
    settings
}

/// 插件目录：跟配置文件同级的 `plugins/`。
pub fn plugins_root(settings_path: &Path) -> PathBuf {
    settings_path
        .parent()
        .map(|d| d.join("plugins"))
        .unwrap_or_else(|| PathBuf::from("plugins"))
}

/// 带修饰键但应该交给编辑器处理的光标移动组合（词级、行首尾、删词）。
///
/// 没有这个判断，`Ctrl+←/→` 会在 `handle_key_down` 里被 `!mod_key` 挡掉，
/// 永远到不了编辑器。
fn editor_motion_key(event: &KeyDownEvent) -> bool {
    let m = &event.keystroke.modifiers;
    let key = event.keystroke.key.as_str();
    if m.alt {
        return matches!(key, "left" | "right" | "backspace" | "delete");
    }
    if m.control || m.platform {
        return matches!(
            key,
            "left" | "right" | "up" | "down" | "home" | "end" | "backspace" | "delete"
        );
    }
    false
}

/// 多光标批量编辑对应的操作；`None` 表示这个按键不归批量路径管。
fn multi_cursor_op(event: &KeyDownEvent, indent: &str) -> Option<EditOp> {
    let mods = &event.keystroke.modifiers;
    if mods.control || mods.platform || mods.alt {
        return None;
    }
    match event.keystroke.key.as_str() {
        "backspace" => Some(EditOp::Backspace),
        "delete" => Some(EditOp::Delete),
        "enter" => Some(EditOp::Newline),
        "tab" if !mods.shift => Some(EditOp::Insert(indent.to_string())),
        _ => None,
    }
}

/// 一篇文档的整篇高亮结果。
///
/// 按 `version` 缓存：只有内容真的变了才重新跑解析器，光标移动/滚动不会触发重解析。
pub struct SyntaxCacheEntry {
    pub version: u64,
    pub language: LanguageId,
    pub lines: Vec<Vec<oxide_syntax::SyntaxToken>>,
}

/// 发出去了、还没回来的 LSP 请求。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LspRequestKind {
    Completion,
    Definition,
}

/// 补全候选浮层。
pub struct CompletionPopup {
    pub items: Vec<oxide_lsp::CompletionEntry>,
    pub selected: usize,
}

/// git diff 弹窗的数据：每行一个 (前缀, 文本)。
///
/// 前缀就是 unified diff 的首字符：`+` 新增、`-` 删除、`@` hunk 头、空格上下文。
pub struct GitDiffView {
    pub title: String,
    pub rows: Vec<(char, String)>,
}

/// 一份视觉行布局缓存。
pub struct WrapCache {
    /// 文档版本：内容一变就失效
    version: u64,
    /// 计算时用的列数：窗口宽度或字号一变就失效
    cols: usize,
    layout: std::rc::Rc<crate::ui::wrap::WrapLayout>,
}

/// 后台更新任务的结果：当场替换成功，还是暂存等下次启动。
enum ApplyOutcome {
    Installed(std::path::PathBuf),
    /// 当场替换失败的原因（新版本已暂存）
    Staged(oxide_update::UpdateError),
}

/// 自动更新的状态机。
#[derive(Debug, Clone)]
pub enum UpdateState {
    /// 还没查过
    Idle,
    /// 正在查 GitHub
    Checking,
    /// 已是最新（带当前版本号）
    UpToDate(String),
    /// 有新版本可用
    Available {
        tag: String,
        asset: oxide_update::Asset,
    },
    /// 正在下载 / 解包
    Downloading,
    /// 已替换，等待重启
    Ready,
    /// 新版本已下载但当场替换被占用，已暂存——下次启动时自动换好
    PendingRestart,
    /// 检查更新失败（网络 / 解析）
    CheckFailed(String),
    /// 下载、解包或替换失败
    InstallFailed(String),
}

impl UpdateState {
    pub fn label(&self) -> String {
        match self {
            UpdateState::Idle => "尚未检查".to_string(),
            UpdateState::Checking => "正在检查更新…".to_string(),
            UpdateState::UpToDate(v) => format!("已是最新版本（v{v}）"),
            UpdateState::Available { tag, .. } => format!("发现新版本 {tag}"),
            UpdateState::Downloading => "正在下载更新…".to_string(),
            UpdateState::Ready => "更新已就绪，即将重启".to_string(),
            UpdateState::PendingRestart => "更新已下载，下次启动时自动完成安装".to_string(),
            UpdateState::CheckFailed(err) => format!("检查失败：{err}"),
            UpdateState::InstallFailed(err) => format!("安装失败：{err}"),
        }
    }

    pub fn has_update(&self) -> bool {
        matches!(self, UpdateState::Available { .. })
    }
}

/// 平滑滚动动画：从 `current` 逐帧逼近 `target`（单位是"滚动距离"，不是像素坐标）。
///
/// 用 `RefCell` 是因为 `ensure_cursor_visible` 遍布只读上下文（render 里也会调），
/// 改成 `&mut self` 会波及十几个调用点，收益却不值。
pub struct ScrollAnim {
    pub pane: PaneId,
    pub current: f32,
    pub target: f32,
}

/// 命令面板的一行。内置命令与插件命令统一成同一种结构，
/// 面板渲染和"回车执行第一项"共用这份列表，避免看到第一行却执行第二行。
#[derive(Debug, Clone)]
pub struct PaletteRow {
    pub id: String,
    pub title: String,
    pub category: String,
    pub shortcut: Option<String>,
}

/// 插件宿主 → 侧栏视图模型。
///
/// 侧栏只认 `PluginItem`，宿主持有的是 `LoadedPlugin`（带源码缓存和运行时状态），
/// 两边字段刻意保持一一对应，转换集中在这一个函数里。
fn plugin_items(host: &PluginHost) -> Vec<PluginItem> {
    host.plugins()
        .iter()
        .map(|loaded| PluginItem {
            id: loaded.manifest.id.clone(),
            name: loaded.manifest.name.clone(),
            version: loaded.manifest.version.clone(),
            publisher: loaded.manifest.publisher.clone(),
            runtime: match loaded.manifest.runtime {
                oxide_plugin::RuntimeKind::RustIpc => PluginRuntime::RustIpc,
                oxide_plugin::RuntimeKind::Javascript => PluginRuntime::Javascript,
            },
            lifecycle: match loaded.state {
                PluginState::Active => PluginLifecycle::Active,
                PluginState::Disabled => PluginLifecycle::Disabled,
                PluginState::Error => PluginLifecycle::Error,
            },
            description: loaded.manifest.description.clone(),
            activation_events: loaded.manifest.activation_events.clone(),
            capabilities: loaded.manifest.capabilities.clone(),
            memory_mb: loaded.memory_mb(),
            error: loaded.error.clone(),
            commands: loaded.commands.len(),
        })
        .collect()
}

/// 会话文件内容：工作区、标签页、活动文档、每标签的光标与滚动、副分屏。
///
/// 存 JSON（老版本是 `key=value` 文本，`read_session` 仍能读，只是升级后不再回写旧格式）。
#[derive(Default, Debug, serde::Serialize, serde::Deserialize)]
struct SessionFile {
    #[serde(default)]
    workspace: Option<String>,
    #[serde(default)]
    tabs: Vec<String>,
    #[serde(default)]
    active: Option<String>,
    /// 路径 → (行, 列)，每个标签各记一份，切回来时光标还在原处
    #[serde(default)]
    cursors: std::collections::BTreeMap<String, (usize, usize)>,
    /// 路径 → 滚动行数（不是像素，窗口大小变了也能用）
    #[serde(default)]
    scroll: std::collections::BTreeMap<String, usize>,
    #[serde(default)]
    secondary_tabs: Vec<String>,
    #[serde(default)]
    secondary_active: Option<String>,
    /// "none" / "horizontal" / "vertical"
    #[serde(default)]
    split: Option<String>,
}

fn read_session(path: &Path) -> SessionFile {
    // 新文件名不存在时回退到改名前的 session.txt（读到后下次渲染会写成 JSON）
    let legacy = path.with_file_name("session.txt");
    let text = std::fs::read_to_string(path)
        .or_else(|_| std::fs::read_to_string(&legacy))
        .unwrap_or_default();
    if text.is_empty() {
        return SessionFile::default();
    }
    if let Ok(session) = serde_json::from_str::<SessionFile>(&text) {
        return session;
    }
    // 兼容改名前的 `workspace=/tab=/active=/cursor=` 文本格式
    let mut session = SessionFile::default();
    let mut legacy_cursor = None;
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("workspace=") {
            let v = v.trim();
            if !v.is_empty() && Path::new(v).is_dir() {
                session.workspace = Some(v.to_string());
            }
        } else if let Some(v) = line.strip_prefix("tab=") {
            let v = v.trim();
            if !v.is_empty() && Path::new(v).is_file() {
                session.tabs.push(v.to_string());
            }
        } else if let Some(v) = line.strip_prefix("active=") {
            session.active = Some(v.trim().to_string());
        } else if let Some(v) = line.strip_prefix("cursor=")
            && let Some((l, c)) = v.split_once(',')
            && let (Ok(l), Ok(c)) = (l.trim().parse::<usize>(), c.trim().parse::<usize>())
        {
            legacy_cursor = Some((l.max(1), c.max(1)));
        }
    }
    if let (Some(active), Some(pos)) = (session.active.clone(), legacy_cursor) {
        session.cursors.insert(active, pos);
    }
    session
}

/// 在指定目录执行 git 并返回 stdout（后台线程用）。
fn run_git_in(root: &Path, args: &[&str]) -> Result<String, String> {
    use std::process::{Command, Stdio};
    let mut command = Command::new("git");
    command
        .args(args)
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let out = command.output().map_err(|e| format!("git 启动失败: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

/// 十六进制视图（010Editor / WinHex 风格）：查看 + 搜索 + 单字节原位改写。
pub struct HexView {
    pub name: String,
    pub path: String,
    pub bytes: Vec<u8>,
    pub selected: Option<usize>,
    /// 拖拽选择的锚点（与 selected 组成区间）
    pub anchor: Option<usize>,
    /// 逐字节改写历史：(偏移, 原值)
    pub undo: Vec<(usize, u8)>,
    /// 插入/删除字节会改变文件长度，无法用"偏移+原值"表达，改成整块快照
    pub structural_undo: Vec<Vec<u8>>,
    pub matches: Vec<usize>,
    pub match_index: usize,
    pub dirty: bool,
    /// 正在输入的半字节（输入两位十六进制后落盘）。
    pub pending: String,
}

/// 十六进制视图最多读入的字节数，超过请用文本视图 + 大文件映射。
const HEX_MAX_BYTES: u64 = 512 * 1024 * 1024;

/// 统计文件树条目数（含目录本身）。
pub fn count_tree_nodes(nodes: &[FileTreeNode]) -> usize {
    nodes
        .iter()
        .map(|n| 1 + count_tree_nodes(&n.children))
        .sum()
}

/// 人类可读的字节数（B / KB / MB / GB）。
pub fn human_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b < KB {
        format!("{bytes} B")
    } else if b < KB * KB {
        format!("{:.1} KB", b / KB)
    } else if b < KB * KB * KB {
        format!("{:.1} MB", b / (KB * KB))
    } else {
        format!("{:.2} GB", b / (KB * KB * KB))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TitleMenuKind {
    File,
    Edit,
    Search,
    View,
    Encoding,
    Tools,
    Ai,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusMenuKind {
    Encoding,
    Eol,
    Language,
}

pub struct OxideApp {
    pub focus_handle: FocusHandle,
    pub documents: Vec<EditorDocument>,
    pub tree: Vec<FileTreeNode>,
    pub expanded_folders: HashSet<String>,
    pub settings: EditorSettings,
    /// 配置文件的路径与"已落盘"快照，用于变更检测
    pub settings_path: PathBuf,
    pub persisted_settings: EditorSettings,
    /// 会话（打开的工作区/标签/光标）持久化
    pub session_path: PathBuf,
    pub last_session_snapshot: String,
    pub pending_restore_cursor: Option<(String, usize, usize)>,

    // Layout & chrome
    pub workspace_open: bool,
    pub sidebar_open: bool,
    pub active_view: ActivityView,
    pub bottom_panel_open: bool,
    pub bottom_tab: BottomPanelTab,
    pub ai_panel_open: bool,
    pub split_direction: SplitDirection,
    pub open_title_menu: Option<TitleMenuKind>,
    pub open_status_menu: Option<StatusMenuKind>,
    pub status_encoding_mode_reopen: bool,
    pub modal_encoding_mode_reopen: bool,

    // Modals
    pub palette_open: bool,
    pub encoding_modal_open: bool,
    pub goto_line_open: bool,
    pub summary_modal_open: bool,
    /// 格式化选项面板
    pub format_menu_open: bool,
    pub mcp_approval: Option<McpToolApprovalRequest>,

    // Editor panes sharing the same document buffer pool
    pub focused_pane: PaneId,
    pub primary_pane: EditorPaneState,
    pub secondary_pane: EditorPaneState,
    pub cursor_offset_primary: usize,
    pub cursor_offset_secondary: usize,

    // Find / Replace / Mark bar
    pub find_open: bool,
    pub find_mode: FindBarMode,
    pub find_options: SearchOptions,
    pub find_match_index: usize,
    pub mark_color: MarkColor,
    pub mark_also_bookmark: bool,
    pub mark_rules_by_doc: HashMap<String, Vec<MarkRule>>,

    // Markdown preview state
    pub markdown_mode_by_doc: HashMap<String, MarkdownViewMode>,
    pub markdown_outline_open: bool,

    // Services & AI state
    pub branch: String,
    pub lsp_started: bool,
    pub diagnostics: Vec<DiagnosticItem>,
    pub plugins: Vec<PluginItem>,
    /// 插件宿主：目录扫描、启停持久化、QuickJS 沙箱执行都在这里。
    pub plugin_host: PluginHost,
    /// 状态栏的一次性提示（插件 notify、命令结果），几秒后自动消失。
    pub status_message: Option<(String, Instant)>,
    /// F1 快捷键总览浮层。
    pub shortcuts_open: bool,
    /// 上次已知的文件 mtime/size，用来发现"外部修改"。
    pub external_stamps: std::collections::HashMap<String, (u64, u64)>,
    /// 检测到外部修改但本地有未保存改动时，挂在这里等用户决定。
    pub external_change: Option<String>,
    /// 路径 → 光标（切标签、写会话用）
    pub doc_cursors: std::collections::HashMap<String, (usize, usize)>,
    /// 路径 → 滚动行数
    pub doc_scrolls: std::collections::HashMap<String, usize>,
    /// 下一帧要恢复到的滚动行（切标签时设置，渲染时消费）
    pub pending_scroll: Option<usize>,
    /// 恢复会话时按路径记住的光标/滚动，等文档加载完成后应用
    pub session_cursors: std::collections::HashMap<String, (usize, usize)>,
    pub session_scroll: std::collections::HashMap<String, usize>,
    /// 恢复会话时指定文件要开在哪个分屏
    pub pending_pane: Option<PaneId>,
    /// 标签拖拽排序：按下时记录来源
    pub drag_tab: Option<(PaneId, String)>,
    /// tree-sitter 高亮缓存：文档版本变了才重新解析
    pub syntax_cache: std::collections::HashMap<String, SyntaxCacheEntry>,
    /// 运行时指标（性能面板读它）
    pub perf: crate::perf::PerfStats,
    /// 平滑滚动动画状态
    pub scroll_anim: std::cell::RefCell<Option<ScrollAnim>>,
    /// 光标贴着的括号与它的配对（相邻高亮用）
    pub bracket_match: Option<(TextPos, TextPos)>,
    /// 本地分支列表（分支切换用）
    pub git_branches: Vec<String>,
    /// 是否展开分支选择列表
    pub git_branch_menu: bool,
    /// 正在查看的 diff（弹窗渲染）
    pub git_diff: Option<GitDiffView>,
    /// 语言服务器客户端（按需启动）
    pub lsp: Option<oxide_lsp::LspClient>,
    /// 资源管理器右键菜单是否已注册
    pub shell_registered: bool,
    /// 已注册的右键菜单是否还指向当前 exe（换目录后会变成 false）
    pub shell_target_current: bool,
    /// 已注册的命令行（设置页展示用）
    pub shell_command: Option<String>,
    /// 在途的 LSP 请求（id → 用途）
    pub lsp_requests: std::collections::HashMap<u64, LspRequestKind>,
    /// 补全候选浮层
    pub completion: Option<CompletionPopup>,
    /// 跳转定义时目标文件还没打开：记下目标行，加载完再跳
    pub pending_jump: Option<(String, usize)>,
    /// 十六进制结构体模板弹窗是否打开
    pub hex_template_open: bool,
    /// 模板文本（下次打开时回填）
    pub hex_template_text: String,
    /// 解析失败的提示
    pub hex_template_error: Option<String>,
    /// 解码出来的字段
    pub hex_fields: Option<Vec<oxide_core::FieldValue>>,
    /// 等待二次确认卸载的插件 id
    pub pending_uninstall: Option<String>,
    pub mcp_servers: Vec<McpServerConfig>,
    pub output_logs: Vec<String>,
    /// ConPTY 会话（懒启动：打开终端面板或 --run 时创建）
    pub terminal_pty: Arc<Mutex<Option<Pty>>>,
    pub terminal_output: Arc<Mutex<Vec<u8>>>,
    /// shell 是否已经把第一批字节（提示符）写出来。
    pub terminal_ready: Arc<AtomicBool>,
    /// 终端选区：起点与活动端都是 `(绝对行, 列)`，绝对行号跨越回滚区。
    pub terminal_sel_start: Option<(usize, usize)>,
    pub terminal_sel_end: Option<(usize, usize)>,
    pub terminal_dragging: bool,
    /// 输入法是否正在组字。组字期间键盘事件里的字母属于拼音，不能直接写进 PTY。
    pub terminal_ime_composing: bool,
    /// 上一次记录到日志的输入状态，避免每帧刷日志。
    pub terminal_last_state: Option<(bool, bool, bool)>,
    /// 渲染时实测的单字符宽度，鼠标命中测试用它换算列号。
    pub terminal_cell_w: f32,
    /// 挂在终端正文上的滚动句柄：只为了拿到元素真实边界（正文本身不滚动）。
    pub terminal_scroll: ScrollHandle,
    pub terminal_state: TerminalState,
    pub terminal_cwd: PathBuf,
    pub terminal_running: bool,
    pub terminal_view_offset: usize,
    pub terminal_cols: usize,
    pub terminal_rows: usize,
    pub terminal_revision: u64,
    pub terminal_exited_notified: bool,
    /// 终端焦点上的输入法处理器是否已注册（注册后字符由 IME 通道写入 PTY）。
    pub terminal_ime_registered: bool,
    pub bottom_search_query: String,
    pub bottom_search_matches: Vec<SearchMatch>,
    pub workspace_search_matches: Vec<SearchMatch>,
    pub workspace_search_error: Option<String>,
    pub workspace_search_options: SearchOptions,
    /// 工作区根目录（打开文件夹后设置，供全文搜索与 git 用）
    pub workspace_root: Option<PathBuf>,
    /// 搜索请求代际：只有最新一次的结果才会被采用
    pub ws_search_gen: u64,
    /// 真实的 `git status --porcelain` 结果：(状态码, 相对路径)
    pub git_changed: Vec<(String, String)>,
    pub git_refreshing: bool,
    /// 外部文件拖入窗口时的悬停高亮
    pub drag_hover: bool,
    pub drag_hover_at: Option<std::time::Instant>,
    pub show_workspace_replace: bool,
    pub ai_provider_idx: usize,
    pub ai_context_idx: usize,
    pub ai_agent_mode: bool,
    pub agent_state: AgentState,
    pub ai_messages: Vec<AiChatMessage>,
    /// 预留：状态栏临时提示条（当前由日志面板承担提示职责）。
    #[allow(dead_code)]
    pub status_notice: Option<String>,

    // 文件加载（异步）
    pub loading: Option<LoadingJob>,
    /// 批量打开时排队等待加载的路径（同一时刻只跑一个加载任务）。
    pub pending_opens: VecDeque<String>,
    /// 与 `pending_opens` 一一对应：这个文件该开在哪个分屏（恢复会话的副分屏标签用）
    pub pending_panes: VecDeque<Option<PaneId>>,
    pub open_path_open: bool,
    pub recent_paths: Vec<String>,
    /// 最近文件列表的落盘位置（与配置同目录）。
    pub recent_path: PathBuf,
    /// 未保存内容的缓存目录（`<配置目录>/backup`）。
    pub backup_dir: PathBuf,
    /// 自动更新状态
    pub update_state: UpdateState,
    /// 设置页里的 GitHub API 输入框
    pub update_api_input: Entity<InputState>,
    /// 设置页里的镜像前缀输入框
    pub update_mirror_input: Entity<InputState>,
    /// 上次写缓存时的内容签名，用来避免每帧都重写文件。
    pub backup_signature: String,
    /// Tab 的 keydown 已经处理过（keyup 据此跳过，避免重复缩进）。
    pub tab_down_handled: bool,
    /// 自动换行的视觉行布局缓存（按文档 + 版本 + 列数失效）。
    pub wrap_cache: std::cell::RefCell<std::collections::HashMap<String, WrapCache>>,
    /// 恢复"有未保存改动的真实文件"时，等文件加载完再覆盖正文。
    pub pending_dirty_content: std::collections::HashMap<String, String>,

    // 十六进制视图
    pub hex: Option<HexView>,
    pub hex_scroll: ScrollHandle,

    /// IME 组字范围（组字期间文本会临时写进文档）
    pub ime_marked: Option<crate::ime::ImeMark>,
    /// 平台输入处理器是否已注册（注册后字符走 IME 通道，键盘侧不再兜底插入）
    pub ime_registered: bool,

    // 鼠标交互
    pub selection: Option<Selection>,
    /// 多光标的额外光标（不含主光标）。切换文档、鼠标单击、Esc 时清空。
    pub extra_cursors: Vec<ExtraCursor>,
    pub dragging_selection: bool,
    /// 右键菜单的窗口坐标（左上角）。
    pub context_menu: Option<(f32, f32)>,

    // GPUI-Kit Input entities
    pub find_input: Entity<InputState>,
    pub replace_input: Entity<InputState>,
    pub goto_input: Entity<InputState>,
    pub palette_input: Entity<InputState>,
    pub ws_search_input: Entity<InputState>,
    pub ws_replace_input: Entity<InputState>,
    pub ws_glob_input: Entity<InputState>,
    pub git_commit_input: Entity<InputState>,
    pub ai_input: Entity<InputState>,
    /// 终端输入行的焦点句柄（点终端正文时把焦点还给它）
    pub terminal_focus: FocusHandle,
    /// 终端是否是当前输入目标。`terminal_focus` 与视图焦点是同一个句柄，
    /// 无法靠它区分"在编辑器里打字"和"在终端里打字"，所以单独用标志位。
    pub terminal_active: bool,
    pub open_path_input: Entity<InputState>,
    pub hex_input: Entity<InputState>,
    pub hex_template_input: Entity<InputState>,
    pub hex_goto_input: Entity<InputState>,

    // Scroll handles
    pub sidebar_scroll: ScrollHandle,
    pub editor_scroll_primary: ScrollHandle,
    pub editor_scroll_secondary: ScrollHandle,
    pub markdown_scroll: ScrollHandle,
    pub bottom_scroll: ScrollHandle,
    pub ai_scroll: ScrollHandle,
    pub modal_scroll: ScrollHandle,
}

impl OxideApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 先定下等宽字体：渲染、点击换算、IME 都用它，避免"量的字"和"画的字"不是同一个
        crate::fonts::init(window);
        // 每次启动重置输入追踪日志，避免越积越大也避免看到上一次的残留。
        let _ = std::fs::remove_file(std::env::temp_dir().join("oxide-input.log"));
        let settings_path = default_settings_path();
        let mut settings = EditorSettings::default();
        let loaded = oxide_core::settings_io::load_from(&settings_path, &mut settings);
        let settings_boot_note = if loaded {
            format!("[settings] 已从 {} 载入偏好", settings_path.display())
        } else {
            "[settings] 未找到配置文件，使用默认偏好".to_string()
        };
        // 首次运行就把默认配置落盘，方便用户直接改文件
        if !settings_path.exists() {
            if let Some(dir) = settings_path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = oxide_core::settings_io::save_to(&settings_path, &settings);
        }
        let persisted_settings = settings.clone();

        // 会话文件放在配置文件同目录
        // 会话改成 JSON 后文件名也跟着改；老版本的 session.txt 由 read_session 兜底读取
        let session_path = settings_path
            .parent()
            .map(|d| d.join("session.json"))
            .unwrap_or_else(|| PathBuf::from("session.json"));
        // 插件目录跟着配置文件走：<配置目录>/plugins，状态文件放同级的 plugins-state.json
        let plugin_root = plugins_root(&settings_path);
        let plugin_host = PluginHost::open(&plugin_root, plugin_root.join("plugins-state.json"));
        let plugins = plugin_items(&plugin_host);
        let plugin_boot_note = format!(
            "[plugin] 插件目录 {} · 已启用 {} / 共 {}",
            plugin_root.display(),
            plugin_host.active_count(),
            plugin_host.plugins().len()
        );
        let recent_path = settings_path
            .parent()
            .map(|d| d.join("recent.json"))
            .unwrap_or_else(|| PathBuf::from("recent.json"));
        let recent_paths = read_recent(&recent_path);
        let backup_dir = backup::dir(&settings_path);
        let session = read_session(&session_path);
        let pending_restore_cursor = session.active.as_ref().and_then(|active| {
            session
                .cursors
                .get(active)
                .map(|pos| (active.clone(), pos.0, pos.1))
        });
        let palette = settings.theme.palette();
        sync_gpui_kit_theme(settings.theme, &palette, Some(window), cx);

        let expanded_folders = HashSet::new();

        // 从空状态启动：没有预置标签页，所有内容都来自真实磁盘文件。
        let primary_pane = EditorPaneState {
            id: PaneId::Primary,
            tabs: Vec::new(),
            active_doc_id: None,
            cursor_line: 1,
            cursor_col: 1,
            selection_count: 0,
        };

        let secondary_pane = EditorPaneState {
            id: PaneId::Secondary,
            tabs: Vec::new(),
            active_doc_id: None,
            cursor_line: 1,
            cursor_col: 1,
            selection_count: 0,
        };

        let find_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("查找内容 (支持正则 / 标记)..."));
        let replace_input = cx.new(|cx| InputState::new(window, cx).placeholder("替换为..."));
        let goto_input = cx.new(|cx| InputState::new(window, cx).placeholder("输入行号..."));
        let palette_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("搜索文件，或输入 > 过滤命令（回车执行第一项）")
        });
        let ws_search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("在工作区搜索..."));
        let ws_replace_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("工作区替换为..."));
        let ws_glob_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("包含路径，如 *.rs, crates/**"));
        let git_commit_input = cx
            .new(|cx| InputState::new(window, cx).placeholder("输入提交说明 (Ctrl+Enter 提交)..."));
        let ai_input = cx
            .new(|cx| InputState::new(window, cx).placeholder("输入编程问题，或点击重构 Diff..."));
        let hex_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("搜索：4D 5A 90 或普通文本"));
        let update_api_input = cx.new(|cx| {
            let mut state =
                InputState::new(window, cx).placeholder("https://api.github.com（可换成镜像 API）");
            state.set_value(settings.update_api.clone(), window, cx);
            state
        });
        let update_mirror_input = cx.new(|cx| {
            let mut state =
                InputState::new(window, cx).placeholder("https://ghfast.top/（留空则直连 GitHub）");
            state.set_value(settings.update_mirror.clone(), window, cx);
            state
        });
        let hex_template_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("u16 magic | u32 count | bytes[4] tag（回车解析）")
        });
        let hex_goto_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("转到偏移，如 0x400 或 1024"));
        let open_path_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("输入文件绝对路径，如 D:\\logs\\huge.log，回车打开")
        });

        cx.subscribe(&open_path_input, |this, _state, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                let path = this.open_path_input.read(cx).value().to_string();
                if !path.trim().is_empty() {
                    this.open_path_open = false;
                    this.open_file_async(path, cx);
                }
                cx.notify();
            }
        })
        .detach();

        // 十六进制搜索框：输入即搜索，回车跳到下一个
        cx.subscribe(&hex_input, |this, _state, event: &InputEvent, cx| {
            match event {
                InputEvent::Change => {
                    let q = this.hex_input.read(cx).value().to_string();
                    this.hex_search_with(&q);
                }
                InputEvent::PressEnter { .. } => this.hex_search_step(true),
                _ => {}
            }
            cx.notify();
        })
        .detach();

        // 更新源的两个输入框：改完立刻写回设置（下次保存配置时落盘）
        cx.subscribe_in(
            &update_api_input,
            window,
            |this, state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.settings.update_api = state.read(cx).value().to_string();
                    cx.notify();
                }
            },
        )
        .detach();
        cx.subscribe_in(
            &update_mirror_input,
            window,
            |this, state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.settings.update_mirror = state.read(cx).value().to_string();
                    cx.notify();
                }
            },
        )
        .detach();

        // 十六进制模板：回车即解析
        cx.subscribe_in(
            &hex_template_input,
            window,
            |this, _state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.apply_hex_template(cx);
                }
            },
        )
        .detach();

        // 十六进制"转到偏移"：回车跳转
        cx.subscribe(&hex_goto_input, |this, _state, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                let q = this.hex_goto_input.read(cx).value().to_string();
                this.hex_goto(&q);
                cx.notify();
            }
        })
        .detach();

        cx.subscribe(&ws_search_input, |this, _state, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.refresh_workspace_search(cx);
            }
        })
        .detach();

        cx.subscribe(&ws_glob_input, |this, _state, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.workspace_search_options.include_glob =
                    this.ws_glob_input.read(cx).value().to_string();
                this.refresh_workspace_search(cx);
            }
        })
        .detach();

        cx.subscribe(&find_input, |this, _state, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.find_match_index = 0;
                cx.notify();
            }
        })
        .detach();

        // 查找栏：回车 = 下一个，Shift+回车 = 上一个，Ctrl+回车 = 发到结果面板，
        // Ctrl+Shift+回车 = 全部替换。焦点在输入框里也能用，不用去点按钮。
        cx.subscribe(&find_input, |this, _state, event: &InputEvent, cx| {
            if let InputEvent::PressEnter { secondary, shift } = event {
                if *secondary && *shift {
                    this.replace_all_in_active(cx);
                } else if *secondary {
                    let query = this.find_input.read(cx).value().to_string();
                    let opts = this.find_options.clone();
                    this.send_find_to_results_panel(&query, &opts);
                    this.bottom_panel_open = true;
                    this.bottom_tab = BottomPanelTab::SearchResults;
                } else {
                    this.step_find(!*shift, cx);
                }
                cx.notify();
            }
        })
        .detach();

        cx.subscribe(&replace_input, |this, _state, event: &InputEvent, cx| {
            if let InputEvent::PressEnter { secondary, shift } = event {
                if *secondary {
                    this.replace_all_in_active(cx);
                } else {
                    this.replace_next(cx);
                    this.step_find(!*shift, cx);
                }
                cx.notify();
            }
        })
        .detach();

        // 命令面板：回车直接执行列表里的第一项。
        //
        // 面板之前只能用鼠标点，键盘用户按回车毫无反应——命令"能搜到但用不上"。
        // 规则与渲染顺序一致：文档在上、命令在下；`>` 前缀表示只看命令。
        cx.subscribe_in(
            &palette_input,
            window,
            |this, _state, event: &InputEvent, window, cx| {
                if !matches!(event, InputEvent::PressEnter { .. }) {
                    return;
                }
                let raw = this.palette_input.read(cx).value().trim().to_string();
                if raw.is_empty() {
                    return;
                }
                let cmd_mode = raw.starts_with('>');
                let query = raw.strip_prefix('>').unwrap_or(&raw).trim().to_string();
                let first_doc = this
                    .palette_documents(&query, cmd_mode)
                    .first()
                    .map(|d| d.id.clone());
                let first_cmd = this
                    .palette_commands(&query)
                    .first()
                    .map(|row| row.id.clone());
                if cmd_mode || first_doc.is_none() {
                    if let Some(id) = first_cmd {
                        this.palette_open = false;
                        this.run_palette_entry(&id, window, cx);
                    }
                } else if let Some(doc_id) = first_doc {
                    this.open_document(&doc_id, None, None);
                    this.palette_open = false;
                }
                cx.notify();
            },
        )
        .detach();

        // 平滑滚动：有动画时 16ms 一帧，空闲时降到 120ms（避免空转烧 CPU）
        cx.spawn(async move |this, cx| {
            loop {
                let busy = this
                    .update(cx, |this, cx| this.tick_scroll(cx))
                    .unwrap_or(false);
                let wait = if busy { 16 } else { 120 };
                cx.background_executor()
                    .timer(Duration::from_millis(wait))
                    .await;
            }
        })
        .detach();

        // 语言服务器轮询：诊断是服务器主动推的，这里只负责搬运
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(400))
                    .await;
                if this.update(cx, |this, cx| this.poll_lsp(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();

        // 外部修改轮询：2 秒一次比对 mtime/size（没有 watcher 依赖，行为可预期）
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let alive = this
                    .update(cx, |this, cx| this.check_external_changes(cx))
                    .is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();

        // 终端轮询：PTY 输出在后台线程堆积，这里定期喂给 VT 屏幕。
        cx.spawn(async move |this, cx| {
            loop {
                let alive = this
                    .update(cx, |this, cx| {
                        this.poll_terminal(cx);
                    })
                    .is_ok();
                if !alive {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
            }
        })
        .detach();

        let mut this = Self {
            focus_handle: cx.focus_handle(),
            documents: initial_documents(),
            tree: initial_workspace_tree(),
            expanded_folders,
            settings,
            settings_path,
            persisted_settings,
            session_path,
            last_session_snapshot: String::new(),
            pending_restore_cursor,
            workspace_open: true,
            // 默认折叠左栏，界面先给出干净的编辑区。
            sidebar_open: false,
            active_view: ActivityView::Explorer,
            bottom_panel_open: false,
            bottom_tab: BottomPanelTab::Terminal,
            ai_panel_open: false,
            split_direction: SplitDirection::None,
            open_title_menu: None,
            open_status_menu: None,
            status_encoding_mode_reopen: false,
            modal_encoding_mode_reopen: false,
            palette_open: false,
            encoding_modal_open: false,
            goto_line_open: false,
            summary_modal_open: false,
            format_menu_open: false,
            mcp_approval: None,
            focused_pane: PaneId::Primary,
            primary_pane,
            secondary_pane,
            cursor_offset_primary: 0,
            cursor_offset_secondary: 0,
            find_open: false,
            find_mode: FindBarMode::Find,
            find_options: SearchOptions::default(),
            find_match_index: 0,
            mark_color: MarkColor::Amber,
            mark_also_bookmark: false,
            mark_rules_by_doc: HashMap::new(),
            markdown_mode_by_doc: HashMap::new(),
            markdown_outline_open: false,
            branch: "main".into(),
            lsp_started: false,
            diagnostics: initial_diagnostics(),
            plugins,
            plugin_host,
            status_message: None,
            shortcuts_open: false,
            external_stamps: std::collections::HashMap::new(),
            external_change: None,
            doc_cursors: std::collections::HashMap::new(),
            doc_scrolls: std::collections::HashMap::new(),
            pending_scroll: None,
            session_cursors: std::collections::HashMap::new(),
            session_scroll: std::collections::HashMap::new(),
            pending_pane: None,
            drag_tab: None,
            syntax_cache: std::collections::HashMap::new(),
            perf: crate::perf::PerfStats::default(),
            scroll_anim: std::cell::RefCell::new(None),
            bracket_match: None,
            git_branches: Vec::new(),
            git_branch_menu: false,
            git_diff: None,
            lsp: None,
            shell_registered: false,
            shell_target_current: false,
            shell_command: None,
            lsp_requests: std::collections::HashMap::new(),
            completion: None,
            pending_jump: None,
            hex_template_open: false,
            hex_template_text: String::new(),
            hex_template_error: None,
            hex_fields: None,
            pending_uninstall: None,
            mcp_servers: initial_mcp_servers(),
            output_logs: vec![
                "[core] Oxide 就绪：Ctrl+O 打开文件，Ctrl+Shift+O 打开文件夹".into(),
                settings_boot_note,
                plugin_boot_note,
            ],
            terminal_pty: Arc::new(Mutex::new(None)),
            terminal_output: Arc::new(Mutex::new(Vec::new())),
            terminal_ready: Arc::new(AtomicBool::new(false)),
            terminal_sel_start: None,
            terminal_sel_end: None,
            terminal_dragging: false,
            terminal_ime_composing: false,
            terminal_last_state: None,
            terminal_cell_w: 7.2,
            terminal_scroll: ScrollHandle::new(),
            terminal_state: TerminalState::new(100, 24),
            terminal_cwd: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            terminal_running: false,
            terminal_view_offset: 0,
            terminal_cols: 100,
            terminal_rows: 24,
            terminal_revision: 0,
            terminal_exited_notified: false,
            terminal_ime_registered: false,
            bottom_search_query: String::new(),
            bottom_search_matches: Vec::new(),
            workspace_search_matches: Vec::new(),
            workspace_search_error: None,
            workspace_search_options: SearchOptions::default(),
            workspace_root: None,
            ws_search_gen: 0,
            git_changed: Vec::new(),
            git_refreshing: false,
            drag_hover: false,
            drag_hover_at: None,
            show_workspace_replace: false,
            ai_provider_idx: 0,
            ai_context_idx: 1,
            ai_agent_mode: true,
            agent_state: AgentState::Idle,
            ai_messages: vec![AiChatMessage {
                id: "ai-welcome".into(),
                role: ChatRole::Assistant,
                provider: Some("AI Engine · Model Gateway".into()),
                timestamp: "就绪".into(),
                content: "AI 原生引擎已按需启动。我可以基于当前文档或工作区上下文提供代码解释、重构与测试生成；所有文件修改均通过 ProposedEdit Diff 审批后才会写入缓冲区。".into(),
                proposed_edit: None,
            }],
            status_notice: None,
            loading: None,
            pending_opens: VecDeque::new(),
            pending_panes: VecDeque::new(),
            open_path_open: false,
            recent_paths,
            recent_path,
            backup_dir,
            update_state: UpdateState::Idle,
            update_api_input,
            update_mirror_input,
            backup_signature: String::new(),
            wrap_cache: std::cell::RefCell::new(std::collections::HashMap::new()),
            tab_down_handled: false,
            pending_dirty_content: std::collections::HashMap::new(),
            hex: None,
            hex_scroll: ScrollHandle::new(),
            ime_marked: None,
            ime_registered: false,
            selection: None,
            extra_cursors: Vec::new(),
            dragging_selection: false,
            context_menu: None,
            find_input,
            replace_input,
            goto_input,
            palette_input,
            ws_search_input,
            ws_replace_input,
            ws_glob_input,
            git_commit_input,
            ai_input,
            terminal_focus: cx.focus_handle(),
            terminal_active: false,
            open_path_input,
            hex_input,
            hex_goto_input,
            hex_template_input,
            sidebar_scroll: ScrollHandle::new(),
            editor_scroll_primary: ScrollHandle::new(),
            editor_scroll_secondary: ScrollHandle::new(),
            markdown_scroll: ScrollHandle::new(),
            bottom_scroll: ScrollHandle::new(),
            ai_scroll: ScrollHandle::new(),
            modal_scroll: ScrollHandle::new(),
        };
        // 启动时读一次右键菜单状态，设置页才能显示"已注册/未注册/指向旧路径"
        this.refresh_shell_state();
        // 上次更新留下的 .old 文件（运行中的 exe 只能改名不能删）
        oxide_update::cleanup_old();
        // 启动几秒后再查更新：让首屏先画出来，网络慢也不影响打开速度
        if this.settings.update_on_start {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                this.update(cx, |this, cx| this.check_update(cx)).ok();
            })
            .detach();
        }
        this
    }

    pub fn palette(&self) -> LeThemePalette {
        self.settings.theme.palette()
    }

    pub fn active_pane(&self) -> &EditorPaneState {
        match self.focused_pane {
            PaneId::Primary => &self.primary_pane,
            PaneId::Secondary => &self.secondary_pane,
        }
    }

    pub fn active_pane_mut(&mut self) -> &mut EditorPaneState {
        match self.focused_pane {
            PaneId::Primary => &mut self.primary_pane,
            PaneId::Secondary => &mut self.secondary_pane,
        }
    }

    pub fn active_doc_id(&self) -> Option<&str> {
        let id = self.active_pane().active_doc_id.as_deref()?;
        if id == SETTINGS_DOC_ID {
            None
        } else {
            Some(id)
        }
    }

    pub fn active_doc(&self) -> Option<&EditorDocument> {
        let id = self.active_doc_id()?;
        self.documents.iter().find(|d| d.id == id)
    }

    pub fn doc_by_id(&self, id: &str) -> Option<&EditorDocument> {
        self.documents.iter().find(|d| d.id == id)
    }

    pub fn doc_by_id_mut(&mut self, id: &str) -> Option<&mut EditorDocument> {
        self.documents.iter_mut().find(|d| d.id == id)
    }

    pub fn changed_files_count(&self) -> usize {
        self.documents
            .iter()
            .filter(|d| d.git_status.is_some() || d.is_dirty())
            .count()
    }

    pub fn append_log(&mut self, msg: impl Into<String>) {
        if self.output_logs.len() >= 40 {
            self.output_logs.remove(0);
        }
        self.output_logs.push(msg.into());
    }

    pub fn open_document(&mut self, doc_id: &str, line: Option<usize>, pane: Option<PaneId>) {
        // 切走之前先把当前标签的位置记下来
        self.remember_view_state();
        let target = pane.unwrap_or(self.focused_pane);
        match target {
            PaneId::Primary => self.primary_pane.open_doc(doc_id),
            PaneId::Secondary => self.secondary_pane.open_doc(doc_id),
        }
        if let Some(ln) = line {
            let p = match target {
                PaneId::Primary => &mut self.primary_pane,
                PaneId::Secondary => &mut self.secondary_pane,
            };
            p.cursor_line = ln.max(1);
            p.cursor_col = 1;
        }
        // 会话恢复：命中待恢复的文档时把光标放回去
        if let Some((path, line, col)) = self.pending_restore_cursor.clone()
            && self
                .doc_by_id(doc_id)
                .map(|d| d.path == path)
                .unwrap_or(false)
        {
            let p = match target {
                PaneId::Primary => &mut self.primary_pane,
                PaneId::Secondary => &mut self.secondary_pane,
            };
            p.cursor_line = line.max(1);
            p.cursor_col = col.max(1);
            self.pending_restore_cursor = None;
        }
        self.open_title_menu = None;
        self.open_status_menu = None;
        // 显式跳行优先；否则恢复该标签上次的光标与滚动
        if line.is_none() && self.pending_restore_cursor.is_none() {
            self.restore_view_state(doc_id);
        } else if let Some(rows) = self.doc_scrolls.get(
            &self
                .active_doc()
                .map(|d| d.path.clone())
                .unwrap_or_default(),
        ) {
            self.pending_scroll = Some(*rows);
        }
    }

    pub fn close_tab(&mut self, pane_id: PaneId, doc_id: &str) {
        match pane_id {
            PaneId::Primary => self.primary_pane.close_doc(doc_id),
            PaneId::Secondary => self.secondary_pane.close_doc(doc_id),
        }
        // 两个分屏都不再显示它了 = 用户真的关掉了这个标签。
        // 必须把文档从内存里摘掉，否则 `sync_backups` 每 2 秒还会把它写回缓存，
        // 下次启动又自动恢复——未命名标签只会越攒越多。
        if !self.doc_is_open(doc_id) {
            self.forget_doc(doc_id);
        }
    }

    /// 这个文档是否还挂在某个分屏的标签栏上。
    fn doc_is_open(&self, doc_id: &str) -> bool {
        self.primary_pane.tabs.iter().any(|t| t.doc_id == doc_id)
            || self.secondary_pane.tabs.iter().any(|t| t.doc_id == doc_id)
    }

    /// 彻底忘掉一个已关闭的文档：内存里的正文、标签栏之外的残留、磁盘上的热退出缓存。
    ///
    /// 只在"用户显式关标签"之后调用。切换工作区那种批量清空走的是 `close_doc`，
    /// 不经过这里——否则一次误切换就会把一堆没保存的稿子连缓存一起清掉。
    fn forget_doc(&mut self, doc_id: &str) {
        let Some(doc) = self.doc_by_id(doc_id) else {
            return;
        };
        let path = doc.path.clone();
        // 未命名文档在文件树里有个占位节点；真实文件的节点属于文件树，得留着
        let untitled = !Path::new(&path).is_file();

        self.documents.retain(|d| d.id != doc_id);
        if untitled {
            self.tree
                .retain(|node| node.doc_id.as_deref() != Some(doc_id));
        } else {
            self.pending_dirty_content.remove(&path);
        }

        backup::forget(&self.backup_dir, doc_id);
        // 签名清空，让下一次 sync 立刻按新的文档集合重写索引
        self.backup_signature.clear();
        self.append_log(format!("[backup] 已丢弃 {doc_id} 的未保存缓存"));
    }

    pub fn toggle_pin_tab(&mut self, pane_id: PaneId, doc_id: &str) {
        match pane_id {
            PaneId::Primary => self.primary_pane.toggle_pin(doc_id),
            PaneId::Secondary => self.secondary_pane.toggle_pin(doc_id),
        }
    }

    /// 关闭当前分屏的活动标签页。
    ///
    /// 只决定"关哪一个"：关掉之后活动标签回退到哪一个是 `EditorPaneState::close_doc` 的事。
    pub fn close_active_tab(&mut self) {
        let pane_id = self.focused_pane;
        let Some(doc_id) = self.active_pane().active_doc_id.clone() else {
            return;
        };
        self.close_tab(pane_id, &doc_id);
    }

    /// 关闭当前分屏里除活动标签页之外的所有标签页。
    pub fn close_other_tabs(&mut self) {
        let pane_id = self.focused_pane;
        let keep = self.active_pane().active_doc_id.clone();
        let others: Vec<String> = self
            .active_pane()
            .tabs
            .iter()
            .map(|t| t.doc_id.clone())
            .filter(|id| Some(id) != keep.as_ref())
            .collect();
        for id in others {
            self.close_tab(pane_id, &id);
        }
    }

    /// 关闭当前分屏的所有标签页。
    pub fn close_all_tabs(&mut self) {
        let pane_id = self.focused_pane;
        let ids: Vec<String> = self
            .active_pane()
            .tabs
            .iter()
            .map(|t| t.doc_id.clone())
            .collect();
        for id in ids {
            self.close_tab(pane_id, &id);
        }
    }

    /// 命令面板当前列出的文档（与 `ui/modals.rs` 的渲染、回车执行共用一个过滤）。
    ///
    /// 抽出来是因为"回车执行的那一项"必须和"眼睛看到的第一个"是同一个：
    /// 两边各写一份过滤条件，迟早会错位。
    pub fn palette_documents(&self, query: &str, cmd_mode: bool) -> Vec<EditorDocument> {
        if cmd_mode {
            return Vec::new();
        }
        let q = query.trim().to_lowercase();
        self.documents
            .iter()
            .filter(|d| {
                q.is_empty()
                    || d.name.to_lowercase().contains(&q)
                    || d.path.to_lowercase().contains(&q)
            })
            .take(8)
            .cloned()
            .collect()
    }

    /// 保存所有已修改的文档。
    ///
    /// 只读文档与大文件映射视图由 `save_doc` 自己跳过并写日志，这里先过滤掉，
    /// 免得好端端按了"保存全部"却在日志里刷一串"已跳过"。
    pub fn save_all_docs(&mut self) {
        let ids: Vec<String> = self
            .documents
            .iter()
            .filter(|d| d.is_dirty() && !d.read_only && !d.is_large())
            .map(|d| d.id.clone())
            .collect();
        let count = ids.len();
        for id in ids {
            self.save_doc(&id);
        }
        if count == 0 {
            self.append_log("[filesystem] 保存全部：没有需要保存的文档".to_string());
        } else {
            self.append_log(format!("[filesystem] 保存全部：{count} 个文档"));
        }
    }

    pub fn save_doc(&mut self, doc_id: &str) {
        if let Some(doc) = self.doc_by_id_mut(doc_id) {
            if doc.is_large() {
                self.append_log("[filesystem] 大文件为只读映射视图，保存已跳过".to_string());
                return;
            }
            if doc.read_only {
                self.append_log("[filesystem] 文档处于只读保护，保存已跳过".to_string());
                return;
            }
            doc.mark_saved();
            let path_str = doc.path.clone();
            let enc = doc.encoding;
            let eol = doc.line_ending;
            let content = doc.content.clone();
            if Path::new(&path_str).exists() {
                let _ = atomic_save_file(Path::new(&path_str), &content, enc, eol);
            }
            self.append_log(format!(
                "[filesystem] atomic_save -> {path_str} ({})",
                enc.label()
            ));
            // 存盘后把全文同步给语言服务器（出了 doc 的借用再调用）
            if let Some(client) = self.lsp.as_mut() {
                let _ = client.did_save(Path::new(&path_str), &content);
            }
        }
    }

    /// 把键盘焦点交回编辑器根视图，按键才会进入 `handle_key_down`。
    pub fn focus_editor(&self, window: &mut Window, cx: &mut gpui_kit::App) {
        self.focus_handle.focus(window, cx);
    }

    /// 打开「按路径打开文件」弹窗，并聚焦输入框。
    pub fn open_path_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_path_open = true;
        let handle = self.open_path_input.read(cx).focus_handle(cx);
        handle.focus(window, cx);
        cx.notify();
    }

    /// 异步打开文件夹作为工作区（资源管理器内容全部来自真实磁盘）。
    pub fn open_folder_async(&mut self, raw_path: String, cx: &mut Context<Self>) {
        let path_str = raw_path.trim().trim_matches('"').to_string();
        if path_str.is_empty() {
            return;
        }
        let path = PathBuf::from(&path_str);
        if !path.is_dir() {
            self.append_log(format!("[workspace] 不是目录: {path_str}"));
            return;
        }
        self.append_log(format!("[workspace] 正在索引 {path_str} ..."));
        let task_path = path.clone();
        let work = cx
            .background_executor()
            .spawn(async move { oxide_fs::scan_workspace(&task_path, 6, 5000) });
        self.workspace_root = Some(path.clone());
        self.refresh_git(cx);
        cx.spawn(async move |this, cx| {
            let tree = work.await;
            this.update(cx, |this, cx| {
                let count = count_tree_nodes(&tree);
                this.tree = tree;
                this.expanded_folders.clear();
                this.workspace_open = true;
                this.sidebar_open = true;
                this.active_view = ActivityView::Explorer;
                this.append_log(format!("[workspace] 已索引 {count} 个条目：{path_str}"));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 把最近列表写盘（失败只记日志，不影响编辑）。
    fn save_recent(&self) {
        if let Some(dir) = self.recent_path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // 落盘失败只记日志：最近列表不重要到值得打断编辑
        if let Ok(json) = serde_json::to_string_pretty(&self.recent_paths) {
            let _ = std::fs::write(&self.recent_path, json);
        }
    }

    fn push_recent_path(&mut self, path: &str) {
        self.recent_paths.retain(|p| p != path);
        self.recent_paths.insert(0, path.to_string());
        self.recent_paths.truncate(8);
        self.save_recent();
    }

    /// 异步打开文件：小文件读入内存可编辑，超过阈值走 mmap 只读虚拟化视图。
    pub fn open_file_async(&mut self, raw_path: String, cx: &mut Context<Self>) {
        if self.loading.is_some() {
            // 批量打开时排队，加载完成后自动继续。
            self.pending_opens.push_back(raw_path);
            self.pending_panes.push_back(None);
            return;
        }
        let path_str = raw_path.trim().trim_matches('"').to_string();
        if path_str.is_empty() {
            return;
        }
        let path = PathBuf::from(&path_str);

        if let Some(existing) = self
            .documents
            .iter()
            .find(|d| d.path == path_str || Path::new(&d.path) == path)
        {
            let id = existing.id.clone();
            self.open_document(&id, None, None);
            return;
        }

        let meta = match std::fs::metadata(&path) {
            Ok(meta) => meta,
            Err(err) => {
                self.append_log(format!("[filesystem] 打开失败: {path_str} ({err})"));
                return;
            }
        };
        if meta.is_dir() {
            self.append_log(format!(
                "[filesystem] {path_str} 是目录，暂不支持整目录打开"
            ));
            return;
        }

        // 二进制嗅探：命中就直接进十六进制视图，别当文本硬解成乱码
        if let Some(reason) = oxide_fs::sniff_binary(&path) {
            self.append_log(format!(
                "[filesystem] {path_str} 看起来是二进制文件（{reason}），已切换十六进制视图"
            ));
            self.open_hex_path(path_str, cx);
            return;
        }

        let total = meta.len();
        let threshold = (self.settings.large_file_threshold_mb as u64).saturating_mul(1024 * 1024);
        let mapped = total > threshold;
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| path_str.clone());

        let scanned = Arc::new(AtomicU64::new(0));
        let finished = Arc::new(AtomicBool::new(false));
        let cancel = Arc::new(AtomicBool::new(false));

        self.loading = Some(LoadingJob {
            name: name.clone(),
            total_bytes: total,
            scanned_bytes: 0,
            mapped,
            started: Instant::now(),
            cancel: cancel.clone(),
        });
        self.append_log(format!(
            "[filesystem] 异步加载 {name}（{}，{}）",
            human_bytes(total),
            if mapped {
                "mmap 大文件模式"
            } else {
                "读入内存"
            }
        ));

        let task_path = path.clone();
        let scanned_bg = scanned.clone();
        let finished_bg = finished.clone();
        let cancel_bg = cancel.clone();
        let work = cx.background_executor().spawn(async move {
            let outcome: Result<LoadedContent, String> = if mapped {
                LargeText::open(&task_path, &cancel_bg, |done, _total| {
                    scanned_bg.store(done, Ordering::Relaxed);
                })
                .map(Arc::new)
                .map(LoadedContent::Mapped)
                .map_err(|e| e.to_string())
            } else {
                load_file(&task_path, None)
                    .map(|(content, encoding, eol)| LoadedContent::InMemory {
                        content,
                        encoding,
                        eol,
                    })
                    .map_err(|e| e.to_string())
            };
            finished_bg.store(true, Ordering::Release);
            outcome
        });

        cx.spawn(async move |this, cx| {
            loop {
                let done = finished.load(Ordering::Acquire);
                let scanned_now = scanned.load(Ordering::Relaxed);
                this.update(cx, |this, cx| {
                    if let Some(job) = this.loading.as_mut() {
                        job.scanned_bytes = scanned_now;
                    }
                    cx.notify();
                })
                .ok();
                if done {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
            }

            let outcome = work.await;
            this.update(cx, |this, cx| {
                this.finish_file_load(path_str, name, total, outcome, cx);
            })
            .ok();
        })
        .detach();
    }

    /// 取消正在进行的大文件索引。
    pub fn cancel_loading(&mut self) {
        if let Some(job) = self.loading.as_ref() {
            job.cancel.store(true, Ordering::Relaxed);
            self.append_log(format!("[filesystem] 已请求取消加载 {}", job.name));
        }
    }

    fn finish_file_load(
        &mut self,
        path: String,
        name: String,
        total: u64,
        outcome: Result<LoadedContent, String>,
        cx: &mut Context<Self>,
    ) {
        let load_started = self.loading.as_ref().map(|job| job.started);
        self.loading = None;
        let id = format!("doc-file-{}", self.documents.len() + 1);
        match outcome {
            Ok(LoadedContent::InMemory {
                content,
                encoding,
                eol,
            }) => {
                let doc = EditorDocument {
                    id: id.clone(),
                    path: path.clone(),
                    name: name.clone(),
                    language: LanguageId::from_extension(&name),
                    saved_content: content.clone(),
                    content,
                    encoding,
                    saved_encoding: Some(encoding),
                    line_ending: eol,
                    version: 1,
                    read_only: false,
                    bookmarks: Vec::new(),
                    undo_stack: Vec::new(),
                    redo_stack: Vec::new(),
                    git_status: None,
                    large: None,
                };
                self.documents.push(doc);
            }
            Ok(LoadedContent::Mapped(large)) => {
                let line_ending = if large.has_crlf() {
                    LineEnding::Crlf
                } else {
                    LineEnding::Lf
                };
                let lines = large.line_count();
                let doc = EditorDocument {
                    id: id.clone(),
                    path: path.clone(),
                    name: name.clone(),
                    language: LanguageId::from_extension(&name),
                    content: String::new(),
                    saved_content: String::new(),
                    encoding: FileEncoding::Utf8,
                    saved_encoding: Some(FileEncoding::Utf8),
                    line_ending,
                    version: 1,
                    read_only: true,
                    bookmarks: Vec::new(),
                    undo_stack: Vec::new(),
                    redo_stack: Vec::new(),
                    git_status: None,
                    large: Some(large),
                };
                self.documents.push(doc);
                self.append_log(format!(
                    "[filesystem] 大文件已映射 {name}（{} / {lines} 行，只读 + 虚拟化渲染）",
                    human_bytes(total)
                ));
            }
            Err(err) => {
                self.append_log(format!("[filesystem] 加载失败 {name}: {err}"));
                if let Some(next) = self.pending_opens.pop_front() {
                    self.pending_pane = self.pending_panes.pop_front().flatten();
                    self.open_file_async(next, cx);
                }
                cx.notify();
                return;
            }
        }
        self.push_recent_path(&path);
        self.perf.load_ms = load_started
            .map(|t| t.elapsed().as_secs_f32() * 1000.0)
            .unwrap_or(0.0);
        // 恢复会话时按路径把光标与滚动灌进内存表，open_document 会自动应用
        if let Some(pos) = self.session_cursors.remove(&path) {
            self.doc_cursors.insert(path.clone(), pos);
        }
        if let Some(rows) = self.session_scroll.remove(&path) {
            self.doc_scrolls.insert(path.clone(), rows);
        }
        // 语言服务器在场时把新文档登记进去（先取信息，避免和 lsp 的可变借用打架）
        let lsp_target = self
            .doc_by_id(&id)
            .filter(|d| d.language == LanguageId::Rust)
            .map(|d| (d.path.clone(), d.content.clone()));
        if let (Some(client), Some((doc_path, text))) = (self.lsp.as_mut(), lsp_target) {
            let _ = client.did_open(Path::new(&doc_path), &text);
        }
        // 恢复"有未保存改动"的文件：磁盘内容当基线，缓存正文盖上去
        if let Some(cached) = self.pending_dirty_content.remove(&path)
            && let Some(doc) = self.doc_by_id_mut(&id)
        {
            doc.content = cached;
            doc.version += 1;
        }
        // 跳转定义时目标文件是"加载完才知道 doc_id"的，这里补一下
        let jump_line = self
            .pending_jump
            .as_ref()
            .filter(|(p, _)| *p == path)
            .map(|(_, line)| *line);
        if jump_line.is_some() {
            self.pending_jump = None;
        }
        let pane = self.pending_pane.take();
        self.open_document(&id, jump_line, pane);
        if let Some(next) = self.pending_opens.pop_front() {
            self.pending_pane = self.pending_panes.pop_front().flatten();
            self.open_file_async(next, cx);
        }
        cx.notify();
    }

    /// 在光标处粘贴剪贴板文本（支持多行，中文/emoji 都按字符列处理）。
    pub fn paste_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return;
        };
        if text.is_empty() {
            return;
        }
        // 有选区先删除，粘贴即替换。
        self.delete_selection();
        let Some(doc_id) = self.active_doc_id().map(ToOwned::to_owned) else {
            return;
        };
        let Some(doc) = self.doc_by_id(&doc_id).cloned() else {
            return;
        };
        if doc.is_large() || doc.read_only {
            self.append_log("[editor] 只读或大文件视图不支持粘贴".to_string());
            return;
        }

        let caret = TextPos::new(
            self.active_pane().cursor_line.max(1),
            self.active_pane().cursor_col.max(1),
        );
        let (next_content, next_caret) = insert_text(&doc.content, caret, &text);
        if let Some(target) = self.doc_by_id_mut(&doc_id) {
            let _ = target.apply_edit(next_content);
        }
        self.active_pane_mut().cursor_line = next_caret.line;
        self.active_pane_mut().cursor_col = next_caret.col;
        self.append_log("[editor] 已粘贴剪贴板内容".to_string());
        cx.notify();
    }

    // ——— 选区 ———

    pub fn selection_for_doc(&self, doc_id: &str) -> Option<&Selection> {
        self.selection.as_ref().filter(|s| s.doc_id == doc_id)
    }

    pub fn has_selection(&self) -> bool {
        self.selection.as_ref().is_some_and(|s| !s.is_empty())
    }

    pub fn set_caret(&mut self, pos: TextPos) {
        self.active_pane_mut().cursor_line = pos.line.max(1);
        self.active_pane_mut().cursor_col = pos.col.max(1);
    }

    /// 鼠标按下：以该点为锚点开始新选区（同时把光标放到这里）。
    pub fn begin_selection(&mut self, doc_id: &str, pos: TextPos) {
        self.selection = Some(Selection {
            doc_id: doc_id.to_string(),
            anchor: pos,
            head: pos,
        });
        self.dragging_selection = true;
        self.set_caret(pos);
    }

    /// 拖动中：更新活动端。
    pub fn extend_selection(&mut self, pos: TextPos) {
        if let Some(sel) = self.selection.as_mut() {
            sel.head = pos;
        }
        self.set_caret(pos);
    }

    /// 松开鼠标：零长度选区视为没有选区。
    pub fn finish_selection(&mut self) {
        self.dragging_selection = false;
        if self.selection.as_ref().is_some_and(|s| s.is_empty()) {
            self.selection = None;
        }
    }

    pub fn clear_selection(&mut self) {
        self.selection = None;
        self.dragging_selection = false;
    }

    // ——— 多光标 / 键盘选区 / 缩进 ———

    /// 一个缩进单元（软空格或硬 Tab）。
    pub fn indent_unit(&self) -> String {
        if self.settings.insert_spaces {
            " ".repeat(self.settings.tab_size)
        } else {
            "\t".to_string()
        }
    }

    /// 增加一个额外光标（Alt/Ctrl+点击）。与主光标重合时忽略。
    pub fn add_extra_cursor(&mut self, pos: TextPos) {
        let primary = TextPos::new(
            self.active_pane().cursor_line.max(1),
            self.active_pane().cursor_col.max(1),
        );
        if pos == primary {
            return;
        }
        let cursor = ExtraCursor {
            anchor: pos,
            head: pos,
        };
        if !self.extra_cursors.contains(&cursor) {
            self.extra_cursors.push(cursor);
        }
    }

    /// 所有光标的字节区间：**0 号位永远是主光标**，其余按额外光标顺序。
    fn cursor_ranges(&self, doc_id: &str, content: &str) -> Vec<(usize, usize)> {
        let mut ranges = Vec::with_capacity(self.extra_cursors.len() + 1);
        if let Some(sel) = self.selection_for_doc(doc_id).filter(|s| !s.is_empty()) {
            let (a, b) = sel.ordered();
            ranges.push((pos_to_byte(content, a), pos_to_byte(content, b)));
        } else {
            let caret = TextPos::new(
                self.active_pane().cursor_line.max(1),
                self.active_pane().cursor_col.max(1),
            );
            let off = pos_to_byte(content, caret);
            ranges.push((off, off));
        }
        for extra in &self.extra_cursors {
            ranges.push((
                pos_to_byte(content, extra.anchor),
                pos_to_byte(content, extra.head),
            ));
        }
        ranges
    }

    /// 用同一个操作处理所有光标。
    ///
    /// 真正干活的是 `oxide_core::apply_multi_edit`（纯文本、有单测），
    /// 这里只负责把结果写回文档并把光标位置摆好。
    pub fn apply_multi_cursor_edit(&mut self, op: EditOp) -> bool {
        let Some(doc_id) = self.active_doc_id().map(ToOwned::to_owned) else {
            return false;
        };
        let Some(doc) = self.doc_by_id(&doc_id).cloned() else {
            return false;
        };
        if doc.is_large() || doc.read_only {
            self.append_log("[editor] 只读或大文件视图不支持多光标编辑".to_string());
            return false;
        }
        let content = doc.content.clone();
        let ranges = self.cursor_ranges(&doc_id, &content);
        let indent = self.indent_unit();
        let (next_content, carets) = apply_multi_edit(&content, &ranges, &op, &indent);
        if next_content == content && carets.len() == ranges.len() {
            // 什么都没变（例如在文件开头按退格）：仍然要把多余光标留住
            return false;
        }
        if let Some(target) = self.doc_by_id_mut(&doc_id) {
            let _ = target.apply_edit(next_content.clone());
        }
        let primary = byte_to_pos(&next_content, carets[0]);
        self.selection = None;
        self.set_caret(primary);
        let mut extras = Vec::new();
        for caret in carets.iter().skip(1) {
            let pos = byte_to_pos(&next_content, *caret);
            if pos == primary {
                continue;
            }
            let cursor = ExtraCursor {
                anchor: pos,
                head: pos,
            };
            if !extras.contains(&cursor) {
                extras.push(cursor);
            }
        }
        self.extra_cursors = extras;
        self.dragging_selection = false;
        true
    }

    /// 多光标复制：每个光标一段（有选区取选区，无选区取整行），用换行拼接。
    pub fn copy_selection_multi(&mut self, cx: &mut Context<Self>) -> bool {
        if self.extra_cursors.is_empty() {
            return self.copy_selection(cx);
        }
        let Some(doc) = self.active_doc().cloned() else {
            return false;
        };
        let content = doc.content.clone();
        let ranges = self.cursor_ranges(&doc.id, &content);
        let mut parts: Vec<String> = Vec::with_capacity(ranges.len());
        for (start, end) in ranges {
            let (start, end) = (start.min(content.len()), end.min(content.len()));
            if end > start {
                parts.push(content[start..end].to_string());
            } else {
                // 没有选区时取整行，和 VS Code 的多光标复制手感一致
                let line_start = line_start_offset(&content, start);
                let line_end = line_end_offset(&content, start);
                parts.push(content[line_start..line_end].to_string());
            }
        }
        if parts.is_empty() {
            return false;
        }
        let joined = parts.join("\n");
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(joined));
        self.append_log(format!("[editor] 已复制 {} 段光标内容", parts.len()));
        true
    }

    /// 多光标剪切：先按多光标复制，再把所有选区清空（无选区时只复制、不删行）。
    pub fn cut_selection_multi(&mut self, cx: &mut Context<Self>) -> bool {
        if self.extra_cursors.is_empty() {
            return self.cut_selection(cx);
        }
        let Some(doc) = self.active_doc().cloned() else {
            return false;
        };
        let ranges = self.cursor_ranges(&doc.id, &doc.content);
        if !self.copy_selection_multi(cx) {
            return false;
        }
        if ranges.iter().all(|(s, e)| s == e) {
            return true;
        }
        self.apply_multi_cursor_edit(EditOp::Insert(String::new()));
        true
    }

    /// Ctrl+D：选中光标所在词；再按一次把下一个出现加成额外选区。
    pub fn select_next_occurrence(&mut self) -> bool {
        let Some(doc_id) = self.active_doc_id().map(ToOwned::to_owned) else {
            return false;
        };
        let Some(doc) = self.doc_by_id(&doc_id).cloned() else {
            return false;
        };
        let content = doc.content.clone();

        // 选什么：已有选区就用选区文本，否则取光标所在的词
        let (needle, primary_range) =
            match self.selection_for_doc(&doc_id).filter(|s| !s.is_empty()) {
                Some(sel) => {
                    let (a, b) = sel.ordered();
                    let (sa, sb) = (pos_to_byte(&content, a), pos_to_byte(&content, b));
                    (content[sa..sb].to_string(), (sa, sb))
                }
                None => {
                    let caret = TextPos::new(
                        self.active_pane().cursor_line.max(1),
                        self.active_pane().cursor_col.max(1),
                    );
                    let off = pos_to_byte(&content, caret);
                    let Some((sa, sb)) = word_at(&content, off) else {
                        return false;
                    };
                    (content[sa..sb].to_string(), (sa, sb))
                }
            };
        if needle.is_empty() || needle.contains('\n') {
            return false;
        }

        // 已经占用的区间（主选区 + 额外光标）跳过，避免同一个词加两次
        let mut taken: Vec<(usize, usize)> = vec![primary_range];
        for extra in &self.extra_cursors {
            taken.push((
                pos_to_byte(&content, extra.anchor),
                pos_to_byte(&content, extra.head),
            ));
        }
        let from = taken
            .iter()
            .map(|(_, b)| *b)
            .max()
            .unwrap_or(primary_range.1);
        let Some(mut hit) = find_next_occurrence(&content, &needle, from) else {
            return false;
        };
        // 命中已占用区间就继续往后找，最多绕一圈
        let mut guard = 0;
        while taken
            .iter()
            .any(|&(a, b)| hit < b && hit + needle.len() > a)
            && guard < 64
        {
            guard += 1;
            match find_next_occurrence(&content, &needle, hit + needle.len()) {
                Some(next) if next != hit => hit = next,
                _ => return false,
            }
        }

        // 第一次按：把当前词变成主选区，光标落在词尾
        if self.selection.as_ref().is_none_or(|s| s.is_empty()) {
            let a = byte_to_pos(&content, primary_range.0);
            let b = byte_to_pos(&content, primary_range.1);
            self.selection = Some(Selection {
                doc_id: doc_id.clone(),
                anchor: a,
                head: b,
            });
            self.set_caret(b);
        }
        self.extra_cursors.push(ExtraCursor {
            anchor: byte_to_pos(&content, hit),
            head: byte_to_pos(&content, hit + needle.len()),
        });
        self.append_log(format!(
            "[editor] 已选中下一个出现「{}」（共 {} 处）",
            needle,
            self.extra_cursors.len() + 1
        ));
        true
    }

    /// 所有键盘移动的唯一入口：`extend` 为真时扩展选区。
    fn move_caret(&mut self, doc_id: &str, to: TextPos, extend: bool) {
        let caret = TextPos::new(
            self.active_pane().cursor_line.max(1),
            self.active_pane().cursor_col.max(1),
        );
        if extend {
            match self.selection.as_mut() {
                Some(sel) if sel.doc_id == doc_id => sel.head = to,
                _ => {
                    self.selection = Some(Selection {
                        doc_id: doc_id.to_string(),
                        anchor: caret,
                        head: to,
                    });
                }
            }
        } else {
            self.selection = None;
            self.extra_cursors.clear();
        }
        self.set_caret(to);
    }

    /// 带修饰键的光标移动 / 删除。
    ///
    /// 键位取舍（Windows 习惯优先于规格里的 macOS 写法）：
    /// - `Ctrl/Alt + ←/→`：词级移动（规格要 Alt+Arrow，Windows 用户习惯 Ctrl，两个都认）
    /// - `Ctrl + ←/→` 在行首行尾时退化为行首/行尾，避免"卡住不动"
    /// - `Home/End` 行首行尾，`Ctrl+Home/End` 文档首尾（规格里的 Cmd+Arrow）
    /// - `Ctrl/Alt + Backspace/Delete` 删词，`Shift+Backspace` 删到行首
    /// - 任意方向键 + `Shift`：扩展选区
    fn handle_modified_edit_key(
        &mut self,
        event: &KeyDownEvent,
        doc_id: &str,
        content: &str,
    ) -> bool {
        let key = event.keystroke.key.as_str();
        let mods = &event.keystroke.modifiers;
        let ctrl = mods.control || mods.platform;
        let shift = mods.shift;
        let alt = mods.alt;
        // 纯 Tab 交给缩进逻辑，这里只管带修饰键的移动/删除
        if !(ctrl
            || alt
            || (shift
                && matches!(
                    key,
                    "left" | "right" | "up" | "down" | "home" | "end" | "backspace"
                )))
        {
            return false;
        }

        let caret_pos = TextPos::new(
            self.active_pane().cursor_line.max(1),
            self.active_pane().cursor_col.max(1),
        );
        let caret = pos_to_byte(content, caret_pos);
        let (sel_start, sel_end) = match self.selection_for_doc(doc_id).filter(|s| !s.is_empty()) {
            Some(sel) => {
                let (a, b) = sel.ordered();
                (pos_to_byte(content, a), pos_to_byte(content, b))
            }
            None => (caret, caret),
        };

        // 上/下：按行移动；Ctrl 跳到文档首尾
        if matches!(key, "up" | "down") {
            let lines: Vec<&str> = content.split('\n').collect();
            let line = self.active_pane().cursor_line.max(1);
            let col = self.active_pane().cursor_col.max(1);
            let target_line = if ctrl {
                if key == "up" { 1 } else { lines.len().max(1) }
            } else if key == "up" {
                line.saturating_sub(1).max(1)
            } else {
                (line + 1).min(lines.len().max(1))
            };
            let target_col = if ctrl {
                if key == "up" {
                    1
                } else {
                    lines[target_line - 1].chars().count() + 1
                }
            } else {
                col.min(lines[target_line - 1].chars().count() + 1)
            };
            self.move_caret(doc_id, TextPos::new(target_line, target_col), shift);
            return true;
        }

        // 左/右/Home/End → 目标字节
        let target: Option<usize> = match key {
            "left" => Some(if alt || ctrl {
                prev_word_offset(content, caret)
            } else if !shift && sel_start != sel_end {
                sel_start
            } else {
                content[..caret]
                    .char_indices()
                    .next_back()
                    .map(|(i, _)| i)
                    .unwrap_or(0)
            }),
            "right" => Some(if alt || ctrl {
                next_word_offset(content, caret)
            } else if !shift && sel_start != sel_end {
                sel_end
            } else {
                content[caret..]
                    .chars()
                    .next()
                    .map(|c| caret + c.len_utf8())
                    .unwrap_or(caret)
            }),
            "home" => Some(if ctrl {
                0
            } else {
                line_start_offset(content, caret)
            }),
            "end" => Some(if ctrl {
                content.len()
            } else {
                line_end_offset(content, caret)
            }),
            _ => None,
        };
        if let Some(off) = target {
            self.move_caret(doc_id, byte_to_pos(content, off), shift);
            return true;
        }

        // 删除：Alt 删词、Shift+Backspace 删到行首
        if key == "backspace" && (alt || shift) {
            let (next_content, new_off) = if alt {
                delete_word_backward(content, caret)
            } else {
                delete_to_line_start(content, caret)
            };
            if let Some(doc) = self.doc_by_id_mut(doc_id) {
                let _ = doc.apply_edit(next_content.clone());
            }
            let pos = byte_to_pos(&next_content, new_off);
            self.selection = None;
            self.set_caret(pos);
            self.ensure_cursor_visible();
            return true;
        }
        if key == "delete" && alt {
            let (next_content, new_off) = delete_word_forward(content, caret);
            if let Some(doc) = self.doc_by_id_mut(doc_id) {
                let _ = doc.apply_edit(next_content.clone());
            }
            let pos = byte_to_pos(&next_content, new_off);
            self.selection = None;
            self.set_caret(pos);
            self.ensure_cursor_visible();
            return true;
        }
        false
    }

    /// 另存为：弹原生保存框，写盘后把文档改指向新路径。
    pub fn save_document_as(&mut self, cx: &mut Context<Self>) {
        let Some(doc_id) = self.active_doc_id().map(ToOwned::to_owned) else {
            return;
        };
        let Some(doc) = self.doc_by_id(&doc_id).cloned() else {
            return;
        };
        if doc.is_large() {
            self.append_log("[filesystem] 大文件映射视图不支持另存为".to_string());
            return;
        }
        let default_dir = Path::new(&doc.path)
            .parent()
            .map(Path::to_path_buf)
            .or_else(|| self.workspace_root.clone())
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."));
        let suggested = doc.name.clone();
        let content = doc.content.clone();
        let encoding = doc.encoding;
        let eol = doc.line_ending;
        let receiver = cx.prompt_for_new_path(&default_dir, Some(&suggested));
        cx.spawn(async move |this, cx| match receiver.await {
            Ok(Ok(Some(path))) => {
                this.update(cx, |this, cx| {
                    match atomic_save_file(&path, &content, encoding, eol) {
                        Ok(()) => {
                            let name = path
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            let path_str = path.display().to_string();
                            if let Some(d) = this.doc_by_id_mut(&doc_id) {
                                d.path = path_str.clone();
                                d.name = name;
                                d.mark_saved();
                            }
                            this.push_recent_path(&path_str);
                            this.notify_status(format!("已另存为 {path_str}"), cx);
                        }
                        Err(err) => this.append_log(format!("[filesystem] 另存为失败: {err}")),
                    }
                    cx.notify();
                })
                .ok();
            }
            Ok(Ok(None)) => {}
            Ok(Err(err)) => {
                this.update(cx, |this, cx| {
                    this.append_log(format!("[filesystem] 保存对话框失败: {err}"));
                    cx.notify();
                })
                .ok();
            }
            Err(_) => {}
        })
        .detach();
    }

    /// 把当前会话写成工作区文件（`.oxide-workspace`，就是 session 的同构 JSON）。
    pub fn save_workspace_as(&mut self, cx: &mut Context<Self>) {
        let dir = self
            .workspace_root
            .clone()
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."));
        let payload = self.session_snapshot();
        let receiver = cx.prompt_for_new_path(&dir, Some("workspace.oxide-workspace"));
        cx.spawn(async move |this, cx| match receiver.await {
            Ok(Ok(Some(path))) => {
                match std::fs::write(&path, &payload) {
                    Ok(()) => this
                        .update(cx, |this, cx| {
                            this.notify_status(format!("工作区已保存到 {}", path.display()), cx);
                            cx.notify();
                        })
                        .ok(),
                    Err(err) => this
                        .update(cx, |this, cx| {
                            this.append_log(format!("[workspace] 保存失败: {err}"));
                            cx.notify();
                        })
                        .ok(),
                };
            }
            Ok(Ok(None)) => {}
            Ok(Err(err)) => {
                this.update(cx, |this, cx| {
                    this.append_log(format!("[workspace] 保存对话框失败: {err}"));
                    cx.notify();
                })
                .ok();
            }
            Err(_) => {}
        })
        .detach();
    }

    /// 打开工作区文件：替换当前标签，恢复根目录、标签、光标、滚动与分屏。
    pub fn open_workspace(&mut self, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("打开工作区".into()),
        });
        cx.spawn(async move |this, cx| match receiver.await {
            Ok(Ok(Some(paths))) => {
                if let Some(path) = paths.first() {
                    let text = std::fs::read_to_string(path).unwrap_or_default();
                    let session: Option<SessionFile> = serde_json::from_str(&text).ok();
                    this.update(cx, |this, cx| match session {
                        Some(session) => this.apply_workspace(session, cx),
                        None => this.append_log(format!(
                            "[workspace] {} 不是有效的工作区文件",
                            path.display()
                        )),
                    })
                    .ok();
                }
            }
            Ok(Ok(None)) => {}
            Ok(Err(err)) => {
                this.update(cx, |this, cx| {
                    this.append_log(format!("[workspace] 打开对话框失败: {err}"));
                    cx.notify();
                })
                .ok();
            }
            Err(_) => {}
        })
        .detach();
    }

    /// 用一份会话内容替换当前工作区。
    fn apply_workspace(&mut self, session: SessionFile, cx: &mut Context<Self>) {
        // 先清空现有标签，避免新旧混在一起。
        // 这里直接调窗格的 `close_doc` 而不是 `close_tab`：切工作区不等于"用户关掉了这些稿子"，
        // 没保存的文档要留在内存和热退出缓存里，回来还能捞。
        for pane in [PaneId::Primary, PaneId::Secondary] {
            let ids: Vec<String> = match pane {
                PaneId::Primary => self
                    .primary_pane
                    .tabs
                    .iter()
                    .map(|t| t.doc_id.clone())
                    .collect(),
                PaneId::Secondary => self
                    .secondary_pane
                    .tabs
                    .iter()
                    .map(|t| t.doc_id.clone())
                    .collect(),
            };
            for id in ids {
                match pane {
                    PaneId::Primary => self.primary_pane.close_doc(&id),
                    PaneId::Secondary => self.secondary_pane.close_doc(&id),
                }
            }
        }
        self.session_cursors = session
            .cursors
            .iter()
            .map(|(k, v)| (k.clone(), *v))
            .collect();
        self.session_scroll = session
            .scroll
            .iter()
            .map(|(k, v)| (k.clone(), *v))
            .collect();
        self.split_direction = match session.split.as_deref() {
            Some("horizontal") => SplitDirection::Horizontal,
            Some("vertical") => SplitDirection::Vertical,
            _ => SplitDirection::None,
        };
        if let Some(root) = session.workspace.clone() {
            self.open_folder_async(root, cx);
        }
        for path in &session.tabs {
            self.open_file_async(path.clone(), cx);
        }
        if self.split_direction != SplitDirection::None {
            let mut secondary: Vec<String> = session.secondary_tabs.clone();
            if let Some(active) = session.secondary_active.clone()
                && !secondary.contains(&active)
            {
                secondary.push(active);
            }
            for path in secondary {
                self.pending_opens.push_back(path);
                self.pending_panes.push_back(Some(PaneId::Secondary));
            }
        }
        self.append_log("[workspace] 已载入工作区".to_string());
        cx.notify();
    }

    /// 启动语言服务器（默认 rust-analyzer，可用 `OXIDE_LSP` 指定）。
    pub fn start_lsp(&mut self, cx: &mut Context<Self>) {
        if self.lsp.is_some() {
            self.lsp_started = true;
            return;
        }
        let Some(root) = self
            .workspace_root
            .clone()
            .or_else(|| std::env::current_dir().ok())
        else {
            self.append_log("[lsp] 没有可用的工作区目录".to_string());
            return;
        };
        let program = std::env::var("OXIDE_LSP").unwrap_or_else(|_| "rust-analyzer".to_string());
        match oxide_lsp::LspClient::spawn(&program, &root) {
            Ok(client) => {
                self.append_log(format!(
                    "[lsp] 已启动 {program}（工作区 {}）",
                    root.display()
                ));
                self.lsp = Some(client);
                self.lsp_started = true;
                // 把已经打开的 Rust 文档补一遍 didOpen，否则服务器不知道它们存在
                let opened: Vec<(String, String)> = self
                    .documents
                    .iter()
                    .filter(|d| d.language == LanguageId::Rust && !d.path.is_empty())
                    .map(|d| (d.path.clone(), d.content.clone()))
                    .collect();
                if let Some(client) = self.lsp.as_mut() {
                    for (path, text) in opened {
                        let _ = client.did_open(Path::new(&path), &text);
                    }
                }
                self.notify_status(format!("语言服务器已启动：{program}"), cx);
            }
            Err(err) => {
                self.lsp_started = false;
                self.append_log(format!("[lsp] {err}"));
                self.notify_status("语言服务器启动失败（详见输出面板）", cx);
            }
        }
        cx.notify();
    }

    /// 停掉语言服务器（状态栏再点一次）。
    pub fn stop_lsp(&mut self, cx: &mut Context<Self>) {
        if self.lsp.take().is_some() {
            self.append_log("[lsp] 已停止语言服务器".to_string());
        }
        self.lsp_started = false;
        cx.notify();
    }

    /// 请求补全（Ctrl+Space）。
    pub fn request_completion(&mut self, cx: &mut Context<Self>) {
        if self.lsp.is_none() {
            self.notify_status("语言服务器没启动（点状态栏 LSP）", cx);
            return;
        }
        let Some(doc) = self.active_doc().cloned() else {
            return;
        };
        if doc.language != LanguageId::Rust || doc.path.is_empty() {
            self.notify_status("补全目前只对 Rust 文件生效", cx);
            return;
        }
        let caret = TextPos::new(
            self.active_pane().cursor_line.max(1),
            self.active_pane().cursor_col.max(1),
        );
        let utf16 = oxide_core::pos_to_utf16(&doc.content, caret);
        let Some(client) = self.lsp.as_mut() else {
            return;
        };
        match client.completion(Path::new(&doc.path), caret.line - 1, utf16) {
            Ok(id) => {
                self.lsp_requests.insert(id, LspRequestKind::Completion);
                self.notify_status("正在请求补全…", cx);
            }
            Err(err) => self.append_log(format!("[lsp] 补全请求失败: {err}")),
        }
        cx.notify();
    }

    /// 请求跳转定义（F12）。
    pub fn request_definition(&mut self, cx: &mut Context<Self>) {
        if self.lsp.is_none() {
            self.notify_status("语言服务器没启动（点状态栏 LSP）", cx);
            return;
        }
        let Some(doc) = self.active_doc().cloned() else {
            return;
        };
        if doc.path.is_empty() {
            return;
        }
        let caret = TextPos::new(
            self.active_pane().cursor_line.max(1),
            self.active_pane().cursor_col.max(1),
        );
        let utf16 = oxide_core::pos_to_utf16(&doc.content, caret);
        let Some(client) = self.lsp.as_mut() else {
            return;
        };
        match client.definition(Path::new(&doc.path), caret.line - 1, utf16) {
            Ok(id) => {
                self.lsp_requests.insert(id, LspRequestKind::Definition);
                self.notify_status("正在查找定义…", cx);
            }
            Err(err) => self.append_log(format!("[lsp] 跳转请求失败: {err}")),
        }
        cx.notify();
    }

    /// 应用补全：把光标前正在输入的词替换成候选文本。
    pub fn apply_completion(&mut self, cx: &mut Context<Self>) {
        let Some(popup) = self.completion.take() else {
            return;
        };
        let Some(item) = popup.items.get(popup.selected).cloned() else {
            return;
        };
        let Some(doc_id) = self.active_doc_id().map(ToOwned::to_owned) else {
            return;
        };
        let Some(doc) = self.doc_by_id(&doc_id).cloned() else {
            return;
        };
        if doc.read_only || doc.is_large() {
            return;
        }
        let caret = TextPos::new(
            self.active_pane().cursor_line.max(1),
            self.active_pane().cursor_col.max(1),
        );
        let caret_byte = pos_to_byte(&doc.content, caret);
        // 往左吃掉正在输入的标识符，作为替换范围
        let mut start = caret_byte;
        while start > 0 {
            let prev = doc.content[..start]
                .char_indices()
                .next_back()
                .map(|(i, _)| i)
                .unwrap_or(0);
            let ch = doc.content[prev..start].chars().next().unwrap_or(' ');
            if ch.is_alphanumeric() || ch == '_' {
                start = prev;
            } else {
                break;
            }
        }
        let mut next = String::with_capacity(doc.content.len() + item.insert_text.len());
        next.push_str(&doc.content[..start]);
        next.push_str(&item.insert_text);
        next.push_str(&doc.content[caret_byte..]);
        let caret_after = byte_to_pos(&next, start + item.insert_text.len());
        if let Some(target) = self.doc_by_id_mut(&doc_id) {
            let _ = target.apply_edit(next);
        }
        self.set_caret(caret_after);
        self.append_log(format!("[lsp] 已插入补全项 {}", item.label));
        cx.notify();
    }

    /// 跳到定义位置：文件已开就直接跳，没开就先加载再跳。
    fn jump_to_definition(&mut self, path: String, line: usize, cx: &mut Context<Self>) {
        if let Some(doc_id) = self
            .documents
            .iter()
            .find(|d| d.path == path || Path::new(&d.path) == Path::new(&path))
            .map(|d| d.id.clone())
        {
            self.open_document(&doc_id, Some(line), None);
            self.ensure_cursor_visible();
            self.notify_status(format!("已跳到定义（第 {line} 行）"), cx);
        } else {
            self.pending_jump = Some((path.clone(), line));
            self.open_file_async(path, cx);
            self.notify_status("已打开定义所在文件", cx);
        }
        cx.notify();
    }

    /// 轮询语言服务器消息：诊断 + 补全/跳转的响应。
    pub fn poll_lsp(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.lsp.as_mut() else {
            return;
        };
        let messages = client.drain();
        let alive = client.is_alive();
        if messages.is_empty() && alive {
            return;
        }
        let mut updated = false;
        for message in messages {
            match message {
                oxide_lsp::Incoming::Diagnostics { path, items } => {
                    self.diagnostics.retain(|d| d.path != path);
                    let doc_id = self
                        .documents
                        .iter()
                        .find(|d| d.path == path)
                        .map(|d| d.id.clone())
                        .unwrap_or_default();
                    for (idx, item) in items.iter().enumerate() {
                        self.diagnostics.push(DiagnosticItem {
                            id: format!("lsp-{}-{idx}", item.path),
                            severity: match item.severity {
                                1 => oxide_ai_mcp::DiagnosticSeverity::Error,
                                2 => oxide_ai_mcp::DiagnosticSeverity::Warning,
                                _ => oxide_ai_mcp::DiagnosticSeverity::Info,
                            },
                            doc_id: doc_id.clone(),
                            path: item.path.clone(),
                            line: item.line,
                            col: item.col,
                            source: item.source.clone(),
                            message: item.message.clone(),
                        });
                    }
                    updated = true;
                }
                oxide_lsp::Incoming::Response { id, result } => {
                    match self.lsp_requests.remove(&id) {
                        Some(LspRequestKind::Completion) => {
                            let items = oxide_lsp::parse_completions(&result);
                            if items.is_empty() {
                                self.notify_status("没有补全候选", cx);
                            } else {
                                let n = items.len();
                                self.completion = Some(CompletionPopup { items, selected: 0 });
                                self.append_log(format!("[lsp] 补全候选 {n} 条"));
                            }
                        }
                        Some(LspRequestKind::Definition) => {
                            match oxide_lsp::parse_definition(&result) {
                                Some((path, line, _col)) => {
                                    self.jump_to_definition(path, line, cx);
                                }
                                None => self.notify_status("没有找到定义", cx),
                            }
                        }
                        None => {}
                    }
                    updated = true;
                }
                oxide_lsp::Incoming::Log(text) => {
                    self.append_log(format!("[lsp] {text}"));
                    updated = true;
                }
            }
        }
        if !alive {
            self.append_log("[lsp] 语言服务器已退出".to_string());
            self.lsp = None;
            self.lsp_started = false;
            updated = true;
        }
        if updated {
            cx.notify();
        }
    }

    /// 外部修改检测：每 ~2 秒比对一次磁盘 mtime/size。
    ///
    /// 干净文档静默重载；有未保存改动就挂起提示，不擅自覆盖用户的编辑。
    pub fn check_external_changes(&mut self, cx: &mut Context<Self>) {
        // 未保存内容落缓存：崩溃/强杀之后还能捞回来
        self.sync_backups();
        // 插件热重载：脚本改了就重新加载（不需要手动点刷新）
        let reloaded = self.plugin_host.hot_reload();
        if !reloaded.is_empty() {
            self.sync_plugins();
            self.append_log(format!(
                "[plugin] 检测到改动并重载: {}",
                reloaded.join(", ")
            ));
            self.notify_status(format!("插件已热重载：{}", reloaded.join(", ")), cx);
        }
        let docs: Vec<(String, String, bool)> = self
            .documents
            .iter()
            .filter(|d| !d.path.is_empty() && !d.is_large())
            .map(|d| (d.id.clone(), d.path.clone(), d.is_dirty()))
            .collect();
        let mut reload: Vec<(String, String)> = Vec::new();
        let mut conflict: Option<String> = None;
        for (id, path, dirty) in docs {
            let Ok(meta) = std::fs::metadata(&path) else {
                continue;
            };
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let stamp = (mtime, meta.len());
            match self.external_stamps.get(&id) {
                Some(&old) if old != stamp => {
                    self.external_stamps.insert(id.clone(), stamp);
                    if dirty {
                        conflict = Some(path);
                    } else {
                        reload.push((id, path));
                    }
                }
                None => {
                    self.external_stamps.insert(id, stamp);
                }
                _ => {}
            }
        }
        for (id, path) in reload {
            match oxide_fs::load_file(Path::new(&path), None) {
                Ok((content, enc, eol)) => {
                    if let Some(doc) = self.doc_by_id_mut(&id) {
                        doc.content = content.clone();
                        doc.saved_content = content;
                        doc.encoding = enc;
                        doc.saved_encoding = Some(enc);
                        doc.line_ending = eol;
                    }
                    self.append_log(format!("[watch] 检测到外部修改，已重新加载 {path}"));
                    cx.notify();
                }
                Err(err) => self.append_log(format!("[watch] 重新加载失败 {path}: {err}")),
            }
        }
        if let Some(path) = conflict
            && self.external_change.is_none()
        {
            self.external_change = Some(path);
            cx.notify();
        }
    }

    /// 接受磁盘上的版本（丢弃本地未保存改动）。
    pub fn accept_external_change(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.external_change.take()
            && let Some(doc) = self.documents.iter().find(|d| d.path == path).cloned()
            && let Ok((content, enc, eol)) = oxide_fs::load_file(Path::new(&path), None)
            && let Some(target) = self.doc_by_id_mut(&doc.id)
        {
            target.content = content.clone();
            target.saved_content = content;
            target.encoding = enc;
            target.saved_encoding = Some(enc);
            target.line_ending = eol;
            self.append_log(format!("[watch] 已用磁盘版本覆盖 {path}"));
        }
        cx.notify();
    }

    /// 标签拖拽换位。
    pub fn move_tab(&mut self, pane_id: PaneId, from_doc: &str, to_doc: &str) {
        let pane = match pane_id {
            PaneId::Primary => &mut self.primary_pane,
            PaneId::Secondary => &mut self.secondary_pane,
        };
        let Some(from) = pane.tabs.iter().position(|t| t.doc_id == from_doc) else {
            return;
        };
        let Some(to) = pane.tabs.iter().position(|t| t.doc_id == to_doc) else {
            return;
        };
        if from == to {
            return;
        }
        let tab = pane.tabs.remove(from);
        pane.tabs.insert(to, tab);
    }

    /// 把标签拖到另一个分屏（同分屏内直接走 `move_tab`）。
    ///
    /// 一个文档可以被两个分屏同时打开（共享文档池），所以这里搬的是"标签"，不是文档。
    pub fn move_tab_across(
        &mut self,
        from_pane: PaneId,
        from_doc: &str,
        to_pane: PaneId,
        to_doc: &str,
    ) {
        if from_pane == to_pane {
            self.move_tab(from_pane, from_doc, to_doc);
            return;
        }
        let src = match from_pane {
            PaneId::Primary => &mut self.primary_pane,
            PaneId::Secondary => &mut self.secondary_pane,
        };
        let Some(pos) = src.tabs.iter().position(|t| t.doc_id == from_doc) else {
            return;
        };
        let tab = src.tabs.remove(pos);
        if src.active_doc_id.as_deref() == Some(from_doc) {
            let fallback = src
                .tabs
                .get(pos.min(src.tabs.len().saturating_sub(1)))
                .map(|t| t.doc_id.clone());
            src.active_doc_id = fallback;
        }
        let dst = match to_pane {
            PaneId::Primary => &mut self.primary_pane,
            PaneId::Secondary => &mut self.secondary_pane,
        };
        let insert_at = dst
            .tabs
            .iter()
            .position(|t| t.doc_id == to_doc)
            .unwrap_or(dst.tabs.len());
        let doc_id = tab.doc_id.clone();
        dst.tabs.insert(insert_at, tab);
        dst.active_doc_id = Some(doc_id);
        // 没有分屏时拖过去就顺手把分屏打开，否则标签会"消失"在一个看不见的 pane 里
        if self.split_direction == SplitDirection::None {
            self.split_direction = SplitDirection::Horizontal;
        }
        self.focused_pane = to_pane;
        self.append_log(format!(
            "[tabs] 已把标签移到{}分屏",
            match to_pane {
                PaneId::Primary => "主",
                PaneId::Secondary => "副",
            }
        ));
    }

    /// 切换标签页（Ctrl+Tab / Ctrl+Shift+Tab / Ctrl+] / Ctrl+[）。
    pub fn cycle_tab(&mut self, forward: bool) {
        let ids: Vec<String> = self
            .active_pane()
            .tabs
            .iter()
            .map(|t| t.doc_id.clone())
            .collect();
        if ids.len() < 2 {
            return;
        }
        let current = self.active_pane().active_doc_id.clone();
        let idx = current
            .as_ref()
            .and_then(|id| ids.iter().position(|x| x == id))
            .unwrap_or(0);
        let next = if forward {
            (idx + 1) % ids.len()
        } else {
            (idx + ids.len() - 1) % ids.len()
        };
        let id = ids[next].clone();
        self.open_document(&id, None, None);
        self.selection = None;
        self.extra_cursors.clear();
    }

    pub fn select_all(&mut self) {
        let Some(doc) = self.active_doc().cloned() else {
            return;
        };
        if doc.is_large() {
            self.append_log("[editor] 大文件只读视图暂不支持全选".to_string());
            return;
        }
        let end = doc_end(&doc.content);
        self.selection = Some(Selection {
            doc_id: doc.id.clone(),
            anchor: TextPos::new(1, 1),
            head: end,
        });
        self.set_caret(end);
    }

    pub fn selected_text(&self) -> Option<String> {
        let doc = self.active_doc()?;
        let sel = self.selection.as_ref().filter(|s| s.doc_id == doc.id)?;
        if sel.is_empty() {
            return None;
        }
        let (a, b) = sel.ordered();
        Some(selection_text(&doc.content, a, b))
    }

    pub fn copy_selection(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(text) = self.selected_text().filter(|t| !t.is_empty()) else {
            return false;
        };
        let chars = text.chars().count();
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
        self.append_log(format!("[editor] 已复制 {chars} 个字符"));
        true
    }

    /// 删除选区，光标落到选区起点。
    pub fn delete_selection(&mut self) -> bool {
        let Some(doc) = self.active_doc().cloned() else {
            return false;
        };
        let Some(sel) = self
            .selection
            .as_ref()
            .filter(|s| s.doc_id == doc.id)
            .cloned()
        else {
            return false;
        };
        if sel.is_empty() || doc.is_large() || doc.read_only {
            return false;
        }
        let (a, b) = sel.ordered();
        let (next, caret) = delete_range(&doc.content, a, b);
        if let Some(target) = self.doc_by_id_mut(&doc.id) {
            let _ = target.apply_edit(next);
        }
        self.selection = None;
        self.set_caret(caret);
        true
    }

    pub fn cut_selection(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.copy_selection(cx) {
            return false;
        }
        self.delete_selection()
    }

    pub fn open_context_menu(&mut self, x: f32, y: f32) {
        self.context_menu = Some((x, y));
    }

    pub fn close_context_menu(&mut self) {
        self.context_menu = None;
    }

    /// 注册 / 注销资源管理器右键菜单。
    /// 读一次注册表状态（设置页展示与"是否该提示重新注册"都靠它）。
    pub fn refresh_shell_state(&mut self) {
        #[cfg(target_os = "windows")]
        {
            self.shell_registered = crate::shell_integration::is_registered();
            self.shell_command = crate::shell_integration::registered_command();
            self.shell_target_current = crate::shell_integration::points_to_current_exe();
        }
        #[cfg(not(target_os = "windows"))]
        {
            self.shell_registered = false;
            self.shell_command = None;
            self.shell_target_current = false;
        }
    }

    /// 设置页里的开关：已注册就移除，未注册就注册。
    pub fn toggle_context_menu(&mut self, cx: &mut Context<Self>) {
        if self.shell_registered {
            self.remove_context_menu();
            self.notify_status("已移除资源管理器右键菜单", cx);
        } else {
            self.install_context_menu();
            self.notify_status(
                if self.shell_registered {
                    "已注册右键菜单（文件 / 文件夹）"
                } else {
                    "右键菜单注册失败，详见输出面板"
                },
                cx,
            );
        }
        cx.notify();
    }

    pub fn install_context_menu(&mut self) {
        #[cfg(target_os = "windows")]
        {
            match crate::shell_integration::register() {
                Ok(()) => self.append_log(
                    "[shell] 已注册右键菜单：文件「用 Oxide 打开」/ 文件夹「在 Oxide 中打开工作区」"
                        .to_string(),
                ),
                Err(err) => self.append_log(format!("[shell] 注册失败: {err}")),
            }
        }
        #[cfg(not(target_os = "windows"))]
        self.append_log("[shell] 右键菜单注册仅支持 Windows".to_string());
        self.refresh_shell_state();
    }

    pub fn remove_context_menu(&mut self) {
        #[cfg(target_os = "windows")]
        {
            match crate::shell_integration::unregister() {
                Ok(()) => self.append_log("[shell] 已移除右键菜单项".to_string()),
                Err(err) => self.append_log(format!("[shell] 移除失败: {err}")),
            }
        }
        #[cfg(not(target_os = "windows"))]
        self.append_log("[shell] 右键菜单注册仅支持 Windows".to_string());
        self.refresh_shell_state();
    }

    /// 把当前文档导出为独立 HTML（Markdown 会渲染成带样式的网页）。
    pub fn export_html(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.active_doc() else {
            self.append_log("[export] 没有打开的文档".to_string());
            return;
        };
        let name = doc.name.clone();
        let stem = Path::new(&name)
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "export".into());
        let content = doc.content.clone();
        let default_dir = Path::new(&doc.path)
            .parent()
            .map(Path::to_path_buf)
            .or_else(|| self.workspace_root.clone())
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."));

        let receiver = cx.prompt_for_new_path(&default_dir, Some(&format!("{stem}.html")));
        cx.spawn(async move |this, cx| {
            let result = receiver.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(Ok(Some(path))) => {
                        let title = stem.clone();
                        let html = oxide_markdown::to_html(&content, &title);
                        match std::fs::write(&path, html) {
                            Ok(()) => {
                                this.append_log(format!("[export] 已导出 HTML: {}", path.display()))
                            }
                            Err(err) => this.append_log(format!("[export] 写入失败: {err}")),
                        }
                    }
                    Ok(Ok(None)) => {}
                    Ok(Err(err)) => this.append_log(format!("[export] 保存对话框失败: {err}")),
                    Err(_canceled) => {}
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 原生「打开文件」对话框（Windows IFileOpenDialog，与记事本一致）。
    pub fn pick_files_native(&mut self, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("打开文件".into()),
        });
        cx.spawn(async move |this, cx| {
            let result = receiver.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(Ok(Some(paths))) if !paths.is_empty() => {
                        for path in paths {
                            let text = path.to_string_lossy().to_string();
                            this.open_file_async(text, cx);
                        }
                    }
                    Ok(Ok(_)) => {}
                    Ok(Err(err)) => this.append_log(format!("[dialog] 打开文件失败: {err}")),
                    Err(_canceled) => {}
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 原生「打开文件夹」对话框。
    pub fn pick_folder_native(&mut self, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("选择工作区文件夹".into()),
        });
        cx.spawn(async move |this, cx| {
            let result = receiver.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.first() {
                            let text = path.to_string_lossy().to_string();
                            this.open_folder_async(text, cx);
                        }
                    }
                    Ok(Ok(_)) => {}
                    Ok(Err(err)) => this.append_log(format!("[dialog] 打开文件夹失败: {err}")),
                    Err(_canceled) => {}
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 把当前会话序列化成文本（工作区 + 标签 + 活动文档 + 光标）。
    fn session_snapshot(&self) -> String {
        let mut file = SessionFile {
            workspace: self
                .workspace_root
                .as_ref()
                .map(|p| p.display().to_string()),
            tabs: Vec::new(),
            active: None,
            cursors: self
                .doc_cursors
                .iter()
                .map(|(k, v)| (k.clone(), *v))
                .collect(),
            scroll: self
                .doc_scrolls
                .iter()
                .map(|(k, v)| (k.clone(), *v))
                .collect(),
            secondary_tabs: Vec::new(),
            secondary_active: None,
            split: Some(
                match self.split_direction {
                    SplitDirection::None => "none",
                    SplitDirection::Horizontal => "horizontal",
                    SplitDirection::Vertical => "vertical",
                }
                .to_string(),
            ),
        };
        for tab in &self.primary_pane.tabs {
            if let Some(doc) = self.doc_by_id(&tab.doc_id)
                && !doc.path.is_empty()
            {
                file.tabs.push(doc.path.clone());
            }
        }
        for tab in &self.secondary_pane.tabs {
            if let Some(doc) = self.doc_by_id(&tab.doc_id)
                && !doc.path.is_empty()
            {
                file.secondary_tabs.push(doc.path.clone());
            }
        }
        if let Some(doc) = self.active_doc() {
            file.active = Some(doc.path.clone());
            // 活动标签的实时状态优先于内存表里的旧值
            file.cursors.insert(
                doc.path.clone(),
                (
                    self.active_pane().cursor_line.max(1),
                    self.active_pane().cursor_col.max(1),
                ),
            );
            let row_h = (self.settings.font_size as f32) * self.settings.line_height;
            let handle = match self.focused_pane {
                PaneId::Primary => &self.editor_scroll_primary,
                PaneId::Secondary => &self.editor_scroll_secondary,
            };
            if row_h > 0.0 {
                let rows = (-f32::from(handle.offset().y) / row_h).round().max(0.0) as usize;
                file.scroll.insert(doc.path.clone(), rows);
            }
        }
        if let Some(active) = self.secondary_pane.active_doc_id.as_deref()
            && let Some(doc) = self.doc_by_id(active)
        {
            file.secondary_active = Some(doc.path.clone());
        }
        serde_json::to_string(&file).unwrap_or_default()
    }

    /// 记住当前标签的光标与滚动（切标签、存会话前调用）。
    fn remember_view_state(&mut self) {
        let Some(doc) = self.active_doc() else { return };
        if doc.path.is_empty() {
            return;
        }
        let path = doc.path.clone();
        let pos = (
            self.active_pane().cursor_line.max(1),
            self.active_pane().cursor_col.max(1),
        );
        self.doc_cursors.insert(path.clone(), pos);
        let row_h = (self.settings.font_size as f32) * self.settings.line_height;
        if row_h <= 0.0 {
            return;
        }
        let handle = match self.focused_pane {
            PaneId::Primary => &self.editor_scroll_primary,
            PaneId::Secondary => &self.editor_scroll_secondary,
        };
        let rows = (-f32::from(handle.offset().y) / row_h).round().max(0.0) as usize;
        self.doc_scrolls.insert(path, rows);
    }

    /// 切到某个标签后，把它的光标与滚动位置还原。
    fn restore_view_state(&mut self, doc_id: &str) {
        let Some(path) = self.doc_by_id(doc_id).map(|d| d.path.clone()) else {
            return;
        };
        if let Some(&(line, col)) = self.doc_cursors.get(&path) {
            self.set_caret(TextPos::new(line.max(1), col.max(1)));
        }
        // 没有记录过的文档从顶部开始：ScrollHandle 是两个文档共用的，
        // 不清零会把上一个文件的滚动位置带过来。
        self.pending_scroll = Some(self.doc_scrolls.get(&path).copied().unwrap_or(0));
    }

    /// 启动时按会话文件恢复工作区与标签页。
    pub fn restore_session(&mut self, cx: &mut Context<Self>) {
        // 先把上次没保存的内容捞回来，再按会话开标签
        self.restore_backups(cx);
        let session = read_session(&self.session_path);
        self.session_cursors = session
            .cursors
            .iter()
            .map(|(k, v)| (k.clone(), *v))
            .collect();
        self.session_scroll = session
            .scroll
            .iter()
            .map(|(k, v)| (k.clone(), *v))
            .collect();
        self.split_direction = match session.split.as_deref() {
            Some("horizontal") => SplitDirection::Horizontal,
            Some("vertical") => SplitDirection::Vertical,
            _ => SplitDirection::None,
        };
        if let Some(root) = session.workspace.clone() {
            self.open_folder_async(root, cx);
        }
        for path in &session.tabs {
            self.open_file_async(path.clone(), cx);
        }
        // 副分屏的标签跟在主分屏后面排队，靠 pending_panes 记住各自该开在哪
        if self.split_direction != SplitDirection::None {
            let mut secondary: Vec<String> = session.secondary_tabs.clone();
            if let Some(active) = session.secondary_active.clone()
                && !secondary.contains(&active)
            {
                secondary.push(active);
            }
            for path in secondary {
                self.pending_opens.push_back(path);
                self.pending_panes.push_back(Some(PaneId::Secondary));
            }
        }
    }

    /// 拖拽离开窗口后不会收到事件，靠"最后一次移动时间"自动收起高亮。
    fn schedule_drag_hover_clear(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(250))
                    .await;
                let keep_waiting = this
                    .update(cx, |this, cx| {
                        if !this.drag_hover {
                            return false;
                        }
                        let stale = this
                            .drag_hover_at
                            .is_some_and(|t| t.elapsed() > std::time::Duration::from_millis(600));
                        if stale {
                            this.drag_hover = false;
                            this.drag_hover_at = None;
                            cx.notify();
                            false
                        } else {
                            true
                        }
                    })
                    .unwrap_or(false);
                if !keep_waiting {
                    break;
                }
            }
        })
        .detach();
    }

    /// 十六进制入口：优先用当前文件，否则弹原生对话框挑一个。
    pub fn open_hex_command(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.active_doc().map(|d| d.path.clone()) {
            self.open_hex_path(path, cx);
            return;
        }
        if let Some(path) = self.recent_paths.first().cloned() {
            self.open_hex_path(path, cx);
            return;
        }
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("以十六进制打开".into()),
        });
        cx.spawn(async move |this, cx| {
            let result = receiver.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.first() {
                            let text = path.to_string_lossy().to_string();
                            this.open_hex_path(text, cx);
                        }
                    }
                    Ok(Ok(_)) => {}
                    Ok(Err(err)) => this.append_log(format!("[dialog] 选择文件失败: {err}")),
                    Err(_canceled) => {}
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 把某个路径以十六进制视图打开。
    pub fn open_hex_path(&mut self, path: String, cx: &mut Context<Self>) {
        let path_buf = PathBuf::from(&path);
        if !path_buf.is_file() {
            self.append_log(format!("[hex] 文件不存在: {path}"));
            return;
        }
        match std::fs::metadata(&path_buf) {
            Ok(meta) if meta.len() > HEX_MAX_BYTES => {
                self.append_log(format!(
                    "[hex] {} 超过 {}，十六进制视图仅支持中小文件",
                    human_bytes(meta.len()),
                    human_bytes(HEX_MAX_BYTES)
                ));
                return;
            }
            Err(err) => {
                self.append_log(format!("[hex] 读取失败: {err}"));
                return;
            }
            _ => {}
        }
        match std::fs::read(&path_buf) {
            Ok(bytes) => {
                let size = bytes.len();
                let name = path_buf
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| path.clone());
                self.hex = Some(HexView {
                    name,
                    path: path.clone(),
                    bytes,
                    selected: if size > 0 { Some(0) } else { None },
                    anchor: if size > 0 { Some(0) } else { None },
                    undo: Vec::new(),
                    structural_undo: Vec::new(),
                    matches: Vec::new(),
                    match_index: 0,
                    dirty: false,
                    pending: String::new(),
                });
                self.append_log(format!("[hex] 已打开 {path}（{size} 字节）"));
                cx.notify();
            }
            Err(err) => self.append_log(format!("[hex] 读取失败: {err}")),
        }
    }

    pub fn close_hex_view(&mut self) {
        self.hex = None;
    }

    /// 按 `0x400` / `1024` 跳转到指定偏移。
    pub fn hex_goto(&mut self, raw: &str) {
        let Some(offset) = oxide_core::hex::parse_offset(raw) else {
            self.append_log(format!("[hex] 无法解析偏移: {raw}"));
            return;
        };
        let total = match self.hex.as_ref() {
            Some(hex) => hex.bytes.len(),
            None => return,
        };
        if offset >= total {
            self.append_log(format!("[hex] 偏移超出文件范围（文件 {total} 字节）"));
            return;
        }
        if let Some(hex) = self.hex.as_mut() {
            hex.selected = Some(offset);
            hex.pending.clear();
        }
        self.hex_scroll_to(offset);
    }

    /// 丢弃内存中的改动并从磁盘重载。
    pub fn reload_hex(&mut self) {
        let Some(path) = self.hex.as_ref().map(|h| h.path.clone()) else {
            return;
        };
        match std::fs::read(&path) {
            Ok(bytes) => {
                let size = bytes.len();
                if let Some(hex) = self.hex.as_mut() {
                    hex.bytes = bytes;
                    hex.dirty = false;
                    hex.matches.clear();
                    hex.pending.clear();
                    hex.selected = hex.selected.filter(|off| *off < size).or(if size > 0 {
                        Some(0)
                    } else {
                        None
                    });
                }
                self.append_log(format!("[hex] 已从磁盘重新载入（{size} 字节）"));
            }
            Err(err) => self.append_log(format!("[hex] 重新载入失败: {err}")),
        }
    }

    pub fn hex_select(&mut self, off: usize) {
        if let Some(hex) = self.hex.as_mut() {
            if off < hex.bytes.len() {
                hex.selected = Some(off);
                hex.anchor = Some(off);
                hex.pending.clear();
            }
        }
    }

    /// 拖拽/Shift+点击：从锚点扩展到新位置。
    pub fn hex_extend_to(&mut self, off: usize) {
        if let Some(hex) = self.hex.as_mut() {
            if off >= hex.bytes.len() {
                return;
            }
            if hex.anchor.is_none() {
                hex.anchor = hex.selected;
            }
            hex.selected = Some(off);
            hex.pending.clear();
        }
    }

    /// 当前十六进制选区（含两端，已排序）。
    pub fn hex_range(&self) -> Option<(usize, usize)> {
        let hex = self.hex.as_ref()?;
        let selected = hex.selected?;
        let anchor = hex.anchor.unwrap_or(selected);
        Some((anchor.min(selected), anchor.max(selected)))
    }

    /// 复制选区字节的十六进制文本。
    pub fn hex_copy_selection(&mut self, cx: &mut Context<Self>) {
        let Some(hex) = self.hex.as_ref() else { return };
        let Some((start, end)) = self.hex_range() else {
            return;
        };
        let end = (end + 1).min(hex.bytes.len());
        let text = hex.bytes[start..end]
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(" ");
        let count = end - start;
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
        self.append_log(format!("[hex] 已复制 {count} 字节"));
    }

    /// 撤销上一次逐字节改写。
    pub fn hex_undo(&mut self) {
        // 插入/删除留下的整块快照优先回滚（它比逐字节记录更"晚"发生）
        if let Some(hex) = self.hex.as_mut()
            && let Some(prev) = hex.structural_undo.pop()
        {
            hex.bytes = prev;
            hex.dirty = true;
            hex.pending.clear();
            let result = std::fs::write(&hex.path, &hex.bytes);
            let len = hex.bytes.len();
            let sel = hex.selected.unwrap_or(0).min(len.saturating_sub(1));
            hex.selected = if len == 0 { None } else { Some(sel) };
            if let Err(err) = result {
                self.append_log(format!("[hex] 撤销后写回失败: {err}"));
            } else {
                self.append_log(format!("[hex] 已撤销结构变更，文件长度 {len}"));
            }
            return;
        }
        let Some((off, old)) = self.hex.as_mut().and_then(|h| h.undo.pop()) else {
            self.append_log("[hex] 没有可撤销的字节修改".to_string());
            return;
        };
        let Some(hex) = self.hex.as_mut() else { return };
        if off >= hex.bytes.len() {
            return;
        }
        hex.bytes[off] = old;
        let path = hex.path.clone();
        hex.selected = Some(off);
        hex.anchor = Some(off);
        hex.pending.clear();
        let result = std::fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .and_then(|mut f| {
                use std::io::{Seek, SeekFrom, Write};
                f.seek(SeekFrom::Start(off as u64))?;
                f.write_all(&[old])
            });
        match result {
            Ok(()) => self.append_log(format!("[hex] 已撤销 0x{off:08X}")),
            Err(err) => self.append_log(format!("[hex] 撤销写回失败: {err}")),
        }
        self.hex_scroll_to(off);
    }

    /// 输入一个十六进制字符：凑满两位就原位改写该字节（直接写回磁盘）。
    pub fn hex_type_char(&mut self, ch: char) -> bool {
        if !ch.is_ascii_hexdigit() {
            return false;
        }
        let (off, value, path, next) = {
            let Some(hex) = self.hex.as_mut() else {
                return false;
            };
            let Some(off) = hex.selected else {
                return false;
            };
            hex.pending.push(ch.to_ascii_uppercase());
            if hex.pending.len() < 2 {
                return true;
            }
            let value = u8::from_str_radix(&hex.pending, 16).unwrap_or(0);
            hex.pending.clear();
            // 覆盖式改写：记录原值以便撤销，光标停在选区起点
            let target = hex.anchor.unwrap_or(off).min(off);
            let old = hex.bytes[target];
            hex.undo.push((target, old));
            if hex.undo.len() > 4096 {
                hex.undo.remove(0);
            }
            hex.bytes[target] = value;
            hex.dirty = true;
            hex.anchor = Some(target);
            let off = target;
            hex.pending.clear();
            let next = (off + 1).min(hex.bytes.len().saturating_sub(1));
            hex.selected = Some(next);
            (off, value, hex.path.clone(), next)
        };

        let result = std::fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .and_then(|mut f| {
                use std::io::{Seek, SeekFrom, Write};
                f.seek(SeekFrom::Start(off as u64))?;
                f.write_all(&[value])
            });
        if let Err(err) = result {
            self.append_log(format!("[hex] 写回失败 0x{off:08X}: {err}"));
        }
        self.hex_scroll_to(next);
        true
    }

    /// 打开结构体模板弹窗（十六进制视图里用）。
    pub fn open_hex_template(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hex.is_none() {
            self.append_log("[hex] 先打开十六进制视图（Ctrl+Shift+H）".to_string());
            return;
        }
        self.hex_template_open = true;
        self.hex_template_error = None;
        let text = self.hex_template_text.clone();
        self.hex_template_input.update(cx, |state, cx| {
            state.set_value(text, window, cx);
        });
        let handle = self.hex_template_input.read(cx).focus_handle(cx);
        handle.focus(window, cx);
        cx.notify();
    }

    /// 解析模板并解码当前文件（从光标处开始）。
    pub fn apply_hex_template(&mut self, cx: &mut Context<Self>) {
        let text = self.hex_template_input.read(cx).value().to_string();
        self.hex_template_text = text.clone();
        let base = self.hex.as_ref().and_then(|h| h.selected).unwrap_or(0);
        match oxide_core::parse_template(&text) {
            Ok(template) => {
                let Some(hex) = self.hex.as_ref() else { return };
                let fields = oxide_core::decode_hex_template(&hex.bytes, &template, base);
                self.append_log(format!(
                    "[hex] 模板解析出 {} 个字段（起始 0x{base:08X}）",
                    fields.len()
                ));
                self.hex_fields = Some(fields);
                self.hex_template_error = None;
            }
            Err(err) => {
                self.hex_template_error = Some(err.clone());
                self.append_log(format!("[hex] 模板错误: {err}"));
            }
        }
        cx.notify();
    }

    /// 在光标处插入一个字节（文件变长，整篇重写）。
    ///
    /// 插入/删除会改变长度，"偏移 + 原值"的撤销记录表达不了，所以走快照：
    /// 8 MB 以内留 8 步快照，再大就只记录但不保证可撤销（日志里会说明）。
    pub fn hex_insert_byte(&mut self, value: u8) {
        let Some(hex) = self.hex.as_mut() else { return };
        let at = hex.selected.unwrap_or(hex.bytes.len()).min(hex.bytes.len());
        if hex.bytes.len() <= 8 * 1024 * 1024 {
            hex.structural_undo.push(hex.bytes.clone());
            if hex.structural_undo.len() > 8 {
                hex.structural_undo.remove(0);
            }
        } else {
            hex.structural_undo.clear();
        }
        hex.bytes.insert(at, value);
        hex.dirty = true;
        hex.pending.clear();
        hex.anchor = Some(at);
        hex.selected = Some(at + 1);
        let result = std::fs::write(&hex.path, &hex.bytes);
        let path = hex.path.clone();
        let len = hex.bytes.len();
        if let Err(err) = result {
            self.append_log(format!("[hex] 插入后写回失败: {err}"));
        } else {
            self.append_log(format!(
                "[hex] 已在 0x{at:08X} 插入 0x{value:02X}，文件长度 {len}"
            ));
        }
        self.hex_search_step_refresh();
        self.hex_scroll_to(at);
        let _ = path;
    }

    /// 删除选中的字节（含两端）；没有选区时删光标处一个字节。
    pub fn hex_delete_selection(&mut self) {
        let Some(hex) = self.hex.as_mut() else { return };
        if hex.bytes.is_empty() {
            return;
        }
        let cur = hex.selected.unwrap_or(0).min(hex.bytes.len() - 1);
        let (start, end) = match hex.anchor {
            Some(anchor) if anchor != cur => (anchor.min(cur), anchor.max(cur)),
            _ => (cur, cur),
        };
        if hex.bytes.len() <= 8 * 1024 * 1024 {
            hex.structural_undo.push(hex.bytes.clone());
            if hex.structural_undo.len() > 8 {
                hex.structural_undo.remove(0);
            }
        } else {
            hex.structural_undo.clear();
        }
        hex.bytes.drain(start..=end);
        hex.dirty = true;
        hex.pending.clear();
        hex.anchor = None;
        hex.selected = Some(start.min(hex.bytes.len().saturating_sub(1)));
        let result = std::fs::write(&hex.path, &hex.bytes);
        let removed = end - start + 1;
        let len = hex.bytes.len();
        if let Err(err) = result {
            self.append_log(format!("[hex] 删除后写回失败: {err}"));
        } else {
            self.append_log(format!(
                "[hex] 已删除 0x{start:08X}..0x{end:08X}（{removed} 字节），文件长度 {len}"
            ));
        }
        self.hex_search_step_refresh();
        self.hex_scroll_to(start.min(len.saturating_sub(1)));
    }

    /// 十六进制视图里的退格：删掉光标前一个字节。
    pub fn hex_backspace(&mut self) {
        let Some(hex) = self.hex.as_mut() else { return };
        let cur = hex.selected.unwrap_or(0);
        if cur == 0 {
            return;
        }
        hex.selected = Some(cur - 1);
        hex.anchor = None;
        self.hex_delete_selection();
    }

    /// 结构变化后重新跑一次当前搜索，避免 matches 指向已失效的偏移。
    fn hex_search_step_refresh(&mut self) {
        let Some(hex) = self.hex.as_ref() else { return };
        let query = hex.pending.clone();
        let _ = query;
        // 搜索是用户显式发起的，这里只把已失效的高亮清掉
        if let Some(hex) = self.hex.as_mut() {
            hex.matches.retain(|off| *off < hex.bytes.len());
        }
    }

    /// 在十六进制视图里跳转到上一个/下一个匹配。
    pub fn hex_search_step(&mut self, forward: bool) {
        let Some(hex) = self.hex.as_mut() else { return };
        if hex.matches.is_empty() {
            return;
        }
        let len = hex.matches.len();
        hex.match_index = if forward {
            (hex.match_index + 1) % len
        } else {
            (hex.match_index + len - 1) % len
        };
        let off = hex.matches[hex.match_index];
        hex.selected = Some(off);
        hex.pending.clear();
        self.hex_scroll_to(off);
    }

    /// 把某个偏移滚动到可视区域中间。
    pub fn hex_scroll_to(&self, off: usize) {
        let row = (off / 16) as f32;
        let y = row * 21.0;
        let viewport = f32::from(self.hex_scroll.bounds().size.height).max(200.0);
        let target = (y - viewport / 2.0 + 10.0).max(0.0);
        self.hex_scroll
            .set_offset(gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(-target)));
    }

    /// 执行十六进制搜索（由输入框内容驱动）。
    ///
    /// 逐字符触发，扫描上限 64 MiB：超过部分不再搜索，保证输入不卡顿。
    pub fn hex_search_with(&mut self, query: &str) {
        const SCAN_LIMIT: usize = 64 * 1024 * 1024;
        let Some(hex) = self.hex.as_mut() else { return };
        hex.matches.clear();
        hex.match_index = 0;
        let needle = oxide_core::hex::parse_hex_query(query);
        if needle.is_empty() {
            return;
        }
        let hay = &hex.bytes[..hex.bytes.len().min(SCAN_LIMIT)];
        hex.matches = oxide_core::hex::find_all(hay, &needle, 20_000);
        if let Some(&first) = hex.matches.first() {
            hex.selected = Some(first);
            self.hex_scroll_to(first);
        }
    }

    pub fn change_doc_encoding(&mut self, doc_id: &str, encoding: FileEncoding, reopen_only: bool) {
        if let Some(doc) = self.doc_by_id_mut(doc_id) {
            let name = doc.name.clone();
            apply_document_encoding(doc, encoding, reopen_only);
            let msg = if reopen_only {
                format!("[filesystem] 以 {} 重新打开 {name}", encoding.label())
            } else {
                format!(
                    "[filesystem] {name} 编码转换为 {}（待 Ctrl+S 落盘）",
                    encoding.label()
                )
            };
            self.append_log(msg);
        }
    }

    /// 把"有改动但没保存"的文档同步到缓存目录。
    ///
    /// 由 2 秒一次的轮询调用：只有内容签名变了才真正落盘，普通输入不会每帧都写文件。
    pub fn sync_backups(&mut self) {
        let mut items: Vec<(String, String, String, bool, String)> = Vec::new();
        let mut signature = String::new();
        for doc in &self.documents {
            if doc.read_only || doc.is_large() || doc.content.is_empty() || !doc.is_dirty() {
                continue;
            }
            let untitled = doc.id.starts_with("doc-untitled-");
            signature.push_str(&format!(
                "{}:{}:{};",
                doc.id,
                doc.version,
                doc.content.len()
            ));
            items.push((
                doc.id.clone(),
                doc.name.clone(),
                doc.path.clone(),
                untitled,
                doc.content.clone(),
            ));
        }
        if signature == self.backup_signature {
            return;
        }
        match backup::sync(&self.backup_dir, &items) {
            Ok(()) => self.backup_signature = signature,
            Err(err) => self.append_log(format!("[backup] 写入缓存失败: {err}")),
        }
    }

    /// 启动时把上次没保存的内容读回来。
    ///
    /// 未命名文档直接重建标签；真实文件先正常打开，等加载完再把缓存正文盖上去
    /// （`saved_content` 仍是磁盘内容，所以恢复后依旧显示为"已修改"）。
    pub fn restore_backups(&mut self, cx: &mut Context<Self>) {
        let index = backup::read_index(&self.backup_dir);
        if index.entries.is_empty() {
            return;
        }
        let mut restored = 0usize;
        let mut files = 0usize;
        for entry in index.entries {
            let Some(content) = backup::read_content(&self.backup_dir, &entry.id) else {
                continue;
            };
            if content.is_empty() {
                continue;
            }
            if entry.untitled {
                let mut id = entry.id.clone();
                let mut bump = 1;
                while self.doc_by_id(&id).is_some() {
                    id = format!("{}-{}", entry.id, bump);
                    bump += 1;
                }
                let doc = EditorDocument {
                    id: id.clone(),
                    path: entry.path.clone(),
                    name: entry.name.clone(),
                    language: LanguageId::Plaintext,
                    content,
                    // saved_content 留空：恢复出来的文档就是"未保存"状态
                    saved_content: String::new(),
                    encoding: self.settings.default_encoding,
                    saved_encoding: Some(self.settings.default_encoding),
                    line_ending: LineEnding::Lf,
                    version: 1,
                    read_only: false,
                    bookmarks: Vec::new(),
                    undo_stack: Vec::new(),
                    redo_stack: Vec::new(),
                    git_status: None,
                    large: None,
                };
                self.documents.push(doc);
                self.tree.push(FileTreeNode {
                    id: format!("node-{id}"),
                    name: entry.name.clone(),
                    path: entry.path.clone(),
                    is_folder: false,
                    doc_id: Some(id.clone()),
                    git_status: None,
                    children: Vec::new(),
                });
                self.primary_pane.open_doc(&id);
                restored += 1;
            } else if Path::new(&entry.path).is_file() {
                self.pending_dirty_content
                    .insert(entry.path.clone(), content);
                self.open_file_async(entry.path.clone(), cx);
                files += 1;
            }
        }
        if restored > 0 || files > 0 {
            self.append_log(format!(
                "[backup] 已恢复 {} 个未命名文档 / {} 个未保存的文件改动",
                restored, files
            ));
        }
    }

    /// 一屏正文能放多少列（换行用）。留一格给右侧滚动条，免得折行正好压到它下面。
    pub fn wrap_cols(&self, viewport_width: f32) -> usize {
        let usable = viewport_width
            - crate::ui::editor_area::GUTTER_W
            - crate::ui::editor_area::ROW_PAD_X
            - 14.0;
        if usable <= 0.0 {
            return 0;
        }
        let cell = crate::fonts::cell_width(self.settings.font_size as f32);
        ((usable / cell).floor() as usize).max(8)
    }

    /// 取（必要时重建）某文档的视觉行布局。
    ///
    /// 缓存键是「文档 + 版本 + 列数」：打字会让版本加一，拉窗口会让列数变，
    /// 两者都没变时直接复用，不用每帧重扫全文。
    pub fn wrap_layout(
        &self,
        doc: &EditorDocument,
        cols: usize,
    ) -> std::rc::Rc<crate::ui::wrap::WrapLayout> {
        let mut cache = self.wrap_cache.borrow_mut();
        if let Some(entry) = cache.get(&doc.id)
            && entry.version == doc.version
            && entry.cols == cols
        {
            return entry.layout.clone();
        }
        let layout = std::rc::Rc::new(crate::ui::wrap::layout_text(&doc.content, cols));
        cache.insert(
            doc.id.clone(),
            WrapCache {
                version: doc.version,
                cols,
                layout: layout.clone(),
            },
        );
        layout
    }

    /// 当前的更新源配置（设置里的 API 根地址 + 镜像前缀）。
    pub fn update_config(&self) -> oxide_update::Config {
        oxide_update::Config {
            api_base: self.settings.update_api.clone(),
            mirror: self.settings.update_mirror.clone(),
        }
    }

    /// 检查更新：网络请求丢到后台，UI 只负责显示状态。
    pub fn check_update(&mut self, cx: &mut Context<Self>) {
        if matches!(
            self.update_state,
            UpdateState::Checking | UpdateState::Downloading
        ) {
            return;
        }
        self.update_state = UpdateState::Checking;
        self.append_log("[update] 正在检查更新…".to_string());
        cx.notify();

        let cfg = self.update_config();
        let task = cx
            .background_executor()
            .spawn(async move { oxide_update::latest(&cfg) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(release) => {
                        if oxide_update::is_newer(env!("CARGO_PKG_VERSION"), &release.tag_name) {
                            match oxide_update::asset_for_current_platform(&release) {
                                Some(asset) => {
                                    this.update_state = UpdateState::Available {
                                        tag: release.tag_name.clone(),
                                        asset: asset.clone(),
                                    };
                                    this.append_log(format!(
                                        "[update] 发现新版本 {}（{}，{} KB）",
                                        release.tag_name,
                                        asset.name,
                                        asset.size / 1024
                                    ));
                                    this.notify_status(
                                        format!(
                                            "发现新版本 {}，可在 设置 → 更新 中安装",
                                            release.tag_name
                                        ),
                                        cx,
                                    );
                                }
                                None => {
                                    this.update_state = UpdateState::CheckFailed(format!(
                                        "{} 没有当前平台的安装包",
                                        release.tag_name
                                    ));
                                }
                            }
                        } else {
                            this.update_state =
                                UpdateState::UpToDate(env!("CARGO_PKG_VERSION").to_string());
                            this.notify_status("已是最新版本", cx);
                        }
                    }
                    Err(err) => {
                        this.update_state = UpdateState::CheckFailed(err.to_string());
                        this.append_log(format!("[update] 检查失败: {err}"));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 下载并安装更新，然后重启。
    ///
    /// 重启前会把未保存内容写进缓存、会话写盘——更新不该让用户丢东西。
    /// 当场替换 exe 可能被杀毒软件/另一个实例短暂占用：替换在后台重试几次，
    /// 仍不行就把新 exe 暂存，重启后由启动流程先换文件再拉起新版本——对用户来说
    /// 都是"重启一下就好了"，而不是弹一段 os error 32。
    pub fn apply_update(&mut self, cx: &mut Context<Self>) {
        let UpdateState::Available { tag, asset } = self.update_state.clone() else {
            self.notify_status("没有可安装的更新，先点「检查更新」", cx);
            return;
        };
        if !cfg!(windows) {
            // macOS/Linux 的发布包是 .tar.gz，当前只实现了 zip 解包；
            // 与其装到一半失败，不如直接说清楚。
            self.notify_status("自动更新目前仅支持 Windows，请到 Releases 手动下载", cx);
            return;
        }
        self.update_state = UpdateState::Downloading;
        self.append_log(format!("[update] 开始下载 {} …", asset.name));
        self.sync_backups();
        cx.notify();

        let cfg = self.update_config();
        let task_tag = tag.clone();
        let task = cx.background_executor().spawn(async move {
            let dir = oxide_update::pending_dir();
            let zip = dir.join("package.zip");
            oxide_update::download(&cfg, &asset, &zip)?;
            let exe_name = if cfg!(windows) {
                "oxide.new.exe"
            } else {
                "oxide.new"
            };
            let extracted = oxide_update::extract_binary(&zip, &dir.join(exe_name))?;
            match oxide_update::replace_current_exe(&extracted) {
                Ok(path) => Ok(ApplyOutcome::Installed(path)),
                Err(err) => {
                    // 立刻替换没成功（多半是文件被占用）：暂存新版本，重启后安装
                    match oxide_update::stage_pending(&extracted, &task_tag) {
                        Ok(_) => Ok(ApplyOutcome::Staged(err)),
                        Err(_) => Err(err),
                    }
                }
            }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| match result {
                Ok(ApplyOutcome::Installed(new_exe)) => {
                    this.update_state = UpdateState::Ready;
                    this.append_log(format!(
                        "[update] 已替换为 {tag}，重启后生效（{}）",
                        new_exe.display()
                    ));
                    this.restart_for_update(cx);
                }
                Ok(ApplyOutcome::Staged(err)) => {
                    this.update_state = UpdateState::PendingRestart;
                    this.append_log(format!(
                        "[update] 当场替换被占用（{err}），{tag} 已暂存，重启后自动安装"
                    ));
                    this.notify_status("更新已下载，正在重启并安装…", cx);
                    this.restart_for_update(cx);
                }
                Err(err) => {
                    this.update_state = UpdateState::InstallFailed(err.to_string());
                    this.append_log(format!("[update] 安装失败: {err}"));
                    this.notify_status("更新失败，详见输出面板", cx);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// 更新完成后重启：先存缓存和会话，再拉起当前 exe 并退出自己。
    fn restart_for_update(&mut self, cx: &mut Context<Self>) {
        self.sync_backups();
        let snapshot = self.session_snapshot();
        let _ = std::fs::write(&self.session_path, snapshot);
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe).spawn();
        }
        cx.quit();
    }

    pub fn create_blank_file(&mut self) {
        let idx = self
            .documents
            .iter()
            .filter(|d| d.name.starts_with("未命名"))
            .count()
            + 1;
        let id = format!("doc-untitled-{idx}");
        let name = format!("未命名-{idx}.txt");
        let new_doc = EditorDocument {
            id: id.clone(),
            path: name.clone(),
            name: name.clone(),
            language: LanguageId::Plaintext,
            content: String::new(),
            saved_content: String::new(),
            encoding: self.settings.default_encoding,
            saved_encoding: Some(self.settings.default_encoding),
            line_ending: LineEnding::Lf,
            version: 1,
            read_only: false,
            bookmarks: Vec::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            git_status: None,
            large: None,
        };
        self.documents.push(new_doc);
        self.tree.push(FileTreeNode {
            id: format!("node-{id}"),
            name,
            path: format!("未命名-{idx}.txt"),
            is_folder: false,
            doc_id: Some(id.clone()),
            git_status: None,
            children: Vec::new(),
        });
        self.open_document(&id, Some(1), None);
    }

    pub fn toggle_split(&mut self) {
        self.split_direction = match self.split_direction {
            SplitDirection::None => {
                if let Some(active_id) = self.active_doc_id().map(ToOwned::to_owned)
                    && !self
                        .secondary_pane
                        .tabs
                        .iter()
                        .any(|t| t.doc_id == active_id)
                {
                    self.secondary_pane.open_doc(&active_id);
                }
                SplitDirection::Vertical
            }
            SplitDirection::Vertical => SplitDirection::Horizontal,
            SplitDirection::Horizontal => SplitDirection::None,
        };
    }

    pub fn cycle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.theme = self.settings.theme.next();
        let palette = self.palette();
        sync_gpui_kit_theme(self.settings.theme, &palette, Some(window), cx);
        cx.notify();
    }

    pub fn set_theme(&mut self, mode: ThemeMode, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.theme = mode;
        let palette = self.palette();
        sync_gpui_kit_theme(mode, &palette, Some(window), cx);
        cx.notify();
    }

    pub fn toggle_zen_mode(&mut self) {
        let next = !self.settings.zen_mode;
        self.settings.zen_mode = next;
        if next {
            self.sidebar_open = false;
            self.bottom_panel_open = false;
            self.ai_panel_open = false;
        } else {
            self.sidebar_open = true;
        }
    }

    pub fn transform_active_doc(&mut self, kind: TextTransformKind) {
        let Some(doc_id) = self.active_doc_id().map(ToOwned::to_owned) else {
            return;
        };
        let cursor_line = self.active_pane().cursor_line;
        let tab_size = self.settings.tab_size;
        let offset = match self.focused_pane {
            PaneId::Primary => self.cursor_offset_primary,
            PaneId::Secondary => self.cursor_offset_secondary,
        };
        if let Some(doc) = self.doc_by_id_mut(&doc_id) {
            if doc.read_only {
                return;
            }
            let next = apply_text_transform(
                &doc.content,
                kind,
                TransformContext {
                    cursor_line,
                    selection_start: Some(offset),
                    selection_end: Some(offset),
                    tab_size,
                    language: doc.language,
                },
            );
            if next != doc.content {
                let name = doc.name.clone();
                let _ = doc.apply_edit(next);
                self.append_log(format!("[editor] 执行文本变换 {kind:?} -> {name}"));
            }
        }
    }

    /// 按内容自动识别的格式化类型（只用于面板上显示提示）。
    pub fn detected_format_kind(&self) -> oxide_core::format::FormatKind {
        self.active_doc()
            .map(|d| oxide_core::format::detect(&d.content))
            .unwrap_or(oxide_core::format::FormatKind::Text)
    }

    /// 打开「格式化选项」面板（不直接格式化，让用户先选）。
    pub fn format_active_doc(&mut self) {
        if self.active_doc().is_none() {
            self.append_log("[formatter] 没有打开的文档".to_string());
            return;
        }
        self.format_menu_open = true;
    }

    /// 用指定格式化器处理当前文档。**不看后缀名，也不看语言着色设置。**
    pub fn format_active_doc_as(
        &mut self,
        kind: oxide_core::format::FormatKind,
        cx: &mut Context<Self>,
    ) {
        self.format_menu_open = false;
        let Some(doc_id) = self.active_doc_id().map(ToOwned::to_owned) else {
            return;
        };
        let tab_size = self.settings.tab_size;
        let mut note = String::new();
        let mut changed = false;
        if let Some(doc) = self.doc_by_id_mut(&doc_id) {
            if doc.read_only || doc.is_large() {
                note = "[formatter] 只读文档或大文件视图不支持格式化".to_string();
            } else {
                let outcome = oxide_core::format::format_as(&doc.content, kind, tab_size);
                note = format!("[formatter] {}", outcome.note);
                changed = outcome.changed;
                if changed {
                    let _ = doc.apply_edit(outcome.text);
                }
            }
        }
        self.append_log(note);
        if !changed {
            self.append_log("[formatter] 内容没有变化".to_string());
        }
        cx.notify();
    }

    pub fn toggle_bookmark_on_line(&mut self, doc_id: &str, line: usize) {
        if let Some(doc) = self.doc_by_id_mut(doc_id) {
            doc.bookmarks = toggle_bookmark_line(&doc.bookmarks, line);
        }
    }

    pub fn jump_bookmark(&mut self, next: bool) {
        let cur = self.active_pane().cursor_line;
        let Some(doc) = self.active_doc() else { return };
        if doc.bookmarks.is_empty() {
            return;
        }
        let mut sorted = doc.bookmarks.clone();
        sorted.sort_unstable();
        let target = if next {
            sorted
                .iter()
                .copied()
                .find(|&l| l > cur)
                .unwrap_or(sorted[0])
        } else {
            sorted
                .iter()
                .copied()
                .rev()
                .find(|&l| l < cur)
                .unwrap_or(*sorted.last().unwrap())
        };
        self.active_pane_mut().cursor_line = target;
        self.active_pane_mut().cursor_col = 1;
    }

    pub fn apply_mark_rule(&mut self, doc_id: &str, cx: &mut Context<Self>) {
        let query = self.find_input.read(cx).value().to_string();
        if query.is_empty() {
            return;
        }
        let Some(content) = self.doc_by_id(doc_id).map(|d| d.content.clone()) else {
            return;
        };
        let matches =
            find_matches_in_text(&content, &query, &self.find_options).unwrap_or_default();
        let rule = MarkRule {
            id: format!("mark-{}", matches.len()),
            query: query.clone(),
            case_sensitive: self.find_options.case_sensitive,
            whole_word: self.find_options.whole_word,
            regex: self.find_options.regex,
            color: self.mark_color,
        };
        let rules = self
            .mark_rules_by_doc
            .entry(doc_id.to_string())
            .or_default();
        rules.retain(|r| r.query != query);
        rules.push(rule);
        if self.mark_also_bookmark && !matches.is_empty() {
            let lines: Vec<usize> = matches.iter().map(|m| m.line).collect();
            if let Some(doc) = self.doc_by_id_mut(doc_id) {
                for ln in lines {
                    if !doc.bookmarks.contains(&ln) {
                        doc.bookmarks.push(ln);
                    }
                }
                doc.bookmarks.sort_unstable();
            }
        }
        self.append_log(format!("[mark] 标记 \"{query}\" ({} 处)", matches.len()));
    }

    pub fn find_next(&mut self, forward: bool, cx: &mut Context<Self>) {
        let query = self.find_input.read(cx).value().to_string();
        let Some(doc) = self.active_doc().cloned() else {
            return;
        };
        let Ok(matches) = find_matches_in_text(&doc.content, &query, &self.find_options) else {
            return;
        };
        if matches.is_empty() {
            return;
        }
        self.find_match_index = if forward {
            (self.find_match_index + 1) % matches.len()
        } else {
            (self.find_match_index + matches.len() - 1) % matches.len()
        };
        let target = &matches[self.find_match_index];
        self.active_pane_mut().cursor_line = target.line;
        self.active_pane_mut().cursor_col = target.start_col;
        match self.focused_pane {
            PaneId::Primary => self.cursor_offset_primary = target.start_offset,
            PaneId::Secondary => self.cursor_offset_secondary = target.start_offset,
        }
    }

    /// 查找下一个 / 上一个（F3 / Shift+F3）。
    ///
    /// 查找框还没内容时先把它打开：F3 在空查询下静默无反应，用起来就像命令没接线。
    pub fn step_find(&mut self, forward: bool, cx: &mut Context<Self>) {
        let has_query = !self.find_input.read(cx).value().trim().is_empty();
        if !self.find_open || !has_query {
            self.find_mode = FindBarMode::Find;
            self.find_open = true;
            cx.notify();
            return;
        }
        self.find_next(forward, cx);
        self.ensure_cursor_visible();
        cx.notify();
    }

    /// 全部替换（当前文件）。缺查询词时先把替换栏拉开。
    pub fn replace_all_command(&mut self, cx: &mut Context<Self>) {
        let query = self.find_input.read(cx).value().to_string();
        if query.trim().is_empty() {
            self.find_mode = FindBarMode::Replace;
            self.find_open = true;
            self.append_log("[replace] 先在查找栏输入要替换的内容".to_string());
            cx.notify();
            return;
        }
        self.replace_all_in_active(cx);
        cx.notify();
    }

    pub fn replace_next(&mut self, cx: &mut Context<Self>) {
        let query = self.find_input.read(cx).value().to_string();
        let replacement = self.replace_input.read(cx).value().to_string();
        let Some(doc_id) = self.active_doc_id().map(ToOwned::to_owned) else {
            return;
        };
        let offset = match self.focused_pane {
            PaneId::Primary => self.cursor_offset_primary,
            PaneId::Secondary => self.cursor_offset_secondary,
        };
        let find_options = self.find_options.clone();
        if let Some(doc) = self.doc_by_id_mut(&doc_id) {
            if doc.read_only {
                return;
            }
            let (next_content, replaced, next_offset) =
                replace_next_match(&doc.content, &query, &replacement, &find_options, offset);
            if replaced.is_some() {
                let _ = doc.apply_edit(next_content);
                match self.focused_pane {
                    PaneId::Primary => self.cursor_offset_primary = next_offset,
                    PaneId::Secondary => self.cursor_offset_secondary = next_offset,
                }
            }
        }
    }

    pub fn replace_all_in_active(&mut self, cx: &mut Context<Self>) {
        let query = self.find_input.read(cx).value().to_string();
        let replacement = self.replace_input.read(cx).value().to_string();
        let Some(doc_id) = self.active_doc_id().map(ToOwned::to_owned) else {
            return;
        };
        let find_options = self.find_options.clone();
        if let Some(doc) = self.doc_by_id_mut(&doc_id) {
            if doc.read_only {
                return;
            }
            let (next_content, count) =
                replace_in_document_content(&doc.content, &query, &replacement, &find_options);
            if count > 0 {
                let _ = doc.apply_edit(next_content);
                self.append_log(format!("[replace] 当前文件共替换 {count} 处"));
            }
        }
    }

    pub fn send_find_to_results_panel(&mut self, query: &str, opts: &SearchOptions) {
        let matches = search_workspace_documents(&self.documents, query, opts).unwrap_or_default();
        self.bottom_search_query = query.to_string();
        self.bottom_search_matches = matches.clone();
        self.bottom_panel_open = true;
        self.bottom_tab = BottomPanelTab::SearchResults;
        self.terminal_active = false;
        self.append_log(format!(
            "[search] 工作区搜索 \"{query}\" -> {} 处匹配",
            matches.len()
        ));
    }

    pub fn refresh_workspace_search(&mut self, cx: &mut Context<Self>) {
        let query = self.ws_search_input.read(cx).value().to_string();
        if query.trim().is_empty() {
            self.workspace_search_matches.clear();
            self.workspace_search_error = None;
            cx.notify();
            return;
        }

        // 有工作区目录时真正扫描磁盘（走 gitignore 规则）；否则退回到已打开的文档。
        let Some(root) = self.workspace_root.clone() else {
            match search_workspace_documents(
                &self.documents,
                &query,
                &self.workspace_search_options,
            ) {
                Ok(matches) => {
                    self.workspace_search_matches = matches;
                    self.workspace_search_error = None;
                }
                Err(err) => {
                    self.workspace_search_matches.clear();
                    self.workspace_search_error = Some(err);
                }
            }
            cx.notify();
            return;
        };

        let options = self.workspace_search_options.clone();
        self.ws_search_gen = self.ws_search_gen.wrapping_add(1);
        let generation = self.ws_search_gen;
        let work = cx
            .background_executor()
            .spawn(async move { search_disk_workspace(&root, &query, &options) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            this.update(cx, |this, cx| {
                if this.ws_search_gen != generation {
                    // 用户又敲了新的查询，丢弃这次结果
                    return;
                }
                match result {
                    Ok(matches) => {
                        this.append_log(format!(
                            "[search] 工作区磁盘搜索命中 {} 处",
                            matches.len()
                        ));
                        this.workspace_search_matches = matches;
                        this.workspace_search_error = None;
                    }
                    Err(err) => {
                        this.workspace_search_matches.clear();
                        this.workspace_search_error = Some(err);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn replace_all_in_workspace(&mut self, cx: &mut Context<Self>) {
        let query = self.ws_search_input.read(cx).value().to_string();
        let replacement = self.ws_replace_input.read(cx).value().to_string();
        if query.trim().is_empty() {
            return;
        }
        let mut total = 0usize;
        for doc in &mut self.documents {
            if doc.read_only {
                continue;
            }
            let (next, count) = replace_in_document_content(
                &doc.content,
                &query,
                &replacement,
                &self.workspace_search_options,
            );
            if count > 0 {
                total += count;
                let _ = doc.apply_edit(next);
            }
        }
        self.append_log(format!("[search] 批量替换完成，共更新 {total} 处"));
        self.refresh_workspace_search(cx);
    }

    pub fn trigger_mcp_approval(&mut self) {
        // 用当前真实文档造 diff：演示文档已清掉，没有活动文档就没法测审批流
        let Some(target) = self.active_doc().cloned() else {
            self.append_log("[mcp] 先打开一个文件再测试审批流".to_string());
            return;
        };
        let before = target.content.clone();
        let mut after = before.clone();
        if !after.is_empty() && !after.ends_with('\n') {
            after.push('\n');
        }
        after.push_str("// Oxide：这一行是外部 MCP 工具提议插入的改动\n");
        self.mcp_approval = Some(McpToolApprovalRequest {
            id: "mcp-req-1".into(),
            actor: "来自外部 AI Agent (Claude Desktop · MCP)".into(),
            tool: "editor.apply_edit".into(),
            summary: format!("在 {} 末尾追加一行（MCP 审批流演示）", target.name),
            before_snippet: before,
            after_snippet: after.clone(),
            doc_id: target.id,
            file_path: target.path.clone(),
            proposed_new_content: Some(after),
        });
    }

    pub fn send_ai_prompt(&mut self, custom_prompt: Option<&str>, cx: &mut Context<Self>) {
        let prompt = custom_prompt
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| self.ai_input.read(cx).value().trim().to_string());
        if prompt.is_empty() {
            return;
        }
        let provider = AI_PROVIDERS[self.ai_provider_idx];
        let context_mode = CONTEXT_MODES[self.ai_context_idx];
        let target = self
            .active_doc()
            .or_else(|| self.documents.first())
            .cloned();
        self.agent_state = if self.ai_agent_mode {
            AgentState::Planning
        } else {
            AgentState::Idle
        };
        let (reply, proposed_edit, next_state) =
            generate_ai_reply(&prompt, provider, context_mode, target.as_ref());
        self.agent_state = next_state;
        self.ai_messages.push(AiChatMessage {
            id: format!("u-{}", self.ai_messages.len() + 1),
            role: ChatRole::User,
            content: prompt,
            provider: None,
            timestamp: "刚刚".into(),
            proposed_edit: None,
        });
        self.ai_messages.push(AiChatMessage {
            id: format!("a-{}", self.ai_messages.len() + 1),
            role: ChatRole::Assistant,
            content: reply,
            provider: Some(provider.to_string()),
            timestamp: "刚刚".into(),
            proposed_edit,
        });
        self.append_log(format!("[ai-engine] {provider} 响应完成 ({context_mode})"));
    }

    pub fn approve_ai_edit(&mut self, msg_id: &str) {
        let mut applied_info = None;
        for msg in &mut self.ai_messages {
            if msg.id == msg_id
                && let Some(edit) = &mut msg.proposed_edit
            {
                edit.status = ProposedEditStatus::Applied;
                applied_info = Some((
                    edit.doc_id.clone(),
                    edit.file_path.clone(),
                    edit.new_content.clone(),
                ));
            }
        }
        if let Some((doc_id, file_path, new_content)) = applied_info {
            if let Some(doc) = self.doc_by_id_mut(&doc_id) {
                let _ = doc.apply_edit(new_content);
            }
            self.open_document(&doc_id, None, None);
            self.agent_state = AgentState::Completed;
            self.append_log(format!("[ai-diff] 批准并应用 ProposedEdit -> {file_path}"));
        }
    }

    pub fn reject_ai_edit(&mut self, msg_id: &str) {
        for msg in &mut self.ai_messages {
            if msg.id == msg_id
                && let Some(edit) = &mut msg.proposed_edit
            {
                edit.status = ProposedEditStatus::Rejected;
            }
        }
        self.agent_state = AgentState::Idle;
    }

    /// 十六进制视图的按键：方向键移动选中字节，十六进制字符直接改写。
    fn handle_hex_key(&mut self, event: &KeyDownEvent) -> bool {
        let key = event.keystroke.key.as_str().to_string();
        // 结构编辑：Insert 插一个 0x00、Delete 删选中、Backspace 删前一个
        match key.as_str() {
            "insert" => {
                self.hex_insert_byte(0);
                return true;
            }
            "delete" => {
                self.hex_delete_selection();
                return true;
            }
            "backspace" => {
                self.hex_backspace();
                return true;
            }
            _ => {}
        }
        let mut next: Option<usize> = None;
        {
            let Some(hex) = self.hex.as_mut() else {
                return false;
            };
            let Some(cur) = hex.selected else {
                return false;
            };
            let len = hex.bytes.len();
            if len == 0 {
                return false;
            }
            let target = match key.as_str() {
                "left" => Some((cur as isize - 1).clamp(0, len as isize - 1) as usize),
                "right" => Some((cur as isize + 1).clamp(0, len as isize - 1) as usize),
                "up" => Some((cur as isize - 16).clamp(0, len as isize - 1) as usize),
                "down" => Some((cur as isize + 16).clamp(0, len as isize - 1) as usize),
                "pageup" => Some((cur as isize - 256).clamp(0, len as isize - 1) as usize),
                "pagedown" => Some((cur as isize + 256).clamp(0, len as isize - 1) as usize),
                "home" => Some(cur - cur % 16),
                "end" => Some((cur - cur % 16 + 15).min(len - 1)),
                _ => None,
            };
            if let Some(target) = target {
                hex.selected = Some(target);
                hex.pending.clear();
                next = Some(target);
            }
        }
        if let Some(off) = next {
            self.hex_scroll_to(off);
            return true;
        }
        if let Some(ch) = event
            .keystroke
            .key_char
            .as_deref()
            .and_then(|s| s.chars().next())
            && ch.is_ascii_hexdigit()
        {
            return self.hex_type_char(ch);
        }
        false
    }

    /// 首次使用时启动 ConPTY；之后整个会话复用同一个 shell。
    pub fn ensure_terminal(&mut self) -> bool {
        if self
            .terminal_pty
            .lock()
            .map(|g| g.is_some())
            .unwrap_or(false)
        {
            return true;
        }
        let (program, args) = pty::default_shell();
        let cwd = if self.terminal_cwd.is_dir() {
            self.terminal_cwd.clone()
        } else {
            std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
        };
        let pty = match Pty::spawn(
            &program,
            &args,
            &cwd,
            self.terminal_cols,
            self.terminal_rows,
        ) {
            Ok(pty) => pty,
            Err(err) => {
                self.append_log(format!("[pty] 启动失败: {err}"));
                return false;
            }
        };
        // 读端交给专用线程；UI 线程仍持有写端，Ctrl+C 不会被阻塞读取卡住。
        match pty.clone_reader() {
            Ok(mut reader) => {
                let out = self.terminal_output.clone();
                let ready = self.terminal_ready.clone();
                std::thread::spawn(move || {
                    let mut buf = [0u8; 4096];
                    loop {
                        let n = match reader.read(&mut buf) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => n,
                        };
                        // 先置位再入队：`--run` 靠这个标志判断 shell 已经能接收输入。
                        ready.store(true, Ordering::Release);
                        if let Ok(mut guard) = out.lock() {
                            guard.extend_from_slice(&buf[..n]);
                        }
                    }
                });
            }
            Err(err) => {
                self.append_log(format!("[pty] 复制读端失败: {err}"));
                return false;
            }
        }
        if let Ok(mut guard) = self.terminal_pty.lock() {
            *guard = Some(pty);
        }
        self.terminal_running = true;
        self.terminal_exited_notified = false;
        self.terminal_view_offset = 0;
        true
    }

    /// 写字节到终端输入。
    pub fn terminal_send(&mut self, bytes: &[u8]) -> bool {
        if !self.ensure_terminal() {
            return false;
        }
        if let Ok(mut guard) = self.terminal_pty.lock()
            && let Some(pty) = guard.as_mut()
        {
            return pty.write(bytes).is_ok();
        }
        false
    }

    /// 重启终端：丢掉旧 ConPTY（`Drop` 里会 TerminateProcess + ClosePseudoConsole），
    /// 清空屏幕后重新拉一个 shell。shell 卡死或提示符错乱时不用重开整个应用。
    pub fn restart_terminal(&mut self) {
        if let Ok(mut guard) = self.terminal_pty.lock() {
            *guard = None;
        }
        if let Ok(mut out) = self.terminal_output.lock() {
            out.clear();
        }
        self.terminal_ready.store(false, Ordering::Release);
        self.terminal_running = false;
        self.terminal_exited_notified = false;
        self.terminal_view_offset = 0;
        self.terminal_clear_selection();
        self.terminal_state = TerminalState::new(self.terminal_cols, self.terminal_rows);
        self.terminal_active = true;
        // 强制下一帧重新记一次状态，日志里能看到"重启"这条时间线。
        self.terminal_last_state = None;
        if self.ensure_terminal() {
            self.append_log("[pty] 终端已重启".to_string());
        }
    }

    /// 键盘输入当前是否该归终端。
    ///
    /// 两个句柄都要认：启动时焦点在根视图（`focus_handle`），而点过终端正文之后
    /// 焦点会落到 `terminal_focus` 上。只认前者会出现"点一下终端就再也打不进字"。
    pub fn terminal_has_focus(&self, window: &Window) -> bool {
        self.focus_handle.is_focused(window) || self.terminal_focus.is_focused(window)
    }

    /// 把输入路径的关键节点写进临时文件（GUI 没有控制台，出问题只能靠它）。
    ///
    /// 常开：每次启动清空一次，写 `%TEMP%\oxide-input.log`，单条几十字节，
    /// 不设开关是为了用户复现后能直接把文件发过来。
    pub(crate) fn trace_input(msg: &str) {
        use std::io::Write as _;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(std::env::temp_dir().join("oxide-input.log"))
        {
            let _ = writeln!(f, "{msg}");
        }
    }

    /// 终端鼠标坐标 → `(绝对行, 列)`。
    ///
    /// 边界来自上一帧布局（`ScrollHandle` 在布局阶段写入），行高固定、
    /// 列宽用渲染时实测的字宽。越界返回 `None`，避免选中不存在的格子。
    pub fn terminal_hit(
        &self,
        position: gpui_kit::Point<gpui_kit::Pixels>,
    ) -> Option<(usize, usize)> {
        let bounds = self.terminal_scroll.bounds();
        let cell_w = self.terminal_cell_w.max(1.0);
        let x = f32::from(position.x) - f32::from(bounds.left());
        let y = f32::from(position.y) - f32::from(bounds.top());
        if x < 0.0 || y < 0.0 {
            return None;
        }
        let row = (y / TERMINAL_ROW_HEIGHT).floor() as usize;
        let rows = self.terminal_rows.max(1);
        if row >= rows {
            return None;
        }
        let col = (x / cell_w).floor() as usize;
        let sb = self.terminal_state.screen.scrollback_len();
        let take = self.terminal_view_offset.min(rows).min(sb);
        let abs = if row < take {
            sb - take + row
        } else {
            sb + (row - take)
        };
        Some((abs, col.min(self.terminal_cols.saturating_sub(1))))
    }

    /// 归一化后的选区（起点在前、终点在后，两端都含）。
    pub fn terminal_selection(&self) -> Option<((usize, usize), (usize, usize))> {
        match (self.terminal_sel_start, self.terminal_sel_end) {
            (Some(a), Some(b)) if a != b => Some(if a <= b { (a, b) } else { (b, a) }),
            _ => None,
        }
    }

    pub fn terminal_clear_selection(&mut self) {
        self.terminal_sel_start = None;
        self.terminal_sel_end = None;
        self.terminal_dragging = false;
    }

    /// 把选区文本写进剪贴板；没有选区时返回 false。
    pub fn terminal_copy_selection(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((start, end)) = self.terminal_selection() else {
            return false;
        };
        let text = self.terminal_state.screen.text_between(start, end);
        if text.is_empty() {
            return false;
        }
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
        true
    }

    /// 按下左键：单击开始拖选，双击选词，三击选整行。
    ///
    /// 返回 true 表示进入拖拽状态，调用方需要后续的 move 事件来扩展选区。
    pub fn terminal_begin_selection(
        &mut self,
        line: usize,
        col: usize,
        click_count: usize,
    ) -> bool {
        self.terminal_active = true;
        match click_count {
            2 => {
                self.terminal_select_word(line, col);
                false
            }
            3.. => {
                self.terminal_sel_start = Some((line, 0));
                self.terminal_sel_end = Some((line, self.terminal_cols.saturating_sub(1)));
                false
            }
            _ => {
                self.terminal_sel_start = Some((line, col));
                self.terminal_sel_end = Some((line, col));
                self.terminal_dragging = true;
                true
            }
        }
    }

    pub fn terminal_extend_selection(&mut self, line: usize, col: usize) {
        if self.terminal_dragging {
            self.terminal_sel_end = Some((line, col));
        }
    }

    fn terminal_select_word(&mut self, line: usize, col: usize) {
        let Some(row) = self.terminal_state.screen.line_at(line) else {
            return;
        };
        // 路径/命令这类 token 里的符号也算词内字符，双选时更符合直觉。
        let is_word = |c: char| {
            c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | '\\' | ':') || !c.is_ascii()
        };
        let at = row.get(col).map(|c| c.ch).unwrap_or(' ');
        if !is_word(at) {
            self.terminal_sel_start = Some((line, col));
            self.terminal_sel_end = Some((line, col));
            return;
        }
        let mut start = col;
        while start > 0 && row.get(start - 1).is_some_and(|c| is_word(c.ch)) {
            start -= 1;
        }
        let mut end = col;
        while row.get(end + 1).is_some_and(|c| is_word(c.ch)) {
            end += 1;
        }
        self.terminal_sel_start = Some((line, start));
        self.terminal_sel_end = Some((line, end));
    }

    /// `--run "<命令>"`：等 shell 打出提示符后再写，避免命令被 conhost 丢掉。
    pub fn run_terminal_line(&mut self, cmd: &str, _window: &mut Window, cx: &mut Context<Self>) {
        self.bottom_panel_open = true;
        self.bottom_tab = oxide_core::BottomPanelTab::Terminal;
        self.terminal_active = true;
        if !self.ensure_terminal() {
            return;
        }
        let mut line = cmd.to_string();
        line.push('\r');
        let pty = self.terminal_pty.clone();
        let ready = self.terminal_ready.clone();
        std::thread::spawn(move || {
            for _ in 0..100 {
                if ready.load(Ordering::Acquire) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            // 提示符刚出来时 shell 可能还在初始化行编辑，稍等一拍更稳。
            std::thread::sleep(Duration::from_millis(200));
            if let Ok(mut guard) = pty.lock()
                && let Some(pty) = guard.as_mut()
            {
                let _ = pty.write(line.as_bytes());
            }
        });
        cx.notify();
    }

    /// 终端快捷键：直接翻译成 VT 输入序列交给 PTY，行编辑交给 shell。
    pub fn handle_terminal_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let mods = &event.keystroke.modifiers;
        let app_keys = self.terminal_state.screen.application_cursor_keys();
        let mut bytes: Option<Vec<u8>> = None;

        Self::trace_input(&format!(
            "[key] {} char={:?} ctrl={} shift={} alt={} active={} focused={} ime={}",
            key,
            event.keystroke.key_char,
            mods.control,
            mods.shift,
            mods.alt,
            self.terminal_active,
            self.terminal_has_focus(window),
            self.terminal_ime_registered
        ));

        // 有选区时 Ctrl+C 复制（Windows Terminal 的习惯），没有选区才发中断信号。
        if mods.control && !mods.alt && key == "c" {
            if self.terminal_copy_selection(cx) {
                self.terminal_clear_selection();
                cx.notify();
                return;
            }
            if !mods.shift {
                self.terminal_send(&[3]);
                cx.notify();
                return;
            }
        }
        // 其余按键视为继续操作终端，先把选区收掉。
        if self.terminal_selection().is_some() {
            self.terminal_clear_selection();
        }

        // Ctrl+V 粘贴：换行统一成 CR（ConPTY 只认 CR），支持 bracketed paste 的
        // 程序（vim / PSReadLine）会走 \e[200~ ... \e[201~ 包裹，避免自动缩进被触发。
        if mods.control && !mods.alt && key == "v" {
            if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                let mut payload = text.replace("\r\n", "\r").replace('\n', "\r");
                if self.terminal_state.screen.bracketed_paste() {
                    payload = format!("\u{1b}[200~{payload}\u{1b}[201~");
                }
                self.terminal_send(payload.as_bytes());
            }
            cx.notify();
            return;
        }

        // Shift+PageUp / Shift+PageDown：翻看回滚区（普通 PageUp 仍交给 shell）。
        if mods.shift && matches!(key, "pageup" | "pagedown") {
            let step = self.terminal_rows.max(1);
            if key == "pageup" {
                self.terminal_view_offset += step;
            } else {
                self.terminal_view_offset = self.terminal_view_offset.saturating_sub(step);
            }
            cx.notify();
            return;
        }

        // 有任何输入就跳回最新输出，符合真实终端习惯。
        self.terminal_view_offset = 0;

        if mods.control && !mods.shift && !mods.alt && !mods.platform {
            bytes = match key {
                "d" => Some(vec![4]),  // EOF
                "l" => Some(vec![12]), // 清屏
                "z" => Some(vec![26]), // 挂起
                "a" => Some(vec![1]),
                "e" => Some(vec![5]),
                "b" => Some(vec![2]),
                "f" => Some(vec![6]),
                "u" => Some(vec![21]),
                "k" => Some(vec![11]),
                "w" => Some(vec![23]),
                _ => None,
            };
        }
        if bytes.is_none() {
            bytes = match key {
                "enter" => Some(vec![b'\r']),
                "backspace" => Some(vec![0x7f]),
                "delete" => Some(b"\x1b[3~".to_vec()),
                "tab" => Some(vec![b'\t']),
                "escape" => Some(vec![0x1b]),
                "up" if app_keys => Some(b"\x1bOA".to_vec()),
                "down" if app_keys => Some(b"\x1bOB".to_vec()),
                "right" if app_keys => Some(b"\x1bOC".to_vec()),
                "left" if app_keys => Some(b"\x1bOD".to_vec()),
                "up" => Some(b"\x1b[A".to_vec()),
                "down" => Some(b"\x1b[B".to_vec()),
                "right" => Some(b"\x1b[C".to_vec()),
                "left" => Some(b"\x1b[D".to_vec()),
                "home" => Some(b"\x1b[H".to_vec()),
                "end" => Some(b"\x1b[F".to_vec()),
                "pageup" => Some(b"\x1b[5~".to_vec()),
                "pagedown" => Some(b"\x1b[6~".to_vec()),
                _ => None,
            };
        }
        // 可打印字符直接由键盘事件送出。
        //
        // 不能只依赖输入法通道：`terminal_ime_registered` 一旦为真，键盘层就再也
        // 不送字符，而输入法只在"有处理器的帧 + 焦点匹配"时才会回调，任何一环
        // 不满足终端就完全打不进字。组字期间（拼音字母）除外，那时交给输入法提交。
        if bytes.is_none()
            && !self.terminal_ime_composing
            && !mods.control
            && !mods.platform
            && !mods.alt
            && let Some(chars) = &event.keystroke.key_char
            && !chars.is_empty()
            && chars.chars().all(|c| !c.is_control())
        {
            bytes = Some(chars.as_bytes().to_vec());
        }
        if let Some(bytes) = bytes {
            let ok = self.terminal_send(&bytes);
            Self::trace_input(&format!("[send] {bytes:?} ok={ok}"));
            cx.notify();
        }
    }

    /// 面板尺寸变化时同步 PTY 与网格（shell 收到 SIGWINCH 会重绘）。
    pub fn sync_terminal_size(&mut self, cols: usize, rows: usize) {
        let cols = cols.clamp(20, 300);
        let rows = rows.clamp(4, 120);
        if cols == self.terminal_cols && rows == self.terminal_rows {
            return;
        }
        self.terminal_cols = cols;
        self.terminal_rows = rows;
        self.terminal_state.resize(cols, rows);
        if let Ok(guard) = self.terminal_pty.lock()
            && let Some(pty) = guard.as_ref()
        {
            let _ = pty.resize(cols, rows);
        }
    }

    /// 轮询 PTY 输出（后台定时器每 50ms 调一次），把 VT 字节喂给 Screen。
    pub fn poll_terminal(&mut self, cx: &mut Context<Self>) {
        let bytes = match self.terminal_output.lock() {
            Ok(mut guard) => std::mem::take(&mut *guard),
            Err(err) => std::mem::take(&mut *err.into_inner()),
        };
        if !bytes.is_empty() {
            if std::env::var_os("OXIDE_TRACE_TERM").is_some() {
                use std::io::Write as _;
                let dir = std::env::temp_dir();
                if let Ok(mut f) = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(dir.join("oxide-term.bin"))
                {
                    let _ = f.write_all(&bytes);
                }
            }
            let before = self.terminal_state.screen.revision;
            self.terminal_state.feed(&bytes);
            if self.terminal_state.screen.revision != before {
                self.terminal_revision = self.terminal_state.screen.revision;
                if std::env::var_os("OXIDE_TRACE_TERM").is_some() {
                    let _ = std::fs::write(
                        std::env::temp_dir().join("oxide-screen.txt"),
                        self.terminal_state.screen.all_text(),
                    );
                }
                cx.notify();
            }
        }
        let mut exited = false;
        if let Ok(mut guard) = self.terminal_pty.lock()
            && let Some(pty) = guard.as_mut()
        {
            exited = pty.try_wait().is_some();
        }
        if exited && !self.terminal_exited_notified {
            self.terminal_exited_notified = true;
            self.terminal_running = false;
            self.terminal_state.feed(b"\r\n[shell exited]\r\n");
            cx.notify();
        }
    }

    pub fn execute_command(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_title_menu = None;
        self.open_status_menu = None;
        match id {
            "file.new_blank" => self.create_blank_file(),
            "file.open_path" => self.pick_files_native(cx),
            "file.export_html" => self.export_html(cx),
            "shell.register_context_menu" => self.install_context_menu(),
            "shell.unregister_context_menu" => self.remove_context_menu(),
            "file.open_path_manual" => self.open_path_modal(window, cx),
            "file.open_hex" => self.open_hex_command(cx),
            "file.open_folder" => self.pick_folder_native(cx),
            "file.save" => {
                if let Some(id) = self.active_doc_id().map(ToOwned::to_owned) {
                    self.save_doc(&id);
                }
            }
            "file.change_encoding" => self.encoding_modal_open = true,
            "file.save_as" => self.save_document_as(cx),
            "workspace.save" => self.save_workspace_as(cx),
            "workspace.open" => self.open_workspace(cx),
            "file.clear_recent" => {
                self.recent_paths.clear();
                self.save_recent();
                self.notify_status("已清空最近打开列表", cx);
            }
            "help.shortcuts" => self.shortcuts_open = true,
            "help.check_update" => self.check_update(cx),
            "help.apply_update" => self.apply_update(cx),
            "edit.select_next_occurrence" => {
                if !self.select_next_occurrence() {
                    self.append_log("[editor] 没有可重复选中的词".to_string());
                }
                self.ensure_cursor_visible();
            }
            "file.save_all" => self.save_all_docs(),
            "file.close_tab" => self.close_active_tab(),
            "file.close_other_tabs" => self.close_other_tabs(),
            "file.close_all_tabs" => self.close_all_tabs(),
            "file.cancel_loading" => self.cancel_loading(),
            "editor.format_document" => self.format_active_doc(),
            "edit.copy" => {
                if !self.copy_selection_multi(cx) {
                    self.append_log("[editor] 没有选中文本可复制".to_string());
                }
            }
            "edit.cut" => {
                if !self.cut_selection_multi(cx) {
                    self.append_log("[editor] 没有选中文本可剪切".to_string());
                }
            }
            "edit.paste" => self.paste_clipboard(cx),
            "edit.select_all" => self.select_all(),
            "editor.find" => {
                self.find_mode = FindBarMode::Find;
                self.find_open = true;
            }
            "editor.replace" => {
                self.find_mode = FindBarMode::Replace;
                self.find_open = true;
            }
            "editor.replace_all" => self.replace_all_command(cx),
            "search.find_next" => self.step_find(true, cx),
            "search.find_prev" => self.step_find(false, cx),
            "editor.mark" => {
                self.find_mode = FindBarMode::Mark;
                self.find_open = true;
            }
            "editor.undo" => {
                if let Some(id) = self.active_doc_id().map(ToOwned::to_owned)
                    && let Some(doc) = self.doc_by_id_mut(&id)
                {
                    let _ = doc.undo();
                }
            }
            "editor.redo" => {
                if let Some(id) = self.active_doc_id().map(ToOwned::to_owned)
                    && let Some(doc) = self.doc_by_id_mut(&id)
                {
                    let _ = doc.redo();
                }
            }
            "editor.toggle_comment" => {
                self.transform_active_doc(TextTransformKind::ToggleLineComment)
            }
            "editor.duplicate_line" => self.transform_active_doc(TextTransformKind::DuplicateLine),
            "editor.delete_line" => self.transform_active_doc(TextTransformKind::DeleteLine),
            "editor.move_line_up" => self.transform_active_doc(TextTransformKind::MoveLineUp),
            "editor.move_line_down" => self.transform_active_doc(TextTransformKind::MoveLineDown),
            "editor.sort_lines_asc" => self.transform_active_doc(TextTransformKind::SortLinesAsc),
            "editor.sort_lines_desc" => self.transform_active_doc(TextTransformKind::SortLinesDesc),
            "editor.remove_empty_lines" => {
                self.transform_active_doc(TextTransformKind::RemoveEmptyLines)
            }
            "editor.join_lines" => self.transform_active_doc(TextTransformKind::JoinLines),
            "editor.uppercase" => self.transform_active_doc(TextTransformKind::Uppercase),
            "editor.lowercase" => self.transform_active_doc(TextTransformKind::Lowercase),
            "editor.titlecase" => self.transform_active_doc(TextTransformKind::Titlecase),
            "editor.invertcase" => self.transform_active_doc(TextTransformKind::Invertcase),
            "editor.trim_trailing" => self.transform_active_doc(TextTransformKind::TrimTrailing),
            "editor.trim_leading" => self.transform_active_doc(TextTransformKind::TrimLeading),
            "editor.tabs_to_spaces" => self.transform_active_doc(TextTransformKind::TabsToSpaces),
            "editor.spaces_to_tabs" => self.transform_active_doc(TextTransformKind::SpacesToTabs),
            "editor.toggle_readonly" => {
                if let Some(id) = self.active_doc_id().map(ToOwned::to_owned)
                    && let Some(doc) = self.doc_by_id_mut(&id)
                {
                    doc.read_only = !doc.read_only;
                }
            }
            "editor.copy_filepath" => {
                if let Some(doc) = self.active_doc() {
                    let path = doc.path.clone();
                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(path.clone()));
                    self.append_log(format!("[clipboard] 已复制路径: {path}"));
                }
            }
            "search.goto_line" => {
                if self.active_doc().is_some() {
                    let cur = self.active_pane().cursor_line.to_string();
                    self.goto_input
                        .update(cx, |s, cx| s.set_value(cur, window, cx));
                    self.goto_line_open = true;
                }
            }
            "search.matching_bracket" => {
                if let Some(doc) = self.active_doc().cloned() {
                    let off = match self.focused_pane {
                        PaneId::Primary => self.cursor_offset_primary,
                        PaneId::Secondary => self.cursor_offset_secondary,
                    };
                    if let Some(match_off) = find_matching_bracket_offset(&doc.content, off) {
                        let (line, col) = compute_cursor_from_offset(&doc.content, match_off);
                        self.active_pane_mut().cursor_line = line;
                        self.active_pane_mut().cursor_col = col;
                        match self.focused_pane {
                            PaneId::Primary => self.cursor_offset_primary = match_off,
                            PaneId::Secondary => self.cursor_offset_secondary = match_off,
                        }
                    } else {
                        self.append_log("[search] 光标处未检测到可匹配的括号");
                    }
                }
            }
            "search.find_in_workspace" | "sidebar.search" => {
                self.sidebar_open = true;
                self.active_view = ActivityView::Search;
            }
            "search.open_results" => {
                self.bottom_panel_open = true;
                self.bottom_tab = BottomPanelTab::SearchResults;
                self.terminal_active = false;
            }
            "search.toggle_bookmark" => {
                if let Some(id) = self.active_doc_id().map(ToOwned::to_owned) {
                    let ln = self.active_pane().cursor_line;
                    self.toggle_bookmark_on_line(&id, ln);
                }
            }
            "search.next_bookmark" => self.jump_bookmark(true),
            "search.prev_bookmark" => self.jump_bookmark(false),
            "search.copy_bookmarked_lines" => {
                if let Some(doc) = self.active_doc() {
                    let text = extract_bookmarked_text(&doc.content, &doc.bookmarks);
                    let count = doc.bookmarks.len();
                    if !text.is_empty() {
                        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
                    }
                    self.append_log(format!("[bookmark] 已复制 {count} 条书签行"));
                }
            }
            "search.remove_bookmarked_lines" => {
                if let Some(id) = self.active_doc_id().map(ToOwned::to_owned)
                    && let Some(doc) = self.doc_by_id_mut(&id)
                    && !doc.read_only
                    && !doc.bookmarks.is_empty()
                {
                    let next = remove_bookmarked_lines_from_content(&doc.content, &doc.bookmarks);
                    let _ = doc.apply_edit(next);
                    doc.bookmarks.clear();
                    self.append_log("[bookmark] 已删除全部带书签行");
                }
            }
            "search.clear_bookmarks" => {
                if let Some(id) = self.active_doc_id().map(ToOwned::to_owned)
                    && let Some(doc) = self.doc_by_id_mut(&id)
                {
                    doc.bookmarks.clear();
                }
            }
            "search.clear_marks" => {
                if let Some(id) = self.active_doc_id().map(ToOwned::to_owned) {
                    self.mark_rules_by_doc.remove(&id);
                    self.append_log("[mark] 已清除当前文档格式标记");
                }
            }
            "view.toggle_split" => self.toggle_split(),
            "markdown.toggle_split_preview" => {
                if let Some(id) = self.active_doc_id().map(ToOwned::to_owned) {
                    let next = match self.markdown_mode_by_doc.get(&id).copied() {
                        Some(MarkdownViewMode::Split) => MarkdownViewMode::Source,
                        _ => MarkdownViewMode::Split,
                    };
                    self.markdown_mode_by_doc.insert(id, next);
                }
            }
            "markdown.toggle_pure_preview" => {
                if let Some(id) = self.active_doc_id().map(ToOwned::to_owned) {
                    let next = match self.markdown_mode_by_doc.get(&id).copied() {
                        Some(MarkdownViewMode::Preview) => MarkdownViewMode::Split,
                        _ => MarkdownViewMode::Preview,
                    };
                    self.markdown_mode_by_doc.insert(id, next);
                }
            }
            "markdown.show_source" => {
                if let Some(id) = self.active_doc_id().map(ToOwned::to_owned) {
                    self.markdown_mode_by_doc
                        .insert(id, MarkdownViewMode::Source);
                }
            }
            "view.toggle_sync_scroll" => {
                self.settings.sync_split_scroll = !self.settings.sync_split_scroll
            }
            "view.toggle_whitespace" => {
                self.settings.show_whitespace = !self.settings.show_whitespace
            }
            "view.toggle_word_wrap" => {
                self.settings.word_wrap = !self.settings.word_wrap;
                // 切换布局后横向偏移没意义了，重置回左端
                let handle = match self.focused_pane {
                    PaneId::Primary => &self.editor_scroll_primary,
                    PaneId::Secondary => &self.editor_scroll_secondary,
                };
                handle.set_offset(gpui_kit::point(gpui_kit::px(0.), handle.offset().y));
            }
            "view.zoom_in" => self.settings.font_size = (self.settings.font_size + 1).min(24),
            "view.zoom_out" => {
                self.settings.font_size = self.settings.font_size.saturating_sub(1).max(11)
            }
            "view.zoom_reset" => self.settings.font_size = 14,
            "view.toggle_zen" => self.toggle_zen_mode(),
            "view.document_summary" => {
                if self.active_doc().is_some() {
                    self.summary_modal_open = true;
                }
            }
            "view.toggle_sidebar" => self.sidebar_open = !self.sidebar_open,
            "view.toggle_activity_bar" => {
                self.settings.show_activity_bar = !self.settings.show_activity_bar
            }
            "view.toggle_terminal" => {
                let opening =
                    !self.bottom_panel_open || self.bottom_tab != BottomPanelTab::Terminal;
                self.bottom_panel_open = opening;
                self.bottom_tab = BottomPanelTab::Terminal;
                self.terminal_active = opening;
            }
            "terminal.clear" => {
                // 0x0c = Ctrl+L：让前台 shell 自己清屏并重画提示符，比清空网格更可靠
                // （PowerShell / cmd 都会重绘，vim 之类全屏程序也不会被搞坏）。
                if self.terminal_send(&[12]) {
                    self.terminal_view_offset = 0;
                }
                cx.notify();
            }
            "terminal.restart" => self.restart_terminal(),
            "hex.close" => self.close_hex_view(),
            "hex.insert_byte" => self.hex_insert_byte(0),
            "hex.template" => self.open_hex_template(window, cx),
            "hex.delete_bytes" => self.hex_delete_selection(),
            "hex.reload" => self.reload_hex(),
            "view.toggle_ai" => self.ai_panel_open = !self.ai_panel_open,
            "view.toggle_minimap" => self.settings.minimap = !self.settings.minimap,
            "view.open_performance" => {
                self.bottom_panel_open = true;
                self.bottom_tab = BottomPanelTab::Performance;
                self.terminal_active = false;
            }
            "view.open_settings" => self.open_document(SETTINGS_DOC_ID, None, None),
            "palette.open" => self.palette_open = true,
            "sidebar.symbols" => {
                self.sidebar_open = true;
                self.active_view = ActivityView::Symbols;
            }
            "sidebar.plugins" => {
                self.sidebar_open = true;
                self.active_view = ActivityView::Plugins;
            }
            "sidebar.mcp" => {
                self.sidebar_open = true;
                self.active_view = ActivityView::Mcp;
            }
            "lsp.completion" => self.request_completion(cx),
            "lsp.goto_definition" => self.request_definition(cx),
            "git.diff" => {
                let path = self
                    .active_doc()
                    .map(|d| d.path.clone())
                    .filter(|p| !p.is_empty());
                self.git_show_diff(path, cx);
            }
            "git.refresh" => self.refresh_git(cx),
            "sidebar.git" => {
                self.sidebar_open = true;
                self.active_view = ActivityView::Git;
                // 打开即刷新：面板里看到的必须是磁盘上的真实状态
                self.refresh_git(cx);
            }
            "theme.cycle" => self.cycle_theme(window, cx),
            "theme.dark" => self.set_theme(ThemeMode::Dark, window, cx),
            "theme.light" => self.set_theme(ThemeMode::Light, window, cx),
            "theme.high_contrast" => self.set_theme(ThemeMode::HighContrast, window, cx),
            "ai.explain" => {
                self.ai_panel_open = true;
                self.send_ai_prompt(Some("请解释当前文件核心结构与设计意图"), cx);
            }
            "ai.refactor" => {
                self.ai_panel_open = true;
                self.send_ai_prompt(Some("为当前文件生成更安全的重构 ProposedEdit Diff"), cx);
            }
            "plugin.rescan" => self.rescan_plugins(cx),
            "plugin.install" => self.install_plugin_from_folder(cx),
            "plugin.open_folder" => self.open_plugins_folder(),
            "mcp.simulate_approval" => self.trigger_mcp_approval(),
            // 走到这里说明命令面板/菜单里的 id 没有对应实现——典型的"点下去没反应"。
            // `command_registry_is_wired` 单测会挡住这种情况，这里再留一条日志兜底。
            other => {
                self.append_log(format!("[command] 未实现的命令: {other}"));
            }
        }
        cx.notify();
    }

    /// 启用 / 禁用插件（侧栏徽标点击）。真正的启停交给宿主，并落盘状态文件。
    pub fn toggle_plugin(&mut self, plugin_id: &str) {
        let active = self
            .plugin_host
            .plugins()
            .iter()
            .find(|p| p.manifest.id == plugin_id)
            .map(|p| p.state == PluginState::Active)
            .unwrap_or(false);
        self.set_plugin_enabled(plugin_id, !active);
    }

    pub fn set_plugin_enabled(&mut self, plugin_id: &str, enabled: bool) {
        match self.plugin_host.set_enabled(plugin_id, enabled) {
            Ok(()) => self.append_log(format!(
                "[plugin] {plugin_id} 已{}",
                if enabled { "启用" } else { "禁用" }
            )),
            Err(err) => self.append_log(format!("[plugin] {plugin_id} 加载失败: {err}")),
        }
        self.sync_plugins();
    }

    /// 从目录安装插件（选一个含 plugin.json 的文件夹）。
    pub fn install_plugin_from_folder(&mut self, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: false,
            directories: true,
            multiple: true,
            prompt: Some("选择插件目录（含 plugin.json）".into()),
        });
        cx.spawn(async move |this, cx| match receiver.await {
            Ok(Ok(Some(paths))) => {
                this.update(cx, |this, cx| {
                    for path in paths {
                        match this.plugin_host.install_from_dir(&path) {
                            Ok(id) => this.append_log(format!("[plugin] 已安装 {id}")),
                            Err(err) => this.append_log(format!("[plugin] 安装失败: {err}")),
                        }
                    }
                    this.sync_plugins();
                    this.rescan_plugins(cx);
                })
                .ok();
            }
            Ok(Ok(None)) => {}
            Ok(Err(err)) => {
                this.update(cx, |this, cx| {
                    this.append_log(format!("[plugin] 选择目录失败: {err}"));
                    cx.notify();
                })
                .ok();
            }
            Err(_) => {}
        })
        .detach();
    }

    /// 卸载插件（侧栏按钮两次点击确认）。
    pub fn request_uninstall_plugin(&mut self, plugin_id: &str, cx: &mut Context<Self>) {
        if self.pending_uninstall.as_deref() != Some(plugin_id) {
            self.pending_uninstall = Some(plugin_id.to_string());
            self.notify_status("再点一次「确认卸载」才会删除插件目录", cx);
            return;
        }
        self.pending_uninstall = None;
        match self.plugin_host.uninstall(plugin_id) {
            Ok(()) => {
                self.sync_plugins();
                self.notify_status(format!("已卸载 {plugin_id}"), cx);
            }
            Err(err) => self.append_log(format!("[plugin] 卸载失败: {err}")),
        }
    }

    /// 重新扫描插件目录：新增/删除插件、或脚本改坏了都用它。
    pub fn rescan_plugins(&mut self, cx: &mut Context<Self>) {
        self.plugin_host.rescan();
        let total = self.plugin_host.plugins().len();
        let active = self.plugin_host.active_count();
        self.sync_plugins();
        self.notify_status(format!("插件：{active}/{total} 已启用"), cx);
    }

    /// 重新加载单个插件（改完脚本不用重启应用）。
    pub fn reload_plugin(&mut self, plugin_id: &str) {
        match self.plugin_host.reload(plugin_id) {
            Ok(()) => self.append_log(format!("[plugin] {plugin_id} 已重新加载")),
            Err(err) => self.append_log(format!("[plugin] {plugin_id} 重新加载失败: {err}")),
        }
        self.sync_plugins();
    }

    fn sync_plugins(&mut self) {
        self.plugins = plugin_items(&self.plugin_host);
    }

    /// 在资源管理器里打开插件目录（目录不存在就先建出来）。
    pub fn open_plugins_folder(&mut self) {
        let root = self.plugin_host.root().to_path_buf();
        let _ = std::fs::create_dir_all(&root);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // CREATE_NO_WINDOW：GUI 子系统下直接 `Command::new` 会闪一个黑窗口
            let _ = std::process::Command::new("explorer")
                .arg(&root)
                .creation_flags(0x0800_0000)
                .spawn();
        }
        #[cfg(not(windows))]
        {
            let _ = std::process::Command::new("xdg-open").arg(&root).spawn();
        }
        self.append_log(format!("[plugin] 已打开插件目录 {}", root.display()));
    }

    /// 状态栏提示（4 秒后自动消失）+ 输出面板留痕。
    ///
    /// 插件的 `light.notify` 走这里：底部面板不一定开着，光写日志用户看不见。
    pub fn notify_status(&mut self, msg: impl Into<String>, cx: &mut Context<Self>) {
        let msg = msg.into();
        self.append_log(msg.clone());
        self.status_message = Some((msg, Instant::now()));
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(4)).await;
            this.update(cx, |this, cx| {
                this.status_message = None;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 光标贴着括号时，把这对括号找出来（渲染层负责高亮）。
    fn refresh_bracket_match(&mut self) {
        self.bracket_match = None;
        let Some((content, large, read_only)) = self
            .active_doc()
            .map(|d| (d.content.clone(), d.is_large(), d.read_only))
        else {
            return;
        };
        if large || read_only {
            return;
        }
        let caret = TextPos::new(
            self.active_pane().cursor_line.max(1),
            self.active_pane().cursor_col.max(1),
        );
        let off = pos_to_byte(&content, caret);
        let Some(matched) = find_matching_bracket_offset(&content, off) else {
            return;
        };
        // 两端都换算成行列，按字节顺序排好，渲染层只需要"哪一行上有哪个括号"
        let left = byte_to_pos(&content, off.min(matched));
        let right = byte_to_pos(&content, off.max(matched));
        self.bracket_match = Some((left, right));
    }

    /// 只为两个分屏正在显示的文档刷新高亮缓存。
    fn refresh_syntax_cache(&mut self) {
        let targets: Vec<String> = [
            self.primary_pane.active_doc_id.clone(),
            self.secondary_pane.active_doc_id.clone(),
        ]
        .into_iter()
        .flatten()
        .collect();
        for id in targets {
            let Some((version, language, len)) = self
                .doc_by_id(&id)
                .map(|d| (d.version, d.language, d.content.len()))
            else {
                continue;
            };
            if !oxide_syntax::supports_tree_sitter(language) || len > 4 * 1024 * 1024 {
                continue;
            }
            if self
                .syntax_cache
                .get(&id)
                .is_some_and(|e| e.version == version && e.language == language)
            {
                continue;
            }
            let started = Instant::now();
            let parsed = self
                .doc_by_id(&id)
                .and_then(|d| oxide_syntax::highlight_document(language, &d.content));
            self.perf.highlight_ms = started.elapsed().as_secs_f32() * 1000.0;
            match parsed {
                Some(lines) => {
                    self.syntax_cache.insert(
                        id,
                        SyntaxCacheEntry {
                            version,
                            language,
                            lines,
                        },
                    );
                }
                None => {
                    self.syntax_cache.remove(&id);
                }
            }
        }
        // 关掉的文档别一直占着缓存
        self.syntax_cache
            .retain(|id, _| self.documents.iter().any(|d| &d.id == id));
    }

    /// 取某一行的着色 token：优先用 tree-sitter 缓存，没有就退回行内分词器。
    pub fn line_tokens(
        &self,
        doc_id: &str,
        line_no: usize,
        fallback: &str,
        language: LanguageId,
    ) -> Vec<oxide_syntax::SyntaxToken> {
        // 显示空白字符时行文本被替换过（·/⇥/↵），列对不齐，直接用行内分词器
        if !self.settings.show_whitespace
            && let Some(entry) = self.syntax_cache.get(doc_id)
            && entry.language == language
            && let Some(tokens) = entry.lines.get(line_no.saturating_sub(1))
            && !tokens.is_empty()
        {
            return tokens.clone();
        }
        oxide_syntax::tokenize_line(fallback, language)
    }

    /// 推进一帧滚动动画；返回 true 表示这一帧有动作（调用方据此决定下一帧等多久）。
    pub fn tick_scroll(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(anim) = self
            .scroll_anim
            .borrow()
            .as_ref()
            .map(|a| (a.pane, a.current, a.target))
        else {
            return false;
        };
        let (pane, current, target) = anim;
        let diff = target - current;
        let next = if diff.abs() < 0.75 {
            target
        } else {
            // 0.35 的逼近系数：大约 6~8 帧到位，肉眼是"滑过去"而不是"弹过去"
            current + diff * 0.35
        };
        let handle = match pane {
            PaneId::Primary => &self.editor_scroll_primary,
            PaneId::Secondary => &self.editor_scroll_secondary,
        };
        handle.set_offset(gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(-next)));
        if (target - next).abs() < 0.75 {
            *self.scroll_anim.borrow_mut() = None;
        } else if let Some(anim) = self.scroll_anim.borrow_mut().as_mut() {
            anim.current = next;
        }
        cx.notify();
        true
    }

    /// 当前编辑器的只读快照，交给插件沙箱。
    fn editor_snapshot(&self) -> EditorSnapshot {
        let doc = self.active_doc();
        EditorSnapshot {
            path: doc.map(|d| d.path.clone()).unwrap_or_default(),
            language: doc
                .map(|d| d.language.label().to_string())
                .unwrap_or_default(),
            selection: self.selected_text().unwrap_or_default(),
            document: doc.map(|d| d.content.clone()).unwrap_or_default(),
        }
    }

    /// 执行插件命令：沙箱里只记录操作，回来后在这里统一落实。
    pub fn run_plugin_command(
        &mut self,
        plugin_id: &str,
        command_id: &str,
        cx: &mut Context<Self>,
    ) {
        let snapshot = self.editor_snapshot();
        let outcome = match self.plugin_host.run(plugin_id, command_id, &snapshot) {
            Ok(outcome) => outcome,
            Err(err) => {
                self.append_log(format!("[plugin] {plugin_id}/{command_id} 执行失败: {err}"));
                cx.notify();
                return;
            }
        };
        for log in &outcome.logs {
            self.append_log(format!("[plugin] {log}"));
        }
        let notes = outcome.notes.clone();
        for op in outcome.ops {
            match op {
                TextOp::ReplaceSelection(text) => self.replace_selection_with(&text),
                TextOp::InsertAtCaret(text) => self.insert_at_caret(&text),
                TextOp::Clipboard(text) => {
                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
                }
            }
        }
        if let Some(note) = notes.first() {
            self.notify_status(note.clone(), cx);
        }
        cx.notify();
    }

    /// 用一段文本替换当前选区（没有选区就等价于在光标处插入）。
    fn replace_selection_with(&mut self, text: &str) {
        self.delete_selection();
        self.insert_at_caret(text);
    }

    /// 输入单个括号/引号时的自动补全与跳越。返回 true 表示这次输入已被消费。
    ///
    /// 只在"没有选区、没有额外光标"时介入：有选区时应当直接替换（用户就是要覆盖），
    /// 多光标时的插入交给 `apply_multi_cursor_edit` 统一处理。
    pub fn try_auto_pair(&mut self, text: &str) -> bool {
        let mut chars = text.chars();
        let Some(ch) = chars.next() else {
            return false;
        };
        if chars.next().is_some() {
            return false;
        }
        let Some(doc_id) = self.active_doc_id().map(ToOwned::to_owned) else {
            return false;
        };
        let Some(doc) = self.doc_by_id(&doc_id).cloned() else {
            return false;
        };
        if doc.read_only || doc.is_large() {
            return false;
        }
        if self
            .selection_for_doc(&doc_id)
            .is_some_and(|s| !s.is_empty())
        {
            return false;
        }
        let caret = TextPos::new(
            self.active_pane().cursor_line.max(1),
            self.active_pane().cursor_col.max(1),
        );
        let off = pos_to_byte(&doc.content, caret);
        match decide_pair(&doc.content, off, ch) {
            Some(PairAction::InsertPair { open, close }) => {
                let mut next = String::with_capacity(doc.content.len() + 8);
                next.push_str(&doc.content[..off]);
                next.push(open);
                next.push(close);
                next.push_str(&doc.content[off..]);
                let pos = byte_to_pos(&next, off + open.len_utf8());
                if let Some(target) = self.doc_by_id_mut(&doc_id) {
                    let _ = target.apply_edit(next);
                }
                self.set_caret(pos);
                true
            }
            Some(PairAction::SkipOver) => {
                // 右侧已经是同一个闭合符：光标直接跨过去，不重复插入
                let pos = byte_to_pos(&doc.content, off + ch.len_utf8());
                self.set_caret(pos);
                true
            }
            None => false,
        }
    }

    /// 在光标处插入文本。只读文档与大文件映射视图直接拒绝。
    pub fn insert_at_caret(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let Some(doc_id) = self.active_doc_id().map(ToOwned::to_owned) else {
            return;
        };
        let Some(doc) = self.doc_by_id(&doc_id).cloned() else {
            return;
        };
        if doc.is_large() || doc.read_only {
            self.append_log("[plugin] 只读或大文件视图不支持写入".to_string());
            return;
        }
        let caret = TextPos::new(
            self.active_pane().cursor_line.max(1),
            self.active_pane().cursor_col.max(1),
        );
        let (next_content, next_caret) = insert_text(&doc.content, caret, text);
        if let Some(target) = self.doc_by_id_mut(&doc_id) {
            let _ = target.apply_edit(next_content);
        }
        self.active_pane_mut().cursor_line = next_caret.line;
        self.active_pane_mut().cursor_col = next_caret.col;
    }

    /// 命令面板要展示的行：内置命令（只留接线的）+ 已启用插件注册的命令。
    pub fn palette_commands(&self, query: &str) -> Vec<PaletteRow> {
        let mut rows: Vec<PaletteRow> = filter_commands(query)
            .into_iter()
            .filter(|c| IMPLEMENTED_COMMANDS.contains(&c.id))
            .map(|c| PaletteRow {
                id: c.id.to_string(),
                title: c.title.to_string(),
                category: c.category.to_string(),
                shortcut: c.shortcut.map(str::to_string),
            })
            .collect();

        let needle = query.trim().to_lowercase();
        // 最近打开的文件排在内置命令之后（"最近"一把就能搜到）
        for (idx, path) in self.recent_paths.iter().enumerate() {
            let name = Path::new(path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.clone());
            if !needle.is_empty() {
                let hay = format!("{} {} 最近", name, path).to_lowercase();
                if !hay.contains(&needle) {
                    continue;
                }
            }
            rows.push(PaletteRow {
                id: format!("recent:{idx}"),
                title: name,
                category: "最近".to_string(),
                shortcut: None,
            });
        }
        for (plugin_id, command_id, title) in self.plugin_host.command_table() {
            let id = format!("plugin:{plugin_id}:{command_id}");
            if !needle.is_empty() {
                let hay = format!("{} {} 插件", title, id).to_lowercase();
                if !hay.contains(&needle) {
                    continue;
                }
            }
            rows.push(PaletteRow {
                id,
                title,
                category: "插件".to_string(),
                shortcut: None,
            });
        }
        rows
    }

    /// 执行命令面板里的一行：`plugin:` 前缀交给沙箱，其余走内置命令表。
    pub fn run_palette_entry(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(rest) = id.strip_prefix("recent:")
            && let Ok(idx) = rest.parse::<usize>()
            && let Some(path) = self.recent_paths.get(idx).cloned()
        {
            self.open_file_async(path, cx);
            return;
        }
        if let Some(rest) = id.strip_prefix("plugin:")
            && let Some((plugin_id, command_id)) = rest.split_once(':')
        {
            self.run_plugin_command(plugin_id, command_id, cx);
            return;
        }
        self.execute_command(id, window, cx);
    }

    pub fn toggle_mcp_server(&mut self, server_id: &str) {
        for s in &mut self.mcp_servers {
            if s.id == server_id {
                s.status = match s.status {
                    McpStatus::Connected => McpStatus::Standby,
                    _ => McpStatus::Connected,
                };
            }
        }
    }

    /// 跑一条 git 命令，收集输出（stdout+stderr）。
    fn run_git(&self, args: &[&str]) -> Result<String, String> {
        use std::process::{Command, Stdio};
        let cwd = self
            .workspace_root
            .clone()
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."));
        let mut command = Command::new("git");
        command
            .args(args)
            .current_dir(&cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        let out = command.output().map_err(|e| format!("git 启动失败: {e}"))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(if err.is_empty() {
                format!("git 退出码 {:?}", out.status.code())
            } else {
                err
            });
        }
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    }

    /// 读取真实的分支名与变更列表（后台执行，避免卡住 UI）。
    pub fn refresh_git(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.workspace_root.clone() else {
            self.git_changed.clear();
            return;
        };
        if self.git_refreshing {
            return;
        }
        self.git_refreshing = true;
        let work = cx.background_executor().spawn(async move {
            let branch = run_git_in(&root, &["rev-parse", "--abbrev-ref", "HEAD"])
                .map(|s| s.trim().to_string())
                .unwrap_or_else(|_| "no-git".to_string());
            let status =
                run_git_in(&root, &["status", "--porcelain=v1", "-uall"]).unwrap_or_default();
            let branches = run_git_in(&root, &["branch", "--format=%(refname:short)"])
                .map(|out| {
                    out.lines()
                        .map(|l| l.trim().to_string())
                        .filter(|l| !l.is_empty())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let mut changed: Vec<(String, String)> = Vec::new();
            for line in status.lines() {
                if line.len() < 4 {
                    continue;
                }
                let code = line[..2].trim().to_string();
                let path = line[3..].trim().trim_matches('"').to_string();
                if !path.is_empty() {
                    changed.push((code, path));
                }
            }
            changed.sort_by(|a, b| a.1.cmp(&b.1));
            (branch, changed, branches)
        });
        cx.spawn(async move |this, cx| {
            let (branch, changed, branches) = work.await;
            this.update(cx, |this, cx| {
                this.git_refreshing = false;
                this.branch = branch;
                this.git_branches = branches;
                let n = changed.len();
                this.git_changed = changed;
                this.append_log(format!("[git] {} · {n} 个变更", this.branch));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 暂存全部变更并提交。
    /// 查看某条路径的 diff（`None` = 整个工作区）。
    pub fn git_show_diff(&mut self, path: Option<String>, cx: &mut Context<Self>) {
        let Some(root) = self.workspace_root.clone() else {
            self.append_log("[git] 还没有打开工作区".to_string());
            return;
        };
        let title = path.clone().unwrap_or_else(|| "整个工作区".to_string());
        let path_for_git = path.clone();
        let work = cx.background_executor().spawn(async move {
            let mut args = vec!["diff", "--no-color", "--relative"];
            if let Some(p) = path_for_git.as_deref() {
                args.push("--");
                args.push(p);
            }
            let unstaged = run_git_in(&root, &args).unwrap_or_default();
            // 已暂存的改动也一起看，否则"暂存后又改"的文件会显示空 diff
            let mut staged_args = vec!["diff", "--cached", "--no-color", "--relative"];
            if let Some(p) = path_for_git.as_deref() {
                staged_args.push("--");
                staged_args.push(p);
            }
            let staged = run_git_in(&root, &staged_args).unwrap_or_default();
            format!("{staged}{unstaged}")
        });
        cx.spawn(async move |this, cx| {
            let text = work.await;
            this.update(cx, |this, cx| {
                if text.trim().is_empty() {
                    this.append_log(format!(
                        "[git] {title}：没有 diff（可能都是新文件，先暂存再看）"
                    ));
                    this.notify_status(format!("{title}：没有可显示的 diff"), cx);
                } else {
                    let rows = parse_unified_diff(&text);
                    let count = rows.len();
                    this.git_diff = Some(GitDiffView { title, rows });
                    this.append_log(format!("[git] diff {count} 行"));
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 暂存单个文件。
    pub fn git_stage_file(&mut self, path: &str, cx: &mut Context<Self>) {
        let Some(root) = self.workspace_root.clone() else {
            return;
        };
        let path = path.to_string();
        let arg = path.clone();
        let work = cx
            .background_executor()
            .spawn(async move { run_git_in(&root, &["add", "-A", "--", &arg]) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(_) => this.append_log(format!("[git] 已暂存 {path}")),
                    Err(err) => this.append_log(format!("[git] 暂存 {path} 失败: {err}")),
                }
                this.refresh_git(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 还原单个文件到 HEAD（未跟踪文件请用资源管理器删除）。
    pub fn git_restore_file(&mut self, path: &str, cx: &mut Context<Self>) {
        let Some(root) = self.workspace_root.clone() else {
            return;
        };
        let path = path.to_string();
        let arg = path.clone();
        let work = cx
            .background_executor()
            .spawn(async move { run_git_in(&root, &["checkout", "--", &arg]) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(_) => this.append_log(format!("[git] 已还原 {path}")),
                    Err(err) => this.append_log(format!("[git] 还原 {path} 失败: {err}")),
                }
                this.refresh_git(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 切换分支。
    pub fn git_checkout_branch(&mut self, branch: &str, cx: &mut Context<Self>) {
        let Some(root) = self.workspace_root.clone() else {
            return;
        };
        let branch = branch.to_string();
        let arg = branch.clone();
        let work = cx
            .background_executor()
            .spawn(async move { run_git_in(&root, &["checkout", &arg]) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(_) => this.notify_status(format!("已切换到分支 {branch}"), cx),
                    Err(err) => this.append_log(format!("[git] 切换分支失败: {err}")),
                }
                this.git_branch_menu = false;
                this.refresh_git(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn commit_git_changes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let msg = self.git_commit_input.read(cx).value().trim().to_string();
        if msg.is_empty() {
            self.append_log("[git] 提交信息不能为空".to_string());
            return;
        }
        match self.run_git(&["add", "-A"]) {
            Ok(_) => match self.run_git(&["commit", "-m", &msg]) {
                Ok(out) => {
                    let first = out.lines().next().unwrap_or("").to_string();
                    self.append_log(format!("[git] {first}"));
                    self.git_commit_input
                        .update(cx, |s, cx| s.set_value("", window, cx));
                    for d in &mut self.documents {
                        d.mark_saved();
                    }
                    self.refresh_git(cx);
                }
                Err(err) => self.append_log(format!("[git] 提交失败: {err}")),
            },
            Err(err) => self.append_log(format!("[git] git add 失败: {err}")),
        }
        cx.notify();
    }

    /// 是否有模态层正在接管键盘（命令面板、各类输入弹窗、MCP 审批浮层）。
    ///
    /// 这些浮层里焦点在 `Input` 上，全局快捷键不该穿透过去改文档。
    fn modal_takes_input(&self) -> bool {
        self.palette_open
            || self.encoding_modal_open
            || self.goto_line_open
            || self.summary_modal_open
            || self.open_path_open
            || self.mcp_approval.is_some()
    }

    /// Tab 的编辑动作：整块缩进 / 反缩进 / 在光标处插入一个缩进单元。
    ///
    /// 单独抽出来是因为 **Tab 的 keydown 会被 GPUI 的焦点导航吃掉**（实测同一个窗口里
    /// `a`、`f1` 的 keydown 都能到，唯独 `tab` 到不了，而它的 keyup 能到）。
    /// 所以除了按键分发，keyup 那条路也要能直接调用这里，否则编辑器里 Tab 永远没反应。
    pub fn apply_tab(&mut self, shift: bool) -> bool {
        let Some(doc_id) = self.active_doc_id().map(ToOwned::to_owned) else {
            return false;
        };
        let Some(doc) = self.documents.iter().find(|d| d.id == doc_id).cloned() else {
            return false;
        };
        if doc.is_large() || doc.read_only {
            return false;
        }
        let indent = self.indent_unit();

        // 多光标：每个光标处都插一个缩进单元
        if !shift && !self.extra_cursors.is_empty() {
            return self.apply_multi_cursor_edit(EditOp::Insert(indent.clone()));
        }

        let pane_line = self.active_pane().cursor_line;
        let pane_col = self.active_pane().cursor_col;
        let byte_idx = pos_to_byte(&doc.content, TextPos::new(pane_line, pane_col));
        let picked = self.selection_for_doc(&doc_id).filter(|s| !s.is_empty());

        // 无选区 + Tab：在光标处插入缩进（写首行缩进、对齐都走这条，和打字一样能撤销）
        if picked.is_none() && !shift {
            self.commit_text(&indent);
            return true;
        }

        let (from, to) = match picked {
            Some(sel) => {
                let (a, b) = sel.ordered();
                (pos_to_byte(&doc.content, a), pos_to_byte(&doc.content, b))
            }
            None => (byte_idx, byte_idx),
        };
        let next = if shift {
            outdent_lines(&doc.content, from, to, self.settings.tab_size)
        } else {
            indent_lines(&doc.content, from, to, &indent)
        };
        if next == doc.content {
            return true;
        }

        let first_line = byte_to_pos(&doc.content, from).line.max(1);
        let last_line = byte_to_pos(&doc.content, to).line.max(1);
        if let Some(target) = self.doc_by_id_mut(&doc_id) {
            let _ = target.apply_edit(next.clone());
        }
        let next_lines: Vec<&str> = next.split('\n').collect();
        let last_len = next_lines
            .get(last_line - 1)
            .map(|l| l.chars().count())
            .unwrap_or(0);
        if self.has_selection() {
            // 选区按"整行"重新框住，和 VS Code 缩进后的观感一致
            let anchor = TextPos::new(first_line, 1);
            let head = TextPos::new(last_line, last_len + 1);
            self.selection = Some(Selection {
                doc_id: doc_id.clone(),
                anchor,
                head,
            });
            self.set_caret(head);
        } else {
            let delta = if shift {
                -(pane_col.saturating_sub(1).min(self.settings.tab_size) as isize)
            } else {
                indent.chars().count() as isize
            };
            let col = (pane_col as isize + delta).clamp(1, last_len as isize + 1) as usize;
            self.set_caret(TextPos::new(pane_line, col));
        }
        true
    }

    /// 捕获阶段的 Tab 处理。
    ///
    /// 只接管"编辑器本体有焦点"的情况：输入框（查找/替换/命令面板）、终端、十六进制视图、
    /// 各种弹层都要用 Tab 做自己的事，所以它们有焦点时直接放行。
    fn handle_tab_capture(
        &mut self,
        event: &KeyDownEvent,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.key != "tab" {
            return;
        }
        let mods = &event.keystroke.modifiers;
        if mods.control || mods.platform || mods.alt {
            return;
        }
        // 焦点不在编辑器（在 Input / 终端 / 其它控件上）就不抢
        if !self.focus_handle.is_focused(window)
            || self.terminal_active
            || self.terminal_has_focus(window)
        {
            return;
        }
        if self.hex.is_some()
            || self.palette_open
            || self.goto_line_open
            || self.summary_modal_open
            || self.open_path_open
            || self.encoding_modal_open
            || self.mcp_approval.is_some()
        {
            return;
        }
        let doc_id = self.active_doc_id().unwrap_or("").to_string();
        // 设置页是渲染出来的虚拟文档，不能往里插字符
        if doc_id.is_empty() || doc_id == SETTINGS_DOC_ID {
            return;
        }
        // 补全浮层开着时，Tab 是"接受补全"
        if self.completion.is_some() {
            self.apply_completion(cx);
            cx.stop_propagation();
            return;
        }
        if self.apply_tab(event.keystroke.modifiers.shift) {
            self.tab_down_handled = true;
            self.ensure_cursor_visible();
            cx.stop_propagation();
            cx.notify();
        }
    }

    /// Tab 的 keyup 兜底。
    ///
    /// GPUI 会把 Tab 的 keydown 当成焦点导航吃掉（同窗口 `a` / `f1` 的 keydown 都能到，
    /// `tab` 到不了），但 keyup 会正常分发。缩进改在抬起时执行：
    /// 手感上察觉不到，且只在 keydown 没处理过时才动手，避免将来 GPUI 修了之后缩进两次。
    fn handle_tab_key_up(
        &mut self,
        event: &gpui_kit::KeyUpEvent,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.key != "tab" {
            return;
        }
        // keydown 已经处理过（可能发生在 focus 正确的窗口上），这里只清标记
        if self.tab_down_handled {
            self.tab_down_handled = false;
            return;
        }
        let mods = &event.keystroke.modifiers;
        if mods.control || mods.platform || mods.alt {
            return;
        }
        if !self.focus_handle.is_focused(window)
            || self.terminal_active
            || self.terminal_has_focus(window)
        {
            return;
        }
        if self.hex.is_some()
            || self.palette_open
            || self.goto_line_open
            || self.summary_modal_open
            || self.open_path_open
            || self.encoding_modal_open
            || self.mcp_approval.is_some()
        {
            return;
        }
        let doc_id = self.active_doc_id().unwrap_or("").to_string();
        if doc_id.is_empty() || doc_id == SETTINGS_DOC_ID {
            return;
        }
        if self.completion.is_some() {
            self.apply_completion(cx);
            return;
        }
        if self.apply_tab(mods.shift) {
            self.ensure_cursor_visible();
            cx.notify();
        }
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let mods = &event.keystroke.modifiers;
        let mod_key = mods.control || mods.platform;
        self.perf.mark_input();

        if self.bottom_panel_open {
            Self::trace_input(&format!(
                "[down] {key} tab={:?} active={} focused={}",
                self.bottom_tab,
                self.terminal_active,
                self.terminal_has_focus(window)
            ));
        }

        // 终端获得焦点时，按键直接翻译成 VT 序列交给 PTY。
        // Ctrl+` 仍留给全局命令，用来收起终端面板。
        if self.bottom_panel_open
            && self.bottom_tab == BottomPanelTab::Terminal
            // 没有打开任何文档时，编辑器本来也吃不到输入，直接让终端接管，
            // 避免"面板开着但输入目标没切过来"导致按键石沉大海。
            && (self.terminal_active || self.active_doc().is_none())
            && self.terminal_has_focus(window)
            && !(mods.control && key == "`")
        {
            self.handle_terminal_key(event, window, cx);
            cx.stop_propagation();
            return;
        }

        // 补全浮层打开时先接管方向键与回车（此时不该把按键送进文档）
        if self.completion.is_some() {
            match key {
                "escape" => {
                    self.completion = None;
                    cx.notify();
                    return;
                }
                "up" => {
                    if let Some(popup) = self.completion.as_mut() {
                        popup.selected = popup.selected.saturating_sub(1);
                    }
                    cx.notify();
                    return;
                }
                "down" => {
                    if let Some(popup) = self.completion.as_mut() {
                        let n = popup.items.len();
                        if n > 0 {
                            popup.selected = (popup.selected + 1).min(n - 1);
                        }
                    }
                    cx.notify();
                    return;
                }
                "enter" | "tab" => {
                    self.apply_completion(cx);
                    return;
                }
                _ => {
                    // 继续输入时收起浮层，让字符正常落进文档
                    self.completion = None;
                }
            }
        }

        if key == "escape" {
            // Esc 收掉多光标与快捷键浮层（与 VS Code 一致）
            self.extra_cursors.clear();
            self.shortcuts_open = false;
            self.hex_template_open = false;
            self.palette_open = false;
            self.encoding_modal_open = false;
            self.goto_line_open = false;
            self.summary_modal_open = false;
            self.open_path_open = false;
            self.mcp_approval = None;
            self.open_title_menu = None;
            self.open_status_menu = None;
            self.context_menu = None;
            self.format_menu_open = false;
            self.find_open = false;
            cx.notify();
            return;
        }

        // Shift+Alt+F 格式化（与命令面板里登记的快捷键一致）
        if mods.alt && mods.shift && key == "f" {
            self.execute_command("editor.format_document", window, cx);
            return;
        }

        // Alt+Up / Alt+Down：上移 / 下移当前行。
        // 命令面板里早就登记了这两个快捷键，但键盘层没接线，等于形同虚设。
        // 有模态层接管键盘时不动文档，否则在命令面板里按方向键会偷偷改文件。
        if mods.alt && !mod_key && !self.modal_takes_input() {
            let cmd = match key {
                "up" => Some("editor.move_line_up"),
                "down" => Some("editor.move_line_down"),
                _ => None,
            };
            if let Some(cmd) = cmd {
                self.execute_command(cmd, window, cx);
                return;
            }
        }

        // LSP：Ctrl+Space 补全、F12 跳转定义
        if mod_key && key == "space" {
            self.execute_command("lsp.completion", window, cx);
            return;
        }

        // 查找栏三个开关：Ctrl+Alt+C / W / R（规格里的 Cmd+Option+C/W/R）
        if self.find_open && mod_key && mods.alt && !mods.shift {
            let changed = match key {
                "c" => {
                    self.find_options.case_sensitive = !self.find_options.case_sensitive;
                    true
                }
                "w" => {
                    self.find_options.whole_word = !self.find_options.whole_word;
                    true
                }
                "r" => {
                    self.find_options.regex = !self.find_options.regex;
                    true
                }
                _ => false,
            };
            if changed {
                self.find_match_index = 0;
                cx.notify();
                return;
            }
        }

        // Ctrl+Alt 组合：避开 Ctrl 单键，给"另存为/查找替换/主题"留位置
        if mod_key && mods.alt {
            match key {
                "s" => {
                    self.execute_command("file.save_all", window, cx);
                    return;
                }
                "f" => {
                    self.execute_command("editor.replace", window, cx);
                    return;
                }
                "k" => {
                    self.execute_command("theme.cycle", window, cx);
                    return;
                }
                _ => {}
            }
        }

        // Alt+Z：切换自动换行
        if mods.alt && !mod_key && key == "z" {
            self.execute_command("view.toggle_word_wrap", window, cx);
            return;
        }

        if mod_key {
            match (key, mods.shift) {
                ("o", false) => {
                    self.execute_command("file.open_path", window, cx);
                    return;
                }
                ("o", true) => {
                    self.execute_command("file.open_folder", window, cx);
                    return;
                }
                ("h", true) => {
                    self.execute_command("file.open_hex", window, cx);
                    return;
                }
                ("k", false) => {
                    self.palette_open = !self.palette_open;
                    cx.notify();
                    return;
                }
                ("f", true) => {
                    self.sidebar_open = true;
                    self.active_view = ActivityView::Search;
                    cx.notify();
                    return;
                }
                ("v", true) => {
                    self.execute_command("markdown.toggle_split_preview", window, cx);
                    return;
                }
                ("f", false) => {
                    self.execute_command("editor.find", window, cx);
                    return;
                }
                ("h", false) => {
                    self.execute_command("editor.replace", window, cx);
                    return;
                }
                ("m", false) => {
                    self.execute_command("editor.mark", window, cx);
                    return;
                }
                ("g", false) => {
                    self.execute_command("search.goto_line", window, cx);
                    return;
                }
                ("b", false) => {
                    self.execute_command("view.toggle_sidebar", window, cx);
                    return;
                }
                ("b", true) => {
                    self.execute_command("search.matching_bracket", window, cx);
                    return;
                }
                ("d", false) => {
                    // 与 VS Code 对齐：Ctrl+D 选中下一个出现，复制行挪到 Ctrl+Shift+D
                    self.execute_command("edit.select_next_occurrence", window, cx);
                    return;
                }
                ("d", true) => {
                    self.execute_command("editor.duplicate_line", window, cx);
                    return;
                }
                ("/", false) => {
                    self.execute_command("editor.toggle_comment", window, cx);
                    return;
                }
                ("l", false) => {
                    self.execute_command("view.toggle_ai", window, cx);
                    return;
                }
                ("`", false) => {
                    self.execute_command("view.toggle_terminal", window, cx);
                    return;
                }
                ("\\", false) => {
                    self.execute_command("view.toggle_split", window, cx);
                    return;
                }
                ("s", false) => {
                    self.execute_command("file.save", window, cx);
                    return;
                }
                ("s", true) => {
                    // 与规格对齐：Ctrl+Shift+S = 另存为；保存全部挪到 Ctrl+Alt+S
                    self.execute_command("file.save_as", window, cx);
                    return;
                }
                ("p", true) => {
                    self.palette_open = true;
                    cx.notify();
                    return;
                }
                ("tab", false) => {
                    self.cycle_tab(true);
                    cx.notify();
                    return;
                }
                ("tab", true) => {
                    self.cycle_tab(false);
                    cx.notify();
                    return;
                }
                ("]", false) => {
                    self.cycle_tab(true);
                    cx.notify();
                    return;
                }
                ("[", false) => {
                    self.cycle_tab(false);
                    cx.notify();
                    return;
                }
                ("w", false) => {
                    self.execute_command("file.close_tab", window, cx);
                    return;
                }
                ("v", false) => {
                    self.paste_clipboard(cx);
                    return;
                }
                ("a", false) => {
                    self.select_all();
                    cx.notify();
                    return;
                }
                ("c", false) => {
                    if !self.copy_selection_multi(cx) {
                        self.append_log("[editor] 没有选中文本可复制".to_string());
                    }
                    cx.notify();
                    return;
                }
                ("x", false) => {
                    if !self.cut_selection_multi(cx) {
                        self.append_log("[editor] 没有选中文本可剪切".to_string());
                    }
                    cx.notify();
                    return;
                }
                ("z", false) => {
                    self.execute_command("editor.undo", window, cx);
                    return;
                }
                ("y", false) => {
                    self.execute_command("editor.redo", window, cx);
                    return;
                }
                // Ctrl+Shift+Z 也是重做（macOS 习惯，规格里写的就是它）
                ("z", true) => {
                    self.execute_command("editor.redo", window, cx);
                    return;
                }
                ("f2", false) => {
                    self.execute_command("search.toggle_bookmark", window, cx);
                    return;
                }
                _ => {}
            }
        } else {
            match (key, mods.shift) {
                ("f1", _) => {
                    self.execute_command("help.shortcuts", window, cx);
                    return;
                }
                ("f12", _) => {
                    self.execute_command("lsp.goto_definition", window, cx);
                    return;
                }
                ("f7", _) => {
                    self.execute_command("search.open_results", window, cx);
                    return;
                }
                ("f3", false) => {
                    self.execute_command("search.find_next", window, cx);
                    return;
                }
                ("f3", true) => {
                    self.execute_command("search.find_prev", window, cx);
                    return;
                }
                ("f2", false) => {
                    self.execute_command("search.next_bookmark", window, cx);
                    return;
                }
                ("f2", true) => {
                    self.execute_command("search.prev_bookmark", window, cx);
                    return;
                }
                ("f11", _) => {
                    self.execute_command("view.toggle_zen", window, cx);
                    return;
                }
                _ => {}
            }
        }

        // 十六进制视图：Ctrl+C 复制、Ctrl+Z 撤销、Ctrl+A 全选
        if self.hex.is_some() && mod_key && !mods.alt {
            match (key, mods.shift) {
                ("c", false) => {
                    self.hex_copy_selection(cx);
                    cx.notify();
                    return;
                }
                ("z", false) => {
                    self.hex_undo();
                    cx.notify();
                    return;
                }
                ("a", false) => {
                    if let Some(hex) = self.hex.as_mut() {
                        hex.anchor = Some(0);
                        hex.selected = Some(hex.bytes.len().saturating_sub(1));
                    }
                    cx.notify();
                    return;
                }
                _ => {}
            }
        }

        // 十六进制视图按键（选中字节 + 输入十六进制改写）
        if self.hex.is_some() && !mod_key && !mods.alt {
            if self.handle_hex_key(event) {
                cx.notify();
                return;
            }
        }

        // Direct buffer editing when focus is on the editor surface and no modal is open
        let motion = editor_motion_key(event);
        if !self.palette_open
            && !self.encoding_modal_open
            && !self.goto_line_open
            && !self.summary_modal_open
            && !self.open_path_open
            && self.mcp_approval.is_none()
            && ((!mod_key && !mods.alt) || motion)
        {
            if self.handle_editor_buffer_key(event) {
                self.ensure_cursor_visible();
                cx.notify();
            }
        }
    }

    /// 让当前光标行保持可见：滚动位置按行高直接换算，避免大文件下逐元素测量。
    ///
    /// 开了自动换行后"行"是视觉行：一个逻辑行可能占好几行，
    /// 所以先把 (行, 列) 换算成视觉行下标，再按行高算像素位置。
    pub fn ensure_cursor_visible(&self) {
        let row_h = (self.settings.font_size as f32) * self.settings.line_height;
        let handle = match self.focused_pane {
            PaneId::Primary => &self.editor_scroll_primary,
            PaneId::Secondary => &self.editor_scroll_secondary,
        };
        let viewport = f32::from(handle.bounds().size.height);
        if viewport <= 0.0 {
            return;
        }
        let pane = self.active_pane();
        let line = pane.cursor_line.max(1);
        let col = pane.cursor_col.max(1);
        let first_row = self
            .active_doc()
            .filter(|doc| self.settings.word_wrap && !doc.is_large())
            .map(|doc| {
                let cols = self.wrap_cols(f32::from(handle.bounds().size.width));
                if cols == 0 {
                    line - 1
                } else {
                    self.wrap_layout(doc, cols).row_index_for(line - 1, col - 1)
                }
            })
            .unwrap_or(line - 1);
        let row_top = first_row as f32 * row_h;
        let row_bottom = row_top + row_h;
        let offset = -f32::from(handle.offset().y);
        let next = if row_top < offset {
            row_top
        } else if row_bottom > offset + viewport {
            row_bottom - viewport
        } else {
            return;
        };
        // 交给动画器逐帧逼近；跳一整屏不至于"瞬移"到新位置
        *self.scroll_anim.borrow_mut() = Some(ScrollAnim {
            pane: self.focused_pane,
            current: offset,
            target: next.max(0.0),
        });
    }

    fn handle_editor_buffer_key(&mut self, event: &KeyDownEvent) -> bool {
        let Some(doc_id) = self.active_doc_id().map(ToOwned::to_owned) else {
            return false;
        };

        // 有选区时，控制键先删除选区。可打印字符由平台输入处理器（IME）插入，
        // 它在 replace_text_in_range 里自己会清掉选区，所以这里不重复处理。
        let key = event.keystroke.key.as_str();
        // 多光标必须先整批处理：一旦先删掉主选区，后面每个光标的偏移就全错位了。
        if !self.extra_cursors.is_empty() {
            let indent = self.indent_unit();
            if let Some(op) = multi_cursor_op(event, &indent) {
                return self.apply_multi_cursor_edit(op);
            }
        }
        // Tab 不再"先删选区"：它在 edit_buffer_key 里负责整体缩进
        let replaces_selection = matches!(key, "backspace" | "delete" | "enter");
        if replaces_selection && self.has_selection() && self.delete_selection() {
            if matches!(key, "backspace" | "delete") {
                return true;
            }
        }

        let pane_line = self.active_pane().cursor_line;
        let pane_col = self.active_pane().cursor_col;

        let Some(doc) = self.documents.iter().find(|d| d.id == doc_id).cloned() else {
            return false;
        };

        // 大文件映射视图：只允许光标移动，不允许写入。
        let mapped = doc.is_large();
        let logical_lines = doc.line_count();
        let mut lines: Vec<String> = if mapped {
            // 大文件绝不整表展开：只为当前行分配一个缓冲区。
            Vec::new()
        } else {
            doc.content.split('\n').map(ToOwned::to_owned).collect()
        };
        if !mapped && lines.is_empty() {
            lines.push(String::new());
        }
        let line_idx = pane_line
            .saturating_sub(1)
            .min(logical_lines.saturating_sub(1));

        // —— 大文件映射视图：仅光标移动，不做任何写入 ——
        if mapped {
            let current_len = doc
                .large_lines(line_idx, 1)
                .pop()
                .map(|(_, text)| text.chars().count())
                .unwrap_or(0);
            match key {
                "up" if line_idx > 0 => {
                    let prev_len = doc
                        .large_lines(line_idx - 1, 1)
                        .pop()
                        .map(|(_, text)| text.chars().count())
                        .unwrap_or(0);
                    self.active_pane_mut().cursor_line = line_idx;
                    self.active_pane_mut().cursor_col = pane_col.min(prev_len + 1);
                    true
                }
                "down" if line_idx + 1 < logical_lines => {
                    let next_len = doc
                        .large_lines(line_idx + 1, 1)
                        .pop()
                        .map(|(_, text)| text.chars().count())
                        .unwrap_or(0);
                    self.active_pane_mut().cursor_line = line_idx + 2;
                    self.active_pane_mut().cursor_col = pane_col.min(next_len + 1);
                    true
                }
                "left" if pane_col > 1 => {
                    self.active_pane_mut().cursor_col = pane_col - 1;
                    true
                }
                "right" if pane_col < current_len + 1 => {
                    self.active_pane_mut().cursor_col = pane_col + 1;
                    true
                }
                "home" => {
                    self.active_pane_mut().cursor_col = 1;
                    true
                }
                "end" => {
                    self.active_pane_mut().cursor_col = current_len + 1;
                    true
                }
                "pageup" => {
                    self.active_pane_mut().cursor_line = line_idx.saturating_sub(20).max(1);
                    true
                }
                "pagedown" => {
                    self.active_pane_mut().cursor_line =
                        (line_idx + 20).min(logical_lines.saturating_sub(1)) + 1;
                    true
                }
                _ => false,
            }
        } else {
            self.edit_buffer_key(&doc, &doc_id, event, lines, line_idx, pane_col)
        }
    }

    /// 普通内存文档的按键处理（可写）。
    fn edit_buffer_key(
        &mut self,
        doc: &EditorDocument,
        doc_id: &str,
        event: &KeyDownEvent,
        mut lines: Vec<String>,
        line_idx: usize,
        pane_col: usize,
    ) -> bool {
        // 带修饰键的移动 / 删除（Shift 扩选、Ctrl·Alt 词级、Home/End 行首尾）
        if self.handle_modified_edit_key(event, doc_id, &doc.content) {
            return true;
        }
        let pane_line = self.active_pane().cursor_line;
        let key = event.keystroke.key.as_str();
        match key {
            "up" => {
                if line_idx > 0 {
                    let target_len = lines[line_idx - 1].chars().count() + 1;
                    self.active_pane_mut().cursor_line = line_idx;
                    self.active_pane_mut().cursor_col = pane_col.min(target_len);
                    return true;
                }
                return false;
            }
            "down" => {
                if line_idx + 1 < lines.len() {
                    let target_len = lines[line_idx + 1].chars().count() + 1;
                    self.active_pane_mut().cursor_line = line_idx + 2;
                    self.active_pane_mut().cursor_col = pane_col.min(target_len);
                    return true;
                }
                return false;
            }
            "left" => {
                if pane_col > 1 {
                    self.active_pane_mut().cursor_col = pane_col - 1;
                    return true;
                }
                return false;
            }
            "right" => {
                let max_col = lines[line_idx].chars().count() + 1;
                if pane_col < max_col {
                    self.active_pane_mut().cursor_col = pane_col + 1;
                    return true;
                }
                return false;
            }
            "home" => {
                self.active_pane_mut().cursor_col = 1;
                return true;
            }
            "end" => {
                self.active_pane_mut().cursor_col = lines[line_idx].chars().count() + 1;
                return true;
            }
            "pageup" => {
                self.active_pane_mut().cursor_line = line_idx.saturating_sub(20).max(1);
                return true;
            }
            "pagedown" => {
                self.active_pane_mut().cursor_line = (line_idx + 20).min(lines.len() - 1) + 1;
                return true;
            }
            _ => {}
        }

        if doc.read_only {
            return false;
        }

        let char_col = pane_col
            .saturating_sub(1)
            .min(lines[line_idx].chars().count());
        // 光标在当前文档里的绝对字节偏移（回车缩进、空括号判断都要用）
        let byte_idx_abs = pos_to_byte(&doc.content, TextPos::new(line_idx + 1, char_col + 1));
        let byte_idx = lines[line_idx]
            .char_indices()
            .nth(char_col)
            .map(|(b, _)| b)
            .unwrap_or(lines[line_idx].len());

        let mut next_line_num = pane_line;
        let mut next_col_num = pane_col;
        let mut changed = false;

        // 光标正好在一对空括号中间：退格一次把两边一起删掉
        if key == "backspace"
            && !self.has_selection()
            && let Some((a, b)) = empty_pair_at(&doc.content, byte_idx_abs)
        {
            let mut next = String::with_capacity(doc.content.len());
            next.push_str(&doc.content[..a]);
            next.push_str(&doc.content[b..]);
            if let Some(target) = self.doc_by_id_mut(doc_id) {
                let _ = target.apply_edit(next.clone());
            }
            let pos = byte_to_pos(&next, a);
            self.set_caret(pos);
            return true;
        }

        if key == "enter" {
            // 回车继承当前行缩进；光标前以 { ( [ : 结尾时再补一级（"围绕括号智能缩进"）
            let indent = auto_indent_for_newline(&doc.content, byte_idx_abs, &self.indent_unit());
            let tail = lines[line_idx].split_off(byte_idx);
            let tail = format!("{indent}{}", tail.trim_start());
            lines.insert(line_idx + 1, tail);
            next_line_num = line_idx + 2;
            next_col_num = indent.chars().count() + 1;
            changed = true;
        } else if key == "backspace" {
            if char_col > 0 {
                let prev_byte = lines[line_idx]
                    .char_indices()
                    .nth(char_col - 1)
                    .map(|(b, _)| b)
                    .unwrap_or(0);
                lines[line_idx].replace_range(prev_byte..byte_idx, "");
                next_col_num = char_col;
                changed = true;
            } else if line_idx > 0 {
                let cur_line = lines.remove(line_idx);
                let prev_chars = lines[line_idx - 1].chars().count();
                lines[line_idx - 1].push_str(&cur_line);
                next_line_num = line_idx;
                next_col_num = prev_chars + 1;
                changed = true;
            }
        } else if key == "delete" {
            // 向后删除：行内删除光标处字符，行尾则吞掉下一行的第一个字符（或整行合并）。
            if char_col < lines[line_idx].chars().count() {
                let next_byte = lines[line_idx]
                    .char_indices()
                    .nth(char_col + 1)
                    .map(|(b, _)| b)
                    .unwrap_or(lines[line_idx].len());
                lines[line_idx].replace_range(byte_idx..next_byte, "");
                changed = true;
            } else if line_idx + 1 < lines.len() {
                let next_line = lines.remove(line_idx + 1);
                lines[line_idx].push_str(&next_line);
                changed = true;
            }
        } else if key == "tab" {
            return self.apply_tab(event.keystroke.modifiers.shift);
        } else if !self.ime_registered
            && let Some(ch_str) = &event.keystroke.key_char
            && !ch_str.chars().any(char::is_control)
        {
            // 兜底：万一平台输入处理器没注册成功，至少还能输入 ASCII
            lines[line_idx].insert_str(byte_idx, ch_str);
            next_col_num = char_col + ch_str.chars().count() + 1;
            changed = true;
        }

        if changed {
            let next_content = lines.join("\n");
            if let Some(target_doc) = self.doc_by_id_mut(doc_id) {
                let _ = target_doc.apply_edit(next_content);
            }
            self.active_pane_mut().cursor_line = next_line_num;
            self.active_pane_mut().cursor_col = next_col_num;
        }
        changed
    }
}

impl Render for OxideApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // 设置变了就落盘（字段很少，比较开销可以忽略）
        if self.settings != self.persisted_settings {
            if let Some(dir) = self.settings_path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            match oxide_core::settings_io::save_to(&self.settings_path, &self.settings) {
                Ok(()) => self.persisted_settings = self.settings.clone(),
                Err(err) => self.append_log(format!("[settings] 保存失败: {err}")),
            }
        }
        // 会话变化就落盘（只比较拼出来的快照字符串，开销很小）
        let snapshot = self.session_snapshot();
        if snapshot != self.last_session_snapshot {
            if let Some(dir) = self.session_path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if std::fs::write(&self.session_path, &snapshot).is_ok() {
                self.last_session_snapshot = snapshot;
            }
        }
        // 运行时指标：结算上一次按键的延迟 + 刷新堆占用
        self.perf.on_frame();
        // 语法高亮：版本没变就直接用缓存，改动了才重解析
        self.refresh_syntax_cache();
        self.refresh_bracket_match();
        // 切标签 / 恢复会话后补滚动位置（要在布局出来之后设，否则会被夹回 0）
        if let Some(rows) = self.pending_scroll.take() {
            let row_h = (self.settings.font_size as f32) * self.settings.line_height;
            if row_h > 0.0 {
                let y = -(rows as f32) * row_h;
                let handle = match self.focused_pane {
                    PaneId::Primary => &self.editor_scroll_primary,
                    PaneId::Secondary => &self.editor_scroll_secondary,
                };
                handle.set_offset(gpui_kit::Point::new(px(0.), px(y)));
            }
        }
        let p = self.palette();

        div()
            .id("oxide-root")
            .track_focus(&self.focus_handle)
            // Tab 在冒泡阶段会被输入处理链吃掉（查找栏的注释里记过这个坑），
            // 只能在捕获阶段先接住，否则编辑器里按 Tab 永远不缩进。
            .capture_key_down(cx.listener(Self::handle_tab_capture))
            .on_key_up(cx.listener(Self::handle_tab_key_up))
            .on_key_down(cx.listener(Self::handle_key_down))
            // 拖拽经过窗口时给个"可放置"的高亮
            .on_drag_move::<gpui_kit::ExternalPaths>(cx.listener(
                |this, _event: &gpui_kit::DragMoveEvent<gpui_kit::ExternalPaths>, _, cx| {
                    if !this.drag_hover {
                        this.drag_hover = true;
                        this.append_log("[drop] 松开鼠标即可打开拖入的文件".to_string());
                        this.schedule_drag_hover_clear(cx);
                    }
                    this.drag_hover_at = Some(std::time::Instant::now());
                    cx.notify();
                },
            ))
            // 从资源管理器拖文件进来直接打开（目录按工作区打开）
            .on_drop::<gpui_kit::ExternalPaths>(cx.listener(
                |this, paths: &gpui_kit::ExternalPaths, _, cx| {
                    let items = paths.paths().to_vec();
                    for path in items {
                        let text = path.to_string_lossy().to_string();
                        if path.is_dir() {
                            this.open_folder_async(text, cx);
                        } else if this.hex.is_some() {
                            this.open_hex_path(text, cx);
                        } else {
                            this.open_file_async(text, cx);
                        }
                    }
                    this.drag_hover = false;
                    this.drag_hover_at = None;
                    this.append_log("[drop] 已接收拖入路径".to_string());
                    cx.notify();
                },
            ))
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(crate::theme_ext::color(p.bg_canvas))
            .text_color(crate::theme_ext::color(p.text_primary))
            .text_size(px(13.))
            .relative()
            // 1. Title Bar & Menus
            .child(render_title_bar(self, window, cx))
            // 2. Main Middle Shell
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .overflow_hidden()
                    .when(
                        self.settings.show_activity_bar && !self.settings.zen_mode,
                        |el| el.child(render_activity_bar(self, cx)),
                    )
                    .when(self.sidebar_open && !self.settings.zen_mode, |el| {
                        el.child(render_sidebar(self, cx))
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .overflow_hidden()
                            .child(render_editor_area(self, cx))
                            .when(self.bottom_panel_open && !self.settings.zen_mode, |el| {
                                el.child(render_bottom_panel(self, window, cx))
                            }),
                    )
                    .when(self.ai_panel_open && !self.settings.zen_mode, |el| {
                        el.child(render_ai_panel(self, cx))
                    }),
            )
            // 2.5 菜单打开时铺一层透明背板：点空白处即关闭。
            // 必须画在状态栏之前——状态栏的语言/编码下拉是普通 absolute 元素，
            // 背板若画在它后面会盖住下拉项，导致菜单"点不动"。
            .when(
                self.open_title_menu.is_some() || self.open_status_menu.is_some(),
                |el| {
                    el.child(
                        div()
                            .id("chrome-menu-backdrop")
                            .absolute()
                            .inset_0()
                            .on_mouse_down(
                                gpui_kit::MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.open_title_menu = None;
                                    this.open_status_menu = None;
                                    this.context_menu = None;
                                    cx.notify();
                                }),
                            )
                            .on_mouse_down(
                                gpui_kit::MouseButton::Right,
                                cx.listener(|this, _, _, cx| {
                                    this.open_title_menu = None;
                                    this.open_status_menu = None;
                                    this.context_menu = None;
                                    cx.notify();
                                }),
                            ),
                    )
                },
            )
            // 3. Status Bar
            .child(render_status_bar(self, cx))
            // 3.9 边角缩发热区（无边框窗口自己补缩放命中）
            .child(resize_edge_hotzone(
                "resize-top",
                div().top_0().left_0().right_0().h(px(4.)),
                crate::window_chrome::Edge::Top,
                cx,
            ))
            .child(resize_edge_hotzone(
                "resize-bottom",
                div().bottom_0().left_0().right_0().h(px(4.)),
                crate::window_chrome::Edge::Bottom,
                cx,
            ))
            .child(resize_edge_hotzone(
                "resize-left",
                div().left_0().top_0().bottom_0().w(px(4.)),
                crate::window_chrome::Edge::Left,
                cx,
            ))
            .child(resize_edge_hotzone(
                "resize-right",
                div().right_0().top_0().bottom_0().w(px(4.)),
                crate::window_chrome::Edge::Right,
                cx,
            ))
            // 四角（同时覆盖两条边的交叉区）
            .child(resize_edge_hotzone(
                "resize-top-left",
                div().top_0().left_0().w(px(12.)).h(px(12.)),
                crate::window_chrome::Edge::TopLeft,
                cx,
            ))
            .child(resize_edge_hotzone(
                "resize-top-right",
                div().top_0().right_0().w(px(12.)).h(px(12.)),
                crate::window_chrome::Edge::TopRight,
                cx,
            ))
            .child(resize_edge_hotzone(
                "resize-bottom-left",
                div().bottom_0().left_0().w(px(12.)).h(px(12.)),
                crate::window_chrome::Edge::BottomLeft,
                cx,
            ))
            .child(resize_edge_hotzone(
                "resize-bottom-right",
                div().bottom_0().right_0().w(px(12.)).h(px(12.)),
                crate::window_chrome::Edge::BottomRight,
                cx,
            ))
            // 3.95 拖拽悬停高亮
            .when(self.drag_hover, |el| {
                el.child(
                    div()
                        .id("drop-overlay")
                        .absolute()
                        .inset(px(6.))
                        .rounded(px(10.))
                        .border_2()
                        .border_color(crate::theme_ext::color(self.palette().accent))
                        .bg(crate::theme_ext::color(self.palette().accent_soft))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .px_4()
                                .py_2()
                                .rounded(px(8.))
                                .bg(crate::theme_ext::color(self.palette().bg_surface))
                                .text_size(px(13.))
                                .text_color(crate::theme_ext::color(self.palette().text_primary))
                                .child("松开鼠标在 Oxide 中打开"),
                        ),
                )
            })
            // 4. Overlays & Modals
            .children(render_active_modals(self, cx))
    }
}

/// 窗口边缘的缩放热区：按下即交给系统缩放循环。
fn resize_edge_hotzone(
    id: &'static str,
    layout: gpui_kit::Div,
    edge: crate::window_chrome::Edge,
    cx: &mut Context<OxideApp>,
) -> impl IntoElement {
    layout.id(SharedString::from(id)).absolute().on_mouse_down(
        gpui_kit::MouseButton::Left,
        cx.listener(move |_this, _: &gpui_kit::MouseDownEvent, _window, _cx| {
            crate::window_chrome::start_system_resize(edge);
        }),
    )
}

#[cfg(test)]
mod command_wiring_tests {
    use super::IMPLEMENTED_COMMANDS;
    use oxide_core::COMMAND_REGISTRY;

    /// 面板里能搜到的命令必须有实现，有实现的命令也必须能搜到。
    ///
    /// 两边一旦脱钩，表现出来的就是"命令面板里点一下毫无反应"，而且没有任何报错——
    /// 这正是这批缺口的来源，所以用单测把它焊死。
    #[test]
    fn command_registry_is_wired() {
        let missing: Vec<&str> = COMMAND_REGISTRY
            .iter()
            .map(|c| c.id)
            .filter(|id| !IMPLEMENTED_COMMANDS.contains(id))
            .collect();
        assert!(missing.is_empty(), "这些命令在面板里但没实现: {missing:?}");

        let unregistered: Vec<&str> = IMPLEMENTED_COMMANDS
            .iter()
            .copied()
            .filter(|id| !COMMAND_REGISTRY.iter().any(|c| c.id == *id))
            .collect();
        assert!(
            unregistered.is_empty(),
            "这些命令有实现但没进面板: {unregistered:?}"
        );
    }

    /// 菜单里引用的命令 id 必须真的存在于注册表。
    ///
    /// 这是"源码级 lint"：菜单是渲染期拼出来的，没法在运行时枚举，
    /// 但 `act("...")` 的字面量可以静态抠出来——改 id 忘了改菜单，这里会红。
    #[test]
    fn menu_action_ids_are_registered() {
        let src = include_str!("ui/title_bar.rs");
        let mut ids = Vec::new();
        let mut rest = src;
        while let Some(pos) = rest.find("act(\"") {
            rest = &rest[pos + 5..];
            if let Some(end) = rest.find('"') {
                ids.push(&rest[..end]);
            }
        }
        assert!(!ids.is_empty(), "应当能从菜单源码里抠出命令 id");
        let missing: Vec<&&str> = ids
            .iter()
            // enc.* 走编码菜单的专用分支（MenuAction.encoding），不经过 execute_command
            .filter(|id| !id.starts_with("enc."))
            .filter(|id| !COMMAND_REGISTRY.iter().any(|c| c.id == **id))
            .collect();
        assert!(missing.is_empty(), "菜单引用了不存在的命令: {missing:?}");
    }

    /// 快捷键不能撞车（同一个组合只该对应一个命令）。
    #[test]
    fn shortcuts_are_unique() {
        use std::collections::HashMap;
        let mut seen: HashMap<String, &str> = HashMap::new();
        for cmd in COMMAND_REGISTRY {
            let Some(shortcut) = cmd.shortcut else {
                continue;
            };
            // "Ctrl+H / Ctrl+Alt+F" 这类复合写法按 / 拆开逐个登记
            for part in shortcut.split('/') {
                let key = part.trim().to_ascii_lowercase();
                if key.is_empty() {
                    continue;
                }
                if let Some(prev) = seen.insert(key.clone(), cmd.id) {
                    panic!("快捷键 {key} 被 {prev} 和 {} 同时占用", cmd.id);
                }
            }
        }
    }

    /// 同一份清单里不该有重复项（重复基本等于复制粘贴时漏改）。
    #[test]
    fn implemented_commands_are_unique() {
        let mut seen = std::collections::HashSet::new();
        for id in IMPLEMENTED_COMMANDS {
            assert!(seen.insert(*id), "重复登记: {id}");
        }
    }
}
