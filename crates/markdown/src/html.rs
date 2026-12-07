//! Markdown → 独立 HTML：用于「导出为 HTML」。
//!
//! 复用已有的块级/行内解析结果，输出一份自带样式、双击即可用浏览器打开的文档。
//! 所有文本都做过转义，链接只允许 http/https/mailto/相对路径，避免导出文件里带脚本。

use crate::{InlineNode, MarkdownBlock, TableAlign, parse_markdown_document};

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn safe_href(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("mailto:")
        || lower.starts_with("#")
        || lower.starts_with("./")
        || lower.starts_with("../")
    {
        Some(escape(trimmed))
    } else if lower.contains(':') {
        // 其它协议（javascript: / data: 等）一律丢弃
        None
    } else {
        Some(escape(trimmed))
    }
}

fn inline_to_html(nodes: &[InlineNode]) -> String {
    let mut out = String::new();
    for node in nodes {
        match node {
            InlineNode::Text(t) => out.push_str(&escape(t)),
            InlineNode::Bold(c) => {
                out.push_str("<strong>");
                out.push_str(&inline_to_html(c));
                out.push_str("</strong>");
            }
            InlineNode::Italic(c) => {
                out.push_str("<em>");
                out.push_str(&inline_to_html(c));
                out.push_str("</em>");
            }
            InlineNode::BoldItalic(c) => {
                out.push_str("<strong><em>");
                out.push_str(&inline_to_html(c));
                out.push_str("</em></strong>");
            }
            InlineNode::Strike(c) => {
                out.push_str("<del>");
                out.push_str(&inline_to_html(c));
                out.push_str("</del>");
            }
            InlineNode::Code(t) => {
                out.push_str("<code>");
                out.push_str(&escape(t));
                out.push_str("</code>");
            }
            InlineNode::Link { text, href } => match safe_href(href) {
                Some(link) => {
                    out.push_str(&format!("<a href=\"{link}\">{}</a>", escape(text)));
                }
                None => out.push_str(&escape(text)),
            },
            InlineNode::Image { alt, src } => match safe_href(src) {
                Some(link) => {
                    out.push_str(&format!("<img src=\"{link}\" alt=\"{}\" />", escape(alt)));
                }
                None => out.push_str(&escape(alt)),
            },
        }
    }
    out
}

fn align_attr(align: TableAlign) -> &'static str {
    match align {
        TableAlign::Left => "left",
        TableAlign::Center => "center",
        TableAlign::Right => "right",
        TableAlign::None => "left",
    }
}

