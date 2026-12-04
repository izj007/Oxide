//! UTF-16 偏移换算与按词/行选取。
//!
//! 平台输入法（IME）用 UTF-16 码元描述光标与选区的偏移，而编辑器内部用的是
//! 「1 起始行号 + 字符列」。这个模块只做换算，便于单测覆盖 emoji（代理对）等边界。

use crate::selection::TextPos;

/// 字符串的 UTF-16 码元长度。
pub fn utf16_len(text: &str) -> usize {
    text.chars().map(|c| c.len_utf16()).sum()
}

/// 字节偏移 → UTF-16 偏移。
pub fn byte_to_utf16(content: &str, byte: usize) -> usize {
    let byte = byte.min(content.len());
    utf16_len(&content[..byte])
}

/// UTF-16 偏移 → 字节偏移（落在代理对中间时向前取整）。
pub fn utf16_to_byte(content: &str, utf16: usize) -> usize {
    let mut units = 0usize;
    for (byte, ch) in content.char_indices() {
        if units >= utf16 {
            return byte;
        }
        units += ch.len_utf16();
    }
    content.len()
}

/// 文档内「行/列」→ 全文 UTF-16 偏移。
pub fn pos_to_utf16(content: &str, pos: TextPos) -> usize {
    let mut offset = 0usize;
    for (idx, line) in content.split('\n').enumerate() {
        let line_no = idx + 1;
        if line_no == pos.line {
            let col_chars = pos.col.saturating_sub(1);
            let take: String = line.chars().take(col_chars).collect();
            return offset + utf16_len(&take);
        }
        offset += utf16_len(line) + 1; // +1 是 '\n'
    }
    utf16_len(content)
}

/// 全文 UTF-16 偏移 → 文档内「行/列」。
pub fn utf16_to_pos(content: &str, utf16: usize) -> TextPos {
    let mut units = 0usize;
    for (idx, line) in content.split('\n').enumerate() {
        let line_units = utf16_len(line) + 1;
        if units + line_units > utf16 {
            let mut col = 1usize;
            let mut acc = 0usize;
            for ch in line.chars() {
                if units + acc >= utf16 {
                    break;
                }
                acc += ch.len_utf16();
                col += 1;
            }
            return TextPos::new(idx + 1, col);
        }
        units += line_units;
    }
    let last_line = content.split('\n').count().max(1);
    let last_col = content
        .split('\n')
        .last()
        .map(|l| l.chars().count())
        .unwrap_or(0)
        + 1;
    TextPos::new(last_line, last_col)
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || !ch.is_ascii()
}

/// 双击选词：返回该行内被选中部分的 (起始列, 结束列)，均为 1 起始、右端开区间。
pub fn word_range_at(line: &str, col: usize) -> (usize, usize) {
    let chars: Vec<char> = line.chars().collect();
    if chars.is_empty() {
        return (1, 1);
    }
    let mut idx = col.saturating_sub(1).min(chars.len().saturating_sub(1));
    // 点到空白：选中连续空白段
    let want_word = is_word_char(chars[idx]);
    let same = |c: char| is_word_char(c) == want_word && c.is_whitespace() != want_word;

    let mut start = idx;
    while start > 0 && same(chars[start - 1]) {
        start -= 1;
    }
    let mut end = idx;
    while end + 1 < chars.len() && same(chars[end + 1]) {
        end += 1;
    }
    // 点到空白段末尾时向前靠一格，避免落在行尾空白外侧
    if !want_word && start == idx && idx + 1 >= chars.len() {
        idx = idx.saturating_sub(1);
        start = idx;
    }
    (start + 1, end + 2)
}

/// 三击选行：整行（含行尾）的范围，1 起始、右端开区间。
pub fn line_range_at(line: &str) -> (usize, usize) {
    let len = line.chars().count();
    (1, len + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_roundtrip_with_emoji() {
        let text = "a😀中b";
        // a=1, 😀=2, 中=1, b=1 → 5 个 UTF-16 码元
        assert_eq!(utf16_len(text), 5);
        assert_eq!(byte_to_utf16(text, 1), 1);
        assert_eq!(byte_to_utf16(text, 5), 3); // 跳过 emoji
        assert_eq!(utf16_to_byte(text, 3), 5);
        assert_eq!(utf16_to_byte(text, 99), text.len());
    }

    #[test]
    fn pos_and_utf16_are_inverse() {
        let text = "第一行\nsecond line\n第三行";
        let pos = TextPos::new(2, 4);
        let utf16 = pos_to_utf16(text, pos);
        assert_eq!(utf16_to_pos(text, utf16), pos);

        let pos = TextPos::new(3, 3);
        assert_eq!(utf16_to_pos(text, pos_to_utf16(text, pos)), pos);
    }

    #[test]
    fn word_range_selects_identifier() {
        let line = "let total_count = 42;";
        let (s, e) = word_range_at(line, 6); // 在 total_count 中
        let picked: String = line.chars().skip(s - 1).take(e - s).collect();
        assert_eq!(picked, "total_count");
    }

    #[test]
    fn word_range_on_whitespace() {
        let line = "foo   bar";
        let (s, e) = word_range_at(line, 4); // 空白中间
        let picked: String = line.chars().skip(s - 1).take(e - s).collect();
        assert_eq!(picked, "   ");
    }

    #[test]
    fn line_range_covers_whole_line() {
        assert_eq!(line_range_at("hello"), (1, 6));
        assert_eq!(line_range_at(""), (1, 1));
    }
}
