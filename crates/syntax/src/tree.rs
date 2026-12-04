//! tree-sitter 驱动的高亮。
//!
//! 与 `tokenize_line` 的分工：
//! - 这里有真语法树，能正确处理跨行字符串/注释、嵌套结构、`#` 开头的属性等；
//! - `tokenize_line` 保留给没有语法包的语言（Markdown / TOML / 纯文本）与超大文件兜底。
//!
//! 输出形状刻意与旧接口一致（每行一组 `SyntaxToken`），这样渲染层不用改结构。

use oxide_core::LanguageId;
use tree_sitter::{Node, Parser};

use crate::{SyntaxToken, SyntaxTokenKind};

/// 这些语言走 tree-sitter。其余（Markdown / TOML / 纯文本）仍用行内分词器。
pub fn supports_tree_sitter(language: LanguageId) -> bool {
    matches!(
        language,
        LanguageId::Rust | LanguageId::Typescript | LanguageId::Json
    )
}

fn grammar(language: LanguageId) -> Option<tree_sitter::Language> {
    Some(match language {
        LanguageId::Rust => tree_sitter_rust::LANGUAGE.into(),
        // .ts 与 .tsx 共用一个语法（TSX 是超集，纯 TS 也能解析）
        LanguageId::Typescript => tree_sitter_typescript::LANGUAGE_TSX.into(),
        LanguageId::Json => tree_sitter_json::LANGUAGE.into(),
        _ => return None,
    })
}

/// 关键字集合：tree-sitter 把关键字作为匿名叶子节点，名字就是关键字本身。
const KEYWORDS: &[&str] = &[
    // Rust
    "fn",
    "let",
    "pub",
    "mut",
    "impl",
    "struct",
    "enum",
    "trait",
    "use",
    "mod",
    "const",
    "static",
    "if",
    "else",
    "match",
    "for",
    "while",
    "loop",
    "return",
    "async",
    "await",
    "where",
    "type",
    "self",
    "Self",
    "super",
    "crate",
    "true",
    "false",
    "in",
    "as",
    "ref",
    "move",
    "dyn",
    "unsafe",
    "extern",
    "break",
    "continue",
    "yield",
    "macro_rules",
    // TypeScript / JavaScript
    "export",
    "import",
    "from",
    "function",
    "var",
    "interface",
    "extends",
    "implements",
    "class",
    "new",
    "null",
    "undefined",
    "this",
    "try",
    "catch",
    "finally",
    "throw",
    "switch",
    "case",
    "default",
    "break",
    "do",
    "typeof",
    "instanceof",
    "delete",
    "void",
    "get",
    "set",
    "of",
    "readonly",
    "public",
    "private",
    "protected",
    "abstract",
    "declare",
    "namespace",
    "enum",
    "satisfies",
    "keyof",
    // JSON
    "true",
    "false",
    "null",
];

fn classify(kind: &str) -> SyntaxTokenKind {
    let k = kind;
    if k.contains("comment") {
        return SyntaxTokenKind::Comment;
    }
    if k.contains("string")
        || k.contains("char_literal")
        || k.contains("escape")
        || k.contains("raw_string")
    {
        return SyntaxTokenKind::String;
    }
    if k.contains("number") || k.contains("integer") || k.contains("float") {
        return SyntaxTokenKind::Number;
    }
    if k.contains("macro") {
        return SyntaxTokenKind::Macro;
    }
    if k == "type_identifier" || k == "primitive_type" || k == "predefined_type" {
        return SyntaxTokenKind::Type;
    }
    if k == "field_identifier" || k == "property_identifier" {
        return SyntaxTokenKind::Property;
    }
    if KEYWORDS.contains(&k) {
        return SyntaxTokenKind::Keyword;
    }
    // 纯符号（"( ", "->", "::", "=" 等）当运算符；字母数字的标识符保持默认色
    if !k.is_empty() && k.chars().all(|c| !c.is_alphanumeric() && c != '_') {
        return SyntaxTokenKind::Operator;
    }
    SyntaxTokenKind::Plain
}

/// 整篇文档高亮。返回 `Some` 表示这一行数据可用（按行对齐，行号从 0 开始）。
pub fn highlight_document(language: LanguageId, content: &str) -> Option<Vec<Vec<SyntaxToken>>> {
    let grammar = grammar(language)?;
    if content.is_empty() {
        return Some(Vec::new());
    }
    let mut parser = Parser::new();
    parser.set_language(&grammar).ok()?;
    let tree = parser.parse(content, None)?;

    // 行首字节偏移表：把节点区间换算成"第几行、哪一段"
    let mut line_starts = vec![0usize];
    for (i, b) in content.bytes().enumerate() {
        if b == b'\n' {
            line_starts.push(i + 1);
        }
    }

    // 收集叶子节点区间（迭代遍历，避免深嵌套把栈打爆）
    let mut spans: Vec<(usize, usize, SyntaxTokenKind)> = Vec::new();
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        let kind = classify(node.kind());
        // 注释与字符串整体着色：它们的子节点是 `//`、引号、内容碎片，
        // 拆开只会把一段注释拆成好几个颜色的碎块。
        if node.child_count() == 0
            || matches!(kind, SyntaxTokenKind::Comment | SyntaxTokenKind::String)
        {
            push_node(&node, &mut spans);
        } else {
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                stack.push(child);
            }
        }
    }
    spans.sort_by_key(|(start, end, _)| (*start, *end));

    // 按顺序铺满全文：token 之间的空白也要补成 Plain，
    // 否则渲染出来是 "fnmain(){" 这种被挤掉的文本（空格全丢了）。
    let mut lines: Vec<Vec<SyntaxToken>> = vec![Vec::new(); line_starts.len()];
    let mut pos = 0usize;
    for (start, end, kind) in spans {
        let start = start.max(pos);
        if start > pos {
            emit_span(
                content,
                &line_starts,
                pos,
                start,
                SyntaxTokenKind::Plain,
                &mut lines,
            );
        }
        if end > start {
            emit_span(content, &line_starts, start, end, kind, &mut lines);
        }
        pos = pos.max(end);
    }
    if pos < content.len() {
        emit_span(
            content,
            &line_starts,
            pos,
            content.len(),
            SyntaxTokenKind::Plain,
            &mut lines,
        );
    }
    Some(lines)
}

