//! 终端内核：VT 解析 + 自建 Screen 网格 + Windows ConPTY 后端。

pub mod pty;
pub mod screen;

pub use screen::{Attr, Cell, Color, Cursor, DEFAULT_SCROLLBACK, Screen};

/// Screen + 解析器。`vte::Parser` 必须跨读取块保留，
/// 否则被拆成两段的 UTF-8 字符或 CSI 序列会解析错。
pub struct TerminalState {
    pub screen: Screen,
    parser: vte::Parser,
}

impl TerminalState {
    pub fn new(cols: usize, rows: usize) -> Self {
        Self {
            screen: Screen::new(cols, rows),
            parser: vte::Parser::new(),
        }
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        self.screen.feed(&mut self.parser, bytes);
    }

    pub fn resize(&mut self, cols: usize, rows: usize) {
        self.screen.resize(cols, rows);
    }
}
