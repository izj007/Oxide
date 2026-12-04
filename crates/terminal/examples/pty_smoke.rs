//! 最小 ConPTY 冒烟程序（console 子系统），用于把终端内核问题与桌面端外壳问题分开。
//!
//! 用法：`cargo run -p oxide-terminal --example pty_smoke -- "echo HI"`
//!
//! 流程：起 shell → 等提示符出现 → 写一条命令 → 把 PTY 输出喂给 `Screen` → 打印屏幕文本。
//! 屏幕上出现命令回显，就说明 ConPTY 的输入、输出两个方向都通了。

use std::io::Read as _;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use oxide_terminal::{TerminalState, pty};

fn main() {
    let cmd = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "echo HI".to_string());
    let (program, args) = pty::default_shell();
    let cwd = std::env::current_dir().expect("cwd");
    let mut pty = match pty::Pty::spawn(&program, &args, &cwd, 100, 24) {
        Ok(pty) => pty,
        Err(err) => {
            eprintln!("spawn failed: {err}");
            std::process::exit(1);
        }
    };
    let mut reader = pty.clone_reader().expect("clone reader");
    let sink = Arc::new(Mutex::new(Vec::<u8>::new()));
    let writer = sink.clone();
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if let Ok(mut guard) = writer.lock() {
                        guard.extend_from_slice(&buf[..n]);
                    }
                }
            }
        }
    });

    // 等提示符出现再写命令，否则 conhost 可能把输入丢掉。
    let mut ready = false;
    for _ in 0..60 {
        std::thread::sleep(Duration::from_millis(100));
        if sink.lock().map(|g| !g.is_empty()).unwrap_or(false) {
            ready = true;
            break;
        }
    }
    if !ready {
        eprintln!("warning: 6 秒内没有收到提示符");
    }
    std::thread::sleep(Duration::from_millis(300));
    let _ = pty.write(format!("{cmd}\r").as_bytes());
    std::thread::sleep(Duration::from_millis(1200));

    let bytes = sink.lock().map(|g| g.clone()).unwrap_or_default();
    let mut state = TerminalState::new(100, 24);
    state.feed(&bytes);
    println!("bytes={} exit={:?}", bytes.len(), pty.try_wait());
    print!("{}", state.screen.all_text());
}
