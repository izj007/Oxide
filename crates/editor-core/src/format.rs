//! 文档格式化：JSON 用真正的解析器重排，其余语言用「括号深度感知的重新缩进」。
//!
//! 这里刻意不假装拥有完整 AST 格式化器（那是 rustfmt / prettier / taplo 的活儿），
//! 但保证做到两件事：
//! 1. JSON 走 `serde_json` 解析 + pretty 输出，是货真价实的格式化；
//! 2. 其它语言按语法括号重新计算每行缩进（跳过字符串与注释里的括号），
//!    修掉粘贴进来的乱缩进，且不会改动行内内容。

use crate::document::LanguageId;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormatOutcome {
    pub text: String,
    /// 给状态栏/日志看的一句话说明（成功或降级原因）。
    pub note: String,
    pub changed: bool,
}

/// 可选的格式化器。刻意与文件后缀/语言着色解耦：用户说了算。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatKind {
    /// 按内容自动识别
    Auto,
    Json,
    JavaScript,
    Rust,
    Toml,
    Markdown,
    Text,
}

impl FormatKind {
    pub const ALL: [Self; 6] = [
        Self::Json,
        Self::JavaScript,
        Self::Rust,
        Self::Toml,
        Self::Markdown,
        Self::Text,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "自动识别",
            Self::Json => "JSON",
            Self::JavaScript => "JavaScript / TypeScript",
            Self::Rust => "Rust",
            Self::Toml => "TOML",
            Self::Markdown => "Markdown",
            Self::Text => "纯文本（缩进整理）",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Auto => "按内容猜一个最合适的格式化器",
            Self::Json => "解析后用 2 空格重排，语法错误会回落为缩进整理",
            Self::JavaScript => "按括号层级重排缩进（含对象字面量、箭头函数）",
            Self::Rust => "按括号层级重排缩进（含 match 分支）",
            Self::Toml => "按括号层级重排缩进，适合嵌套表",
            Self::Markdown => "整理空行、标题间距与行尾空白",
            Self::Text => "只按括号层级重排缩进，不改内容",
        }
    }

    /// 给日志/按钮用的短标识。
    pub fn code(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Json => "json",
            Self::JavaScript => "javascript",
            Self::Rust => "rust",
            Self::Toml => "toml",
            Self::Markdown => "markdown",
            Self::Text => "text",
        }
    }
}

/// 按内容猜格式：**不看文件名，也不看语法高亮设置**。
pub fn detect(content: &str) -> FormatKind {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return FormatKind::Text;
    }

    // JSON：首字符是 { 或 [ 并且能真的解析
    if (trimmed.starts_with('{') || trimmed.starts_with('['))
        && serde_json::from_str::<serde_json::Value>(trimmed).is_ok()
    {
        return FormatKind::Json;
    }

    let lines: Vec<&str> = trimmed.lines().take(80).collect();
    let line_count = lines.len().max(1);

    // Markdown：标题 / 列表 / 代码块 / 引用 / 表格
    let md_markers = lines
        .iter()
        .filter(|l| {
            let l = l.trim_start();
            l.starts_with("# ")
                || l.starts_with("## ")
                || l.starts_with("- ")
                || l.starts_with("* ")
                || l.starts_with("> ")
                || l.starts_with("```")
                || (l.starts_with('|') && l.ends_with('|'))
                || l.starts_with("- [ ]")
                || l.starts_with("- [x]")
        })
        .count();
    if trimmed.starts_with("# ") || md_markers * 4 >= line_count {
        return FormatKind::Markdown;
    }

    // TOML：[section] + key = value 占多数
    let toml_sections = lines
        .iter()
        .filter(|l| {
            let l = l.trim();
            (l.starts_with('[') && l.ends_with(']') && !l.starts_with("[["))
                || (l.split_once('=').is_some() && !l.contains("=>") && !l.contains("=="))
        })
        .count();
    if toml_sections * 2 >= line_count && !trimmed.contains(';') && !trimmed.contains("=>") {
        return FormatKind::Toml;
    }

    // Rust：关键字 + 典型语法
    let rust_hits = [
        "fn ", "let mut ", "impl ", "pub fn", "use std", "-> ", "#[derive", "match ", "Option<",
        "Result<",
    ]
    .iter()
    .filter(|k| trimmed.contains(*k))
    .count();
    if rust_hits >= 2 {
        return FormatKind::Rust;
    }

    // JavaScript / TypeScript
    let js_hits = [
        "function ",
        "const ",
        "=>",
        "console.log",
        "document.",
        "export ",
        "import ",
        "async ",
        "await ",
        "let ",
    ]
    .iter()
    .filter(|k| trimmed.contains(*k))
    .count();
    if js_hits >= 2 {
        return FormatKind::JavaScript;
    }

    // 只有括号结构的片段（如 {a:1} 手写对象），按 JS 处理更实用
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        return FormatKind::JavaScript;
    }

    FormatKind::Text
}

