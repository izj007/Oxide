//! 自建 VT 屏幕缓冲区。
//!
//! `vte` 只负责把字节流拆成语义事件（打印字符、CSI、OSC……），真正的
//! 网格状态在这里维护：单元格、SGR 属性、光标、滚动区、回滚、备用屏幕。
//! 这样 ConPTY 吐出来的光标定位 / 重绘序列才能正确落到网格上，
//! `vim` / `top` 这类全屏程序才不会被渲染成一堆乱七八糟的文本行。

use unicode_width::UnicodeWidthChar;
use vte::{Params, Perform};

/// 默认最多保留的回滚行数。
pub const DEFAULT_SCROLLBACK: usize = 5000;

/// SGR 颜色：默认色、ANSI 256 色索引、真彩色。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Color {
    #[default]
    Default,
    Indexed(u8),
    Rgb(u8, u8, u8),
}

/// 一个单元格的显示属性（SGR 子集）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Attr {
    pub fg: Color,
    pub bg: Color,
    pub bold: bool,
    pub dim: bool,
    pub italic: bool,
    pub underline: bool,
    pub blink: bool,
    pub reverse: bool,
    pub hidden: bool,
    pub strike: bool,
}

/// 网格中的一格。宽字符（CJK）占两格：首格 `wide=true`，次格 `wide_cont=true`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub attr: Attr,
    pub wide: bool,
    pub wide_cont: bool,
}

impl Cell {
    pub fn blank(attr: Attr) -> Self {
        Self {
            ch: ' ',
            attr,
            wide: false,
            wide_cont: false,
        }
    }
}

impl Default for Cell {
    fn default() -> Self {
        Self::blank(Attr::default())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub col: usize,
    pub row: usize,
    pub visible: bool,
}

#[derive(Clone, Copy, Debug)]
struct SavedState {
    cursor: Cursor,
    attr: Attr,
    origin_mode: bool,
    wrap_pending: bool,
}

#[derive(Clone, Debug)]
struct AltScreen {
    grid: Vec<Vec<Cell>>,
    cursor: Cursor,
    saved: Option<SavedState>,
    scrollback: Vec<Vec<Cell>>,
}

/// VT 屏幕。外部通过 [`Screen::feed`] 喂入 ConPTY 的原始输出字节。
pub struct Screen {
    pub cols: usize,
    pub rows: usize,
    pub cursor: Cursor,
    pub title: String,
    /// 每次内容变化自增，UI 用它判断是否需要重绘。
    pub revision: u64,

    grid: Vec<Vec<Cell>>,
    scrollback: Vec<Vec<Cell>>,
    max_scrollback: usize,
    saved: Option<SavedState>,
    attr: Attr,
    scroll_top: usize,
    scroll_bottom: usize,
    insert_mode: bool,
    auto_wrap: bool,
    origin_mode: bool,
    wrap_pending: bool,
    application_cursor_keys: bool,
    bracketed_paste: bool,
    alt: Option<AltScreen>,
}

impl Screen {
    pub fn new(cols: usize, rows: usize) -> Self {
        let cols = cols.max(1);
        let rows = rows.max(1);
        Self {
            cols,
            rows,
            cursor: Cursor {
                col: 0,
                row: 0,
                visible: true,
            },
            title: String::new(),
            revision: 0,
            grid: vec![vec![Cell::default(); cols]; rows],
            scrollback: Vec::new(),
            max_scrollback: DEFAULT_SCROLLBACK,
            saved: None,
            attr: Attr::default(),
            scroll_top: 0,
            scroll_bottom: rows - 1,
            insert_mode: false,
            auto_wrap: true,
            origin_mode: false,
            wrap_pending: false,
            application_cursor_keys: false,
            bracketed_paste: false,
            alt: None,
        }
    }

