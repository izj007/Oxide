use oxide_theme::ThemeMode;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum EditorError {
    #[error("document is read-only")]
    ReadOnly,
    #[error("version conflict: expected {expected}, actual {actual}")]
    VersionConflict { expected: u64, actual: u64 },
    #[error("document not found: {0}")]
    DocumentNotFound(String),
}

pub type EditorResult<T> = Result<T, EditorError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LanguageId {
    Rust,
    Typescript,
    Json,
    Toml,
    Markdown,
    Plaintext,
}

impl LanguageId {
    pub fn label(self) -> &'static str {
        match self {
            Self::Markdown => "Markdown",
            Self::Rust => "Rust",
            Self::Typescript => "JavaScript / TS",
            Self::Json => "JSON",
            Self::Toml => "TOML",
            Self::Plaintext => "Plain Text",
        }
    }

    pub fn from_extension(name: &str) -> Self {
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".rs") {
            Self::Rust
        } else if lower.ends_with(".ts")
            || lower.ends_with(".tsx")
            || lower.ends_with(".js")
            || lower.ends_with(".jsx")
        {
            Self::Typescript
        } else if lower.ends_with(".json") || lower.ends_with(".jsonc") {
            Self::Json
        } else if lower.ends_with(".toml") {
            Self::Toml
        } else if lower.ends_with(".md") || lower.ends_with(".markdown") {
            Self::Markdown
        } else {
            Self::Plaintext
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FileEncoding {
    #[default]
    Utf8,
    Utf8Bom,
    Gb18030,
    Gbk,
    Utf16Le,
    Utf16Be,
    Big5,
    ShiftJis,
    Iso88591,
}

impl FileEncoding {
    pub const ALL: [Self; 9] = [
        Self::Utf8,
        Self::Utf8Bom,
        Self::Gb18030,
        Self::Gbk,
        Self::Utf16Le,
        Self::Utf16Be,
        Self::Big5,
        Self::ShiftJis,
        Self::Iso88591,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8Bom => "UTF-8 BOM",
            Self::Gb18030 => "GB18030",
            Self::Gbk => "GBK",
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
            Self::Big5 => "Big5",
            Self::ShiftJis => "Shift_JIS",
            Self::Iso88591 => "ISO-8859-1",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Utf8 => "通用标准 · 无 BOM",
            Self::Utf8Bom => "含 3 字节 BOM · Windows 兼容",
            Self::Gb18030 => "中文国标全字库",
            Self::Gbk => "简体中文历史文档 / 日志",
            Self::Utf16Le => "Windows Unicode 小端",
            Self::Utf16Be => "Unicode 大端",
            Self::Big5 => "繁体中文编码",
            Self::ShiftJis => "日文编码",
            Self::Iso88591 => "Latin-1 西欧单字节",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum LineEnding {
    #[default]
    Lf,
    Crlf,
    Cr,
}

impl LineEnding {
    pub fn label(self) -> &'static str {
        match self {
            Self::Lf => "LF",
            Self::Crlf => "CRLF",
            Self::Cr => "CR",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ActivityView {
    #[default]
    Explorer,
    Search,
    Git,
    Plugins,
    Symbols,
    Mcp,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BottomPanelTab {
    #[default]
    Terminal,
    Problems,
    Output,
    SearchResults,
    Performance,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SplitDirection {
    #[default]
    None,
    Vertical,
    Horizontal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum MarkdownViewMode {
    Source,
    #[default]
    Split,
    Preview,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FindBarMode {
    #[default]
    Find,
    Replace,
    Mark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum MarkColor {
    #[default]
    Amber,
    Sky,
    Emerald,
    Rose,
}

impl MarkColor {
    pub fn label(self) -> &'static str {
        match self {
            Self::Amber => "琥珀黄",
            Self::Sky => "天空蓝",
            Self::Emerald => "翡翠绿",
            Self::Rose => "玫瑰红",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkRule {
    pub id: String,
    pub query: String,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
    pub color: MarkColor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GitStatus {
    Modified,
    Added,
    Untracked,
}

impl GitStatus {
    pub fn code(self) -> &'static str {
        match self {
            Self::Modified => "M",
            Self::Added => "A",
            Self::Untracked => "U",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EditorDocument {
    pub id: String,
    pub path: String,
    pub name: String,
    pub language: LanguageId,
    pub content: String,
    pub saved_content: String,
    pub encoding: FileEncoding,
    pub saved_encoding: Option<FileEncoding>,
    pub line_ending: LineEnding,
    pub version: u64,
    pub read_only: bool,
    pub bookmarks: Vec<usize>,
    pub undo_stack: Vec<String>,
    pub redo_stack: Vec<String>,
    pub git_status: Option<GitStatus>,
    /// 超过阈值的文件走内存映射只读模式：`content` 为空，正文从映射里按需读取。
    #[serde(skip)]
    pub large: Option<std::sync::Arc<crate::large_text::LargeText>>,
}

impl EditorDocument {
    pub fn is_dirty(&self) -> bool {
        self.content != self.saved_content
            || self
                .saved_encoding
                .is_some_and(|saved| saved != self.encoding)
    }

    pub fn is_markdown(&self) -> bool {
        self.language == LanguageId::Markdown || self.name.to_ascii_lowercase().ends_with(".md")
    }

    /// 是否为大文件只读映射视图。
    pub fn is_large(&self) -> bool {
        self.large.is_some()
    }

    pub fn line_count(&self) -> usize {
        match &self.large {
            Some(large) => large.line_count() as usize,
            None => self.content.split('\n').count().max(1),
        }
    }

    /// 大文件模式下按需读取一段行；普通文档返回空（由调用方直接切分 `content`）。
    pub fn large_lines(&self, start: usize, count: usize) -> Vec<(usize, String)> {
        match &self.large {
            Some(large) => large
                .lines_range(start as u64, count)
                .into_iter()
                .map(|(idx, text)| (idx as usize, text))
                .collect(),
            None => Vec::new(),
        }
    }

    pub fn apply_edit(&mut self, next_content: String) -> EditorResult<()> {
        if self.read_only || self.large.is_some() {
            return Err(EditorError::ReadOnly);
        }
        if next_content == self.content {
            return Ok(());
        }
        // 撤销历史以"份数 + 总字节"双重限额，避免大文档把内存吃穿。
        const UNDO_DEPTH_LIMIT: usize = 50;
        const UNDO_BYTE_BUDGET: usize = 32 * 1024 * 1024;
        if self.undo_stack.len() >= UNDO_DEPTH_LIMIT {
            let drain_count = self.undo_stack.len() - (UNDO_DEPTH_LIMIT - 1);
            self.undo_stack.drain(..drain_count);
        }
        self.undo_stack.push(self.content.clone());
        let mut total: usize = self.undo_stack.iter().map(String::len).sum();
        while total > UNDO_BYTE_BUDGET && self.undo_stack.len() > 1 {
            let dropped = self.undo_stack.remove(0);
            total -= dropped.len();
        }
        self.content = next_content;
        self.version += 1;
        self.redo_stack.clear();
        Ok(())
    }

    pub fn undo(&mut self) -> EditorResult<bool> {
        if self.read_only || self.large.is_some() {
            return Err(EditorError::ReadOnly);
        }
        let Some(prev) = self.undo_stack.pop() else {
            return Ok(false);
        };
        self.redo_stack.push(self.content.clone());
        self.content = prev;
        self.version += 1;
        Ok(true)
    }

    pub fn redo(&mut self) -> EditorResult<bool> {
        if self.read_only || self.large.is_some() {
            return Err(EditorError::ReadOnly);
        }
        let Some(next) = self.redo_stack.pop() else {
            return Ok(false);
        };
        self.undo_stack.push(self.content.clone());
        self.content = next;
        self.version += 1;
        Ok(true)
    }

    pub fn mark_saved(&mut self) {
        self.saved_content = self.content.clone();
        self.saved_encoding = Some(self.encoding);
    }

    pub fn apply_encoding(&mut self, encoding: FileEncoding, reopen_only: bool) {
        if reopen_only {
            self.encoding = encoding;
            self.saved_encoding = Some(encoding);
        } else {
            if self.saved_encoding.is_none() {
                self.saved_encoding = Some(self.encoding);
            }
            if self.encoding != encoding {
                self.version += 1;
            }
            self.encoding = encoding;
        }
    }

    pub fn summary(&self, estimated_bytes: usize) -> DocumentSummary {
        if let Some(large) = &self.large {
            return DocumentSummary {
                lines: large.line_count() as usize,
                non_empty_lines: 0,
                words: 0,
                chars: 0,
                non_space_chars: 0,
                bytes: large.byte_len() as usize,
            };
        }
        let lines_vec: Vec<&str> = self.content.split('\n').collect();
        let non_empty_lines = lines_vec.iter().filter(|l| !l.trim().is_empty()).count();
        let words = self.content.split_whitespace().count();
        let chars = self.content.chars().count();
        let non_space_chars = self.content.chars().filter(|c| !c.is_whitespace()).count();
        DocumentSummary {
            lines: lines_vec.len(),
            non_empty_lines,
            words,
            chars,
            non_space_chars,
            bytes: estimated_bytes,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentSummary {
    pub lines: usize,
    pub non_empty_lines: usize,
    pub words: usize,
    pub chars: usize,
    pub non_space_chars: usize,
    pub bytes: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PaneId {
    Primary,
    Secondary,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EditorTab {
    pub doc_id: String,
    pub pinned: bool,
    pub preview: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EditorPaneState {
    pub id: PaneId,
    pub tabs: Vec<EditorTab>,
    pub active_doc_id: Option<String>,
    pub cursor_line: usize,
    pub cursor_col: usize,
    pub selection_count: usize,
}

impl EditorPaneState {
    pub fn open_doc(&mut self, doc_id: &str) {
        if !self.tabs.iter().any(|t| t.doc_id == doc_id) {
            self.tabs.push(EditorTab {
                doc_id: doc_id.to_string(),
                pinned: false,
                preview: false,
            });
        }
        self.active_doc_id = Some(doc_id.to_string());
    }

    pub fn close_doc(&mut self, doc_id: &str) {
        self.tabs.retain(|t| t.doc_id != doc_id);
        // 不变量：active_doc_id 必须仍存在于 tabs 里，否则回退到最后一个标签或清空。
        // 之前只判断"关的是不是当前标签"，一旦 active_doc_id 与关闭项不一致，
        // 就会出现"标签全关了、正文还在"的脏状态。
        let still_open = self
            .active_doc_id
            .as_ref()
            .is_some_and(|id| self.tabs.iter().any(|t| &t.doc_id == id));
        if !still_open {
            self.active_doc_id = self.tabs.last().map(|t| t.doc_id.clone());
        }
    }

    pub fn toggle_pin(&mut self, doc_id: &str) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.doc_id == doc_id) {
            tab.pinned = !tab.pinned;
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileTreeNode {
    pub id: String,
    pub name: String,
    pub path: String,
    pub is_folder: bool,
    pub doc_id: Option<String>,
    pub git_status: Option<GitStatus>,
    pub children: Vec<FileTreeNode>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EditorSettings {
    pub font_size: u16,
    pub line_height: f32,
    pub tab_size: usize,
    pub insert_spaces: bool,
    pub word_wrap: bool,
    pub minimap: bool,
    pub line_numbers: bool,
    pub indent_guides: bool,
    pub show_whitespace: bool,
    pub sync_split_scroll: bool,
    pub zen_mode: bool,
    pub auto_save: bool,
    pub animations: bool,
    pub theme: ThemeMode,
    /// Lightweight default: activity bar hidden by default (`false`).
    pub show_activity_bar: bool,
    pub default_encoding: FileEncoding,
    pub require_edit_approval: bool,
    pub allow_remote_mcp: bool,
    pub large_file_threshold_mb: u32,
    /// 启动时检查更新
    pub update_on_start: bool,
    /// GitHub API 根地址（可换成镜像代理）
    pub update_api: String,
    /// 下载前缀，例如 `https://ghfast.top/`；留空直连 GitHub
    pub update_mirror: String,
}

impl Default for EditorSettings {
    fn default() -> Self {
        Self {
            font_size: 14,
            line_height: 1.55,
            tab_size: 4,
            insert_spaces: true,
            word_wrap: false,
            minimap: false,
            line_numbers: true,
            indent_guides: true,
            show_whitespace: false,
            sync_split_scroll: false,
            zen_mode: false,
            auto_save: false,
            animations: false,
            theme: ThemeMode::Light,
            show_activity_bar: false,
            default_encoding: FileEncoding::Utf8,
            require_edit_approval: true,
            allow_remote_mcp: false,
            // 超过该大小改走 mmap 只读虚拟化视图：String 模型不适合把上百 MB 装进内存反复克隆。
            large_file_threshold_mb: 32,
            update_on_start: true,
            update_api: "https://api.github.com".to_string(),
            update_mirror: String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_doc() -> EditorDocument {
        EditorDocument {
            id: "doc-1".into(),
            path: "src/main.rs".into(),
            name: "main.rs".into(),
            language: LanguageId::Rust,
            content: "fn main() {}".into(),
            saved_content: "fn main() {}".into(),
            encoding: FileEncoding::Utf8,
            saved_encoding: None,
            line_ending: LineEnding::Lf,
            version: 1,
            read_only: false,
            bookmarks: vec![],
            undo_stack: vec![],
            redo_stack: vec![],
            git_status: None,
            large: None,
        }
    }

    #[test]
    fn undo_redo_and_read_only_guard() {
        let mut doc = sample_doc();
        doc.apply_edit("fn main() { println!(\"ok\"); }".into())
            .unwrap();
        assert_eq!(doc.version, 2);
        assert!(doc.is_dirty());
        assert!(doc.undo().unwrap());
        assert_eq!(doc.content, "fn main() {}");
        assert!(doc.redo().unwrap());
        assert!(doc.content.contains("println!"));

        doc.read_only = true;
        assert!(matches!(
            doc.apply_edit("x".into()),
            Err(EditorError::ReadOnly)
        ));
    }

    #[test]
    fn encoding_convert_vs_reopen() {
        let mut doc = sample_doc();
        doc.apply_encoding(FileEncoding::Gb18030, false);
        assert!(doc.is_dirty());
        assert_eq!(doc.encoding, FileEncoding::Gb18030);

        doc.apply_encoding(FileEncoding::Utf8, true);
        assert!(!doc.is_dirty());
    }

    #[test]
    fn settings_defaults_keep_activity_bar_hidden() {
        let s = EditorSettings::default();
        assert!(!s.show_activity_bar);
        assert_eq!(s.theme, ThemeMode::Light);
    }

    #[test]
    fn closing_tabs_never_leaves_a_stale_active_doc() {
        let tab = |id: &str| EditorTab {
            doc_id: id.into(),
            pinned: false,
            preview: false,
        };
        let mut pane = EditorPaneState {
            id: PaneId::Primary,
            tabs: vec![tab("a")],
            active_doc_id: Some("a".into()),
            cursor_line: 1,
            cursor_col: 1,
            selection_count: 0,
        };
        pane.close_doc("a");
        assert!(pane.tabs.is_empty());
        assert_eq!(pane.active_doc_id, None);

        // 关掉的不是当前标签时，当前标签保持不变
        pane.tabs = vec![tab("a"), tab("b")];
        pane.active_doc_id = Some("a".into());
        pane.close_doc("b");
        assert_eq!(pane.active_doc_id.as_deref(), Some("a"));

        // 脏状态（active 指向已不存在的文档）也要被纠正
        pane.active_doc_id = Some("ghost".into());
        pane.close_doc("a");
        assert!(pane.tabs.is_empty());
        assert_eq!(pane.active_doc_id, None);
    }

    #[test]
    fn large_documents_reject_edits_and_report_mapped_line_count() {
        let dir = std::env::temp_dir().join("oxide-large-doc-tests");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("big.log");
        std::fs::write(&path, b"a\nb\nc\n").unwrap();
        let large = std::sync::Arc::new(
            crate::large_text::LargeText::open(
                &path,
                &std::sync::atomic::AtomicBool::new(false),
                |_, _| {},
            )
            .unwrap(),
        );
        let mut doc = sample_doc();
        doc.large = Some(large);
        doc.read_only = true;
        assert!(doc.is_large());
        assert_eq!(doc.line_count(), 4);
        assert_eq!(
            doc.large_lines(1, 2),
            vec![(1, "b".to_string()), (2, "c".to_string())]
        );
        assert!(matches!(
            doc.apply_edit("x".into()),
            Err(EditorError::ReadOnly)
        ));
    }
}
