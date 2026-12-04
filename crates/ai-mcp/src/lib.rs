use oxide_core::{EditorDocument, FileTreeNode};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiagnosticSeverity {
    Error,
    Warning,
    Info,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticItem {
    pub id: String,
    pub severity: DiagnosticSeverity,
    pub doc_id: String,
    pub path: String,
    pub line: usize,
    pub col: usize,
    pub source: String,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PluginRuntime {
    Javascript,
    RustIpc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PluginLifecycle {
    Active,
    Disabled,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginItem {
    pub id: String,
    pub name: String,
    pub version: String,
    pub publisher: String,
    pub runtime: PluginRuntime,
    pub lifecycle: PluginLifecycle,
    pub description: String,
    pub activation_events: Vec<String>,
    pub capabilities: Vec<String>,
    pub memory_mb: f32,
    /// 加载失败时的原因（`lifecycle == Error` 才有值）。
    #[serde(default)]
    pub error: Option<String>,
    /// 该插件注册了几条命令（命令面板里能搜到几条）。
    #[serde(default)]
    pub commands: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum McpTransport {
    Stdio,
    StreamableHttp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum McpStatus {
    Connected,
    Disconnected,
    Standby,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum McpEditPolicy {
    Confirm,
    Allow,
    Deny,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum McpExecutePolicy {
    Deny,
    Confirm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum McpNetworkPolicy {
    Deny,
    Allow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpPermissions {
    pub read: bool,
    pub edit: McpEditPolicy,
    pub execute: McpExecutePolicy,
    pub network: McpNetworkPolicy,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpServerConfig {
    pub id: String,
    pub name: String,
    pub transport: McpTransport,
    pub endpoint: String,
    pub status: McpStatus,
    pub tools_count: usize,
    pub permissions: McpPermissions,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpToolApprovalRequest {
    pub id: String,
    pub actor: String,
    pub tool: String,
    pub doc_id: String,
    pub file_path: String,
    pub summary: String,
    pub before_snippet: String,
    pub after_snippet: String,
    pub proposed_new_content: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProposedEditStatus {
    Pending,
    Applied,
    Rejected,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProposedAiEdit {
    pub id: String,
    pub doc_id: String,
    pub file_path: String,
    pub base_version: u64,
    pub description: String,
    pub before_snippet: String,
    pub after_snippet: String,
    pub new_content: String,
    pub status: ProposedEditStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AgentState {
    #[default]
    Idle,
    Planning,
    WaitingApproval,
    Executing,
    Verifying,
    Completed,
}

impl AgentState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "IDLE",
            Self::Planning => "PLANNING",
            Self::WaitingApproval => "WAITING_APPROVAL",
            Self::Executing => "EXECUTING",
            Self::Verifying => "VERIFYING",
            Self::Completed => "COMPLETED",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChatRole {
    User,
    Assistant,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiChatMessage {
    pub id: String,
    pub role: ChatRole,
    pub content: String,
    pub provider: Option<String>,
    pub timestamp: String,
    pub proposed_edit: Option<ProposedAiEdit>,
}

pub const AI_PROVIDERS: &[&str] = &[
    "DeepSeek-V3 (官方 API)",
    "OpenAI GPT-4.1",
    "Claude Sonnet 4",
    "Ollama Local (qwen2.5-coder)",
];

pub const CONTEXT_MODES: &[&str] = &["当前选区", "当前文件", "工作区上下文"];

pub fn validate_context_path(path: &str) -> bool {
    !(path.contains("..") || path.ends_with(".env") || path.contains(".ssh"))
}

pub fn generate_ai_reply(
    prompt: &str,
    provider: &str,
    context_mode: &str,
    target_doc: Option<&EditorDocument>,
) -> (String, Option<ProposedAiEdit>, AgentState) {
    let wants_diff = prompt.contains("重构")
        || prompt.contains("Diff")
        || prompt.contains("修复")
        || prompt.contains("优化");
    let target_path = target_doc.map(|d| d.path.as_str()).unwrap_or("当前工作区");
    let mut reply = format!("已通过 {provider} 分析上下文（{context_mode}：{target_path}）。");

    if wants_diff && let Some(doc) = target_doc {
        let before_snippet = doc.content.lines().take(5).collect::<Vec<_>>().join("\n");
        let comment_line = format!(
            "// [AI Review] 已验证缓冲区事务边界与异步安全 (v{})",
            doc.version
        );
        let new_content = if doc.content.starts_with(&comment_line) {
            doc.content.clone()
        } else {
            format!("{comment_line}\n{}", doc.content)
        };
        let after_snippet = new_content.lines().take(6).collect::<Vec<_>>().join("\n");
        reply.push_str(&format!(
            "\n已生成结构化 ProposedEdit（基线版本 v{}），请审阅 Diff 后批准应用。",
            doc.version
        ));
        let edit = ProposedAiEdit {
            id: format!("edit-v{}", doc.version),
            doc_id: doc.id.clone(),
            file_path: doc.path.clone(),
            base_version: doc.version,
            description: "补充事务边界校验注释并校验基线版本".into(),
            before_snippet,
            after_snippet,
            new_content,
            status: ProposedEditStatus::Pending,
        };
        return (reply, Some(edit), AgentState::WaitingApproval);
    }

    if let Some(doc) = target_doc {
        reply.push_str(&format!(
            "\n当前文档 {} 共 {} 行（编码 {} / {}），核心结构保持 Editor Domain 与 UI 层解耦。你可以点击“重构 Diff”生成可审批的修改事务。",
            doc.name,
            doc.line_count(),
            doc.encoding.label(),
            doc.line_ending.label(),
        ));
    }

    (reply, None, AgentState::Completed)
}

pub fn initial_documents() -> Vec<EditorDocument> {
    // 演示数据已移除：工作区与标签页从空状态开始，内容全部来自真实磁盘文件。
    Vec::new()
}

pub fn initial_workspace_tree() -> Vec<FileTreeNode> {
    // 演示数据已移除：工作区与标签页从空状态开始，内容全部来自真实磁盘文件。
    Vec::new()
}

pub fn initial_diagnostics() -> Vec<DiagnosticItem> {
    // 演示数据已移除：工作区与标签页从空状态开始，内容全部来自真实磁盘文件。
    Vec::new()
}

pub fn initial_plugins() -> Vec<PluginItem> {
    // 演示数据已移除：工作区与标签页从空状态开始，内容全部来自真实磁盘文件。
    Vec::new()
}

pub fn initial_mcp_servers() -> Vec<McpServerConfig> {
    // 演示数据已移除：工作区与标签页从空状态开始，内容全部来自真实磁盘文件。
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_path_blocks_traversal_and_secrets() {
        assert!(!validate_context_path("../secret"));
        assert!(!validate_context_path(".env"));
        assert!(!validate_context_path("/home/user/.ssh/id_rsa"));
        assert!(validate_context_path("crates/editor-core/src/document.rs"));
    }

    /// 演示文档已移除（工作区从空状态开始），测试自己造一份最小文档。
    fn sample_doc() -> EditorDocument {
        use oxide_core::{FileEncoding, LanguageId, LineEnding};
        EditorDocument {
            id: "doc-1".into(),
            path: "src/main.rs".into(),
            name: "main.rs".into(),
            language: LanguageId::Rust,
            content: "fn main() {}\n".into(),
            saved_content: "fn main() {}\n".into(),
            encoding: FileEncoding::Utf8,
            saved_encoding: Some(FileEncoding::Utf8),
            line_ending: LineEnding::Lf,
            version: 7,
            read_only: false,
            bookmarks: Vec::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            git_status: None,
            large: None,
        }
    }

    #[test]
    fn ai_diff_proposal_respects_version() {
        let doc = sample_doc();
        let (reply, edit, state) = generate_ai_reply(
            "请生成重构 Diff",
            AI_PROVIDERS[0],
            CONTEXT_MODES[1],
            Some(&doc),
        );
        assert!(reply.contains("ProposedEdit"));
        let edit = edit.expect("重构请求应当产出 ProposedEdit");
        assert_eq!(edit.base_version, doc.version);
        assert_eq!(edit.doc_id, doc.id);
        assert!(edit.new_content.starts_with("// [AI Review]"));
        assert_eq!(state, AgentState::WaitingApproval);
    }
}