    /// 终端面板尺寸变化时调用。shell 收到 SIGWINCH 后会重绘，这里尽量保留现有内容。
    pub fn resize(&mut self, cols: usize, rows: usize) {
        let cols = cols.max(1);
        let rows = rows.max(1);
        if cols == self.cols && rows == self.rows {
            return;
        }
        self.grid = resize_grid(std::mem::take(&mut self.grid), cols, rows);
        if let Some(alt) = self.alt.as_mut() {
            alt.grid = resize_grid(std::mem::take(&mut alt.grid), cols, rows);
        }
        self.cols = cols;
        self.rows = rows;
        self.scroll_top = self.scroll_top.min(rows - 1);
        self.scroll_bottom = rows - 1;
        self.cursor.col = self.cursor.col.min(cols - 1);
        self.cursor.row = self.cursor.row.min(rows - 1);
        self.wrap_pending = false;
        self.revision = self.revision.wrapping_add(1);
    }

    /// 解析一段 VT 输出。`parser` 由外层持有，保证转义序列跨读取块时状态不丢。
    pub fn feed(&mut self, parser: &mut vte::Parser, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        parser.advance(self, bytes);
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn set_max_scrollback(&mut self, max: usize) {
        self.max_scrollback = max;
        self.trim_scrollback();
    }

    pub fn scrollback_len(&self) -> usize {
        self.scrollback.len()
    }

    pub fn application_cursor_keys(&self) -> bool {
        self.application_cursor_keys
    }

    pub fn bracketed_paste(&self) -> bool {
        self.bracketed_paste
    }

    /// `offset=0` 表示显示最新的网格；`offset>0` 表示向上回滚多少行。
    pub fn visible_rows(&self, offset: usize) -> Vec<&[Cell]> {
        let offset = offset.min(self.scrollback.len());
        let mut rows: Vec<&[Cell]> = Vec::with_capacity(self.rows);
        let from_back = self.scrollback.len() - offset;
        let take = offset.min(self.rows);
        for row in self.scrollback.iter().skip(from_back).take(take) {
            rows.push(&row[..row.len().min(self.cols)]);
        }
        let remaining = self.rows - take;
        for row in self.grid.iter().take(remaining) {
            rows.push(&row[..]);
        }
        rows
    }

    /// 可被选中的总行数：回滚行 + 当前网格行。
    pub fn total_lines(&self) -> usize {
        self.scrollback.len() + self.grid.len()
    }

    /// 按绝对行号取一行（0 是当前保留的最早回滚行）。
    ///
    /// 选区和渲染共用这一套坐标：绝对行号在"网格顶行滚进回滚区"时保持不变，
    /// 所以滚动、新输出都不会让已有选区错位。
    pub fn line_at(&self, abs: usize) -> Option<&[Cell]> {
        if abs < self.scrollback.len() {
            self.scrollback.get(abs).map(|row| row.as_slice())
        } else {
            self.grid
                .get(abs - self.scrollback.len())
                .map(|row| row.as_slice())
        }
    }

    /// 取 `(起始行, 起始列)` 到 `(结束行, 结束列)` 之间的文本，两端都含。
    ///
    /// 行尾空白会被裁掉，行与行之间用 `\n` 连接；调用方不必关心顺序，
    /// 起止点传反了也会自动纠正。列号按网格列算（宽字符占两列，取到中间列时
    /// 只会输出该字符一次）。
    pub fn text_between(&self, a: (usize, usize), b: (usize, usize)) -> String {
        let (start, end) = if a <= b { (a, b) } else { (b, a) };
        let mut out = String::new();
        for line in start.0..=end.0 {
            if line > start.0 {
                out.push('\n');
            }
            let Some(row) = self.line_at(line) else {
                continue;
            };
            let from = if line == start.0 {
                start.1.min(row.len())
            } else {
                0
            };
            let to = if line == end.0 {
                (end.1 + 1).min(row.len())
            } else {
                row.len()
            };
            if to > from {
                out.push_str(&cells_to_text(&row[from..to]));
            }
        }
        out
    }

    /// 纯文本快照，用于测试与自动化冒烟验证。
    pub fn plain_text(&self) -> String {
        let mut out = String::new();
        for row in &self.grid {
            let mut line = String::new();
            for cell in row.iter() {
                if cell.wide_cont {
                    continue;
                }
                if cell.ch != '\0' {
                    line.push(cell.ch);
                }
            }
            out.push_str(line.trim_end());
            out.push('\n');
        }
        out
    }

    /// 整屏可见文本（含回滚），供自动化验证使用。
    pub fn all_text(&self) -> String {
        let mut out = String::new();
        for row in &self.scrollback {
            out.push_str(&cells_to_text(row));
            out.push('\n');
        }
        for row in &self.grid {
            out.push_str(&cells_to_text(row));
            out.push('\n');
        }
        out
    }

    fn trim_scrollback(&mut self) {
        if self.scrollback.len() > self.max_scrollback {
            let drop = self.scrollback.len() - self.max_scrollback;
            self.scrollback.drain(0..drop);
        }
    }

    fn effective_top(&self) -> usize {
        if self.origin_mode { self.scroll_top } else { 0 }
    }

    fn set_cursor(&mut self, col: usize, row: usize) {
        let top = self.effective_top();
        self.cursor.col = col.clamp(0, self.cols - 1);
        self.cursor.row = row.clamp(top, self.scroll_bottom).clamp(0, self.rows - 1);
        self.wrap_pending = false;
        self.skip_wide_cont();
    }

    fn skip_wide_cont(&mut self) {
        if self.cursor.col + 1 < self.cols
            && self.grid[self.cursor.row][self.cursor.col + 1].wide_cont
        {
            self.cursor.col += 1;
        }
    }

    fn clear_span(&mut self, row: usize, col: usize) {
        if col >= self.cols || row >= self.rows {
            return;
        }
        let cell = self.grid[row][col];
        if cell.wide && col + 1 < self.cols {
            self.grid[row][col + 1] = Cell::blank(cell.attr);
        } else if cell.wide_cont && col > 0 {
            self.grid[row][col - 1] = Cell::blank(cell.attr);
        }
    }

    fn put_char(&mut self, ch: char) {
        if self.wrap_pending && self.auto_wrap {
            self.cursor.col = 0;
            self.line_feed();
            self.wrap_pending = false;
        }
        let width = ch.width().unwrap_or(1).max(1);
        if self.cursor.col >= self.cols {
            self.cursor.col = 0;
            self.line_feed();
        }
        let row = self.cursor.row;
        let col = self.cursor.col;
        if width >= 2 && col + 1 >= self.cols {
            self.clear_span(row, col);
            self.grid[row][col] = Cell::blank(self.attr);
            self.cursor.col = self.cols - 1;
            self.wrap_pending = self.auto_wrap;
            return;
        }
        self.clear_span(row, col);
        if width >= 2 {
            self.clear_span(row, col + 1);
        }
        if self.insert_mode {
            for c in (col + width..self.cols).rev() {
                self.grid[row][c] = self.grid[row][c.saturating_sub(width)];
            }
            for c in col..(col + width).min(self.cols) {
                self.grid[row][c] = Cell::blank(self.attr);
            }
        }
        if width >= 2 {
            self.grid[row][col + 1] = Cell {
                ch: '\0',
                attr: self.attr,
                wide: false,
                wide_cont: true,
            };
        }
        self.grid[row][col] = Cell {
            ch,
            attr: self.attr,
            wide: width >= 2,
            wide_cont: false,
        };
        self.cursor.col += width;
        if self.cursor.col >= self.cols {
            self.cursor.col = self.cols - 1;
            self.wrap_pending = self.auto_wrap;
        }
    }

    fn line_feed(&mut self) {
        if self.cursor.row >= self.scroll_bottom {
            self.scroll_up(1);
        } else {
            self.cursor.row += 1;
        }
        self.wrap_pending = false;
    }

    fn reverse_index(&mut self) {
        if self.cursor.row <= self.scroll_top {
            self.scroll_down(1);
        } else {
            self.cursor.row -= 1;
        }
    }

    fn scroll_up(&mut self, count: usize) {
        let count = count.max(1).min(self.rows);
        if self.alt.is_none() {
            for _ in 0..count {
                let line = self.grid[self.scroll_top].clone();
                self.scrollback.push(line);
            }
            self.trim_scrollback();
        }
        for row in self.scroll_top..=self.scroll_bottom {
            let next = row + count;
            if next <= self.scroll_bottom {
                self.grid[row] = std::mem::take(&mut self.grid[next]);
            } else {
                self.grid[row] = vec![Cell::blank(self.attr); self.cols];
            }
        }
    }

    fn scroll_down(&mut self, count: usize) {
        let count = count.max(1).min(self.rows);
        for row in (self.scroll_top..=self.scroll_bottom).rev() {
            let prev = row.checked_sub(count);
            self.grid[row] = match prev {
                Some(p) if p >= self.scroll_top => std::mem::take(&mut self.grid[p]),
                _ => vec![Cell::blank(self.attr); self.cols],
            };
        }
    }

    fn erase_line(&mut self, mode: u16) {
        let row = self.cursor.row;
        let col = self.cursor.col;
        let range = match mode {
            0 => col..self.cols,
            1 => 0..(col + 1).min(self.cols),
            2 => 0..self.cols,
            _ => return,
        };
        for c in range {
            self.clear_span(row, c);
            self.grid[row][c] = Cell::blank(self.attr);
        }
    }

    fn erase_display(&mut self, mode: u16) {
        let row = self.cursor.row;
        match mode {
            0 => {
                self.erase_line(0);
                for r in (row + 1)..self.rows {
                    self.grid[r].fill(Cell::blank(self.attr));
                }
            }
            1 => {
                self.erase_line(1);
                for r in 0..row {
                    self.grid[r].fill(Cell::blank(self.attr));
                }
            }
            2 | 3 => {
                for r in 0..self.rows {
                    self.grid[r].fill(Cell::blank(self.attr));
                }
                if mode == 3 {
                    self.scrollback.clear();
                }
            }
            _ => {}
        }
    }

    fn insert_lines(&mut self, count: usize) {
        let top = self.scroll_top;
        let bottom = self.scroll_bottom;
        for r in (top..=bottom).rev() {
            if r.saturating_sub(count) < top {
                self.grid[r] = vec![Cell::blank(self.attr); self.cols];
            } else {
                self.grid[r] = std::mem::take(&mut self.grid[r - count]);
            }
        }
        self.cursor.col = 0;
    }

    fn delete_lines(&mut self, count: usize) {
        let top = self.scroll_top;
        let bottom = self.scroll_bottom;
        for r in top..=bottom {
            let next = r + count;
            self.grid[r] = if next <= bottom {
                std::mem::take(&mut self.grid[next])
            } else {
                vec![Cell::blank(self.attr); self.cols]
            };
        }
        self.cursor.col = 0;
    }

    fn delete_chars(&mut self, count: usize) {
        let row = self.cursor.row;
        let col = self.cursor.col;
        for c in col..self.cols {
            let next = c + count;
            self.grid[row][c] = if next < self.cols {
                self.grid[row][next]
            } else {
                Cell::blank(self.attr)
            };
        }
    }

    fn erase_chars(&mut self, count: usize) {
        let row = self.cursor.row;
        for c in self.cursor.col..(self.cursor.col + count).min(self.cols) {
            self.clear_span(row, c);
            self.grid[row][c] = Cell::blank(self.attr);
        }
    }

    fn save_cursor(&mut self) {
        self.saved = Some(SavedState {
            cursor: self.cursor,
            attr: self.attr,
            origin_mode: self.origin_mode,
            wrap_pending: self.wrap_pending,
        });
    }

    fn restore_cursor(&mut self) {
        if let Some(saved) = self.saved.take() {
            self.cursor = saved.cursor;
            self.attr = saved.attr;
            self.origin_mode = saved.origin_mode;
            self.wrap_pending = saved.wrap_pending;
        }
    }

    fn reset(&mut self) {
        self.grid = vec![vec![Cell::default(); self.cols]; self.rows];
        self.scrollback.clear();
        self.cursor = Cursor {
            col: 0,
            row: 0,
            visible: true,
        };
        self.attr = Attr::default();
        self.saved = None;
        self.scroll_top = 0;
        self.scroll_bottom = self.rows - 1;
        self.insert_mode = false;
        self.auto_wrap = true;
        self.origin_mode = false;
        self.wrap_pending = false;
        self.application_cursor_keys = false;
        self.bracketed_paste = false;
        self.alt = None;
        self.title.clear();
    }

    fn enter_alt_screen(&mut self) {
        if self.alt.is_some() {
            return;
        }
        self.save_cursor();
        self.alt = Some(AltScreen {
            grid: std::mem::replace(
                &mut self.grid,
                vec![vec![Cell::default(); self.cols]; self.rows],
            ),
            cursor: self.cursor,
            saved: self.saved.take(),
            scrollback: std::mem::take(&mut self.scrollback),
        });
        self.cursor = Cursor {
            col: 0,
            row: 0,
            visible: self.cursor.visible,
        };
        self.scroll_top = 0;
        self.scroll_bottom = self.rows - 1;
    }

    fn leave_alt_screen(&mut self) {
        let Some(alt) = self.alt.take() else { return };
        self.grid = alt.grid;
        self.scrollback = alt.scrollback;
        self.saved = alt.saved;
        self.cursor = alt.cursor;
        self.scroll_top = 0;
        self.scroll_bottom = self.rows - 1;
    }

    fn set_mode(&mut self, private: bool, params: &Params, enable: bool) {
        if private {
            for p in params.iter().flatten().copied() {
                match p {
                    6 => self.origin_mode = enable,
                    7 => self.auto_wrap = enable,
                    25 => self.cursor.visible = enable,
                    1 => self.application_cursor_keys = enable,
                    2004 => self.bracketed_paste = enable,
                    1047 => {
                        if enable {
                            self.enter_alt_screen();
                        } else {
                            self.leave_alt_screen();
                        }
                    }
                    1049 => {
                        if enable {
                            self.enter_alt_screen();
                        } else {
                            self.leave_alt_screen();
                            self.restore_cursor();
                        }
                    }
                    1048 if !enable => self.restore_cursor(),
                    _ => {}
                }
            }
        } else {
            for p in params.iter().flatten().copied() {
                match p {
                    4 => self.insert_mode = enable,
                    _ => {}
                }
            }
        }
    }

    fn apply_sgr(&mut self, params: &Params) {
        if params.is_empty() {
            self.attr = Attr::default();
            return;
        }
        let items: Vec<u16> = params.iter().flatten().copied().collect();
        let mut i = 0;
        while i < items.len() {
            match items[i] {
                0 => self.attr = Attr::default(),
                1 => self.attr.bold = true,
                2 => self.attr.dim = true,
                3 => self.attr.italic = true,
                4 => self.attr.underline = true,
                5 | 6 => self.attr.blink = true,
                7 => self.attr.reverse = true,
                8 => self.attr.hidden = true,
                9 => self.attr.strike = true,
                21 | 22 => {
                    self.attr.bold = false;
                    self.attr.dim = false;
                }
                23 => self.attr.italic = false,
                24 => self.attr.underline = false,
                25 => self.attr.blink = false,
                27 => self.attr.reverse = false,
                28 => self.attr.hidden = false,
                29 => self.attr.strike = false,
                30..=37 => self.attr.fg = Color::Indexed((items[i] - 30) as u8),
                38 => {
                    if let Some((color, used)) = parse_extended_color(&items, i + 1) {
                        self.attr.fg = color;
                        i += used;
                    }
                }
                39 => self.attr.fg = Color::Default,
                40..=47 => self.attr.bg = Color::Indexed((items[i] - 40) as u8),
                48 => {
                    if let Some((color, used)) = parse_extended_color(&items, i + 1) {
                        self.attr.bg = color;
                        i += used;
                    }
                }
                49 => self.attr.bg = Color::Default,
                90..=97 => self.attr.fg = Color::Indexed((items[i] - 90 + 8) as u8),
                100..=107 => self.attr.bg = Color::Indexed((items[i] - 100 + 8) as u8),
                _ => {}
            }
            i += 1;
        }
    }
}

fn parse_extended_color(items: &[u16], start: usize) -> Option<(Color, usize)> {
    match items.get(start).copied()? {
        5 => Some((
            Color::Indexed(u8::try_from(items.get(start + 1).copied()?).ok()?),
            2,
        )),
        2 => {
            let r = u8::try_from(items.get(start + 1).copied()?).ok()?;
            let g = u8::try_from(items.get(start + 2).copied()?).ok()?;
            let b = u8::try_from(items.get(start + 3).copied()?).ok()?;
            Some((Color::Rgb(r, g, b), 4))
        }
        _ => None,
    }
}

fn resize_grid(mut old: Vec<Vec<Cell>>, cols: usize, rows: usize) -> Vec<Vec<Cell>> {
    let mut new = vec![vec![Cell::default(); cols]; rows];
    for (r, row) in old.iter_mut().enumerate().take(rows) {
        let n = row.len().min(cols);
        new[r][..n].copy_from_slice(&row[..n]);
        // 宽字符被裁掉一半时，另一半也要清掉
        if n > 0 && new[r][n - 1].wide {
            new[r][n - 1] = Cell::blank(new[r][n - 1].attr);
        }
    }
    new
}

fn cells_to_text(row: &[Cell]) -> String {
    let mut line = String::new();
    for cell in row {
        if cell.wide_cont {
            continue;
        }
        if cell.ch != '\0' {
            line.push(cell.ch);
        }
    }
    line.trim_end().to_string()
}

fn param(params: &Params, index: usize, default: u16) -> u16 {
    params
        .iter()
        .nth(index)
        .and_then(|p| p.first().copied())
        .unwrap_or(default)
}

fn param_nonzero(params: &Params, index: usize, default: u16) -> u16 {
    let value = param(params, index, default);
    if value == 0 { default } else { value }
}

impl Perform for Screen {
    fn print(&mut self, ch: char) {
        self.put_char(ch);
    }

