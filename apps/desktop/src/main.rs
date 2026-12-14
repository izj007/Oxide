// 必须显式声明 Windows 子系统为 GUI。
//
// 不加这一行，Rust 默认走控制台子系统：双击 exe 时 Windows 会先给进程分配一个
// 控制台窗口（标题正是 exe 全路径），它盖在应用窗口前面并抢走前台焦点，
// 于是应用窗口里的按键全部落空——表现就是"终端打得开、但一个字都打不进去"。
// 无界面模式（`--pty-test` 等）在父进程重定向了 stdout 时仍能正常写出；
// 输出同时落一份到 `%TEMP%\oxide-cli.log`，双击运行也能事后查看。
#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod assets;
mod backup;
mod fonts;
mod icons;
mod ime;
mod perf;
// 资源管理器右键菜单只有 Windows 有；其它平台给一份同签名占位实现，
// 这样上层的调用点不用到处写 cfg，跨平台编译也不会断。
#[cfg(windows)]
mod shell_integration;
#[cfg(not(windows))]
mod shell_integration {
    pub fn is_registered() -> bool {
        false
    }
    pub fn registered_command() -> Option<String> {
        None
    }
    pub fn points_to_current_exe() -> bool {
        false
    }
    pub fn register() -> Result<(), String> {
        Err("资源管理器右键菜单仅支持 Windows".to_string())
    }
    pub fn unregister() -> Result<(), String> {
        Err("资源管理器右键菜单仅支持 Windows".to_string())
    }
}
mod theme_ext;
mod ui;
mod window_chrome;

use app::OxideApp;
use assets::CombinedAssets;
use gpui_kit::{
    AppContext as _, Bounds, Keystroke, Size, TitlebarOptions, WindowBounds, WindowOptions, px,
};
use std::sync::atomic::Ordering;

// 计数分配器只为性能面板的"堆占用"服务，行为与系统分配器一致
#[global_allocator]
static GLOBAL_ALLOC: perf::CountingAllocator = perf::CountingAllocator;
use std::time::Duration;

