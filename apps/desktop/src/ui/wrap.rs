//! 视觉行布局（自动换行）。
//!
//! 逻辑行 → 视觉行的映射。编辑器之前一个逻辑行就是一行、超宽直接裁掉，
//! 长行（比如一行 curl 命令）根本看不到后半截。这里把每行按**字符列数**切成若干段，
//! 渲染、点击定位、光标滚动、"滚到光标"都走同一份结果。
//!
//! 为什么按列数而不是逐段量字宽：现在等宽字体是启动时解析出来的（`fonts::mono()`），
//! ASCII 一律 1 列、CJK/全角 2 列，用列数估算和实际渲染的偏差不到 1 个字符，
//! 但一次扫描就能算完全文并缓存，不会每帧去排版几万个字符串。
//!
//! 索引都是**字符**下标（不是字节）：光标列本身就是 1 基字符列，换算不用转来转去。

/// 一段视觉行：属于哪个逻辑行、覆盖哪些字符。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    /// 0 基逻辑行号
    pub line: usize,
    /// 起始字符下标（含）
    pub start: usize,
    /// 结束字符下标（不含）
    pub end: usize,
}

/// 整篇文档的换行结果。
#[derive(Debug, Default, Clone)]
pub struct WrapLayout {
    pub rows: Vec<Row>,
    /// 每个逻辑行的第一个视觉行在 `rows` 里的下标
    pub line_first: Vec<usize>,
    /// 最长一行的列数（横向滚动时用来撑开内容宽度）
    pub max_cols: usize,
}

/// 一个字符占几列。全角/宽字符算 2 列，组合符算 0 列。
pub fn char_cols(c: char) -> usize {
    let cp = c as u32;
    // 零宽：组合符、变体选择符、零宽连接符
    if matches!(cp, 0x200B..=0x200F | 0xFE00..=0xFE0F | 0x0300..=0x036F) {
        return 0;
    }
    // 东亚宽字符的主要区段。宁可宽一点也不要把 CJK 排到框外。
    let wide = matches!(cp,
        0x1100..=0x115F | 0x2E80..=0x303E | 0x3041..=0x33FF |
        0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xA000..=0xA4CF |
        0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFE30..=0xFE6F |
        0xFF00..=0xFF60 | 0xFFE0..=0xFFE6 | 0x1F300..=0x1F64F |
        0x1F900..=0x1F9FF | 0x20000..=0x3FFFD
    );
    if wide { 2 } else { 1 }
}

/// 按列数把全文切成视觉行。`cols == 0` 表示不换行（一行一个视觉行）。
pub fn layout_text(text: &str, cols: usize) -> WrapLayout {
    let mut rows: Vec<Row> = Vec::new();
    let mut line_first: Vec<usize> = Vec::new();
    let mut max_cols = 0usize;

    for (line_idx, line) in text.split('\n').enumerate() {
        line_first.push(rows.len());
        let line_chars = line.chars().count();
        // 注意比的是**列数**：70 个汉字是 140 列，按字符数比会漏掉换行
        let line_cols = count_cols(line);
        max_cols = max_cols.max(line_cols);
        if cols == 0 || line_cols <= cols {
            rows.push(Row {
                line: line_idx,
                start: 0,
                end: line_chars,
            });
            continue;
        }
        wrap_line(line_idx, line, cols, &mut rows, &mut max_cols);
    }

    if rows.is_empty() {
        rows.push(Row {
            line: 0,
            start: 0,
            end: 0,
        });
        line_first.push(0);
    }
    WrapLayout {
        rows,
        line_first,
        max_cols,
    }
}

fn count_cols(line: &str) -> usize {
    line.chars().map(char_cols).sum()
}

/// 单行的折行：优先在空白处断，实在没得断就硬切。
fn wrap_line(line_idx: usize, line: &str, cols: usize, rows: &mut Vec<Row>, max_cols: &mut usize) {
    let mut start_char = 0usize; // 当前视觉行的起始字符
    let mut width = 0usize; // 当前视觉行已占列数
    // 最近的断点：(断点后的字符下标, 断点前已占列数)
    let mut last_break: Option<(usize, usize)> = None;

    for (char_idx, ch) in line.chars().enumerate() {
        let w = char_cols(ch);
        *max_cols = (*max_cols).max(width + w);

        if width + w > cols && width > 0 {
            let (end, next_width) = match last_break {
                Some((byte_after, width_before)) if byte_after > start_char => {
                    (byte_after, width - width_before)
                }
                // 整行没有一个断点：只能硬切，当前字符挪到下一行
                _ => (char_idx, 0),
            };
            rows.push(Row {
                line: line_idx,
                start: start_char,
                end,
            });
            start_char = end;
            width = next_width;
        }

        width += w;
        if ch.is_whitespace() {
            last_break = Some((char_idx + 1, width));
        }
    }

    rows.push(Row {
        line: line_idx,
        start: start_char,
        end: line.chars().count(),
    });
}

