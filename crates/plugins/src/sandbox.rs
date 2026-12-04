//! QuickJS 沙箱：一次调用一个运行时，跑完就扔。
//!
//! 不长期持有 `Runtime` / `Context` 是有意为之：
//! - 命令之间互不共享状态，一个插件跑飞了也污染不到下一次调用；
//! - 宿主只保存纯 Rust 数据（清单、命令名、错误信息），不碰 `!Send` 的 JS 句柄，
//!   GPUI 的实体里放着也安全。
//!
//! 沙箱边界靠三件事：
//! 1. `set_memory_limit` 限制堆，`set_interrupt_handler` 卡死循环（默认 2 秒）；
//! 2. 插件只能看到 `light.*`，没有 `require`/`fetch`/`fs`；
//! 3. 写操作只记录成 `TextOp`，由宿主在脚本结束后统一校验能力并落实。

use std::rc::Rc;
use std::time::{Duration, Instant};

use rquickjs::{CatchResultExt, Context, Ctx, Function, Runtime};
use serde::Deserialize;

use crate::PluginError;
use crate::manifest::PluginManifest;

/// 沙箱资源上限。
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// 单个插件实例可用的堆内存。
    pub memory_bytes: usize,
    /// 单次脚本执行（激活或命令）的墙钟上限。
    pub timeout: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            memory_bytes: 32 * 1024 * 1024,
            timeout: Duration::from_secs(2),
        }
    }
}

/// 宿主传给脚本的只读上下文。
#[derive(Debug, Clone, Default)]
pub struct EditorSnapshot {
    pub path: String,
    pub language: String,
    pub selection: String,
    pub document: String,
}

/// 脚本想对编辑器做的事。宿主执行前会再校验一次能力。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextOp {
    ReplaceSelection(String),
    InsertAtCaret(String),
    Clipboard(String),
}

/// 一次命令执行的产物。
#[derive(Debug, Clone, Default)]
pub struct PluginOutcome {
    pub logs: Vec<String>,
    pub notes: Vec<String>,
    pub ops: Vec<TextOp>,
}

/// 激活结果：声明了哪些命令 + 实际占用多少内存。
#[derive(Debug, Clone)]
pub struct Activation {
    pub commands: Vec<PluginCommand>,
    pub memory_bytes: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginCommand {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Deserialize)]
struct RawCommand {
    id: String,
    title: String,
}

#[derive(Debug, Deserialize)]
struct RawOutcome {
    #[serde(default)]
    logs: Vec<String>,
    #[serde(default)]
    notes: Vec<String>,
    #[serde(default)]
    ops: Vec<RawOp>,
}

#[derive(Debug, Deserialize)]
struct RawOp {
    k: String,
    t: String,
}

/// 跑一遍插件脚本，收集它注册的命令。
pub fn activate(
    manifest: &PluginManifest,
    source: &str,
    limits: Limits,
) -> Result<Activation, PluginError> {
    let (commands, memory_bytes) = run_isolated(
        manifest,
        source,
        &EditorSnapshot::default(),
        limits,
        |ctx| {
            let json: String = ctx
                .eval("__light_commands()")
                .catch(ctx)
                .map_err(|e| PluginError::Script(describe(e)))?;
            let raw: Vec<RawCommand> = serde_json::from_str(&json)
                .map_err(|e| PluginError::Script(format!("命令清单不是合法 JSON: {e}")))?;
            let mut commands = Vec::with_capacity(raw.len());
            for cmd in raw {
                if cmd.id.trim().is_empty() || cmd.title.trim().is_empty() {
                    return Err(PluginError::Script(
                        "registerCommand 的 id / title 不能为空".into(),
                    ));
                }
                commands.push(PluginCommand {
                    id: cmd.id,
                    title: cmd.title,
                });
            }
            Ok(commands)
        },
    )?;
    Ok(Activation {
        commands,
        memory_bytes,
    })
}

