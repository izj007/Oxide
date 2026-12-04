//! `runtime: "rust-ipc"` —— 外部进程插件。
//!
//! 适合"不想用 JS、但又想扩展编辑器"的场景：插件就是一个可执行文件（exe / bat / cmd），
//! 通过 stdio 上的单行 JSON 协议与宿主对话。宿主不加载任何动态库，插件崩了也伤不到编辑器。
//!
//! 协议（两个子命令，都是**单次调用、进程用完即退**）：
//!
//! ```text
//! plugin.exe --describe
//!   → stdout: {"commands":[{"id":"upper","title":"转大写"}]}
//!
//! plugin.exe --run upper
//!   stdin : {"path":"a.txt","language":"Rust","selection":"abc","document":"abc"}
//!   → stdout: {"logs":["..."],"notes":["..."],
//!              "ops":[{"k":"replace_selection","t":"ABC"}]}
//! ```
//!
//! 与 QuickJS 一样，副作用只记录成 `ops`，由宿主校验能力之后统一落实；
//! 进程有墙钟上限（默认 2 秒），超时直接 kill。

use std::io::{Read as _, Write as _};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::PluginError;
use crate::sandbox::{EditorSnapshot, Limits, PluginCommand, PluginOutcome, TextOp};

#[derive(Debug, Deserialize)]
struct RawDescribe {
    #[serde(default)]
    commands: Vec<RawCommand>,
}

#[derive(Debug, Deserialize)]
struct RawCommand {
    id: String,
    #[serde(default)]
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

/// 问插件要命令清单。
pub fn describe(program: &Path, limits: Limits) -> Result<Vec<PluginCommand>, PluginError> {
    let mut cmd = base_command(program);
    cmd.arg("--describe");
    let stdout = run_with_timeout(cmd, None, limits.timeout)?;
    let raw: RawDescribe = serde_json::from_str(stdout.trim()).map_err(|e| {
        PluginError::Script(format!(
            "插件 --describe 输出不是合法 JSON（{e}）：{}",
            truncate(&stdout)
        ))
    })?;
    let mut out = Vec::with_capacity(raw.commands.len());
    for c in raw.commands {
        if c.id.trim().is_empty() {
            return Err(PluginError::Script("命令 id 不能为空".into()));
        }
        out.push(PluginCommand {
            id: c.id.clone(),
            title: if c.title.trim().is_empty() {
                c.id
            } else {
                c.title
            },
        });
    }
    Ok(out)
}

/// 执行一条命令。
pub fn invoke(
    program: &Path,
    command_id: &str,
    snapshot: &EditorSnapshot,
    limits: Limits,
) -> Result<PluginOutcome, PluginError> {
    let mut cmd = base_command(program);
    cmd.arg("--run").arg(command_id);
    let payload = serde_json::json!({
        "path": snapshot.path,
        "language": snapshot.language,
        "selection": snapshot.selection,
        "document": snapshot.document,
    })
    .to_string();
    let stdout = run_with_timeout(cmd, Some(&payload), limits.timeout)?;
    let raw: RawOutcome = serde_json::from_str(stdout.trim()).map_err(|e| {
        PluginError::Script(format!(
            "插件输出不是合法 JSON（{e}）：{}",
            truncate(&stdout)
        ))
    })?;
    let mut ops = Vec::with_capacity(raw.ops.len());
    for op in raw.ops {
        ops.push(match op.k.as_str() {
            "replace_selection" => TextOp::ReplaceSelection(op.t),
            "insert_caret" => TextOp::InsertAtCaret(op.t),
            "clipboard" => TextOp::Clipboard(op.t),
            other => return Err(PluginError::Script(format!("未知操作类型: {other}"))),
        });
    }
    Ok(PluginOutcome {
        logs: raw.logs,
        notes: raw.notes,
        ops,
    })
}

fn base_command(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    // 工作目录设在插件自己目录里，插件读自己的资源文件不用拼路径
    if let Some(dir) = program.parent() {
        cmd.current_dir(dir);
    }
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW：GUI 子系统下不能让插件闪一个黑窗口
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

/// 起进程 → 写 stdin → 带超时等退出 → 收 stdout。
///
/// stdout/stderr 必须用独立线程读：插件输出超过管道缓冲区会把自己堵死，
/// 那时候等 `try_wait` 只会等到超时。
fn run_with_timeout(
    mut cmd: Command,
    input: Option<&str>,
    timeout: Duration,
) -> Result<String, PluginError> {
    let mut child = cmd
        .spawn()
        .map_err(|e| PluginError::Io(format!("启动插件进程失败: {e}")))?;

    if let Some(data) = input
        && let Some(mut stdin) = child.stdin.take()
    {
        // 插件不读 stdin 时写入会失败（EPIPE），这不是错误
        let _ = stdin.write_all(data.as_bytes());
    } else {
        // 显式关掉 stdin，插件里 read_to_string 才不会一直挂着
        drop(child.stdin.take());
    }

    let mut stdout_pipe = child
        .stdout
        .take()
        .ok_or_else(|| PluginError::Io("拿不到插件 stdout".into()))?;
    let mut stderr_pipe = child
        .stderr
        .take()
        .ok_or_else(|| PluginError::Io("拿不到插件 stderr".into()))?;
    let out_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout_pipe.read_to_end(&mut buf);
        buf
    });
    let err_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stderr_pipe.read_to_end(&mut buf);
        buf
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if Instant::now() > deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(e) => return Err(PluginError::Io(format!("等待插件退出失败: {e}"))),
        }
    };

    let out = out_handle.join().unwrap_or_default();
    let err = err_handle.join().unwrap_or_default();
    let stdout = String::from_utf8_lossy(&out).to_string();
    let stderr = String::from_utf8_lossy(&err).trim().to_string();

    let Some(status) = status else {
        return Err(PluginError::Script(format!(
            "插件超时（{} ms）已被终止{}",
            timeout.as_millis(),
            if stderr.is_empty() {
                String::new()
            } else {
                format!("：{stderr}")
            }
        )));
    };
    if !status.success() {
        return Err(PluginError::Script(format!(
            "插件退出码 {:?}{}",
            status.code(),
            if stderr.is_empty() {
                String::new()
            } else {
                format!("：{stderr}")
            }
        )));
    }
    Ok(stdout)
}

