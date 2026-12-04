//! Oxide 插件系统：清单解析 + QuickJS 沙箱 + 宿主生命周期。
//!
//! 三层职责：
//! - `manifest`：把 `plugin.json` 解析成受校验的 [`PluginManifest`]（能力白名单、路径越界检查）；
//! - `sandbox`：一次调用建一个 QuickJS 运行时，注入只读上下文与原语，产出 [`PluginOutcome`]；
//! - `host`：扫目录、启停、持久化状态、执行命令，并把副作用交回编辑器落实。
//!
//! 为什么不长期持有 JS 运行时：命令之间不共享状态（一次跑飞污染不到下一次），
//! 宿主只存纯 Rust 数据，`!Send` 的 JS 句柄不会跑进 UI 实体里；代价是每条命令都要
//! 重新执行一次插件脚本，对一个几千字节的插件来说是微秒级开销。

mod host;
mod manifest;
mod process;
mod sandbox;

pub use host::{LoadedPlugin, PluginHost, PluginState};
pub use manifest::{KNOWN_CAPABILITIES, PluginManifest, RuntimeKind};
pub use sandbox::{EditorSnapshot, Limits, PluginCommand, PluginOutcome, TextOp};

/// 注入沙箱的 JS 前置代码（设计说明见 `prelude.js` 顶部注释）。
pub(crate) const PRELUDE: &str = include_str!("prelude.js");

#[derive(Debug, thiserror::Error)]
pub enum PluginError {
    #[error("插件清单无效: {0}")]
    Manifest(String),
    #[error("读取插件文件失败: {0}")]
    Io(String),
    #[error("插件脚本错误: {0}")]
    Script(String),
    #[error("找不到插件或命令: {0}")]
    NotFound(String),
    #[error("插件未启用: {0}")]
    Disabled(String),
}
