use crate::document::LanguageId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TextTransformKind {
    Uppercase,
    Lowercase,
    Titlecase,
    Invertcase,
    DuplicateLine,
    DeleteLine,
    MoveLineUp,
    MoveLineDown,
    SortLinesAsc,
    SortLinesDesc,
    RemoveEmptyLines,
    JoinLines,
    TrimTrailing,
    TrimLeading,
    TabsToSpaces,
    SpacesToTabs,
    ToggleLineComment,
}

#[derive(Debug, Clone, Copy)]
pub struct TransformContext {
    pub cursor_line: usize,
    pub selection_start: Option<usize>,
    pub selection_end: Option<usize>,
    pub tab_size: usize,
    pub language: LanguageId,
}

fn get_comment_prefix(lang: LanguageId) -> &'static str {
    match lang {
        LanguageId::Toml | LanguageId::Plaintext => "# ",
        LanguageId::Markdown => "> ",
        _ => "// ",
    }
}

fn to_title_case(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_word = false;
    for ch in input.chars() {
        if ch.is_ascii_alphabetic() {
            if !prev_word {
                out.extend(ch.to_uppercase());
            } else {
                out.extend(ch.to_lowercase());
            }
            prev_word = true;
        } else {
            prev_word = ch.is_ascii_alphanumeric() || ch == '_';
            out.push(ch);
        }
    }
    out
}

fn invert_case(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if ch.is_uppercase() {
            out.extend(ch.to_lowercase());
        } else {
            out.extend(ch.to_uppercase());
        }
    }
    out
}

pub fn apply_text_transform(
    content: &str,
    kind: TextTransformKind,
    ctx: TransformContext,
) -> String {
    let mut lines: Vec<String> = content.split('\n').map(ToOwned::to_owned).collect();
    if lines.is_empty() {
        lines.push(String::new());
    }
    let line_idx = ctx.cursor_line.saturating_sub(1).min(lines.len() - 1);
    let tab_spaces = " ".repeat(ctx.tab_size.max(1));

    match kind {
        TextTransformKind::Uppercase
        | TextTransformKind::Lowercase
        | TextTransformKind::Titlecase
        | TextTransformKind::Invertcase => {
            let transform = |text: &str| -> String {
                match kind {
                    TextTransformKind::Uppercase => text.to_uppercase(),
                    TextTransformKind::Lowercase => text.to_lowercase(),
                    TextTransformKind::Titlecase => to_title_case(text),
                    TextTransformKind::Invertcase => invert_case(text),
                    _ => unreachable!(),
                }
            };
            if let (Some(start), Some(end)) = (ctx.selection_start, ctx.selection_end)
                && end > start
                && end <= content.len()
                && content.is_char_boundary(start)
                && content.is_char_boundary(end)
            {
                let mut res = String::with_capacity(content.len());
                res.push_str(&content[..start]);
                res.push_str(&transform(&content[start..end]));
                res.push_str(&content[end..]);
                return res;
            }
            lines[line_idx] = transform(&lines[line_idx]);
            lines.join("\n")
        }
        TextTransformKind::DuplicateLine => {
            let dup = lines[line_idx].clone();
            lines.insert(line_idx + 1, dup);
            lines.join("\n")
        }
        TextTransformKind::DeleteLine => {
            if lines.len() == 1 {
                return String::new();
            }
            lines.remove(line_idx);
            lines.join("\n")
        }
        TextTransformKind::MoveLineUp => {
            if line_idx == 0 {
                return content.to_string();
            }
            lines.swap(line_idx - 1, line_idx);
            lines.join("\n")
        }
        TextTransformKind::MoveLineDown => {
            if line_idx + 1 >= lines.len() {
                return content.to_string();
            }
            lines.swap(line_idx + 1, line_idx);
            lines.join("\n")
        }
        TextTransformKind::SortLinesAsc | TextTransformKind::SortLinesDesc => {
            let has_trailing = content.ends_with('\n');
            let mut core = if has_trailing && lines.len() > 1 {
                lines[..lines.len() - 1].to_vec()
            } else {
                lines
            };
            if kind == TextTransformKind::SortLinesAsc {
                core.sort();
            } else {
                core.sort_by(|a, b| b.cmp(a));
            }
            let mut joined = core.join("\n");
            if has_trailing {
                joined.push('\n');
            }
            joined
        }
        TextTransformKind::RemoveEmptyLines => lines
            .into_iter()
            .filter(|l| !l.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        TextTransformKind::JoinLines => {
            if line_idx + 1 >= lines.len() {
                return content.to_string();
            }
            let first = lines[line_idx].trim_end().to_string();
            let second = lines.remove(line_idx + 1);
            lines[line_idx] = format!("{first} {}", second.trim_start());
            lines.join("\n")
        }
        TextTransformKind::TrimTrailing => lines
            .into_iter()
            .map(|l| l.trim_end_matches([' ', '\t']).to_string())
            .collect::<Vec<_>>()
            .join("\n"),
        TextTransformKind::TrimLeading => lines
            .into_iter()
            .map(|l| l.trim_start_matches([' ', '\t']).to_string())
            .collect::<Vec<_>>()
            .join("\n"),
        TextTransformKind::TabsToSpaces => content.replace('\t', &tab_spaces),
        TextTransformKind::SpacesToTabs => lines
            .into_iter()
            .map(|l| {
                let mut rest = l.as_str();
                let mut count = 0usize;
                while let Some(next) = rest.strip_prefix(&tab_spaces) {
                    count += 1;
                    rest = next;
                }
                if count > 0 {
                    format!("{}{}", "\t".repeat(count), rest)
                } else {
                    l
                }
            })
            .collect::<Vec<_>>()
            .join("\n"),
        TextTransformKind::ToggleLineComment => {
            let prefix = get_comment_prefix(ctx.language);
            let trimmed_prefix = prefix.trim();
            let target = &lines[line_idx];
            let indent_len = target.len() - target.trim_start().len();
            let indent = &target[..indent_len];
            let rest = &target[indent_len..];
            let updated = if let Some(after) = rest.strip_prefix(prefix) {
                format!("{indent}{after}")
            } else if let Some(after) = rest.strip_prefix(trimmed_prefix) {
                format!("{indent}{}", after.strip_prefix(' ').unwrap_or(after))
            } else {
                format!("{indent}{prefix}{rest}")
            };
            lines[line_idx] = updated;
            lines.join("\n")
        }
    }
}

pub fn compute_cursor_from_offset(text: &str, offset: usize) -> (usize, usize) {
    let clamped = offset.min(text.len());
    let slice = &text[..clamped];
    let mut line = 1usize;
    let mut last_line_start = 0usize;
    for (idx, b) in slice.bytes().enumerate() {
        if b == b'\n' {
            line += 1;
            last_line_start = idx + 1;
        }
    }
    let col = slice[last_line_start..].chars().count() + 1;
    (line, col)
}

pub fn find_matching_bracket_offset(content: &str, offset: usize) -> Option<usize> {
    let bytes = content.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    let is_bracket = |b: u8| matches!(b, b'(' | b'[' | b'{' | b')' | b']' | b'}');
    let idx = if offset < bytes.len() && is_bracket(bytes[offset]) {
        offset
    } else if offset > 0 && offset - 1 < bytes.len() && is_bracket(bytes[offset - 1]) {
        offset - 1
    } else {
        return None;
    };

    let ch = bytes[idx];
    match ch {
        b'(' | b'[' | b'{' => {
            let close = match ch {
                b'(' => b')',
                b'[' => b']',
                b'{' => b'}',
                _ => unreachable!(),
            };
            let mut depth = 0i32;
            for (i, &b) in bytes.iter().enumerate().skip(idx) {
                if b == ch {
                    depth += 1;
                } else if b == close {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i);
                    }
                }
            }
            None
        }
        b')' | b']' | b'}' => {
            let open = match ch {
                b')' => b'(',
                b']' => b'[',
                b'}' => b'{',
                _ => unreachable!(),
            };
            let mut depth = 0i32;
            for i in (0..=idx).rev() {
                if bytes[i] == ch {
                    depth += 1;
                } else if bytes[i] == open {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i);
                    }
                }
            }
            None
        }
        _ => None,
    }
}

