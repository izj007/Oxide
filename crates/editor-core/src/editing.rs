//! 编辑原语：多光标批处理、词级移动、括号配对、行缩进。
//!
//! 这一层刻意只做**纯文本 → 纯文本**的转换，不碰 UI、不碰撤销栈，方便单测。
//! 坐标统一用**字节偏移**（`TextPos` 与字节的互转在 `text_index` 里），
//! 因为多光标编辑必须从后往前改字节，按行列改会互相污染。

use crate::TextPos;
use crate::text_index::{byte_to_utf16, pos_to_utf16, utf16_to_byte, utf16_to_pos};

/// 行列坐标 → 字节偏移。
pub fn pos_to_byte(content: &str, pos: TextPos) -> usize {
    utf16_to_byte(content, pos_to_utf16(content, pos))
}

/// 字节偏移 → 行列坐标。
pub fn byte_to_pos(content: &str, byte: usize) -> TextPos {
    utf16_to_pos(content, byte_to_utf16(content, byte.min(content.len())))
}

/// 把偏移夹到最近的字符边界上（多光标位置可能来自鼠标取整）。
fn snap(content: &str, off: usize) -> usize {
    let off = off.min(content.len());
    if content.is_char_boundary(off) {
        return off;
    }
    let mut i = off;
    while i > 0 && !content.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn prev_char_boundary(content: &str, off: usize) -> usize {
    content[..off]
        .char_indices()
        .next_back()
        .map(|(i, _)| i)
        .unwrap_or(0)
}

fn next_char_boundary(content: &str, off: usize) -> usize {
    content[off..]
        .chars()
        .next()
        .map(|c| off + c.len_utf8())
        .unwrap_or(off)
}

/// 词内字符：字母数字、下划线，以及 CJK 这类非 ASCII 文字。
///
/// 与双击选词保持一致的直觉：`std::vec` 是 `std`、`vec` 两段，而「中文段落」整体算一个词。
fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || !c.is_ascii()
}

/// 当前偏移之后的下一个词首。
///
/// 顺序很重要：先跳过光标所在的词，再跳过空白与标点，最后落在一个词首上。
/// 直接"找下一个词字符"会在光标已经在词首时原地不动。
pub fn next_word_offset(content: &str, off: usize) -> usize {
    let off = snap(content, off);
    let mut idx = off;
    // 1) 跳过当前所在的词
    while idx < content.len() {
        let c = content[idx..].chars().next().unwrap_or(' ');
        if !is_word_char(c) {
            break;
        }
        idx = next_char_boundary(content, idx);
    }
    // 2) 跳过空白，停在标点上（`=` 这种符号自己也该是一站，和 VS Code 一致）
    while idx < content.len() {
        let c = content[idx..].chars().next().unwrap_or(' ');
        if !c.is_whitespace() {
            break;
        }
        idx = next_char_boundary(content, idx);
    }
    idx
}

/// 当前偏移之前的词首。
pub fn prev_word_offset(content: &str, off: usize) -> usize {
    let off = snap(content, off);
    let mut idx = off;
    // 先退掉词前的空白与标点
    while idx > 0 {
        let prev = prev_char_boundary(content, idx);
        let c = content[prev..idx].chars().next().unwrap_or(' ');
        if is_word_char(c) {
            break;
        }
        idx = prev;
    }
    // 再退掉整个词
    while idx > 0 {
        let prev = prev_char_boundary(content, idx);
        let c = content[prev..idx].chars().next().unwrap_or(' ');
        if !is_word_char(c) {
            break;
        }
        idx = prev;
    }
    idx
}

/// 行首（`\n` 之后的第一个字节）。
pub fn line_start_offset(content: &str, off: usize) -> usize {
    let off = snap(content, off);
    content[..off].rfind('\n').map(|i| i + 1).unwrap_or(0)
}

/// 行尾（`\n` 之前）。
pub fn line_end_offset(content: &str, off: usize) -> usize {
    let off = snap(content, off);
    content[off..]
        .find('\n')
        .map(|i| off + i)
        .unwrap_or(content.len())
}

/// 当前行从行首到 `off` 之间的前导空白。
fn leading_indent(content: &str, off: usize) -> &str {
    let start = line_start_offset(content, off);
    let line = &content[start..off];
    let len = line.len() - line.trim_start_matches([' ', '\t']).len();
    &line[..len]
}

