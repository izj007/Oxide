//! 极简 LSP 客户端：只做"诊断"这一条链路。
//!
//! 为什么只做诊断：补全/跳转要实现"光标处请求 → 结果回填 UI"的完整交互，
//! 而诊断是"服务器主动推、编辑器收下就完事"，能在最小改动上把 LSP 真正跑通。
//!
//! 协议层是 LSP 规定的 `Content-Length: N\r\n\r\n{json}` 帧，读写都在这里完成；
//! 进程管理交给 `LspClient`，消息通过 channel 交给 UI 线程轮询。

use std::io::{BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};

use serde_json::{Value, json};

/// 把一条 JSON-RPC 消息编成 LSP 帧。
pub fn encode(value: &Value) -> Vec<u8> {
    let body = value.to_string();
    let mut out = Vec::with_capacity(body.len() + 32);
    out.extend_from_slice(format!("Content-Length: {}\r\n\r\n", body.len()).as_bytes());
    out.extend_from_slice(body.as_bytes());
    out
}

/// 从字节缓冲里解出一帧（返回消息体，缓冲里剩余部分留着下次再解）。
///
/// 单独拿出来是为了能测：帧头解析错了会表现为"服务器一直不回话"，
/// 极难从现象反推，必须有单测。
pub fn decode_one(buffer: &mut Vec<u8>) -> Option<Value> {
    let header_end = find_subslice(buffer, b"\r\n\r\n")?;
    let header = String::from_utf8_lossy(&buffer[..header_end]).to_string();
    let mut length: Option<usize> = None;
    for line in header.split("\r\n") {
        if let Some(rest) = line.strip_prefix("Content-Length:") {
            length = rest.trim().parse::<usize>().ok();
        }
    }
    let length = length?;
    let body_start = header_end + 4;
    if buffer.len() < body_start + length {
        return None;
    }
    let body = buffer[body_start..body_start + length].to_vec();
    buffer.drain(..body_start + length);
    serde_json::from_slice(&body).ok()
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// 一条诊断（只保留 UI 需要的字段）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub path: String,
    /// 1 起始行号
    pub line: usize,
    /// 1 起始列号（LSP 给的是 0 起始 UTF-16，这里已经换算过 +1）
    pub col: usize,
    /// 1=Error 2=Warning 3=Info 4=Hint
    pub severity: u8,
    pub message: String,
    pub source: String,
}

/// 客户端从服务器收到的消息（目前只有诊断与日志两类）。
#[derive(Debug, Clone)]
pub enum Incoming {
    Diagnostics {
        path: String,
        items: Vec<Diagnostic>,
    },
    /// 请求的响应（补全 / 跳转定义都走这里）
    Response {
        id: u64,
        result: Value,
    },
    Log(String),
}

pub struct LspClient {
    child: Child,
    stdin: ChildStdin,
    receiver: Receiver<Incoming>,
    next_id: u64,
    /// 已经 didOpen 过的文件，避免重复打开
    opened: std::collections::HashSet<String>,
}