    fn execute(&mut self, byte: u8) {
        match byte {
            b'\r' => {
                self.cursor.col = 0;
                self.wrap_pending = false;
            }
            b'\n' | 0x0b | 0x0c => self.line_feed(),
            b'\x08' => {
                self.wrap_pending = false;
                if self.cursor.col > 0 {
                    self.cursor.col -= 1;
                    while self.cursor.col > 0
                        && self.grid[self.cursor.row][self.cursor.col].wide_cont
                    {
                        self.cursor.col -= 1;
                    }
                }
            }
            b'\t' => {
                let next = (self.cursor.col / 8 + 1) * 8;
                self.cursor.col = next.min(self.cols - 1);
                self.wrap_pending = false;
            }
            b'\x07' => {}     // bell
            0x0e | 0x0f => {} // charset shift，ConPTY 用不到
            _ => {}
        }
    }

    fn csi_dispatch(&mut self, params: &Params, intermediates: &[u8], _ignore: bool, action: char) {
        if intermediates.first() == Some(&b'?') && action == 'h' {
            self.set_mode(true, params, true);
            return;
        }
        if intermediates.first() == Some(&b'?') && action == 'l' {
            self.set_mode(true, params, false);
            return;
        }
        let p0 = param_nonzero(params, 0, 1);
        let p1 = param_nonzero(params, 1, 1);
        let n = p0 as usize;
        match action {
            'A' => {
                let row = self.cursor.row.saturating_sub(n);
                self.set_cursor(self.cursor.col, row);
            }
            'B' => {
                let row = (self.cursor.row + n).min(self.rows - 1);
                self.set_cursor(self.cursor.col, row);
            }
            'C' => self.set_cursor((self.cursor.col + n).min(self.cols - 1), self.cursor.row),
            'D' => self.set_cursor(self.cursor.col.saturating_sub(n), self.cursor.row),
            'E' => self.set_cursor(0, (self.cursor.row + n).min(self.rows - 1)),
            'F' => self.set_cursor(0, self.cursor.row.saturating_sub(n)),
            'G' | '`' => self.set_cursor(n.saturating_sub(1), self.cursor.row),
            'H' | 'f' => {
                let row = p0.saturating_sub(1) as usize;
                let col = p1.saturating_sub(1) as usize;
                self.set_cursor(col, row);
            }
            'd' => {
                let row = n.saturating_sub(1);
                self.set_cursor(self.cursor.col, row);
            }
            'J' => self.erase_display(param(params, 0, 0)),
            'K' => self.erase_line(param(params, 0, 0)),
            'L' => self.insert_lines(n.min(self.rows)),
            'M' => self.delete_lines(n.min(self.rows)),
            'P' => self.delete_chars(n.min(self.cols)),
            'X' => self.erase_chars(n.min(self.cols)),
            '@' => {
                let row = self.cursor.row;
                let col = self.cursor.col;
                for c in (col + n..self.cols).rev() {
                    self.grid[row][c] = self.grid[row][c.saturating_sub(n)];
                }
                for c in col..(col + n).min(self.cols) {
                    self.grid[row][c] = Cell::blank(self.attr);
                }
            }
            'S' => {
                let top = self.scroll_top;
                let bottom = self.scroll_bottom;
                let saved = (top, bottom);
                self.scroll_top = top;
                self.scroll_bottom = bottom;
                self.scroll_up(n);
                let _ = saved;
            }
            'T' => self.scroll_down(n),
            'm' => self.apply_sgr(params),
            'r' => {
                let top = n.saturating_sub(1).min(self.rows - 1);
                let bottom = (p1 as usize).saturating_sub(1).min(self.rows - 1);
                if top < bottom {
                    self.scroll_top = top;
                    self.scroll_bottom = bottom;
                } else {
                    self.scroll_top = 0;
                    self.scroll_bottom = self.rows - 1;
                }
                self.set_cursor(0, 0);
            }
            's' => self.save_cursor(),
            'u' => self.restore_cursor(),
            'h' => self.set_mode(false, params, true),
            'l' => self.set_mode(false, params, false),
            _ => {} // DA / DSR / 窗口操作等，对渲染无影响
        }
    }