/// 回车时该补的缩进：继承当前行前导空白，若光标前以 `{` `(` `[` `:` 结尾再加一级。
pub fn auto_indent_for_newline(content: &str, off: usize, indent: &str) -> String {
    let mut out = leading_indent(content, off).to_string();
    let line_start = line_start_offset(content, off);
    let before = content[line_start..off].trim_end();
    if before.ends_with('{')
        || before.ends_with('(')
        || before.ends_with('[')
        || before.ends_with(':')
    {
        out.push_str(indent);
    }
    out
}

/// 向后（左）删一个词，返回新内容与新光标。
pub fn delete_word_backward(content: &str, off: usize) -> (String, usize) {
    let off = snap(content, off);
    let from = prev_word_offset(content, off);
    let mut next = String::with_capacity(content.len());
    next.push_str(&content[..from]);
    next.push_str(&content[off..]);
    (next, from)
}

/// 向前（右）删一个词：先吃掉紧跟的空白，再吃掉一个词。
///
/// 与"光标右移一个词"不同：删除时把词前的空格一起带走，
/// 否则 `hello| world` 按一次只会删掉空格，看起来像没反应。
pub fn delete_word_forward(content: &str, off: usize) -> (String, usize) {
    let off = snap(content, off);
    let mut to = off;
    while to < content.len() {
        let c = content[to..].chars().next().unwrap_or(' ');
        if !c.is_whitespace() {
            break;
        }
        to = next_char_boundary(content, to);
    }
    while to < content.len() {
        let c = content[to..].chars().next().unwrap_or(' ');
        if !is_word_char(c) {
            break;
        }
        to = next_char_boundary(content, to);
    }
    let mut next = String::with_capacity(content.len());
    next.push_str(&content[..off]);
    next.push_str(&content[to..]);
    (next, off)
}

/// 删到行首（Shift+Backspace）。
pub fn delete_to_line_start(content: &str, off: usize) -> (String, usize) {
    let off = snap(content, off);
    let from = line_start_offset(content, off);
    let mut next = String::with_capacity(content.len());
    next.push_str(&content[..from]);
    next.push_str(&content[off..]);
    (next, from)
}

/// 一次编辑操作。多光标下每个光标都执行同一个操作。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditOp {
    Insert(String),
    Backspace,
    Delete,
    Newline,
}

/// 多光标批量编辑。
///
/// `ranges` 是每个光标的 `(起点, 终点)` 字节区间（`start == end` 即纯插入点），
/// 返回值第二项与输入**一一对应**：第 i 个元素是第 i 个光标的新位置。
///
/// 关键点：从后往前改，前面的偏移才不会被后面的编辑带偏；重叠区间只保留靠前的那个。
pub fn apply_multi_edit(
    content: &str,
    ranges: &[(usize, usize)],
    op: &EditOp,
    indent: &str,
) -> (String, Vec<usize>) {
    let mut plans: Vec<Option<(usize, usize, String)>> = vec![None; ranges.len()];
    // 按起点排序后再生成计划，保证"重叠只留一个"的判断是对的
    let mut order: Vec<usize> = (0..ranges.len()).collect();
    order.sort_by_key(|&i| snap(content, ranges[i].0));

    let mut last_end = 0usize;
    for &idx in &order {
        let (s, e) = ranges[idx];
        let (s, e) = (snap(content, s), snap(content, e.max(s)));
        if s < last_end {
            // 与前面的编辑区间重叠：这个光标并到前一个上去
            continue;
        }
        last_end = e;
        let plan = match op {
            EditOp::Insert(text) => (s, e, text.clone()),
            EditOp::Newline => (
                s,
                e,
                format!("\n{}", auto_indent_for_newline(content, s, indent)),
            ),
            EditOp::Backspace => {
                if e > s {
                    (s, e, String::new())
                } else if s == 0 {
                    (0, 0, String::new())
                } else {
                    (prev_char_boundary(content, s), s, String::new())
                }
            }
            EditOp::Delete => {
                if e > s {
                    (s, e, String::new())
                } else if s >= content.len() {
                    (s, s, String::new())
                } else {
                    (s, next_char_boundary(content, s), String::new())
                }
            }
        };
        plans[idx] = Some(plan);
    }

    let mut out = content.to_string();
    for plan in plans.iter().rev().flatten() {
        out.replace_range(plan.0..plan.1, &plan.2);
    }

    // 新位置 = 自身起点 + 自己插入的长度 + 所有更靠前的编辑带来的位移
    let mut carets = vec![0usize; ranges.len()];
    let mut shift = 0isize;
    for (idx, plan) in plans.iter().enumerate() {
        let Some((from, to, text)) = plan else {
            // 被合并掉的光标：落到合并它的那个位置上，先记 0，下面统一修
            carets[idx] = usize::MAX;
            continue;
        };
        let pos = *from as isize + text.len() as isize + shift;
        carets[idx] = pos.max(0) as usize;
        shift += text.len() as isize - (*to - *from) as isize;
    }
    // 合并掉的光标复用前一个有效位置，避免落到文件开头
    let mut last_valid = 0;
    for caret in carets.iter_mut() {
        if *caret == usize::MAX {
            *caret = last_valid;
        } else {
            last_valid = *caret;
        }
    }
    (out, carets)
}

