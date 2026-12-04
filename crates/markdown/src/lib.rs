use oxide_core::LanguageId;
use regex::Regex;
use serde::{Deserialize, Serialize};

pub mod html;

pub use html::to_html;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum InlineNode {
    Text(String),
    Bold(Vec<InlineNode>),
    Italic(Vec<InlineNode>),
    BoldItalic(Vec<InlineNode>),
    Strike(Vec<InlineNode>),
    Code(String),
    Link { text: String, href: String },
    Image { alt: String, src: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TableAlign {
    Left,
    Center,
    Right,
    None,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListItemNode {
    pub text: String,
    pub inline: Vec<InlineNode>,
    pub checked: Option<bool>,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum MarkdownBlock {
    Heading {
        level: u8,
        text: String,
        inline: Vec<InlineNode>,
        slug: String,
        line: usize,
    },
    Paragraph {
        inline: Vec<InlineNode>,
        line: usize,
    },
    Blockquote {
        lines: Vec<Vec<InlineNode>>,
        line: usize,
    },
    Code {
        language: String,
        code: String,
        line: usize,
    },
    List {
        ordered: bool,
        items: Vec<ListItemNode>,
        line: usize,
    },
    Table {
        headers: Vec<Vec<InlineNode>>,
        alignments: Vec<TableAlign>,
        rows: Vec<Vec<Vec<InlineNode>>>,
        line: usize,
    },
    Hr {
        line: usize,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MarkdownStats {
    pub chars: usize,
    pub words: usize,
    pub headings: usize,
    pub read_minutes: usize,
}

pub fn sanitize_markdown_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "#".into();
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("javascript:")
        || lower.starts_with("data:")
        || lower.starts_with("vbscript:")
    {
        "#".into()
    } else {
        trimmed.to_string()
    }
}

pub fn map_fence_language(lang: &str) -> LanguageId {
    match lang.trim().to_ascii_lowercase().as_str() {
        "rs" | "rust" => LanguageId::Rust,
        "ts" | "tsx" | "js" | "jsx" | "javascript" | "typescript" => LanguageId::Typescript,
        "json" | "jsonc" => LanguageId::Json,
        "toml" => LanguageId::Toml,
        "md" | "markdown" => LanguageId::Markdown,
        _ => LanguageId::Plaintext,
    }
}

fn slugify_heading(text: &str) -> String {
    let mut slug = String::new();
    let mut last_dash = false;
    for ch in text.trim().chars() {
        if ch.is_alphanumeric() || ch == '_' || ('\u{4e00}'..='\u{9fa5}').contains(&ch) {
            for lc in ch.to_lowercase() {
                slug.push(lc);
            }
            last_dash = false;
        } else if (ch.is_whitespace() || ch == '-') && !slug.is_empty() && !last_dash {
            slug.push('-');
            last_dash = true;
        }
    }
    let trimmed = slug.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "section".into()
    } else {
        trimmed
    }
}

pub fn parse_inline_markdown(input: &str) -> Vec<InlineNode> {
    let mut nodes: Vec<InlineNode> = Vec::new();
    let mut i = 0usize;

    let push_text = |nodes: &mut Vec<InlineNode>, txt: &str| {
        if txt.is_empty() {
            return;
        }
        if let Some(InlineNode::Text(prev)) = nodes.last_mut() {
            prev.push_str(txt);
        } else {
            nodes.push(InlineNode::Text(txt.to_string()));
        }
    };

    let img_rx = Regex::new(r#"^!\[([^\]]*)\]\(([^)\s]+)(?:\s+"[^"]*")?\)"#).unwrap();
    let link_rx = Regex::new(r#"^\[([^\]]+)\]\(([^)\s]+)(?:\s+"[^"]*")?\)"#).unwrap();

    while i < input.len() {
        let rest = &input[i..];

        if rest.starts_with('\\') && rest.len() > 1 {
            let next_ch = rest[1..].chars().next().unwrap();
            if "\\`*_{}[]()#+-!~|.".contains(next_ch) {
                let mut buf = [0u8; 4];
                push_text(&mut nodes, next_ch.encode_utf8(&mut buf));
                i += 1 + next_ch.len_utf8();
                continue;
            }
        }

        if rest.starts_with('`')
            && let Some(end) = rest[1..].find('`')
        {
            nodes.push(InlineNode::Code(rest[1..1 + end].to_string()));
            i += end + 2;
            continue;
        }

        if rest.starts_with("![")
            && let Some(caps) = img_rx.captures(rest)
        {
            nodes.push(InlineNode::Image {
                alt: caps[1].to_string(),
                src: sanitize_markdown_url(&caps[2]),
            });
            i += caps[0].len();
            continue;
        }

        if rest.starts_with('[')
            && let Some(caps) = link_rx.captures(rest)
        {
            nodes.push(InlineNode::Link {
                text: caps[1].to_string(),
                href: sanitize_markdown_url(&caps[2]),
            });
            i += caps[0].len();
            continue;
        }

        if (rest.starts_with("***") || rest.starts_with("___"))
            && let Some(end) = rest[3..].find(&rest[..3])
            && end > 0
        {
            nodes.push(InlineNode::BoldItalic(parse_inline_markdown(
                &rest[3..3 + end],
            )));
            i += end + 6;
            continue;
        }

        if (rest.starts_with("**") || rest.starts_with("__"))
            && let Some(end) = rest[2..].find(&rest[..2])
            && end > 0
        {
            nodes.push(InlineNode::Bold(parse_inline_markdown(&rest[2..2 + end])));
            i += end + 4;
            continue;
        }

        if rest.starts_with("~~")
            && let Some(end) = rest[2..].find("~~")
            && end > 0
        {
            nodes.push(InlineNode::Strike(parse_inline_markdown(&rest[2..2 + end])));
            i += end + 4;
            continue;
        }

        if rest.starts_with('*') || rest.starts_with('_') {
            let delim = &rest[..1];
            if let Some(end) = rest[1..].find(delim)
                && end > 0
            {
                let inner = &rest[1..1 + end];
                if !inner.starts_with(' ') && !inner.ends_with(' ') {
                    nodes.push(InlineNode::Italic(parse_inline_markdown(inner)));
                    i += end + 2;
                    continue;
                }
            }
        }

        let ch = rest.chars().next().unwrap();
        let mut buf = [0u8; 4];
        push_text(&mut nodes, ch.encode_utf8(&mut buf));
        i += ch.len_utf8();
    }

    nodes
}

fn split_table_row(line: &str) -> Vec<String> {
    let trimmed = line.trim().strip_prefix('|').unwrap_or(line.trim());
    let trimmed = trimmed.strip_suffix('|').unwrap_or(trimmed);
    let mut cells = Vec::new();
    let mut current = String::new();
    let mut chars = trimmed.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' && chars.peek() == Some(&'|') {
            current.push('|');
            chars.next();
        } else if ch == '|' {
            cells.push(current.trim().to_string());
            current.clear();
        } else {
            current.push(ch);
        }
    }
    cells.push(current.trim().to_string());
    cells
}

fn is_table_separator_line(line: &str) -> Option<Vec<TableAlign>> {
    if !line.contains('|') {
        return None;
    }
    let sep_rx = Regex::new(r"^:?-{2,}:?$").unwrap();
    let cells = split_table_row(line);
    if cells.is_empty() {
        return None;
    }
    let mut aligns = Vec::with_capacity(cells.len());
    for cell in cells {
        if !sep_rx.is_match(&cell) {
            return None;
        }
        let starts = cell.starts_with(':');
        let ends = cell.ends_with(':');
        aligns.push(match (starts, ends) {
            (true, true) => TableAlign::Center,
            (false, true) => TableAlign::Right,
            (true, false) => TableAlign::Left,
            (false, false) => TableAlign::None,
        });
    }
    Some(aligns)
}

pub fn parse_markdown_document(content: &str) -> Vec<MarkdownBlock> {
    let normalized = content.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    let mut blocks = Vec::new();
    let mut i = 0usize;

    let heading_rx = Regex::new(r"^(#{1,6})\s+(.+?)(?:\s+#+)?$").unwrap();
    let hr_rx = Regex::new(r"^(?:---+|===+|\*\*\*+|___+)$").unwrap();
    let ul_rx = Regex::new(r"^\s*[-*+]\s+(.*)$").unwrap();
    let ol_rx = Regex::new(r"^\s*\d+[.)]\s+(.*)$").unwrap();
    let task_rx = Regex::new(r"^\[([ xX])\]\s+(.*)$").unwrap();

    while i < lines.len() {
        let raw = lines[i];
        let trimmed = raw.trim();

        if trimmed.is_empty() {
            i += 1;
            continue;
        }

        if let Some(fence) = trimmed
            .strip_prefix("```")
            .map(|l| ("```", l))
            .or_else(|| trimmed.strip_prefix("~~~").map(|l| ("~~~", l)))
        {
            let start_line = i + 1;
            let language = fence.1.trim().to_string();
            let mut code_lines = Vec::new();
            i += 1;
            while i < lines.len() && !lines[i].trim().starts_with(fence.0) {
                code_lines.push(lines[i]);
                i += 1;
            }
            if i < lines.len() {
                i += 1;
            }
            blocks.push(MarkdownBlock::Code {
                language,
                code: code_lines.join("\n"),
                line: start_line,
            });
            continue;
        }

        if let Some(caps) = heading_rx.captures(trimmed) {
            let level = caps[1].len() as u8;
            let text = caps[2].trim().to_string();
            blocks.push(MarkdownBlock::Heading {
                level,
                inline: parse_inline_markdown(&text),
                slug: slugify_heading(&text),
                text,
                line: i + 1,
            });
            i += 1;
            continue;
        }

        if hr_rx.is_match(trimmed) {
            blocks.push(MarkdownBlock::Hr { line: i + 1 });
            i += 1;
            continue;
        }

        if trimmed.starts_with('>') {
            let start_line = i + 1;
            let mut quote_lines = Vec::new();
            while i < lines.len() && lines[i].trim().starts_with('>') {
                let stripped = lines[i].trim().trim_start_matches('>').trim_start();
                if !stripped.is_empty() {
                    quote_lines.push(parse_inline_markdown(stripped));
                }
                i += 1;
            }
            blocks.push(MarkdownBlock::Blockquote {
                lines: quote_lines,
                line: start_line,
            });
            continue;
        }

        if trimmed.contains('|')
            && i + 1 < lines.len()
            && let Some(alignments) = is_table_separator_line(lines[i + 1])
        {
            let start_line = i + 1;
            let headers_raw = split_table_row(raw);
            i += 2;
            let mut rows = Vec::new();
            while i < lines.len() && lines[i].trim().contains('|') && !lines[i].trim().is_empty() {
                let cells = split_table_row(lines[i]);
                let normalized_row = (0..headers_raw.len())
                    .map(|idx| {
                        parse_inline_markdown(cells.get(idx).map(String::as_str).unwrap_or(""))
                    })
                    .collect();
                rows.push(normalized_row);
                i += 1;
            }
            blocks.push(MarkdownBlock::Table {
                headers: headers_raw
                    .iter()
                    .map(|h| parse_inline_markdown(h))
                    .collect(),
                alignments,
                rows,
                line: start_line,
            });
            continue;
        }

        if ul_rx.is_match(raw) || ol_rx.is_match(raw) {
            let ordered = ol_rx.is_match(raw);
            let start_line = i + 1;
            let mut items = Vec::new();
            while i < lines.len() {
                let cur = lines[i];
                let caps = if ordered {
                    ol_rx.captures(cur)
                } else {
                    ul_rx.captures(cur)
                };
                let Some(c) = caps else { break };
                let mut item_text = c[1].to_string();
                let mut checked = None;
                if let Some(t) = task_rx.captures(&item_text) {
                    checked = Some(t[1].eq_ignore_ascii_case("x"));
                    item_text = t[2].to_string();
                }
                items.push(ListItemNode {
                    inline: parse_inline_markdown(&item_text),
                    text: item_text,
                    checked,
                    line: i + 1,
                });
                i += 1;
            }
            blocks.push(MarkdownBlock::List {
                ordered,
                items,
                line: start_line,
            });
            continue;
        }

        let start_line = i + 1;
        let mut para_lines = Vec::new();
        while i < lines.len() {
            let cur = lines[i];
            let cur_trim = cur.trim();
            if cur_trim.is_empty()
                || heading_rx.is_match(cur_trim)
                || cur_trim.starts_with('>')
                || cur_trim.starts_with("```")
                || cur_trim.starts_with("~~~")
                || hr_rx.is_match(cur_trim)
                || ul_rx.is_match(cur)
                || ol_rx.is_match(cur)
                || (cur_trim.contains('|')
                    && i + 1 < lines.len()
                    && is_table_separator_line(lines[i + 1]).is_some())
            {
                break;
            }
            para_lines.push(cur_trim);
            i += 1;
        }
        if !para_lines.is_empty() {
            blocks.push(MarkdownBlock::Paragraph {
                inline: parse_inline_markdown(&para_lines.join(" ")),
                line: start_line,
            });
        } else {
            i += 1;
        }
    }

    blocks
}

pub fn toggle_markdown_task_line(content: &str, line_number: usize) -> String {
    let mut lines: Vec<String> = content.split('\n').map(ToOwned::to_owned).collect();
    let idx = line_number.saturating_sub(1);
    if idx >= lines.len() {
        return content.to_string();
    }
    let rx = Regex::new(r"^(\s*[-*+]\s+)\[([ xX])\]").unwrap();
    let line = &lines[idx];
    let replaced = rx
        .replace(line, |caps: &regex::Captures| {
            let next_mark = if caps[2].eq_ignore_ascii_case("x") {
                " "
            } else {
                "x"
            };
            format!("{}[{next_mark}]", &caps[1])
        })
        .into_owned();
    if replaced == *line {
        return content.to_string();
    }
    lines[idx] = replaced;
    lines.join("\n")
}

pub fn extract_markdown_stats(content: &str, blocks: &[MarkdownBlock]) -> MarkdownStats {
    let chars = content.chars().filter(|c| !c.is_whitespace()).count();
    let words = content.split_whitespace().count();
    let headings = blocks
        .iter()
        .filter(|b| matches!(b, MarkdownBlock::Heading { .. }))
        .count();
    let read_minutes = (chars / 350).max(1);
    MarkdownStats {
        chars,
        words,
        headings,
        read_minutes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_headings_tables_code_and_tasks() {
        let md = "# Title\n\n| A | B |\n| :--- | ---: |\n| `x` | 1 |\n\n- [ ] Task one\n- [x] Done";
        let blocks = parse_markdown_document(md);
        assert!(matches!(
            &blocks[0],
            MarkdownBlock::Heading { level: 1, .. }
        ));
        assert!(
            matches!(&blocks[1], MarkdownBlock::Table { alignments, .. } if alignments == &[TableAlign::Left, TableAlign::Right])
        );
        assert!(
            matches!(&blocks[2], MarkdownBlock::List { items, .. } if items[0].checked == Some(false) && items[1].checked == Some(true))
        );

        let toggled = toggle_markdown_task_line(md, 7);
        assert!(toggled.contains("- [x] Task one"));
    }

    #[test]
    fn sanitizes_dangerous_urls() {
        assert_eq!(sanitize_markdown_url("javascript:alert(1)"), "#");
        assert_eq!(
            sanitize_markdown_url("https://example.com"),
            "https://example.com"
        );
    }
}