pub fn toggle_bookmark_line(bookmarks: &[usize], line: usize) -> Vec<usize> {
    let mut next = bookmarks.to_vec();
    if let Some(pos) = next.iter().position(|&l| l == line) {
        next.remove(pos);
    } else {
        next.push(line);
        next.sort_unstable();
    }
    next
}

pub fn extract_bookmarked_text(content: &str, bookmarks: &[usize]) -> String {
    if bookmarks.is_empty() {
        return String::new();
    }
    let lines: Vec<&str> = content.split('\n').collect();
    bookmarks
        .iter()
        .filter_map(|&ln| lines.get(ln.saturating_sub(1)).copied())
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn remove_bookmarked_lines_from_content(content: &str, bookmarks: &[usize]) -> String {
    if bookmarks.is_empty() {
        return content.to_string();
    }
    content
        .split('\n')
        .enumerate()
        .filter(|(idx, _)| !bookmarks.contains(&(idx + 1)))
        .map(|(_, line)| line)
        .collect::<Vec<_>>()
        .join("\n")
}

/// 兼容旧调用点：真正的格式化逻辑在 [`crate::format`]。
pub fn format_document_content(content: &str, language: LanguageId) -> String {
    crate::format::format_document(content, language, 4).text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_sort_and_comment_transforms() {
        let src = "let a = 1;\nlet b = 2;";
        let dup = apply_text_transform(
            src,
            TextTransformKind::DuplicateLine,
            TransformContext {
                cursor_line: 1,
                selection_start: None,
                selection_end: None,
                tab_size: 4,
                language: LanguageId::Rust,
            },
        );
        assert_eq!(dup, "let a = 1;\nlet a = 1;\nlet b = 2;");

        let commented = apply_text_transform(
            src,
            TextTransformKind::ToggleLineComment,
            TransformContext {
                cursor_line: 2,
                selection_start: None,
                selection_end: None,
                tab_size: 4,
                language: LanguageId::Rust,
            },
        );
        assert_eq!(commented, "let a = 1;\n// let b = 2;");
    }

    #[test]
    fn matching_bracket_and_bookmarks() {
        let code = "fn foo() { bar(1); }";
        let open_brace = code.find('{').unwrap();
        let close_brace = find_matching_bracket_offset(code, open_brace).unwrap();
        assert_eq!(close_brace, code.len() - 1);
        assert_eq!(
            find_matching_bracket_offset(code, close_brace),
            Some(open_brace)
        );

        let bm = toggle_bookmark_line(&[3], 1);
        assert_eq!(bm, vec![1, 3]);
        assert_eq!(extract_bookmarked_text("a\nb\nc", &bm), "a\nc");
        assert_eq!(remove_bookmarked_lines_from_content("a\nb\nc", &bm), "b");
    }
}