fn main() {
    gpui_kit::application()
        .with_assets(CombinedAssets)
        .run(|cx| {
            gpui_kit::init(cx);

            // 无界面模式：`--register-shell-menu` / `--unregister-shell-menu`
            // 供安装脚本与自动化验证使用。
            if let Some(flag) = std::env::args()
                .skip(1)
                .find(|a| a == "--register-shell-menu" || a == "--unregister-shell-menu")
            {
                let result = if flag == "--register-shell-menu" {
                    shell_integration::register()
                } else {
                    shell_integration::unregister()
                };
                match result {
                    Ok(()) => cli_out(&format!("[shell] {flag} 完成")),
                    Err(err) => cli_out(&format!("[shell] {flag} 失败: {err}")),
                }
                cx.quit();
                return;
            }

            // 无界面 PTY 自检：`--pty-test "<命令>"`，用于自动化验证 ConPTY + Screen。
            if let Some(cmd) = pty_test_arg() {
                pty_self_test(&cmd);
                cx.quit();
                return;
            }

            // 无界面检查右键菜单注册状态（reg.exe 常被安全策略拦，用这个替代）
            if std::env::args().any(|a| a == "--shell-test") {
                shell_self_test();
                cx.quit();
                return;
            }

            // 无界面执行更新：`--apply-update`，走和生产一样的"下载→解包→替换"，
            // 但不重启；下次启动就是新版本。给脚本/排查用。
            if std::env::args().any(|a| a == "--apply-update") {
                apply_update_cli();
                cx.quit();
                return;
            }

            // 无界面更新自检：`--update-test`，打印版本比较与挑中的资产
            if std::env::args().any(|a| a == "--update-test") {
                update_self_test();
                cx.quit();
                return;
            }

            // 无界面语法自检：`--syntax-test <文件>`，打印前若干行的着色 token
            if let Some(path) = syntax_test_arg() {
                syntax_self_test(&path);
                cx.quit();
                return;
            }

            // 无界面插件自检：`--plugin-test "<插件id>/<命令id>"`。
            // 不传目标时只列插件与状态，用来确认"目录被扫到了、脚本能激活"。
            if let Some(target) = plugin_test_arg() {
                plugin_self_test(&target);
                cx.quit();
                return;
            }

            // 上次更新因为 exe 被占用而暂存了新版本：上个进程刚退出、占用已释放，
            // 在开窗口之前先把文件换掉并直接拉起新版本，用户只会看到应用重启了一次。
            if oxide_update::has_pending() {
                match oxide_update::apply_pending() {
                    Ok(path) => {
                        let _ = std::process::Command::new(&path).spawn();
                        cx.quit();
                        return;
                    }
                    Err(err) => cli_out(&format!("[update] 启动时安装暂存的更新失败: {err}")),
                }
            }

            let window_options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    Size::new(px(1440.), px(900.)),
                    cx,
                ))),
                // 隐藏系统标题栏与边框：窗口外观完全由应用自绘（标题栏 + 窗口按钮）。
                titlebar: Some(TitlebarOptions {
                    title: Some("Oxide".into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                ..Default::default()
            };

            gpui_kit::open_window(window_options, cx, |window, cx| {
                let view = cx.new(|cx| OxideApp::new(window, cx));
                // 启动即把键盘焦点交给编辑器，否则根视图收不到 key_down，编辑框会像只读一样。
                let handle = view.read(cx).focus_handle.clone();
                handle.focus(window, cx);

                // 调试/自动化：`--run "<命令>"` 启动后直接在终端执行一条命令
                if let Some(cmd) = run_arg() {
                    view.update(cx, |app, cx| app.run_terminal_line(&cmd, window, cx));
                }

                // 自检：把一段文本当成真实按键派发进来。
                // 自动化环境里没法真敲键盘，这条链路能覆盖"按键 → 分发 → PTY"。
                if let Some(text) = self_type_arg() {
                    view.update(cx, |app, cx| {
                        app.run_terminal_line("", window, cx);
                        let task = cx.spawn_in(window, async move |this, cx| {
                            for _ in 0..80 {
                                cx.background_executor()
                                    .timer(Duration::from_millis(100))
                                    .await;
                                let ready = this
                                    .update(cx, |app, _| app.terminal_ready.load(Ordering::Acquire))
                                    .unwrap_or(false);
                                if ready {
                                    break;
                                }
                            }
                            cx.background_executor()
                                .timer(Duration::from_millis(300))
                                .await;
                            for ch in text.chars() {
                                let keystroke = Keystroke {
                                    modifiers: Default::default(),
                                    key: ch.to_string(),
                                    key_char: Some(ch.to_string()),
                                };
                                let _ = cx
                                    .update(|window, cx| window.dispatch_keystroke(keystroke, cx));
                                cx.background_executor()
                                    .timer(Duration::from_millis(25))
                                    .await;
                            }
                            let enter = Keystroke {
                                modifiers: Default::default(),
                                key: "enter".to_string(),
                                key_char: Some("\r".to_string()),
                            };
                            let _ = cx.update(|window, cx| window.dispatch_keystroke(enter, cx));
                        });
                        task.detach();
                    });
                }

                // 没有命令行目标时，恢复上次的工作区与标签页
                if cli_target().is_none() && run_arg().is_none() {
                    view.update(cx, |app, cx| app.restore_session(cx));
                }

                // 命令行/资源管理器右键传入的路径：`light-editor <file>` 或 `light-editor --folder <dir>`
                if let Some((target, as_folder)) = cli_target() {
                    view.update(cx, |app, cx| {
                        if as_folder {
                            app.open_folder_async(target, cx);
                        } else {
                            app.open_file_async(target, cx);
                        }
                    });
                }
                view
            })
            .expect("Failed to open Oxide desktop window");
        });
}

/// 无界面模式的输出。
///
/// GUI 子系统进程没有控制台，`println!` 写失败会直接 panic，所以这里忽略写失败，
/// 并额外把内容追加到 `%TEMP%\oxide-cli.log`——自动化脚本可以直接读文件。
fn cli_out(line: &str) {
    use std::io::Write as _;
    let mut out = std::io::stdout();
    let _ = out.write_all(line.as_bytes());
    let _ = out.write_all(b"\n");
    let _ = out.flush();
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(std::env::temp_dir().join("oxide-cli.log"))
    {
        let _ = writeln!(f, "{line}");
    }
}