/// 按用户选择的格式化器执行（`Auto` 会先做一次内容识别）。
pub fn format_as(content: &str, kind: FormatKind, tab_size: usize) -> FormatOutcome {
    let resolved = if kind == FormatKind::Auto {
        detect(content)
    } else {
        kind
    };
    let mut outcome = match resolved {
        FormatKind::Json => format_document(content, LanguageId::Json, tab_size),
        FormatKind::Markdown => format_document(content, LanguageId::Markdown, tab_size),
        FormatKind::Rust => format_document(content, LanguageId::Rust, tab_size),
        FormatKind::Toml => format_document(content, LanguageId::Toml, tab_size),
        FormatKind::JavaScript => format_document(content, LanguageId::Typescript, tab_size),
        FormatKind::Text | FormatKind::Auto => {
            let text = reindent(content, tab_size);
            FormatOutcome {
                changed: text != content,
                text,
                note: "已按括号层级重排缩进".into(),
            }
        }
    };
    outcome.note = format!("{} · {}", resolved.label(), outcome.note);
    outcome
}

fn finish(original: &str, text: String, note: String) -> FormatOutcome {
    let changed = text != original;
    FormatOutcome {
        text,
        note,
        changed,
    }
}

/// 统一入口：按语言选择格式化策略。
pub fn format_document(content: &str, language: LanguageId, tab_size: usize) -> FormatOutcome {
    let tab = tab_size.clamp(1, 8);
    match language {
        LanguageId::Json => match serde_json::from_str::<serde_json::Value>(content) {
            Ok(value) => {
                let pretty =
                    serde_json::to_string_pretty(&value).unwrap_or_else(|_| content.to_string());
                finish(
                    content,
                    format!("{pretty}\n"),
                    "JSON 已格式化（serde_json 解析）".into(),
                )
            }
            Err(err) => {
                let text = reindent(content, tab);
                finish(
                    content,
                    text,
                    format!("JSON 语法有误，已按括号缩进整理：{err}"),
                )
            }
        },
        LanguageId::Markdown => {
            let text = tidy_markdown(content);
            finish(
                content,
                text,
                "Markdown 已整理（行尾空格/空行/标题空行）".into(),
            )
        }
        LanguageId::Plaintext => finish(content, content.to_string(), "纯文本无需格式化".into()),
        LanguageId::Rust | LanguageId::Typescript | LanguageId::Toml => {
            let text = reindent(content, tab);
            finish(content, text, "已按括号层级重新缩进".into())
        }
    }
}

/// 逐行重新计算缩进：括号深度决定层级，字符串/注释内部的括号不计入。
pub fn reindent(content: &str, tab_size: usize) -> String {
    let indent_unit = " ".repeat(tab_size.clamp(1, 8));
    let mut depth: usize = 0;
    let mut out = String::with_capacity(content.len() + content.len() / 8);
    let lines: Vec<&str> = content.split('\n').collect();

    for line in &lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            out.push('\n');
            continue;
        }

        // 行首是闭合括号时，本行先退一级
        let closes_first =
            trimmed.starts_with('}') || trimmed.starts_with(')') || trimmed.starts_with(']');
        let line_depth = if closes_first {
            depth.saturating_sub(1)
        } else {
            depth
        };

        for _ in 0..line_depth {
            out.push_str(&indent_unit);
        }
        out.push_str(trimmed);

        let (opens, closes) = count_brackets(trimmed);
        depth = depth.saturating_add(opens).saturating_sub(closes);
        out.push('\n');
    }

    // split('\n') 会为结尾换行多产生一个空元素，去掉多余的那个换行
    if out.ends_with('\n') && !content.ends_with('\n') {
        out.pop();
    }
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// 统计一行里净增加的括号数（忽略字符串、注释中的括号）。
fn count_brackets(line: &str) -> (usize, usize) {
    let mut opens = 0usize;
    let mut closes = 0usize;
    let mut chars = line.chars().peekable();
    let mut in_single = false;
    let mut in_double = false;
    let mut in_backtick = false;

    while let Some(ch) = chars.next() {
        match ch {
            '\\' if in_single || in_double || in_backtick => {
                chars.next();
            }
            '"' if !in_single && !in_backtick => in_double = !in_double,
            '\'' if !in_double && !in_backtick => in_single = !in_single,
            '`' if !in_double && !in_single => in_backtick = !in_backtick,
            '/' if !in_single && !in_double && !in_backtick && chars.peek() == Some(&'/') => break,
            _ if in_single || in_double || in_backtick => {}
            '{' | '(' | '[' => opens += 1,
            '}' | ')' | ']' => closes += 1,
            _ => {}
        }
    }
    (opens, closes)
}