    fn esc_dispatch(&mut self, intermediates: &[u8], _ignore: bool, byte: u8) {
        match byte {
            b'7' => self.save_cursor(),
            b'8' => self.restore_cursor(),
            b'D' | b'M' => self.reverse_index(),
            b'E' => {
                self.cursor.col = 0;
                self.line_feed();
            }
            b'c' if intermediates.is_empty() => self.reset(),
            _ => {} // charset designate: ESC ( B / ESC ) 0 等
        }
    }

    fn osc_dispatch(&mut self, params: &[&[u8]], _bell_terminated: bool) {
        let Some(command) = params.first().and_then(|c| std::str::from_utf8(c).ok()) else {
            return;
        };
        if matches!(command, "0" | "1" | "2") {
            if let Some(value) = params.get(1) {
                self.title = String::from_utf8_lossy(value).to_string();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(screen: &mut Screen, text: &str) {
        let mut parser = vte::Parser::new();
        screen.feed(&mut parser, text.as_bytes());
    }

    #[test]
    fn prints_and_wraps_at_the_right_edge() {
        let mut s = Screen::new(4, 2);
        feed(&mut s, "abcd");
        assert_eq!(s.cursor.col, 3);
        assert!(s.wrap_pending);
        feed(&mut s, "e");
        assert_eq!(s.cursor.row, 1);
        assert_eq!(s.cursor.col, 1);
        assert_eq!(s.plain_text(), "abcd\ne\n");
    }

    #[test]
    fn carriage_return_overwrites_the_same_line() {
        let mut s = Screen::new(8, 2);
        feed(&mut s, "hello\rHI");
        assert_eq!(s.plain_text(), "HIllo\n\n");
    }

    #[test]
    fn cursor_movement_and_clear_line() {
        let mut s = Screen::new(10, 3);
        feed(&mut s, "abcdef");
        feed(&mut s, "\u{1b}[3G"); // CUP 到第三列
        feed(&mut s, "\u{1b}[K");
        assert_eq!(s.plain_text(), "ab\n\n\n");
        feed(&mut s, "\u{1b}[2;1Hxy");
        assert_eq!(s.plain_text(), "ab\nxy\n\n");
    }

    #[test]
    fn scrollback_keeps_scrolled_off_lines() {
        let mut s = Screen::new(4, 2);
        feed(&mut s, "a\r\nb\r\nc\r\nd\r\ne\r\n");
        assert_eq!(s.scrollback_len(), 4);
        assert_eq!(s.all_text(), "a\nb\nc\nd\ne\n\n");
        let view = s.visible_rows(2);
        assert_eq!(cells_to_text(view[0]), "c");
        assert_eq!(cells_to_text(view[1]), "d");
    }

    #[test]
    fn sgr_attributes_are_stored_per_cell() {
        let mut s = Screen::new(8, 1);
        feed(&mut s, "\u{1b}[1;31m红的\u{1b}[0m白");
        let cell = s.grid[0][0];
        assert!(cell.attr.bold);
        assert_eq!(cell.attr.fg, Color::Indexed(1));
        assert_eq!(cell.ch, '红');
        assert!(!s.grid[0][4].attr.bold);
    }

    #[test]
    fn true_color_and_256_color_are_parsed() {
        let mut s = Screen::new(8, 1);
        feed(&mut s, "\u{1b}[38;5;200mA\u{1b}[48;2;1;2;3mB");
        assert_eq!(s.grid[0][0].attr.fg, Color::Indexed(200));
        assert_eq!(s.grid[0][1].attr.bg, Color::Rgb(1, 2, 3));
    }

    #[test]
    fn alternate_screen_preserves_the_main_grid() {
        let mut s = Screen::new(8, 2);
        feed(&mut s, "main");
        feed(&mut s, "\u{1b}[?1049h\u{1b}[2J\u{1b}[Halt");
        assert_eq!(s.plain_text(), "alt\n\n");
        feed(&mut s, "\u{1b}[?1049l");
        assert_eq!(s.plain_text(), "main\n\n");
    }

    #[test]
    fn insert_delete_and_erase_cells() {
        let mut s = Screen::new(6, 1);
        feed(&mut s, "abcdef");
        feed(&mut s, "\u{1b}[2G\u{1b}[2P"); // 从第二列删 2 个字符
        assert_eq!(cells_to_text(&s.grid[0]), "adef");
        feed(&mut s, "\u{1b}[2G\u{1b}[2@"); // 插回 2 个空格
        assert_eq!(cells_to_text(&s.grid[0]), "a  def");
    }

    #[test]
    fn wide_characters_occupy_two_cells() {
        let mut s = Screen::new(6, 1);
        feed(&mut s, "A中B");
        assert_eq!(s.grid[0][1].ch, '中');
        assert!(s.grid[0][1].wide);
        assert!(s.grid[0][2].wide_cont);
        assert_eq!(s.grid[0][3].ch, 'B');
        assert_eq!(s.plain_text(), "A中B\n");
    }

    #[test]
    fn osc_title_is_captured() {
        let mut s = Screen::new(4, 1);
        feed(&mut s, "\u{1b}]0;我的终端\u{7}");
        assert_eq!(s.title, "我的终端");
    }

    #[test]
    fn scroll_region_and_reverse_index() {
        let mut s = Screen::new(4, 3);
        feed(&mut s, "a\r\nb\r\nc\r\nd");
        feed(&mut s, "\u{1b}[2;3r");
        feed(&mut s, "\u{1b}M"); // Reverse Index，只滚动区域内
        assert_eq!(s.cursor.row, 0);
        assert_eq!(s.plain_text(), "b\n\nc\n");
    }

    #[test]
    fn selection_text_spans_lines_and_handles_reverse_drag() {
        let mut s = Screen::new(10, 4);
        feed(&mut s, "hello\r\nworld!");
        assert_eq!(s.text_between((0, 1), (0, 3)), "ell");
        assert_eq!(s.text_between((1, 4), (0, 0)), "hello\nworld");
        // 起始行只取后半段，结束行只取前半段
        assert_eq!(s.text_between((0, 3), (1, 0)), "lo\nw");
        // 行尾空白不进选区
        assert_eq!(s.text_between((0, 0), (0, 9)), "hello");
    }

    #[test]
    fn selection_uses_absolute_lines_across_scrollback() {
        let mut s = Screen::new(4, 2);
        feed(&mut s, "a\r\nb\r\nc");
        assert_eq!(s.total_lines(), s.scrollback_len() + 2);
        let last = s.total_lines() - 1;
        assert_eq!(s.line_at(last).map(cells_to_text), Some("c".to_string()));
        // 第一行已经滚进回滚区，仍能按绝对行号取到
        assert_eq!(s.line_at(0).map(cells_to_text), Some("a".to_string()));
    }

    #[test]
    fn reset_restores_defaults() {
        let mut s = Screen::new(4, 2);
        feed(&mut s, "\u{1b}[31mabc\u{1b}[?25l");
        assert!(!s.cursor.visible);
        feed(&mut s, "\u{1b}c");
        assert!(s.cursor.visible);
        assert_eq!(s.grid[0][0].attr.fg, Color::Default);
        assert_eq!(s.cursor.col, 0);
    }
}