/// 把 Markdown 正文转成完整 HTML 文档（带内嵌样式表）。
pub fn to_html(markdown: &str, title: &str) -> String {
    let blocks = parse_markdown_document(markdown);
    let mut body = String::new();

    for block in &blocks {
        match block {
            MarkdownBlock::Heading { level, inline, .. } => {
                let lvl = (*level).clamp(1, 6);
                body.push_str(&format!("<h{lvl}>{}</h{lvl}>\n", inline_to_html(inline)));
            }
            MarkdownBlock::Paragraph { inline, .. } => {
                body.push_str(&format!("<p>{}</p>\n", inline_to_html(inline)));
            }
            MarkdownBlock::Blockquote { lines, .. } => {
                body.push_str("<blockquote>\n");
                for line in lines {
                    body.push_str(&format!("<p>{}</p>\n", inline_to_html(line)));
                }
                body.push_str("</blockquote>\n");
            }
            MarkdownBlock::Code { language, code, .. } => {
                let lang = if language.is_empty() {
                    "text"
                } else {
                    language
                };
                body.push_str(&format!(
                    "<pre class=\"code\"><code data-lang=\"{}\">{}</code></pre>\n",
                    escape(lang),
                    escape(code)
                ));
            }
            MarkdownBlock::List { ordered, items, .. } => {
                let tag = if *ordered { "ol" } else { "ul" };
                body.push_str(&format!("<{tag}>\n"));
                for item in items {
                    match item.checked {
                        Some(true) => body.push_str(&format!(
                            "<li class=\"task done\"><input type=\"checkbox\" checked disabled /> {}</li>\n",
                            inline_to_html(&item.inline)
                        )),
                        Some(false) => body.push_str(&format!(
                            "<li class=\"task\"><input type=\"checkbox\" disabled /> {}</li>\n",
                            inline_to_html(&item.inline)
                        )),
                        None => body.push_str(&format!(
                            "<li>{}</li>\n",
                            inline_to_html(&item.inline)
                        )),
                    }
                }
                body.push_str(&format!("</{tag}>\n"));
            }
            MarkdownBlock::Table {
                headers,
                alignments,
                rows,
                ..
            } => {
                body.push_str("<table>\n<thead><tr>");
                for (i, cell) in headers.iter().enumerate() {
                    let align = alignments.get(i).copied().unwrap_or(TableAlign::None);
                    body.push_str(&format!(
                        "<th style=\"text-align:{}\">{}</th>",
                        align_attr(align),
                        inline_to_html(cell)
                    ));
                }
                body.push_str("</tr></thead>\n<tbody>\n");
                for row in rows {
                    body.push_str("<tr>");
                    for (i, cell) in row.iter().enumerate() {
                        let align = alignments.get(i).copied().unwrap_or(TableAlign::None);
                        body.push_str(&format!(
                            "<td style=\"text-align:{}\">{}</td>",
                            align_attr(align),
                            inline_to_html(cell)
                        ));
                    }
                    body.push_str("</tr>\n");
                }
                body.push_str("</tbody>\n</table>\n");
            }
            MarkdownBlock::Hr { .. } => body.push_str("<hr />\n"),
        }
    }

    format!(
        r#"<!DOCTYPE html>
<html lang="zh-CN">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1" />
<title>{title}</title>
<style>
:root {{ color-scheme: light dark; }}
body {{
  margin: 0 auto; max-width: 780px; padding: 48px 24px 96px;
  font-family: -apple-system, "Segoe UI", "Microsoft YaHei", "PingFang SC", sans-serif;
  font-size: 16px; line-height: 1.75; color: #1f2328; background: #ffffff;
}}
h1,h2,h3,h4,h5,h6 {{ line-height: 1.35; margin: 1.6em 0 0.6em; }}
h1 {{ font-size: 2em; border-bottom: 1px solid #e5e7eb; padding-bottom: .3em; }}
h2 {{ font-size: 1.55em; border-bottom: 1px solid #eef0f3; padding-bottom: .25em; }}
h3 {{ font-size: 1.28em; }}
p {{ margin: 0.85em 0; }}
a {{ color: #2563eb; text-decoration: none; }}
a:hover {{ text-decoration: underline; }}
code {{ background: #f3f4f6; border-radius: 4px; padding: .15em .35em; font-size: .9em;
        font-family: "JetBrains Mono", "Cascadia Mono", Consolas, "Courier New", monospace; }}
pre.code {{ background: #f6f8fa; border: 1px solid #e5e7eb; border-radius: 8px;
            padding: 14px 16px; overflow-x: auto; }}
pre.code code {{ background: none; padding: 0; font-size: .88em; }}
blockquote {{ margin: 1em 0; padding: .2em 1em; border-left: 4px solid #d0d7de; color: #57606a; }}
table {{ border-collapse: collapse; width: 100%; margin: 1.2em 0; font-size: .95em; }}
th, td {{ border: 1px solid #e5e7eb; padding: 8px 12px; }}
th {{ background: #f6f8fa; font-weight: 600; }}
hr {{ border: none; border-top: 1px solid #e5e7eb; margin: 2em 0; }}
li.task {{ list-style: none; margin-left: -1.2em; }}
li.task.done {{ color: #6b7280; }}
img {{ max-width: 100%; }}
@media (prefers-color-scheme: dark) {{
  body {{ background: #0d1117; color: #e6edf3; }}
  code, pre.code, th {{ background: #161b22; }}
  pre.code, th, td, h1, h2, hr {{ border-color: #30363d; }}
  blockquote {{ border-color: #30363d; color: #9da7b3; }}
  a {{ color: #58a6ff; }}
}}
</style>
</head>
<body>
{body}</body>
</html>
"#,
        title = escape(title),
        body = body
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_headings_paragraphs_and_inline_marks() {
        let html = to_html("# 标题\n\n正文 **粗体** 与 `代码`", "doc");
        assert!(html.contains("<h1>标题</h1>"));
        assert!(html.contains("<strong>粗体</strong>"));
        assert!(html.contains("<code>代码</code>"));
    }

    #[test]
    fn escapes_html_and_blocks_dangerous_links() {
        let html = to_html(
            "<script>alert(1)</script>\n\n[点我](javascript:alert(1))",
            "doc",
        );
        assert!(!html.contains("<script>alert"));
        assert!(!html.contains("javascript:"));
        assert!(html.contains("&lt;script&gt;"));
    }

    #[test]
    fn renders_lists_tables_and_code() {
        let src = "- [x] 完成\n- [ ] 未完成\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n\n```rust\nfn main() {}\n```";
        let html = to_html(src, "doc");
        assert!(html.contains("<input type=\"checkbox\" checked"));
        assert!(html.contains("<table>"));
        assert!(html.contains("<pre class=\"code\">"));
        assert!(html.contains("fn main() {}"));
    }
}