/// 在沙箱里执行一条已注册的命令。
pub fn invoke(
    manifest: &PluginManifest,
    source: &str,
    command_id: &str,
    snapshot: &EditorSnapshot,
    limits: Limits,
) -> Result<PluginOutcome, PluginError> {
    let (outcome, _) = run_isolated(manifest, source, snapshot, limits, |ctx| {
        // 用 JSON 字面量拼调用，既处理转义，也避免注入（命令 id 来自清单，仍要当不可信输入）。
        let id_lit = serde_json::to_string(command_id)
            .map_err(|e| PluginError::Script(format!("命令 id 无法转义: {e}")))?;
        let call = format!("__light_run({id_lit}, {{}})");
        let json: String = ctx
            .eval(call)
            .catch(ctx)
            .map_err(|e| PluginError::Script(describe(e)))?;
        let raw: RawOutcome = serde_json::from_str(&json)
            .map_err(|e| PluginError::Script(format!("命令返回值不是合法 JSON: {e}")))?;

        let mut ops = Vec::with_capacity(raw.ops.len());
        for op in raw.ops {
            ops.push(match op.k.as_str() {
                "replace_selection" => TextOp::ReplaceSelection(op.t),
                "insert_caret" => TextOp::InsertAtCaret(op.t),
                "clipboard" => TextOp::Clipboard(op.t),
                other => {
                    return Err(PluginError::Script(format!("未知操作类型: {other}")));
                }
            });
        }
        Ok(PluginOutcome {
            logs: raw.logs,
            notes: raw.notes,
            ops,
        })
    })?;
    Ok(outcome)
}

/// 建运行时 → 装原语 → 跑前置 → 跑插件脚本 → 交给 `body`。
fn run_isolated<T>(
    manifest: &PluginManifest,
    source: &str,
    snapshot: &EditorSnapshot,
    limits: Limits,
    body: impl FnOnce(&Ctx<'_>) -> Result<T, PluginError>,
) -> Result<(T, usize), PluginError> {
    let runtime = Runtime::new().map_err(|e| PluginError::Script(e.to_string()))?;
    runtime.set_memory_limit(limits.memory_bytes);
    runtime.set_max_stack_size(512 * 1024);
    let deadline = Instant::now() + limits.timeout;
    runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() > deadline)));

    let context = Context::full(&runtime).map_err(|e| PluginError::Script(e.to_string()))?;
    let value = context.with(|ctx| {
        install_primitives(&ctx, manifest, snapshot)?;
        ctx.eval::<(), _>(crate::PRELUDE)
            .catch(&ctx)
            .map_err(|e| PluginError::Script(format!("前置脚本失败: {}", describe(e))))?;
        // 插件脚本本身：语法错误、顶层 throw 都在这里变成 Error 状态。
        ctx.eval::<(), _>(source)
            .catch(&ctx)
            .map_err(|e| PluginError::Script(describe(e)))?;
        body(&ctx)
    })?;
    // 内存统计要在 `context.with` 之外读：闭包里 Ctx 已经占着运行时的锁，
    // 再调 `memory_usage()` 会二次加锁直接 panic（RefCell already borrowed）。
    let used = runtime.memory_usage().memory_used_size.max(0) as usize;
    Ok((value, used))
}

/// 安装沙箱原语。
///
/// 这些函数会在前置脚本里被闭包捕获后删除，插件看不见它们；
/// 读取类原语在 Rust 侧再查一次能力，防止绕过 `light.*` 直接读文档。
fn install_primitives(
    ctx: &Ctx<'_>,
    manifest: &PluginManifest,
    snapshot: &EditorSnapshot,
) -> Result<(), PluginError> {
    let caps = Rc::new(manifest.capabilities.clone());
    let globals = ctx.globals();

    {
        let caps = caps.clone();
        globals
            .set(
                "__light_cap",
                Function::new(ctx.clone(), move |name: String| {
                    caps.iter().any(|c| c == &name)
                })
                .map_err(script_err)?,
            )
            .map_err(script_err)?;
    }

    // 三个读取原语：没有能力时返回空串并抛异常（异常由前置脚本的 need() 提前拦，
    // 这里再兜一层，防止插件记住内部函数名后直接调用）。
    let selection = if manifest.has_capability("selection.read") {
        snapshot.selection.clone()
    } else {
        String::new()
    };
    globals
        .set(
            "__light_sel",
            Function::new(ctx.clone(), move || selection.clone()).map_err(script_err)?,
        )
        .map_err(script_err)?;

    let document = if manifest.has_capability("document.read") {
        snapshot.document.clone()
    } else {
        String::new()
    };
    globals
        .set(
            "__light_doc",
            Function::new(ctx.clone(), move || document.clone()).map_err(script_err)?,
        )
        .map_err(script_err)?;

    let path = if manifest.has_capability("document.read") {
        snapshot.path.clone()
    } else {
        String::new()
    };
    globals
        .set(
            "__light_path",
            Function::new(ctx.clone(), move || path.clone()).map_err(script_err)?,
        )
        .map_err(script_err)?;

    let plugin_id = manifest.id.clone();
    globals
        .set(
            "__light_plugin_id",
            Function::new(ctx.clone(), move || plugin_id.clone()).map_err(script_err)?,
        )
        .map_err(script_err)?;

    Ok(())
}

