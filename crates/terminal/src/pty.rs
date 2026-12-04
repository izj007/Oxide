//! Windows ConPTY 后端。
//!
//! 与"每条命令起一个进程"不同，这里启动一个常驻 shell，并把它的输入/输出
//! 接到伪控制台。前台程序（vim / top / ssh / cargo watch）看到的仍然是
//! 一台真正的终端，所以 Ctrl+C、全屏重绘、交互式确认都能正常工作。

/// 默认 shell。ConPTY 会打开虚拟终端处理，PowerShell 因此输出 VT 序列。
///
/// `OXIDE_SHELL` 可整体覆盖（排障用，例如换成 `cmd.exe` 判断
/// 问题出在 ConPTY 还是某个 shell 的启动初始化）。
#[cfg(windows)]
pub fn default_shell() -> (String, Vec<String>) {
    if let Some(custom) = std::env::var_os("OXIDE_SHELL") {
        return (custom.to_string_lossy().into_owned(), Vec::new());
    }
    // `-NoExit -Command` 把控制台代码页切成 UTF-8 后继续留在交互模式；
    // 不切的话中文路径会按 GBK 输出，我们的屏幕按 UTF-8 解码就成了乱码。
    // 参数里刻意不留空格，避免再走一轮命令行引号转义。
    (
        "powershell.exe".to_string(),
        vec![
            "-NoLogo".to_string(),
            "-NoProfile".to_string(),
            "-NoExit".to_string(),
            "-Command".to_string(),
            "[Console]::OutputEncoding=[Text.Encoding]::UTF8;$OutputEncoding=[Text.Encoding]::UTF8"
                .to_string(),
        ],
    )
}