impl LspClient {
    /// 启动语言服务器并与工作区握手。
    pub fn spawn(program: &str, root: &Path) -> Result<Self, String> {
        let mut child = Command::new(program)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .current_dir(root)
            .spawn()
            .map_err(|e| format!("启动 {program} 失败: {e}（未安装时可用 OXIDE_LSP 指定路径）"))?;
        let stdin = child.stdin.take().ok_or("拿不到语言服务器 stdin")?;
        let stdout = child.stdout.take().ok_or("拿不到语言服务器 stdout")?;
        let (tx, receiver) = channel();

        // 读线程：解帧 → 把诊断/日志塞进 channel
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut buffer: Vec<u8> = Vec::new();
            loop {
                let mut chunk = [0u8; 8192];
                let n = match reader.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                buffer.extend_from_slice(&chunk[..n]);
                while let Some(value) = decode_one(&mut buffer) {
                    if let Some(message) = parse_message(&value)
                        && tx.send(message).is_err()
                    {
                        return;
                    }
                }
            }
            let _ = tx.send(Incoming::Log("语言服务器已退出".to_string()));
        });

        let mut client = Self {
            child,
            stdin,
            receiver,
            next_id: 1,
            opened: Default::default(),
        };
        client.initialize(root)?;
        Ok(client)
    }

    fn send(&mut self, value: &Value) -> Result<(), String> {
        self.stdin
            .write_all(&encode(value))
            .and_then(|_| self.stdin.flush())
            .map_err(|e| format!("写入语言服务器失败: {e}"))
    }

    fn initialize(&mut self, root: &Path) -> Result<(), String> {
        let uri = path_to_uri(root);
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "initialize",
            "params": {
                "processId": std::process::id(),
                "rootUri": uri,
                "capabilities": {
                    "textDocument": {
                        "publishDiagnostics": { "relatedInformation": false },
                        "synchronization": { "didSave": true }
                    }
                },
                "workspaceFolders": [{ "uri": uri, "name": "oxide" }]
            }
        }))?;
        self.send(&json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} }))
    }

    /// 打开文档（同一路径只发一次）。
    pub fn did_open(&mut self, path: &Path, text: &str) -> Result<(), String> {
        let key = path_to_uri(path);
        if !self.opened.insert(key.clone()) {
            return Ok(());
        }
        self.send(&json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {
                "textDocument": {
                    "uri": key,
                    "languageId": "rust",
                    "version": 1,
                    "text": text,
                }
            }
        }))
    }

    /// 保存后同步全文（增量同步要维护版本与变更区间，先用全量替换）。
    pub fn did_save(&mut self, path: &Path, text: &str) -> Result<(), String> {
        let uri = path_to_uri(path);
        self.send(&json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {
                "textDocument": { "uri": uri, "version": self.next_id },
                "contentChanges": [{ "text": text }]
            }
        }))?;
        self.next_id += 1;
        self.send(&json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didSave",
            "params": { "textDocument": { "uri": uri }, "text": text }
        }))
    }

    /// 发一个带 id 的请求，返回 id（响应会以 `Incoming::Response` 回来）。
    pub fn request(&mut self, method: &str, params: Value) -> Result<u64, String> {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        }))?;
        Ok(id)
    }

    /// 补全请求。
    pub fn completion(
        &mut self,
        path: &Path,
        line: usize,
        utf16_col: usize,
    ) -> Result<u64, String> {
        self.request(
            "textDocument/completion",
            json!({
                "textDocument": { "uri": path_to_uri(path) },
                "position": { "line": line, "character": utf16_col },
                "context": { "triggerKind": 1 }
            }),
        )
    }

    /// 跳转定义请求。
    pub fn definition(
        &mut self,
        path: &Path,
        line: usize,
        utf16_col: usize,
    ) -> Result<u64, String> {
        self.request(
            "textDocument/definition",
            json!({
                "textDocument": { "uri": path_to_uri(path) },
                "position": { "line": line, "character": utf16_col }
            }),
        )
    }

    /// 取走这一轮收到的所有消息（非阻塞）。
    pub fn drain(&self) -> Vec<Incoming> {
        let mut out = Vec::new();
        while let Ok(message) = self.receiver.try_recv() {
            out.push(message);
        }
        out
    }

    pub fn is_alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

impl Drop for LspClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// 补全候选（只留插入需要的字段）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionEntry {
    pub label: String,
    pub detail: String,
    /// 插入用的文本（LSP 的 insertText / textEdit.newText，缺省用 label）
    pub insert_text: String,
}

/// 补全响应 → 候选列表。`CompletionList` 与裸数组两种形状都要认。
pub fn parse_completions(result: &Value) -> Vec<CompletionEntry> {
    let items = result
        .get("items")
        .and_then(|v| v.as_array())
        .or_else(|| result.as_array());
    let Some(items) = items else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let label = item.get("label")?.as_str()?.to_string();
            let insert_text = item
                .get("textEdit")
                .and_then(|t| t.get("newText"))
                .and_then(|v| v.as_str())
                .or_else(|| item.get("insertText").and_then(|v| v.as_str()))
                .unwrap_or(&label)
                .to_string();
            let detail = item
                .get("detail")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            Some(CompletionEntry {
                label,
                detail,
                insert_text,
            })
        })
        .take(200)
        .collect()
}