fn script_err(err: rquickjs::Error) -> PluginError {
    PluginError::Script(err.to_string())
}

/// 把 `CaughtError` 压成一行人话。
fn describe(err: rquickjs::CaughtError<'_>) -> String {
    match err {
        rquickjs::CaughtError::Exception(ex) => {
            let message = ex.message().unwrap_or_else(|| "未知异常".to_string());
            let stack = ex.stack().unwrap_or_default();
            if stack.is_empty() {
                message
            } else {
                // 只留前几行栈，够定位到插件的哪一行
                let head: Vec<&str> = stack.lines().take(4).collect();
                format!("{message}\n{}", head.join("\n"))
            }
        }
        rquickjs::CaughtError::Value(value) => format!("抛出非异常值: {value:?}"),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::parse;

    fn manifest_with(caps: &[&str]) -> PluginManifest {
        let caps_json = caps
            .iter()
            .map(|c| format!("\"{c}\""))
            .collect::<Vec<_>>()
            .join(",");
        parse(&format!(
            r#"{{ "id": "demo.test", "name": "测试", "version": "1.0.0", "capabilities": [{caps_json}] }}"#
        ))
        .expect("清单应当有效")
    }

    const SCRIPT: &str = r#"
        light.registerCommand("upper", "转大写", function () {
            light.replaceSelection(light.selection.toUpperCase());
            light.log("选中 " + light.selection.length + " 字");
            light.notify("已转换");
        });
    "#;

    #[test]
    fn activate_collects_registered_commands() {
        let activation = activate(
            &manifest_with(&["selection.read", "selection.write", "notify"]),
            SCRIPT,
            Limits::default(),
        )
        .expect("应当激活成功");
        assert_eq!(activation.commands.len(), 1);
        assert_eq!(activation.commands[0].id, "upper");
        assert_eq!(activation.commands[0].title, "转大写");
    }

    #[test]
    fn invoke_applies_declared_capabilities() {
        let manifest = manifest_with(&["selection.read", "selection.write", "notify"]);
        let snapshot = EditorSnapshot {
            path: "a.txt".into(),
            selection: "abc".into(),
            ..Default::default()
        };
        let outcome =
            invoke(&manifest, SCRIPT, "upper", &snapshot, Limits::default()).expect("应当执行成功");
        assert_eq!(outcome.ops, vec![TextOp::ReplaceSelection("ABC".into())]);
        assert_eq!(outcome.notes, vec!["已转换".to_string()]);
        assert_eq!(outcome.logs.len(), 1);
    }

    #[test]
    fn missing_capability_throws() {
        let manifest = manifest_with(&["selection.read"]);
        let snapshot = EditorSnapshot {
            selection: "abc".into(),
            ..Default::default()
        };
        let err = invoke(&manifest, SCRIPT, "upper", &snapshot, Limits::default())
            .expect_err("缺少写能力必须失败");
        assert!(err.to_string().contains("selection.write"), "{err}");
    }

    #[test]
    fn runaway_script_is_interrupted() {
        let manifest = manifest_with(&[]);
        let script = r#"light.registerCommand("spin", "死循环", function () { while (true) {} });"#;
        let limits = Limits {
            timeout: Duration::from_millis(150),
            ..Limits::default()
        };
        let err = invoke(
            &manifest,
            script,
            "spin",
            &EditorSnapshot::default(),
            limits,
        )
        .expect_err("死循环必须被中断");
        assert!(
            err.to_string().contains("中断") || err.to_string().contains("interrupt"),
            "{err}"
        );
    }

    #[test]
    fn syntax_error_is_reported() {
        let err = activate(&manifest_with(&[]), "function ( {", Limits::default())
            .expect_err("语法错误必须报错");
        assert!(err.to_string().contains("Script") || !err.to_string().is_empty());
    }
}