#[cfg(not(windows))]
pub fn default_shell() -> (String, Vec<String>) {
    ("/bin/sh".to_string(), Vec::new())
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use std::fs::File;
    use std::io::{self, Write};
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle};
    use std::path::Path;
    use std::ptr;

    use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows::Win32::Security::SECURITY_ATTRIBUTES;
    use windows::Win32::Storage::FileSystem::{ReadFile, WriteFile};
    use windows::Win32::System::Console::{
        COORD, ClosePseudoConsole, CreatePseudoConsole, HPCON, ResizePseudoConsole,
    };
    use windows::Win32::System::Pipes::CreatePipe;
    use windows::Win32::System::Threading::{
        CreateProcessW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT,
        GetExitCodeProcess, InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
        PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, PROCESS_INFORMATION, STARTF_USESTDHANDLES,
        STARTUPINFOEXW, TerminateProcess, UpdateProcThreadAttribute,
    };
    use windows::core::{BOOL, PCWSTR, PWSTR};

    /// 一个运行中的伪终端会话。
    ///
    /// `output` 供后台读取线程独占，`input` 供 UI 线程写命令；二者是管道两端，
    /// 可以并发使用。句柄的关闭由 `Drop` 统一负责。
    pub struct Pty {
        input: File,
        output: File,
        // 存成整数而非 windows 的指针包装，让 Pty 天然 Send + Sync，
        // 可以被 Arc<Mutex<_>> 安全地交给读取线程和 UI 线程。
        hpcon: isize,
        // ConPTY 侧的两个句柄：实测不能提前关闭，否则输入通道不再转发。
        conpty_in: isize,
        conpty_out: isize,
        process: isize,
        process_exited: bool,
    }

    impl Pty {
        /// 启动 shell 并连接到 ConPTY。`cols`/`rows` 是初始网格尺寸。
        pub fn spawn(
            program: &str,
            args: &[String],
            cwd: &Path,
            cols: usize,
            rows: usize,
        ) -> io::Result<Self> {
            unsafe {
                let sa = SECURITY_ATTRIBUTES {
                    nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                    lpSecurityDescriptor: ptr::null_mut(),
                    bInheritHandle: BOOL(0),
                };
                let sa_ptr: *const SECURITY_ATTRIBUTES = &raw const sa;

                let mut in_read = HANDLE::default();
                let mut in_write = HANDLE::default();
                let mut out_read = HANDLE::default();
                let mut out_write = HANDLE::default();
                CreatePipe(&mut in_read, &mut in_write, Some(sa_ptr), 0)
                    .map_err(io::Error::other)?;
                CreatePipe(&mut out_read, &mut out_write, Some(sa_ptr), 0)
                    .map_err(io::Error::other)?;

                let size = COORD {
                    X: cols.clamp(1, i16::MAX as usize) as i16,
                    Y: rows.clamp(1, i16::MAX as usize) as i16,
                };
                let hpcon =
                    CreatePseudoConsole(size, in_read, out_write, 0).map_err(io::Error::other)?;

                // 进程属性列表：把 HPCON 传给 CreateProcessW。
                let mut attr_size = 0usize;
                // 第一次调用只用来取所需字节数（返回 ERROR_INSUFFICIENT_BUFFER）。
                let _ = InitializeProcThreadAttributeList(None, 1, None, &mut attr_size);
                let words = attr_size.div_ceil(std::mem::size_of::<usize>()).max(1);
                let mut attr_buffer = vec![0usize; words];
                let list = LPPROC_THREAD_ATTRIBUTE_LIST(attr_buffer.as_mut_ptr().cast());
                InitializeProcThreadAttributeList(Some(list), 1, None, &mut attr_size)
                    .map_err(io::Error::other)?;
                let updated = UpdateProcThreadAttribute(
                    list,
                    0,
                    PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
                    // 注意：PSEUDOCONSOLE 属性要求 lpValue 直接是 HPCON 的值，
                    // 不是指向 HPCON 变量的指针（与 Microsoft 官方 EchoCon 样例一致）。
                    Some(hpcon.0 as *const c_void),
                    std::mem::size_of::<HPCON>(),
                    None,
                    None,
                );
                if let Err(err) = updated {
                    DeleteProcThreadAttributeList(list);
                    ClosePseudoConsole(hpcon);
                    for h in [in_read, in_write, out_read, out_write] {
                        let _ = CloseHandle(h);
                    }
                    return Err(io::Error::other(err));
                }

                let mut command_line = quote_argument(program);
                for arg in args {
                    command_line.push(' ');
                    command_line.push_str(&quote_argument(arg));
                }
                let mut cmd_wide: Vec<u16> = command_line.encode_utf16().chain(Some(0)).collect();
                let cwd_wide: Vec<u16> = cwd.as_os_str().encode_wide().chain(Some(0)).collect();

                let mut startup = STARTUPINFOEXW::default();
                startup.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
                // 显式把标准句柄置为无效：否则子进程会继承宿主进程的 stdin，
                // 于是 shell 从宿主管道读输入，而 ConPTY 输入管道里的按键永远送不进去。
                startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
                startup.StartupInfo.hStdInput = INVALID_HANDLE_VALUE;
                startup.StartupInfo.hStdOutput = INVALID_HANDLE_VALUE;
                startup.StartupInfo.hStdError = INVALID_HANDLE_VALUE;
                startup.lpAttributeList = list;
                let mut info = PROCESS_INFORMATION::default();
                let created = CreateProcessW(
                    None,
                    Some(PWSTR(cmd_wide.as_mut_ptr())),
                    None,
                    None,
                    false,
                    EXTENDED_STARTUPINFO_PRESENT,
                    None,
                    PCWSTR(cwd_wide.as_ptr()),
                    &startup.StartupInfo,
                    &mut info,
                );
                DeleteProcThreadAttributeList(list);
                if let Err(err) = created {
                    ClosePseudoConsole(hpcon);
                    for h in [in_read, in_write, out_read, out_write] {
                        let _ = CloseHandle(h);
                    }
                    return Err(io::Error::other(err));
                }
                let _ = CloseHandle(info.hThread);

                Ok(Self {
                    input: File::from_raw_handle(in_write.0 as *mut c_void),
                    output: File::from_raw_handle(out_read.0 as *mut c_void),
                    hpcon: hpcon.0,
                    conpty_in: in_read.0 as isize,
                    conpty_out: out_write.0 as isize,
                    process: info.hProcess.0 as isize,
                    process_exited: false,
                })
            }
        }

        /// 写字节到终端输入（UTF-8；PowerShell / ConPTY 按 UTF-8 解释）。
        pub fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
            if bytes.is_empty() {
                return Ok(());
            }
            unsafe {
                let mut written = 0u32;
                WriteFile(
                    HANDLE(self.input.as_raw_handle() as *mut c_void),
                    Some(bytes),
                    Some(&mut written),
                    None,
                )
                .map_err(io::Error::other)?;
            }
            self.input.flush()
        }

        /// 复制读端句柄给后台线程。这样读取时不必锁住整个 Pty，
        /// UI 线程仍能随时写输入（例如 Ctrl+C 中断前台程序）。
        pub fn clone_reader(&self) -> io::Result<std::fs::File> {
            self.output.try_clone()
        }

        /// 读一段输出；没有数据时阻塞，放在专用线程里调用。
        pub fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            unsafe {
                let mut read = 0u32;
                ReadFile(
                    HANDLE(self.output.as_raw_handle() as *mut c_void),
                    Some(buf),
                    Some(&mut read),
                    None,
                )
                .map_err(io::Error::other)?;
                Ok(read as usize)
            }
        }

        pub fn resize(&self, cols: usize, rows: usize) -> io::Result<()> {
            if cols == 0 || rows == 0 {
                return Ok(());
            }
            unsafe {
                ResizePseudoConsole(
                    HPCON(self.hpcon),
                    COORD {
                        X: cols.clamp(1, i16::MAX as usize) as i16,
                        Y: rows.clamp(1, i16::MAX as usize) as i16,
                    },
                )
                .map_err(io::Error::other)
            }
        }

        /// 发送控制键。ConPTY 会把 0x03 转成前台进程的 Ctrl+C 信号。
        pub fn send_control(&mut self, byte: u8) -> io::Result<()> {
            self.write(&[byte])
        }

        /// 非阻塞地查询 shell 是否已退出。
        pub fn try_wait(&mut self) -> Option<i32> {
            if self.process_exited {
                return Some(0);
            }
            unsafe {
                let mut code = 0u32;
                if GetExitCodeProcess(HANDLE(self.process as *mut c_void), &mut code).is_ok()
                    && code != 259
                {
                    self.process_exited = true;
                    return Some(code as i32);
                }
            }
            None
        }
    }

    impl Drop for Pty {
        fn drop(&mut self) {
            unsafe {
                let _ = TerminateProcess(HANDLE(self.process as *mut c_void), 1);
                let _ = CloseHandle(HANDLE(self.process as *mut c_void));
                ClosePseudoConsole(HPCON(self.hpcon));
                let _ = CloseHandle(HANDLE(self.conpty_in as *mut c_void));
                let _ = CloseHandle(HANDLE(self.conpty_out as *mut c_void));
            }
            // input / output 两个 File 由标准库关闭。
        }
    }

    fn quote_argument(arg: &str) -> String {
        if !arg.is_empty() && !arg.chars().any(|c| c.is_whitespace() || c == '"') {
            return arg.to_string();
        }
        let mut out = String::from("\"");
        for ch in arg.chars() {
            match ch {
                '"' => out.push_str("\\\""),
                _ => out.push(ch),
            }
        }
        out.push('"');
        out
    }
}

#[cfg(windows)]
pub use win::Pty;

#[cfg(not(windows))]
pub struct Pty;

#[cfg(not(windows))]
impl Pty {
    pub fn spawn(
        _program: &str,
        _args: &[String],
        _cwd: &std::path::Path,
        _cols: usize,
        _rows: usize,
    ) -> std::io::Result<Self> {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "ConPTY 仅支持 Windows",
        ))
    }

    pub fn write(&mut self, _bytes: &[u8]) -> std::io::Result<()> {
        Err(std::io::Error::other("PTY 未启动"))
    }

    pub fn clone_reader(&self) -> std::io::Result<std::fs::File> {
        Err(std::io::Error::other("PTY 未启动"))
    }

    pub fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
        Ok(0)
    }

    pub fn resize(&self, _cols: usize, _rows: usize) -> std::io::Result<()> {
        Ok(())
    }

    pub fn send_control(&mut self, _byte: u8) -> std::io::Result<()> {
        Ok(())
    }

    pub fn try_wait(&mut self) -> Option<i32> {
        None
    }
}