/// 输入配对字符时的行为。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairAction {
    /// 插入一对，光标落在中间。
    InsertPair { open: char, close: char },
    /// 右侧已经是同一个闭合符，只把光标挪过去（跳越）。
    SkipOver,
}

fn matching_close(open: char) -> Option<char> {
    Some(match open {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '"' => '"',
        '\'' => '\'',
        '`' => '`',
        _ => return None,
    })
}

/// 决定输入 `typed` 时要不要自动补全闭合符。
///
/// 三条规则：
/// 1. 右侧已经是要输入的字符 → 跳越（不重复插入，括号与引号都适用）；
/// 2. 输入开括号 → 总是成对（代码里敲 `(` 几乎总是想要 `)`）；
/// 3. 输入引号 → 只在右侧是空白/行尾/右括号时成对，免得在文字中插一对空引号。
pub fn decide_pair(content: &str, off: usize, typed: char) -> Option<PairAction> {
    let off = snap(content, off);
    let next = content[off..].chars().next();
    if next == Some(typed) && (matching_close(typed).is_some() || is_closing(typed)) {
        return Some(PairAction::SkipOver);
    }
    let close = matching_close(typed)?;
    if close == typed {
        // 引号 / 反引号
        match next {
            None => {}
            Some(c) if c.is_whitespace() || matches!(c, ')' | ']' | '}' | ',' | ';') => {}
            _ => return None,
        }
    }
    Some(PairAction::InsertPair { open: typed, close })
}

fn is_closing(c: char) -> bool {
    matches!(c, ')' | ']' | '}')
}

/// 光标正好在一对空括号中间时，Backspace 应该把两边一起删掉。
pub fn empty_pair_at(content: &str, off: usize) -> Option<(usize, usize)> {
    let off = snap(content, off);
    let prev = content[..off].chars().next_back()?;
    let next = content[off..].chars().next()?;
    let close = matching_close(prev)?;
    if close == next {
        Some((
            prev_char_boundary(content, off),
            next_char_boundary(content, off),
        ))
    } else {
        None
    }
}

/// 整体缩进 `[start, end]` 覆盖的每一行。
pub fn indent_lines(content: &str, start: usize, end: usize, indent: &str) -> String {
    let start = line_start_offset(content, snap(content, start));
    let end = line_end_offset(content, snap(content, end));
    let block = &content[start..end];
    let mut out = String::with_capacity(content.len() + indent.len() * 4);
    out.push_str(&content[..start]);
    for (i, line) in block.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        // 空行不补缩进，否则删来删去会留下一堆尾随空格
        if !line.is_empty() {
            out.push_str(indent);
        }
        out.push_str(line);
    }
    out.push_str(&content[end..]);
    out
}