/// 解析启动参数里的目标路径。
///
/// - `--folder <dir>`（资源管理器"作为工作区打开"）：强制按目录处理；
/// - 直接给一个路径：目录按工作区打开，文件按文档打开。
fn cli_target() -> Option<(String, bool)> {
    let mut args = std::env::args().skip(1).peekable();
    let mut force_folder = false;
    while let Some(arg) = args.next() {
        if arg == "--folder" || arg == "-d" {
            force_folder = true;
            continue;
        }
        if arg.starts_with('-') {
            continue;
        }
        let path = std::path::PathBuf::from(&arg);
        let is_dir = path.is_dir();
        return Some((arg, force_folder || is_dir));
    }
    None
}

/// 解析 `--pty-test "<命令>"`。
fn pty_test_arg() -> Option<String> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--pty-test" {
            return args.next();
        }
        if let Some(rest) = arg.strip_prefix("--pty-test=") {
            return Some(rest.to_string());
        }
    }
    None
}

/// 起一个真实 ConPTY，跑一条命令，把字节喂给终端屏幕再打印出来。
///
/// 之所以需要这个入口：GUI 里的终端状态无法在自动化环境中断言，
/// 而 PTY 是否真的连通、VS 序列是否被正确解析，都必须有可观测证据。
fn pty_self_test(cmd: &str) {
    use std::io::Read as _;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    let (program, args) = oxide_terminal::pty::default_shell();
    let cwd = std::env::current_dir().unwrap_or_else(|_| ".".into());
    let mut pty = match oxide_terminal::pty::Pty::spawn(&program, &args, &cwd, 100, 24) {
        Ok(pty) => pty,
        Err(err) => {
            cli_out(&format!("[pty-test] 启动失败: {err}"));
            return;
        }
    };
    let mut reader = match pty.clone_reader() {
        Ok(reader) => reader,
        Err(err) => {
            cli_out(&format!("[pty-test] 复制读端失败: {err}"));
            return;
        }
    };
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

    // 等提示符真的出现再写命令，否则 conhost 可能把输入丢掉。
    for _ in 0..60 {
        std::thread::sleep(Duration::from_millis(100));
        if sink.lock().map(|g| !g.is_empty()).unwrap_or(false) {
            break;
        }
    }
    std::thread::sleep(Duration::from_millis(300));
    let line = format!("{cmd}\r");
    let _ = pty.write(line.as_bytes());
    std::thread::sleep(Duration::from_millis(1200));

    let bytes = sink.lock().map(|g| g.clone()).unwrap_or_default();
    let mut state = oxide_terminal::TerminalState::new(100, 24);
    state.feed(&bytes);
    cli_out(&format!(
        "[pty-test] bytes={} exit={:?}",
        bytes.len(),
        pty.try_wait()
    ));
    cli_out(&state.screen.all_text());
}

/// 无界面跑一遍更新检查：当前版本 → 最新 tag → 是否更新 → 挑哪个包。
///
/// 网络不通时也会把原因打出来，省得靠"设置页那句话"猜。
fn update_self_test() {
    let settings_path = app::default_settings_path();
    let mut settings = oxide_core::EditorSettings::default();
    let _ = oxide_core::settings_io::load_from(&settings_path, &mut settings);
    let config = oxide_update::Config {
        api_base: settings.update_api.clone(),
        mirror: settings.update_mirror.clone(),
    };
    cli_out(&format!(
        "[update-test] 当前 v{} · API {} · 镜像 {}",
        env!("CARGO_PKG_VERSION"),
        config.api_base,
        if config.mirror.is_empty() {
            "（直连）"
        } else {
            &config.mirror
        }
    ));
    match oxide_update::latest(&config) {
        Ok(release) => {
            cli_out(&format!(
                "[update-test] 最新 {} · 是否更新 {}",
                release.tag_name,
                oxide_update::is_newer(env!("CARGO_PKG_VERSION"), &release.tag_name)
            ));
            match oxide_update::asset_for_current_platform(&release) {
                Some(asset) => cli_out(&format!(
                    "[update-test] 选中资产 {}（{} KB）",
                    asset.name,
                    asset.size / 1024
                )),
                None => cli_out("[update-test] 最新版本里没有当前平台的包"),
            }
        }
        Err(err) => cli_out(&format!("[update-test] 检查失败: {err}")),
    }
}