/// Markdown 轻整理：去行尾空白、压缩多余空行、保证标题前后有空行、结尾单换行。
fn tidy_markdown(content: &str) -> String {
    let mut lines: Vec<String> = content
        .split('\n')
        .map(|l| l.trim_end().to_string())
        .collect();

    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }

    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    for (idx, line) in lines.iter().enumerate() {
        let is_heading = line.starts_with('#');
        if is_heading && idx > 0 && !out.last().is_some_and(|l| l.is_empty()) {
            out.push(String::new());
        }
        out.push(line.clone());
        // 标题后面补一个空行（除非下一行本来就是空行或已是结尾）
        if is_heading {
            let next_is_blank = lines.get(idx + 1).is_none_or(|l| l.is_empty());
            if !next_is_blank {
                out.push(String::new());
            }
        }
    }

    // 压缩连续空行
    let mut collapsed: Vec<String> = Vec::with_capacity(out.len());
    for line in out {
        if line.is_empty() && collapsed.last().is_some_and(|l: &String| l.is_empty()) {
            continue;
        }
        collapsed.push(line);
    }

    let mut text = collapsed.join("\n");
    text.push('\n');
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_is_pretty_printed() {
        let out = format_document("{\"a\":1,\"b\":[1,2]}", LanguageId::Json, 2);
        assert!(out.text.contains("\n  \"a\": 1,"), "got: {}", out.text);
        assert!(out.note.contains("serde_json"));
    }

    #[test]
    fn broken_json_falls_back_to_reindent() {
        let out = format_document("{\n\"a\": 1,\n}", LanguageId::Json, 2);
        assert!(out.note.contains("语法有误"));
        assert!(out.text.contains("  \"a\": 1,"));
    }

    #[test]
    fn javascript_is_reindented() {
        let src = "function f() {\nif (a) {\nreturn 1;\n}\nreturn 2;\n}";
        let out = format_document(src, LanguageId::Typescript, 2);
        assert_eq!(
            out.text,
            "function f() {\n  if (a) {\n    return 1;\n  }\n  return 2;\n}\n"
        );
    }

    #[test]
    fn brackets_in_strings_and_comments_are_ignored() {
        let src = "const s = \"}}}\";\n// {{{\nnext();";
        let out = format_document(src, LanguageId::Typescript, 4);
        assert!(out.text.starts_with("const s = \"}}}\";\n// {{{\nnext();"));
    }

    #[test]
    fn markdown_gets_blank_line_after_heading_and_single_trailing_newline() {
        let src = "# 标题\n正文   \n\n\n\n## 二级\n更多";
        let out = format_document(src, LanguageId::Markdown, 4);
        assert_eq!(out.text, "# 标题\n\n正文\n\n## 二级\n\n更多\n");
    }

    #[test]
    fn plaintext_is_untouched() {
        let src = "  keep  exactly  \n";
        let out = format_document(src, LanguageId::Plaintext, 4);
        assert_eq!(out.text, src);
        assert!(!out.changed);
    }

    #[test]
    fn detects_json_from_content_ignoring_extension() {
        assert_eq!(detect("{\"a\":1,\"b\":[1,2]}"), FormatKind::Json);
        assert_eq!(detect("  [1, 2, 3]  "), FormatKind::Json);
    }

    #[test]
    fn detects_markdown_and_rust_and_js() {
        assert_eq!(detect("# 标题\n\n正文\n- 列表"), FormatKind::Markdown);
        assert_eq!(
            detect("pub fn main() {\n    let mut x = 1;\n}"),
            FormatKind::Rust
        );
        assert_eq!(
            detect("const f = async () => { await x(); };"),
            FormatKind::JavaScript
        );
    }

    #[test]
    fn detects_toml_and_falls_back_to_text() {
        assert_eq!(
            detect("[editor]\nfont_size = 14\ntab_size = 4"),
            FormatKind::Toml
        );
        assert_eq!(detect("就是一段普通的中文文本"), FormatKind::Text);
    }

    #[test]
    fn format_as_auto_pretty_prints_json_fragment() {
        let out = format_as("{\"a\":1}", FormatKind::Auto, 2);
        assert!(out.text.contains("\n  \"a\": 1"), "got {}", out.text);
        assert!(out.note.contains("JSON"));
    }

    #[test]
    fn format_as_respects_explicit_choice() {
        // 内容是 JSON，但用户明确选了 Markdown：不应产生 JSON 美化
        let out = format_as("{\"a\":1}", FormatKind::Markdown, 2);
        assert!(!out.note.contains("JSON"));
        assert!(out.note.contains("Markdown"));
    }
}
