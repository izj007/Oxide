//! 无边框窗口的边角缩放。
//!
//! 自绘标题栏后，Windows 只保留了顶边一条 1px 的缩放命中（后端自己的 WM_NCCALCSIZE
//! 处理），左右/下边几乎点不中。GPUI 的 `start_window_resize` 在 Windows 后端是空实现，
//! 所以这里直接给窗口发 `WM_SYSCOMMAND / SC_SIZE`，让系统进入它自己的缩放循环——
//! 行为、光标、贴边吸附全部由系统负责，比自己算 SetWindowPos 可靠得多。

/// 可缩放的边。
#[derive(Clone, Copy, Debug)]
pub enum Edge {
    Top,
    Bottom,
    Left,
    Right,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[cfg(windows)]
mod imp {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetActiveWindow() -> isize;
        fn PostMessageW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> i32;
    }

    const WM_SYSCOMMAND: u32 = 0x0112;
    const SC_SIZE: usize = 0xF000;

    pub fn start_resize() -> bool {
        unsafe {
            let hwnd = GetActiveWindow();
            if hwnd == 0 {
                return false;
            }
            PostMessageW(hwnd, WM_SYSCOMMAND, SC_SIZE, 0) != 0
        }
    }
}

/// 让系统接手缩放（用户此刻正把鼠标按在窗口边缘上，方向由光标位置决定）。
///
/// 返回 `false` 表示当前平台不支持，调用方可以退回其它处理方式。
pub fn start_system_resize(_edge: Edge) -> bool {
    #[cfg(windows)]
    {
        imp::start_resize()
    }
    #[cfg(not(windows))]
    {
        false
    }
}