fn push_node(node: &Node, out: &mut Vec<(usize, usize, SyntaxTokenKind)>) {
    let start = node.start_byte();
    let end = node.end_byte();
    if end <= start {
        return;
    }
    out.push((start, end, classify(node.kind())));
}

/// 把一个可能跨行的区间按行拆成若干 token。
fn emit_span(
    content: &str,
    line_starts: &[usize],
    start: usize,
    end: usize,
    kind: SyntaxTokenKind,
    lines: &mut [Vec<SyntaxToken>],
) {
    let mut line = match line_starts.binary_search(&start) {
        Ok(i) => i,
        Err(i) => i.saturating_sub(1),
    };
    let mut cursor = start;
    loop {
        let line_end = line_starts
            .get(line + 1)
            .map(|next| next.saturating_sub(1))
            .unwrap_or(content.len());
        let seg_end = end.min(line_end);
        if seg_end > cursor {
            lines[line].push(SyntaxToken {
                text: content[cursor..seg_end].to_string(),
                kind,
            });
        }
        if end <= line_end {
            break;
        }
        line += 1;
        cursor = line_end + 1;
        if line >= lines.len() || cursor >= end {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds_of(lines: &[Vec<SyntaxToken>], needle: &str) -> Option<SyntaxTokenKind> {
        for line in lines {
            for tok in line {
                if tok.text.trim() == needle {
                    return Some(tok.kind);
                }
            }
        }
        None
    }

    #[test]
    fn rust_keyword_string_comment() {
        let code = "// 注释\nfn main() {\n    let s = \"hi\";\n}\n";
        let lines = highlight_document(LanguageId::Rust, code).expect("Rust 应当有语法包");
        assert_eq!(kinds_of(&lines, "fn"), Some(SyntaxTokenKind::Keyword));
        assert_eq!(kinds_of(&lines, "let"), Some(SyntaxTokenKind::Keyword));
        // 字符串 token 带引号，这里按包含判断
        let has_string = lines
            .iter()
            .flat_map(|l| l.iter())
            .any(|t| t.kind == SyntaxTokenKind::String && t.text.contains("hi"));
        assert!(has_string, "字符串应当被识别");
        let has_comment = lines
            .iter()
            .flat_map(|l| l.iter())
            .any(|t| t.kind == SyntaxTokenKind::Comment);
        assert!(has_comment, "注释应当被识别");
    }

    #[test]
    fn multiline_string_spans_lines() {
        let code = "let a = \"line1\nline2\";\n";
        let lines = highlight_document(LanguageId::Rust, code).unwrap();
        // 末尾换行会多出一个空行，这是有意的（与 content.split('\n') 对齐）
        assert!(lines.len() >= 2, "至少两行");
        assert!(lines[0].iter().any(|t| t.kind == SyntaxTokenKind::String));
        assert!(
            lines[1].iter().any(|t| t.kind == SyntaxTokenKind::String),
            "跨行字符串的第二行也要着色"
        );
    }

    #[test]
    fn json_keys_and_numbers() {
        let code = "{\n  \"a\": 1,\n  \"b\": true\n}\n";
        let lines = highlight_document(LanguageId::Json, code).unwrap();
        let has_string = lines
            .iter()
            .flat_map(|l| l.iter())
            .any(|t| t.kind == SyntaxTokenKind::String && t.text.contains("a"));
        assert!(has_string, "JSON 键应当按字符串着色");
        let has_number = lines
            .iter()
            .flat_map(|l| l.iter())
            .any(|t| t.kind == SyntaxTokenKind::Number);
        assert!(has_number);
    }

    #[test]
    fn unsupported_language_returns_none() {
        assert!(highlight_document(LanguageId::Plaintext, "hello").is_none());
        assert!(highlight_document(LanguageId::Markdown, "# 标题").is_none());
        assert!(!supports_tree_sitter(LanguageId::Plaintext));
        assert!(supports_tree_sitter(LanguageId::Rust));
    }

    /// 拼接回去必须和原文逐行相等，否则渲染会错位。
    #[test]
    fn tokens_reconstruct_source_lines() {
        let code = "fn main() {\n\tlet x = 1 + 2;\n}\n";
        let lines = highlight_document(LanguageId::Rust, code).unwrap();
        let src: Vec<&str> = code.split('\n').collect();
        for (i, toks) in lines.iter().enumerate() {
            let joined: String = toks.iter().map(|t| t.text.as_str()).collect();
            if i < src.len() {
                assert_eq!(joined, src[i], "第 {i} 行 token 拼接与原文不一致");
            }
        }
    }
}