/// 跳转定义响应 → (路径, 1 起始行号, 1 起始列号)。
///
/// 兼容 `Location` / `Location[]` / `LocationLink[]` 三种返回形状。
pub fn parse_definition(result: &Value) -> Option<(String, usize, usize)> {
    let first = result
        .as_array()
        .and_then(|items| items.first())
        .unwrap_or(result);
    let uri = first.get("uri").or_else(|| first.get("targetUri"))?;
    let path = uri_to_path(uri.as_str()?);
    let range = first
        .get("range")
        .or_else(|| first.get("targetSelectionRange"))
        .or_else(|| first.get("targetRange"))?;
    let start = range.get("start")?;
    let line = start.get("line")?.as_u64()? as usize + 1;
    let col = start.get("character")?.as_u64()? as usize + 1;
    Some((path, line, col))
}

/// 从 `textDocument/publishDiagnostics` 里抠出诊断。
fn parse_message(value: &Value) -> Option<Incoming> {
    // 先看是不是响应（有 id 没有 method）
    if let Some(id) = value.get("id").and_then(|v| v.as_u64())
        && value.get("method").is_none()
    {
        return Some(Incoming::Response {
            id,
            result: value.get("result").cloned().unwrap_or(Value::Null),
        });
    }
    let method = value.get("method")?.as_str()?;
    if method != "textDocument/publishDiagnostics" {
        return None;
    }
    let params = value.get("params")?;
    let path = params
        .get("uri")
        .and_then(|u| u.as_str())
        .map(uri_to_path)
        .unwrap_or_default();
    let mut items = Vec::new();
    for diag in params
        .get("diagnostics")
        .and_then(|d| d.as_array())
        .into_iter()
        .flatten()
    {
        let start = diag.get("range").and_then(|r| r.get("start"));
        let line = start
            .and_then(|s| s.get("line"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as usize
            + 1;
        let col = start
            .and_then(|s| s.get("character"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as usize
            + 1;
        items.push(Diagnostic {
            path: path.clone(),
            line,
            col,
            severity: diag.get("severity").and_then(|v| v.as_u64()).unwrap_or(1) as u8,
            message: diag
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            source: diag
                .get("source")
                .and_then(|v| v.as_str())
                .unwrap_or("lsp")
                .to_string(),
        });
    }
    Some(Incoming::Diagnostics { path, items })
}

/// Windows 路径 → `file:///C:/...` 形式的 URI。
pub fn path_to_uri(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    if let Some(rest) = text.strip_prefix('/') {
        format!("file:///{rest}")
    } else {
        format!("file:///{text}")
    }
}

/// 反过来（只处理本机绝对路径）。
pub fn uri_to_path(uri: &str) -> String {
    let rest = uri
        .strip_prefix("file:///")
        .or_else(|| uri.strip_prefix("file://"))
        .unwrap_or(uri);
    // Windows 上还原盘符：file:///C:/a → C:/a
    let decoded = percent_decode(rest);
    decoded.replace('/', "\\")
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(value) = u8::from_str_radix(&text[i + 1..i + 3], 16) {
                out.push(value);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip() {
        let value = json!({"jsonrpc": "2.0", "method": "initialized"});
        let mut buf = encode(&value);
        let decoded = decode_one(&mut buf).expect("应当能解出一帧");
        assert_eq!(decoded, value);
        assert!(buf.is_empty(), "解完之后缓冲应当清空");
    }

    #[test]
    fn partial_frame_waits_for_more_bytes() {
        let value = json!({"a": 1});
        let full = encode(&value);
        let mut buf = full[..full.len() - 3].to_vec();
        assert!(decode_one(&mut buf).is_none(), "半帧不应解析");
        buf.extend_from_slice(&full[full.len() - 3..]);
        assert_eq!(decode_one(&mut buf), Some(value));
    }

    #[test]
    fn two_frames_in_one_buffer() {
        let a = json!({"id": 1});
        let b = json!({"id": 2});
        let mut buf = encode(&a);
        buf.extend_from_slice(&encode(&b));
        assert_eq!(decode_one(&mut buf), Some(a));
        assert_eq!(decode_one(&mut buf), Some(b));
        assert!(buf.is_empty());
    }

    #[test]
    fn diagnostics_notification_is_parsed() {
        let value = json!({
            "jsonrpc": "2.0",
            "method": "textDocument/publishDiagnostics",
            "params": {
                "uri": "file:///F:/proj/src/main.rs",
                "diagnostics": [{
                    "range": { "start": { "line": 4, "character": 8 }, "end": { "line": 4, "character": 12 } },
                    "severity": 1,
                    "message": "cannot find value `x`",
                    "source": "rust-analyzer"
                }]
            }
        });
        match parse_message(&value) {
            Some(Incoming::Diagnostics { path, items }) => {
                assert!(path.ends_with("main.rs"), "{path}");
                assert_eq!(items.len(), 1);
                // LSP 是 0 起始，UI 是 1 起始
                assert_eq!(items[0].line, 5);
                assert_eq!(items[0].col, 9);
                assert_eq!(items[0].severity, 1);
            }
            other => panic!("应当解析出诊断，实际 {other:?}"),
        }
    }

    #[test]
    fn completion_list_shapes() {
        let wrapped = json!({
            "isIncomplete": false,
            "items": [
                { "label": "println!", "detail": "macro", "insertText": "println!" },
                { "label": "push", "textEdit": { "newText": "push" } }
            ]
        });
        let items = parse_completions(&wrapped);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].label, "println!");
        assert_eq!(items[0].insert_text, "println!");
        assert_eq!(items[1].insert_text, "push");

        // 裸数组形状（有些服务器直接返回数组）
        let plain = json!([{ "label": "foo" }]);
        let items = parse_completions(&plain);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].insert_text, "foo", "没有 insertText 时用 label");

        assert!(parse_completions(&Value::Null).is_empty());
    }

    #[test]
    fn definition_locations_and_links() {
        // Location
        let loc = json!([{ "uri": "file:///F:/a.rs", "range": { "start": { "line": 9, "character": 2 } } }]);
        assert_eq!(
            parse_definition(&loc).map(|(p, l, c)| (p.replace('\\', "/"), l, c)),
            Some(("F:/a.rs".to_string(), 10, 3))
        );

        // LocationLink（rust-analyzer 常用）
        let link = json!([{
            "targetUri": "file:///F:/b.rs",
            "targetSelectionRange": { "start": { "line": 0, "character": 0 } }
        }]);
        assert_eq!(
            parse_definition(&link).map(|(p, l, c)| (p.replace('\\', "/"), l, c)),
            Some(("F:/b.rs".to_string(), 1, 1))
        );

        // 单个对象而不是数组
        let single = json!({ "uri": "file:///F:/c.rs", "range": { "start": { "line": 1, "character": 4 } } });
        assert_eq!(
            parse_definition(&single).map(|(p, l, c)| (p.replace('\\', "/"), l, c)),
            Some(("F:/c.rs".to_string(), 2, 5))
        );

        assert_eq!(parse_definition(&Value::Null), None);
    }

    #[test]
    fn uri_round_trip() {
        let uri = path_to_uri(Path::new("F:/proj/src/main.rs"));
        assert_eq!(uri, "file:///F:/proj/src/main.rs");
        assert_eq!(uri_to_path(&uri), "F:\\proj\\src\\main.rs");
        // 百分号编码也要能还原（中文路径常见）
        assert_eq!(uri_to_path("file:///F:/a%20b/x.rs"), "F:\\a b\\x.rs");
    }
}