fn truncate(text: &str) -> String {
    let text = text.trim();
    if text.chars().count() <= 200 {
        return text.to_string();
    }
    let head: String = text.chars().take(200).collect();
    format!("{head}…")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 造一个 bat 插件：Windows 下最省事，不需要额外编译产物。
    #[cfg(windows)]
    fn make_plugin(name: &str, body: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("oxide-ipc-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let bat = dir.join("plugin.bat");
        // cmd.exe 对 LF 结尾的 .bat 会错位解析（首字符被吞），必须写 CRLF
        std::fs::write(&bat, body.replace("\n", "\r\n")).unwrap();
        bat
    }

    #[cfg(windows)]
    #[test]
    fn describe_and_invoke_via_bat() {
        let bat = make_plugin(
            "ok",
            r#"@echo off
if "%1"=="--describe" goto describe
echo {"logs":["ran"],"notes":["hello"],"ops":[{"k":"replace_selection","t":"ABC"}]}
exit /b 0
:describe
echo {"commands":[{"id":"hi","title":"greet"}]}
exit /b 0
"#,
        );
        let commands = describe(&bat, Limits::default()).expect("describe 应当成功");
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0].id, "hi");
        assert_eq!(commands[0].title, "greet");

        let snapshot = EditorSnapshot {
            selection: "abc".into(),
            ..Default::default()
        };
        let outcome = invoke(&bat, "hi", &snapshot, Limits::default()).expect("invoke 应当成功");
        assert_eq!(outcome.notes, vec!["hello".to_string()]);
        assert_eq!(outcome.ops, vec![TextOp::ReplaceSelection("ABC".into())]);
        let _ = std::fs::remove_dir_all(bat.parent().unwrap());
    }

    #[cfg(windows)]
    #[test]
    fn nonzero_exit_is_reported() {
        let bat = make_plugin(
            "fail",
            r#"@echo off
echo something broke 1>&2
exit /b 3
"#,
        );
        let err = describe(&bat, Limits::default()).expect_err("非零退出必须报错");
        let msg = err.to_string();
        assert!(msg.contains("3") || msg.contains("退出码"), "{msg}");
        let _ = std::fs::remove_dir_all(bat.parent().unwrap());
    }

    #[cfg(windows)]
    #[test]
    fn hung_plugin_is_killed() {
        // ping 自己是最稳定的"睡一会"手段，不依赖 timeout.exe
        let bat = make_plugin(
            "hang",
            r#"@echo off
ping -n 10 127.0.0.1 > nul
echo {"commands":[]}
"#,
        );
        let limits = Limits {
            timeout: Duration::from_millis(300),
            ..Limits::default()
        };
        let err = describe(&bat, limits).expect_err("超时必须被终止");
        assert!(err.to_string().contains("超时"), "{err}");
        let _ = std::fs::remove_dir_all(bat.parent().unwrap());
    }
}