/// 无界面执行一次更新（`--apply-update`）。
///
/// 复用 GUI 里的同一套函数：`latest` → 挑资产 → `download` → `extract_binary` →
/// `replace_current_exe`（把自己改名成 `.old` 再拷新的）。唯一不做的是自动重启，
/// 因为命令行场景下调用方往往就是脚本，由它决定什么时候再启动。
fn apply_update_cli() {
    let settings_path = app::default_settings_path();
    let mut settings = oxide_core::EditorSettings::default();
    let _ = oxide_core::settings_io::load_from(&settings_path, &mut settings);
    let config = oxide_update::Config {
        api_base: settings.update_api.clone(),
        mirror: settings.update_mirror.clone(),
    };
    let current = env!("CARGO_PKG_VERSION");
    cli_out(&format!("[apply-update] 当前 v{current}"));

    let release = match oxide_update::latest(&config) {
        Ok(release) => release,
        Err(err) => {
            cli_out(&format!("[apply-update] 检查失败: {err}"));
            return;
        }
    };
    if !oxide_update::is_newer(current, &release.tag_name) {
        cli_out(&format!(
            "[apply-update] 已是最新（{}），无需更新",
            release.tag_name
        ));
        return;
    }
    let Some(asset) = oxide_update::asset_for_current_platform(&release) else {
        cli_out(&format!(
            "[apply-update] {} 没有当前平台的包",
            release.tag_name
        ));
        return;
    };
    cli_out(&format!(
        "[apply-update] 下载 {}（{} KB）",
        asset.name,
        asset.size / 1024
    ));

    let dir = oxide_update::pending_dir();
    let zip = dir.join("package.zip");
    if let Err(err) = oxide_update::download(&config, asset, &zip) {
        cli_out(&format!("[apply-update] 下载失败: {err}"));
        return;
    }
    let new_name = if cfg!(windows) {
        "oxide.new.exe"
    } else {
        "oxide.new"
    };
    let extracted = match oxide_update::extract_binary(&zip, &dir.join(new_name)) {
        Ok(path) => path,
        Err(err) => {
            cli_out(&format!("[apply-update] 解包失败: {err}"));
            return;
        }
    };
    match oxide_update::replace_current_exe(&extracted) {
        Ok(path) => cli_out(&format!(
            "[apply-update] 已替换为 {}：下次启动即为新版本",
            path.display()
        )),
        Err(err) => {
            // 被占用时和 GUI 走同一条兜底：暂存起来，下次启动先换文件
            match oxide_update::stage_pending(&extracted, &release.tag_name) {
                Ok(_) => cli_out(&format!(
                    "[apply-update] 当场替换失败（{err}），已暂存 {}：下次启动会自动安装",
                    release.tag_name
                )),
                Err(stage_err) => cli_out(&format!(
                    "[apply-update] 替换失败: {err}（暂存也失败: {stage_err}）"
                )),
            }
        }
    }
}

/// 无界面打印右键菜单注册状态：是否注册、指向哪条命令、指向的是不是当前 exe。
fn shell_self_test() {
    let registered = shell_integration::is_registered();
    let command = shell_integration::registered_command();
    let current = shell_integration::points_to_current_exe();
    cli_out(&format!("[shell-test] 已注册: {registered}"));
    cli_out(&format!(
        "[shell-test] 已注册命令: {}",
        command.unwrap_or_else(|| "（无）".to_string())
    ));
    cli_out(&format!(
        "[shell-test] 指向当前程序: {current}（当前 {}）",
        std::env::current_exe()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| "未知".to_string())
    ));
}

/// 解析 `--syntax-test "<文件路径>"`。
fn syntax_test_arg() -> Option<String> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--syntax-test" {
            return args.next();
        }
        if let Some(rest) = arg.strip_prefix("--syntax-test=") {
            return Some(rest.to_string());
        }
    }
    None
}

