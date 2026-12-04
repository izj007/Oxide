//! 文本选区计算：全部使用「1 起始行号 + 1 起始字符列」的坐标，与编辑器光标状态一致。
//!
//! 单独抽出来是因为选区逻辑（跨行取文本、跨行删除、列宽夹取）最容易写错，
//! 放在 core 里可以用单元测试钉住，UI 层只负责命中测试与绘制。

/// 一个文本位置：`line` 与 `col` 均从 1 开始，`col` 以 Unicode 字符计数。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct TextPos {
    pub line: usize,
    pub col: usize,
}

impl TextPos {
    pub const fn new(line: usize, col: usize) -> Self {
        Self { line, col }
    }
}

fn lines_of(content: &str) -> Vec<&str> {
    content.split('\n').collect()
}

/// 把 `(line, col)` 夹到文本的真实范围内。
pub fn clamp_pos(content: &str, pos: TextPos) -> TextPos {
    let lines = lines_of(content);
    let line = pos.line.clamp(1, lines.len().max(1));
    let max_col = lines.get(line - 1).map(|l| l.chars().count()).unwrap_or(0) + 1;
    TextPos::new(line, pos.col.clamp(1, max_col))
}

/// 规范化选区：返回 `(start, end)`，`start <= end`。
pub fn normalize(a: TextPos, b: TextPos) -> (TextPos, TextPos) {
    if a <= b { (a, b) } else { (b, a) }
}

/// 该行在 `col` 之前的字节偏移（用于字符串切片）。
fn byte_at(line: &str, col: usize) -> usize {
    let chars = col.saturating_sub(1);
    line.char_indices()
        .nth(chars)
        .map(|(b, _)| b)
        .unwrap_or(line.len())
}

/// 取选区内的文本（`end` 为开区间）。
pub fn selection_text(content: &str, a: TextPos, b: TextPos) -> String {
    let (start, end) = normalize(a, b);
    if start == end {
        return String::new();
    }
    let lines = lines_of(content);
    let Some(first) = lines.get(start.line - 1).copied() else {
        return String::new();
    };

    if start.line == end.line {
        let from = byte_at(first, start.col);
        let to = byte_at(first, end.col);
        return first[from..to.max(from)].to_string();
    }

    let mut out = String::new();
    out.push_str(&first[byte_at(first, start.col)..]);
    for line in lines.iter().take(end.line - 1).skip(start.line) {
        out.push('\n');
        out.push_str(line);
    }
    if let Some(last) = lines.get(end.line - 1) {
        out.push('\n');
        out.push_str(&last[..byte_at(last, end.col)]);
    }
    out
}

/// 删除选区，返回 `(新正文, 删除后光标位置)`。
pub fn delete_range(content: &str, a: TextPos, b: TextPos) -> (String, TextPos) {
    let (start, end) = normalize(a, b);
    if start == end {
        return (content.to_string(), start);
    }
    let mut lines: Vec<String> = lines_of(content)
        .into_iter()
        .map(ToOwned::to_owned)
        .collect();
    if lines.is_empty() {
        lines.push(String::new());
    }
    let si = (start.line - 1).min(lines.len() - 1);
    let ei = (end.line - 1).min(lines.len() - 1);

    let head = {
        let line = &lines[si];
        line[..byte_at(line, start.col).min(line.len())].to_string()
    };
    let tail = {
        let line = &lines[ei];
        let idx = byte_at(line, end.col).min(line.len());
        line[idx..].to_string()
    };

    lines.splice(si..=ei, [format!("{head}{tail}")]);
    (lines.join("\n"), TextPos::new(si + 1, start.col))
}

/// 把一段外部文本插入到 `pos` 处（替换选区时先 `delete_range` 再调用），返回 `(新正文, 新光标)`。
pub fn insert_text(content: &str, pos: TextPos, text: &str) -> (String, TextPos) {
    let mut lines: Vec<String> = lines_of(content)
        .into_iter()
        .map(ToOwned::to_owned)
        .collect();
    if lines.is_empty() {
        lines.push(String::new());
    }
    let li = (pos.line - 1).min(lines.len() - 1);
    let idx = byte_at(&lines[li], pos.col);
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let parts: Vec<&str> = normalized.split('\n').collect();

    if parts.len() == 1 {
        lines[li].insert_str(idx, parts[0]);
        return (
            lines.join("\n"),
            TextPos::new(pos.line, pos.col + parts[0].chars().count()),
        );
    }

    let tail = lines[li].split_off(idx);
    lines[li].push_str(parts[0]);
    let last = parts[parts.len() - 1];
    let mut next_line = li + 1;
    for part in &parts[1..parts.len() - 1] {
        lines.insert(next_line, (*part).to_string());
        next_line += 1;
    }
    lines.insert(next_line, format!("{last}{tail}"));
    (
        lines.join("\n"),
        TextPos::new(next_line + 1, last.chars().count() + 1),
    )
}

/// 整篇文本的末尾位置（全选时用）。
pub fn doc_end(content: &str) -> TextPos {
    let lines = lines_of(content);
    let line = lines.len().max(1);
    let col = lines.last().map(|l| l.chars().count()).unwrap_or(0) + 1;
    TextPos::new(line, col)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "alpha\nbeta\ngamma\ndelta";

    #[test]
    fn same_line_selection_and_delete() {
        let a = TextPos::new(1, 2);
        let b = TextPos::new(1, 5);
        assert_eq!(selection_text(SAMPLE, a, b), "lph");
        let (next, caret) = delete_range(SAMPLE, a, b);
        assert_eq!(next, "aa\nbeta\ngamma\ndelta");
        assert_eq!(caret, TextPos::new(1, 2));
    }

    #[test]
    fn multi_line_selection_keeps_newlines() {
        let text = selection_text(SAMPLE, TextPos::new(1, 4), TextPos::new(3, 3));
        assert_eq!(text, "ha\nbeta\nga");
    }

    #[test]
    fn multi_line_delete_merges_boundaries() {
        let (next, caret) = delete_range(SAMPLE, TextPos::new(1, 4), TextPos::new(3, 3));
        assert_eq!(next, "alpmma\ndelta");
        assert_eq!(caret, TextPos::new(1, 4));
    }

    #[test]
    fn reversed_selection_is_normalized() {
        let a = TextPos::new(3, 3);
        let b = TextPos::new(1, 4);
        assert_eq!(normalize(a, b), (b, a));
        assert_eq!(selection_text(SAMPLE, a, b), "ha\nbeta\nga");
    }

    #[test]
    fn insert_multi_line_splices_lines() {
        let (next, caret) = insert_text("abcDEF", TextPos::new(1, 4), "1\n2\n3");
        assert_eq!(next, "abc1\n2\n3DEF");
        assert_eq!(caret, TextPos::new(3, 2));
    }

    #[test]
    fn unicode_columns_count_chars_not_bytes() {
        let text = "中文测试";
        let (next, caret) = delete_range(text, TextPos::new(1, 2), TextPos::new(1, 4));
        assert_eq!(next, "中试");
        assert_eq!(caret, TextPos::new(1, 2));
    }

    #[test]
    fn clamp_and_doc_end() {
        assert_eq!(clamp_pos(SAMPLE, TextPos::new(99, 99)), TextPos::new(4, 6));
        assert_eq!(clamp_pos(SAMPLE, TextPos::new(0, 0)), TextPos::new(1, 1));
        assert_eq!(doc_end(SAMPLE), TextPos::new(4, 6));
    }
}