impl WrapLayout {
    pub fn total_rows(&self) -> usize {
        self.rows.len()
    }

    /// 逻辑行有多少个视觉行。
    pub fn rows_of_line(&self, line: usize) -> usize {
        let start = self.line_first.get(line).copied().unwrap_or(0);
        let end = self
            .line_first
            .get(line + 1)
            .copied()
            .unwrap_or(self.rows.len());
        end.saturating_sub(start)
    }

    /// 逻辑行里第 `col` 个字符（0 基）落在哪个视觉行（整篇的行下标）。
    ///
    /// 落在一段末尾（换行点）时归到**这一段**，这样光标停在折行处不会莫名跳到下一行开头。
    pub fn row_index_for(&self, line: usize, col: usize) -> usize {
        let first = self.line_first.get(line).copied().unwrap_or(0);
        let count = self.rows_of_line(line);
        if count == 0 {
            return first.min(self.rows.len().saturating_sub(1));
        }
        for i in 0..count {
            let row = self.rows[first + i];
            if col < row.end {
                return first + i;
            }
        }
        first + count - 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_of(row: Row, text: &str) -> String {
        text.split('\n')
            .nth(row.line)
            .unwrap_or("")
            .chars()
            .skip(row.start)
            .take(row.end - row.start)
            .collect()
    }

    #[test]
    fn ascii_wraps_at_whitespace() {
        let text = "aaaa bbbb cccc dddd";
        let layout = layout_text(text, 11);
        let joined: Vec<String> = layout.rows.iter().map(|r| text_of(*r, text)).collect();
        assert_eq!(joined, vec!["aaaa bbbb ", "cccc dddd"]);
        // 断在空格之后：空格留在上一段末尾，下一段不以空格开头
        assert!(!joined[1].starts_with(' '));
    }

    #[test]
    fn long_word_is_hard_split() {
        let text = "abcdefghijklmnop";
        let layout = layout_text(text, 6);
        let joined: Vec<String> = layout.rows.iter().map(|r| text_of(*r, text)).collect();
        assert_eq!(joined, vec!["abcdef", "ghijkl", "mnop"]);
    }

    #[test]
    fn every_char_is_covered_exactly_once() {
        let text = "one two three four five six seven\nshort\n\naaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let layout = layout_text(text, 7);
        for line in 0..text.split('\n').count() {
            let chars: usize = text.split('\n').nth(line).unwrap().chars().count();
            let covered: usize = layout
                .rows
                .iter()
                .filter(|r| r.line == line)
                .map(|r| r.end - r.start)
                .sum();
            assert_eq!(covered, chars, "第 {line} 行字符数没对齐");
        }
    }

    #[test]
    fn cjk_counts_as_two_columns() {
        // 每行 6 列 → 3 个汉字一行
        let text = "中文换行测试内容";
        let layout = layout_text(text, 6);
        let joined: Vec<String> = layout.rows.iter().map(|r| text_of(*r, text)).collect();
        assert_eq!(joined, vec!["中文换", "行测试", "内容"]);
    }

    #[test]
    fn caret_maps_to_the_row_it_belongs_to() {
        let text = "aaaa bbbb cccc";
        // 每行 10 列：第一段正好是 "aaaa bbbb "（含断行空格），'c' 从第 11 个字符开始
        let layout = layout_text(text, 10);
        let row = layout.row_index_for(0, 10);
        assert_eq!(layout.rows[row].start, 10);
        assert_eq!(layout.row_index_for(0, 9), 0, "断行前的空格仍在第一段");
        // 行尾光标归到最后一个视觉行
        let last = layout.row_index_for(0, 14);
        assert_eq!(last, layout.rows.len() - 1);
    }

    /// 汉字一行 70 个字符但占 140 列：按字符数判"放得下"是错的。
    #[test]
    fn wide_line_wraps_even_when_char_count_fits() {
        let text = "中".repeat(70);
        let layout = layout_text(&text, 99);
        assert!(layout.total_rows() >= 2, "70 个汉字占 140 列，必须折行");
        assert_eq!(layout.max_cols, 140);
    }

    #[test]
    fn cols_zero_keeps_one_row_per_line() {
        let text = "aaaaaaaaaaaaaaaaaaaaaaaa\nbb";
        let layout = layout_text(text, 0);
        assert_eq!(layout.total_rows(), 2);
        assert_eq!(layout.rows_of_line(0), 1);
        assert_eq!(layout.max_cols, 24);
    }
}