/// 无界面检查高亮：读文件 → 按扩展名定语言 → 打印前 12 行的 token 与颜色分类。
///
/// 渲染层看不到"到底用了 tree-sitter 还是行内分词器"，这个入口把结论摊开。
fn syntax_self_test(path: &str) {
    let path = std::path::Path::new(path);
    let Ok(content) = std::fs::read_to_string(path) else {
        cli_out(&format!("[syntax-test] 读不到 {}", path.display()));
        return;
    };
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let language = oxide_core::LanguageId::from_extension(&name);
    let engine = if oxide_syntax::supports_tree_sitter(language) {
        "tree-sitter"
    } else {
        "line-lexer"
    };
    cli_out(&format!(
        "[syntax-test] {name} · 语言 {:?} · 引擎 {engine} · {} 字节",
        language,
        content.len()
    ));
    let lines = oxide_syntax::highlight_document(language, &content);
    match lines {
        Some(lines) => {
            for (i, toks) in lines.iter().take(12).enumerate() {
                let kinds: Vec<String> = toks
                    .iter()
                    .filter(|t| !t.text.trim().is_empty())
                    .map(|t| format!("{:?}:{:?}", t.text, t.kind))
                    .collect();
                cli_out(&format!("  {:>3} | {}", i + 1, kinds.join(" ")));
            }
        }
        None => cli_out("[syntax-test] 该语言没有语法包，渲染时会退回行内分词器"),
    }
}

/// 解析 `--plugin-test "<插件id>/<命令id>"`。
fn plugin_test_arg() -> Option<String> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--plugin-test" {
            return Some(args.next().unwrap_or_default());
        }
        if let Some(rest) = arg.strip_prefix("--plugin-test=") {
            return Some(rest.to_string());
        }
    }
    None
}

/// 无界面跑一遍插件系统：列插件、激活状态，必要时执行一条命令。
///
/// GUI 里点命令面板没法自动断言，这个入口把"扫目录 → 激活脚本 → 执行 → 产出操作"
/// 整条链路摊到 stdout，改插件或改沙箱后可以直接跑一遍。
fn plugin_self_test(target: &str) {
    let root = app::plugins_root(&app::default_settings_path());
    let host = oxide_plugin::PluginHost::open(&root, root.join("plugins-state.json"));
    cli_out(&format!(
        "[plugin-test] 目录 {} · 发现 {} 个插件 · 启用 {} 个",
        root.display(),
        host.plugins().len(),
        host.active_count()
    ));
    for plugin in host.plugins() {
        cli_out(&format!(
            "  - {} [{}] v{} · {} 个命令{}",
            plugin.manifest.id,
            plugin.state.label(),
            plugin.manifest.version,
            plugin.commands.len(),
            plugin
                .error
                .as_deref()
                .map(|e| format!(" · 错误: {e}"))
                .unwrap_or_default()
        ));
        for cmd in &plugin.commands {
            cli_out(&format!("      * {}  {}", cmd.id, cmd.title));
        }
    }

    let target = target.trim();
    if target.is_empty() {
        return;
    }
    let (plugin_id, command_id) = target.split_once('/').unwrap_or((target, ""));
    if command_id.is_empty() {
        cli_out("[plugin-test] 目标格式应为 <插件id>/<命令id>");
        return;
    }
    let snapshot = oxide_plugin::EditorSnapshot {
        path: "sample.txt".into(),
        language: "PlainText".into(),
        selection: "hello world".into(),
        document: "hello world".into(),
    };
    match host.run(plugin_id, command_id, &snapshot) {
        Ok(outcome) => {
            cli_out(&format!(
                "[plugin-test] {plugin_id}/{command_id} ok · 操作 {} 条",
                outcome.ops.len()
            ));
            for log in &outcome.logs {
                cli_out(&format!("  log: {log}"));
            }
            for note in &outcome.notes {
                cli_out(&format!("  notify: {note}"));
            }
            for op in &outcome.ops {
                cli_out(&format!("  op: {op:?}"));
            }
        }
        Err(err) => cli_out(&format!(
            "[plugin-test] {plugin_id}/{command_id} 失败: {err}"
        )),
    }
}

/// 解析 `--self-type "<文本>"`（自动化验证按键链路用）。
fn self_type_arg() -> Option<String> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--self-type" {
            return args.next();
        }
        if let Some(rest) = arg.strip_prefix("--self-type=") {
            return Some(rest.to_string());
        }
    }
    None
}

/// 解析 `--run "<命令>"`（仅用于自动化验证与排障）。
fn run_arg() -> Option<String> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--run" {
            return args.next();
        }
        if let Some(rest) = arg.strip_prefix("--run=") {
            return Some(rest.to_string());
        }
    }
    None
}