/// 整体反缩进 `[start, end]` 覆盖的每一行（最多去掉 `width` 个前导空格，或一个 Tab）。
pub fn outdent_lines(content: &str, start: usize, end: usize, width: usize) -> String {
    let start = line_start_offset(content, snap(content, start));
    let end = line_end_offset(content, snap(content, end));
    let block = &content[start..end];
    let mut out = String::with_capacity(content.len());
    out.push_str(&content[..start]);
    for (i, line) in block.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let trimmed = if let Some(rest) = line.strip_prefix('\t') {
            rest
        } else {
            let spaces = line.len() - line.trim_start_matches(' ').len();
            &line[spaces.min(width)..]
        };
        out.push_str(trimmed);
    }
    out.push_str(&content[end..]);
    out
}

/// 光标所在（或紧邻）的"词"的字节区间。空白处返回 None。
pub fn word_at(content: &str, off: usize) -> Option<(usize, usize)> {
    let off = snap(content, off);
    let at = |i: usize| content[i..].chars().next();
    let here_is_word = at(off).is_some_and(is_word_char)
        || (off > 0 && content[..off].chars().next_back().is_some_and(is_word_char));
    if !here_is_word {
        return None;
    }
    let mut start = if at(off).is_some_and(is_word_char) {
        off
    } else {
        prev_char_boundary(content, off)
    };
    while start > 0 {
        let prev = prev_char_boundary(content, start);
        if !content[prev..start]
            .chars()
            .next()
            .is_some_and(is_word_char)
        {
            break;
        }
        start = prev;
    }
    let mut end = start;
    while end < content.len() {
        let next = next_char_boundary(content, end);
        if !content[end..next].chars().next().is_some_and(is_word_char) {
            break;
        }
        end = next;
    }
    Some((start, end))
}

