//! 插件清单（`plugin.json`）的解析与校验。
//!
//! 清单是插件唯一的静态契约：插件目录里有什么、能调哪些 API、叫什么名字，
//! 全在这里声明。校验放在解析阶段做，坏清单直接进 `Error` 状态，不会去执行脚本。

use std::path::{Component, Path};

use serde::{Deserialize, Serialize};

use crate::PluginError;

/// 执行环境。当前只实现 JavaScript（QuickJS）。
///
/// `rust-ipc` 是给未来的原生插件预留的：真做起来需要进程隔离 + 消息协议，
/// 现在遇到直接报"尚未支持"，比静默忽略诚实。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum RuntimeKind {
    #[default]
    Javascript,
    RustIpc,
}

impl RuntimeKind {
    pub fn label(self) -> &'static str {
        match self {
            RuntimeKind::Javascript => "QuickJS",
            RuntimeKind::RustIpc => "Rust IPC",
        }
    }
}

/// 沙箱能给的权限。
///
/// 权限是"能力"而不是"接口白名单"：脚本无论怎么调，没有对应能力就直接抛异常，
/// 而且所有副作用都只是记录成操作，由宿主在脚本跑完之后再落实。
pub const KNOWN_CAPABILITIES: &[&str] = &[
    "selection.read",  // light.selection
    "document.read",   // light.document / light.path
    "selection.write", // light.replaceSelection / light.insertAtCaret
    "clipboard.write", // light.copy
    "notify",          // light.notify
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub publisher: String,
    pub description: String,
    pub runtime: RuntimeKind,
    /// 入口脚本，相对插件目录的路径。
    pub main: String,
    pub capabilities: Vec<String>,
    pub activation_events: Vec<String>,
}

impl PluginManifest {
    pub fn has_capability(&self, cap: &str) -> bool {
        self.capabilities.iter().any(|c| c == cap)
    }
}

/// 反序列化的原始结构：宽松收，严格验。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawManifest {
    id: Option<String>,
    name: Option<String>,
    version: Option<String>,
    publisher: Option<String>,
    description: Option<String>,
    runtime: Option<String>,
    main: Option<String>,
    capabilities: Option<Vec<String>>,
    activation_events: Option<Vec<String>>,
}

/// 解析并校验一份清单。
pub fn parse(json: &str) -> Result<PluginManifest, PluginError> {
    let raw: RawManifest = serde_json::from_str(json).map_err(|e| {
        PluginError::Manifest(format!(
            "JSON 语法错误（第 {} 行第 {} 列）: {e}",
            e.line(),
            e.column()
        ))
    })?;

    let id = required(raw.id, "id")?;
    validate_id(&id)?;
    let name = required(raw.name, "name")?;
    let version = required(raw.version, "version")?;

    let runtime = match raw.runtime.as_deref().unwrap_or("javascript") {
        "javascript" | "js" => RuntimeKind::Javascript,
        "rust-ipc" | "rust" => RuntimeKind::RustIpc,
        other => {
            return Err(PluginError::Manifest(format!(
                "未知 runtime \"{other}\"，目前只支持 javascript"
            )));
        }
    };

    let main = raw.main.unwrap_or_else(|| "index.js".to_string());
    validate_relative_path(&main)?;

    let capabilities = raw.capabilities.unwrap_or_default();
    let mut unknown: Vec<&str> = capabilities
        .iter()
        .map(|c| c.as_str())
        .filter(|c| !KNOWN_CAPABILITIES.contains(c))
        .collect();
    if !unknown.is_empty() {
        unknown.sort_unstable();
        return Err(PluginError::Manifest(format!(
            "未知能力 {}，可用：{}",
            unknown.join(", "),
            KNOWN_CAPABILITIES.join(", ")
        )));
    }

    Ok(PluginManifest {
        id,
        name,
        version,
        publisher: raw.publisher.unwrap_or_default(),
        description: raw.description.unwrap_or_default(),
        runtime,
        main,
        capabilities,
        activation_events: raw.activation_events.unwrap_or_default(),
    })
}

fn required(value: Option<String>, field: &str) -> Result<String, PluginError> {
    match value {
        Some(v) if !v.trim().is_empty() => Ok(v.trim().to_string()),
        _ => Err(PluginError::Manifest(format!("缺少必填字段 {field}"))),
    }
}

/// 插件 id 要同时能当目录名和命令 id 片段，所以只允许 `[A-Za-z0-9._-]`。
fn validate_id(id: &str) -> Result<(), PluginError> {
    if id.len() > 64 {
        return Err(PluginError::Manifest("id 过长（最多 64 字符）".into()));
    }
    let ok = id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    if !ok || id.contains("..") {
        return Err(PluginError::Manifest(format!(
            "id \"{id}\" 含非法字符（只允许字母、数字、. _ -，且不能包含 ..）"
        )));
    }
    Ok(())
}

/// 入口脚本必须是插件目录内的相对路径：绝对路径与 `..` 一律拒绝，
/// 否则一个清单就能读到插件目录之外的文件。
fn validate_relative_path(path: &str) -> Result<(), PluginError> {
    let p = Path::new(path);
    if p.is_absolute() {
        return Err(PluginError::Manifest(format!(
            "main 不能是绝对路径: {path}"
        )));
    }
    for comp in p.components() {
        match comp {
            Component::Normal(_) | Component::CurDir => {}
            _ => {
                return Err(PluginError::Manifest(format!(
                    "main 不能包含 .. 或盘符: {path}"
                )));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_minimal_manifest() {
        let m = parse(
            r#"{
                "id": "com.example.demo",
                "name": "演示",
                "version": "0.1.0",
                "main": "index.js",
                "capabilities": ["selection.read", "notify"]
            }"#,
        )
        .expect("应当解析成功");
        assert_eq!(m.id, "com.example.demo");
        assert_eq!(m.runtime, RuntimeKind::Javascript);
        assert!(m.has_capability("notify"));
        assert!(!m.has_capability("clipboard.write"));
    }

    #[test]
    fn rejects_unknown_capability() {
        let err =
            parse(r#"{ "id": "a", "name": "b", "version": "1", "capabilities": ["fs.write"] }"#)
                .expect_err("未知能力必须报错");
        assert!(err.to_string().contains("fs.write"), "{err}");
    }

    #[test]
    fn rejects_escaping_entry_path() {
        for main in ["../evil.js", "C:\\evil.js", "/abs/evil.js"] {
            let json = format!(r#"{{ "id": "a", "name": "b", "version": "1", "main": "{main}" }}"#);
            parse(&json.replace("\\\\", "\\")).expect_err("越界路径必须报错");
        }
    }

    #[test]
    fn rejects_unknown_runtime_and_bad_id() {
        parse(r#"{ "id": "a", "name": "b", "version": "1", "runtime": "wasm" }"#)
            .expect_err("未知 runtime 必须报错");
        parse(r#"{ "id": "../a", "name": "b", "version": "1" }"#).expect_err("非法 id 必须报错");
        parse(r#"{ "id": "a", "version": "1" }"#).expect_err("缺 name 必须报错");
    }
}