/// 从 `from` 开始找 `needle` 的下一个出现（含 `from` 本身之外的第一个）。
///
/// `from` 通常是上一个匹配的结尾，这样连续 Ctrl+D 会一路往后走；
/// 走到文件尾还没找到就回到开头再找一次（循环），和 VS Code 的多光标选择一致。
pub fn find_next_occurrence(content: &str, needle: &str, from: usize) -> Option<usize> {
    if needle.is_empty() {
        return None;
    }
    let from = snap(content, from).min(content.len());
    if let Some(i) = content[from..].find(needle) {
        return Some(from + i);
    }
    if from == 0 {
        return None;
    }
    content[..from].find(needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_motion_crosses_whitespace_and_symbols() {
        let text = "let foo_bar = baz(1);";
        let start = 0;
        let second = next_word_offset(text, start);
        assert_eq!(&text[second..second + 3], "foo");
        let third = next_word_offset(text, second);
        assert_eq!(&text[third..third + 1], "=");
        assert_eq!(prev_word_offset(text, third), 4);
        // 行首/行尾
        assert_eq!(line_start_offset(text, 8), 0);
        assert_eq!(line_end_offset(text, 8), text.len());
    }

    #[test]
    fn chinese_runs_are_single_words() {
        let text = "打开 文件";
        let next = next_word_offset(text, 0);
        assert_eq!(&text[next..], "文件");
    }

    #[test]
    fn delete_word_variants() {
        let text = "hello world";
        let (out, caret) = delete_word_backward(text, 11);
        assert_eq!(out, "hello ");
        assert_eq!(caret, 6);

        let (out, caret) = delete_word_forward("hello world", 5);
        assert_eq!(out, "hello");
        assert_eq!(caret, 5);

        // "    indented" 的第 9 个字节是 't'，删到行首后只剩 "ted"
        let (out, caret) = delete_to_line_start("    indented", 9);
        assert_eq!(out, "ted");
        assert_eq!(caret, 0);
    }

    #[test]
    fn multi_cursor_insert_keeps_all_positions() {
        let text = "aa\nbb\ncc";
        // 三个行尾
        let ranges = [(2, 2), (5, 5), (8, 8)];
        let (out, carets) = apply_multi_edit(text, &ranges, &EditOp::Insert("!".into()), "  ");
        assert_eq!(out, "aa!\nbb!\ncc!");
        assert_eq!(carets, vec![3, 7, 11]);
    }

    #[test]
    fn multi_cursor_backspace_joins_lines_once() {
        let text = "a\nb\nc";
        let ranges = [(2, 2), (4, 4)];
        let (out, carets) = apply_multi_edit(text, &ranges, &EditOp::Backspace, "  ");
        assert_eq!(out, "abc");
        assert_eq!(carets, vec![1, 2]);
    }

    #[test]
    fn multi_cursor_replaces_each_selection() {
        let text = "one two one";
        let ranges = [(0, 3), (8, 11)];
        let (out, carets) = apply_multi_edit(text, &ranges, &EditOp::Insert("X".into()), "  ");
        assert_eq!(out, "X two X");
        assert_eq!(carets, vec![1, 7]);
    }

    #[test]
    fn overlapping_ranges_are_merged() {
        let text = "abcdef";
        let ranges = [(1, 3), (2, 4)];
        let (out, _) = apply_multi_edit(text, &ranges, &EditOp::Insert("-".into()), "  ");
        assert_eq!(out, "a-def");
    }

    #[test]
    fn newline_inherits_indent_and_bracket_level() {
        let text = "  if x {";
        let ranges = [(text.len(), text.len())];
        let (out, carets) = apply_multi_edit(text, &ranges, &EditOp::Newline, "    ");
        assert_eq!(out, "  if x {\n      ");
        assert_eq!(carets, vec![out.len()]);
    }

    #[test]
    fn pair_rules() {
        assert_eq!(
            decide_pair("", 0, '('),
            Some(PairAction::InsertPair {
                open: '(',
                close: ')'
            })
        );
        // 右侧已经是右括号 → 跳越
        // 右侧已经是同一个右括号：跳越（光标直接跨过去）
        assert_eq!(decide_pair(")", 0, ')'), Some(PairAction::SkipOver));
        assert_eq!(decide_pair("()", 1, ')'), Some(PairAction::SkipOver));
        // 已有文字时不补引号
        assert_eq!(decide_pair("abc", 0, '"'), None);
        assert_eq!(
            decide_pair("", 0, '"'),
            Some(PairAction::InsertPair {
                open: '"',
                close: '"'
            })
        );
        assert_eq!(empty_pair_at("()", 1), Some((0, 2)));
        assert_eq!(empty_pair_at("(x)", 1), None);
    }

    #[test]
    fn indent_and_outdent_lines() {
        let text = "a\nb\nc";
        let indented = indent_lines(text, 0, 2, "  ");
        assert_eq!(indented, "  a\n  b\nc");
        let back = outdent_lines(&indented, 0, 5, 2);
        assert_eq!(back, "a\nb\nc");
        // Tab 缩进反缩进一个 Tab
        let tabs = "a\n\tb";
        assert_eq!(outdent_lines(tabs, 0, 3, 4), "a\nb");
    }

    #[test]
    fn word_at_and_next_occurrence() {
        let text = "foo bar foo";
        assert_eq!(word_at(text, 1), Some((0, 3)));
        // 光标紧贴词尾时仍算在这个词里
        assert_eq!(word_at(text, 3), Some((0, 3)));
        assert_eq!(word_at("foo bar", 4), Some((4, 7)));
        assert_eq!(find_next_occurrence(text, "foo", 3), Some(8));
        // 到尾后回到开头
        assert_eq!(find_next_occurrence(text, "foo", 9), Some(0));
    }

    #[test]
    fn indent_lines_covers_every_selected_line() {
        let text = "a\nbb\nccc";
        // 从第 1 行中间到第 3 行中间：两端所在行都要缩进
        let out = indent_lines(text, 0, text.len() - 1, "    ");
        assert_eq!(out, "    a\n    bb\n    ccc");
    }

    #[test]
    fn indent_lines_skips_empty_lines() {
        let text = "a\n\nb";
        let out = indent_lines(text, 0, text.len(), "\t");
        // 空行不补缩进，否则反复缩进会留下一堆尾随空白
        assert_eq!(out, "\ta\n\n\tb");
    }

    #[test]
    fn outdent_lines_drops_one_level() {
        let text = "    a\n\tb\n  c";
        let out = outdent_lines(text, 0, text.len(), 4);
        // 4 空格 → 去掉 4；Tab → 去掉一个 Tab；2 空格 → 只去掉现有的 2 个
        assert_eq!(out, "a\nb\nc");
    }

    #[test]
    fn outdent_lines_never_panics_on_flush_left_line() {
        let text = "a\n  b";
        let out = outdent_lines(text, 0, text.len(), 4);
        assert_eq!(out, "a\nb");
    }
}
