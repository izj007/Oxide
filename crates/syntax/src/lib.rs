use oxide_core::LanguageId;

mod tree;
pub use tree::{highlight_document, supports_tree_sitter};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyntaxTokenKind {
    Plain,
    Keyword,
    Type,
    Function,
    String,
    Number,
    Comment,
    Macro,
    Operator,
    Property,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxToken {
    pub text: String,
    pub kind: SyntaxTokenKind,
}

const RUST_KEYWORDS: &[&str] = &[
    "pub", "fn", "struct", "enum", "trait", "impl", "use", "mod", "let", "mut", "const", "static",
    "if", "else", "match", "for", "while", "loop", "return", "async", "await", "where", "type",
    "self", "Self", "super", "crate", "true", "false", "in", "as", "ref",
];

const RUST_TYPES: &[&str] = &[
    "String",
    "str",
    "u8",
    "u16",
    "u32",
    "u64",
    "usize",
    "i32",
    "i64",
    "f32",
    "f64",
    "bool",
    "Vec",
    "Option",
    "Result",
    "Ok",
    "Err",
    "Some",
    "None",
    "Box",
    "Arc",
    "Mutex",
    "Document",
    "Buffer",
    "DocumentId",
    "DocumentPath",
    "DocumentSnapshot",
    "TextEdit",
    "EditReceipt",
    "EditorResult",
    "EditorState",
    "ProposedEdit",
    "CompletionRequest",
    "CompletionResponse",
    "ModelStream",
    "ModelInfo",
    "ModelProvider",
    "EditorService",
];

const TS_KEYWORDS: &[&str] = &[
    "export",
    "import",
    "from",
    "function",
    "async",
    "await",
    "const",
    "let",
    "var",
    "return",
    "if",
    "else",
    "for",
    "of",
    "in",
    "interface",
    "type",
    "true",
    "false",
    "null",
];

pub fn tokenize_line(line: &str, language: LanguageId) -> Vec<SyntaxToken> {
    if line.is_empty() {
        return vec![SyntaxToken {
            text: " ".into(),
            kind: SyntaxTokenKind::Plain,
        }];
    }

    if language == LanguageId::Markdown {
        let trimmed = line.trim();
        let kind = if trimmed.starts_with('#') {
            SyntaxTokenKind::Keyword
        } else if trimmed.starts_with('>') {
            SyntaxTokenKind::Comment
        } else {
            SyntaxTokenKind::Plain
        };
        return vec![SyntaxToken {
            text: line.to_string(),
            kind,
        }];
    }

    let mut tokens = Vec::new();
    let mut i = 0usize;
    let bytes = line.as_bytes();

    while i < line.len() {
        let rest = &line[i..];

        if matches!(
            language,
            LanguageId::Rust | LanguageId::Typescript | LanguageId::Json
        ) && rest.starts_with("//")
        {
            tokens.push(SyntaxToken {
                text: rest.to_string(),
                kind: SyntaxTokenKind::Comment,
            });
            break;
        }
        if language == LanguageId::Toml && rest.starts_with('#') {
            tokens.push(SyntaxToken {
                text: rest.to_string(),
                kind: SyntaxTokenKind::Comment,
            });
            break;
        }

        if language == LanguageId::Rust
            && rest.starts_with("#[")
            && let Some(end) = rest.find(']')
        {
            tokens.push(SyntaxToken {
                text: rest[..=end].to_string(),
                kind: SyntaxTokenKind::Macro,
            });
            i += end + 1;
            continue;
        }

        let first = bytes[i];
        if first == b'"' || first == b'\'' {
            let quote = first as char;
            let mut j = 1usize;
            let chars: Vec<(usize, char)> = rest.char_indices().collect();
            let mut idx = 1usize;
            while idx < chars.len() {
                let (byte_pos, ch) = chars[idx];
                if ch == '\\' {
                    idx += 2;
                    j = chars.get(idx).map(|x| x.0).unwrap_or(rest.len());
                    continue;
                }
                if ch == quote {
                    j = byte_pos + ch.len_utf8();
                    break;
                }
                j = byte_pos + ch.len_utf8();
                idx += 1;
            }
            if idx >= chars.len() {
                j = rest.len();
            }
            let str_text = &rest[..j];
            let kind = if language == LanguageId::Json && rest[j..].trim_start().starts_with(':') {
                SyntaxTokenKind::Property
            } else {
                SyntaxTokenKind::String
            };
            tokens.push(SyntaxToken {
                text: str_text.to_string(),
                kind,
            });
            i += j;
            continue;
        }

        if first.is_ascii_digit() {
            let mut j = 1usize;
            let mut seen_dot = false;
            while j < rest.len() {
                let b = rest.as_bytes()[j];
                if b.is_ascii_digit() {
                    j += 1;
                } else if b == b'.'
                    && !seen_dot
                    && rest.as_bytes().get(j + 1).is_some_and(u8::is_ascii_digit)
                {
                    seen_dot = true;
                    j += 1;
                } else {
                    break;
                }
            }
            tokens.push(SyntaxToken {
                text: rest[..j].to_string(),
                kind: SyntaxTokenKind::Number,
            });
            i += j;
            continue;
        }

        if first.is_ascii_alphabetic() || first == b'_' {
            let mut j = 1usize;
            while j < rest.len() {
                let b = rest.as_bytes()[j];
                if b.is_ascii_alphanumeric() || b == b'_' {
                    j += 1;
                } else {
                    break;
                }
            }
            let word = &rest[..j];
            let after = &rest[j..];
            if after.starts_with('!') {
                tokens.push(SyntaxToken {
                    text: format!("{word}!"),
                    kind: SyntaxTokenKind::Macro,
                });
                i += j + 1;
                continue;
            }
            let kind = match language {
                LanguageId::Rust => {
                    if RUST_KEYWORDS.contains(&word) {
                        SyntaxTokenKind::Keyword
                    } else if RUST_TYPES.contains(&word) || word.as_bytes()[0].is_ascii_uppercase()
                    {
                        SyntaxTokenKind::Type
                    } else if after.starts_with('(') {
                        SyntaxTokenKind::Function
                    } else {
                        SyntaxTokenKind::Plain
                    }
                }
                LanguageId::Typescript => {
                    if TS_KEYWORDS.contains(&word) {
                        SyntaxTokenKind::Keyword
                    } else if word.as_bytes()[0].is_ascii_uppercase() {
                        SyntaxTokenKind::Type
                    } else if after.starts_with('(') {
                        SyntaxTokenKind::Function
                    } else {
                        SyntaxTokenKind::Plain
                    }
                }
                LanguageId::Toml => {
                    if word == "true" || word == "false" {
                        SyntaxTokenKind::Keyword
                    } else if after.trim_start().starts_with('=') {
                        SyntaxTokenKind::Property
                    } else {
                        SyntaxTokenKind::Plain
                    }
                }
                LanguageId::Json => {
                    if matches!(word, "true" | "false" | "null") {
                        SyntaxTokenKind::Keyword
                    } else {
                        SyntaxTokenKind::Plain
                    }
                }
                _ => SyntaxTokenKind::Plain,
            };
            tokens.push(SyntaxToken {
                text: word.to_string(),
                kind,
            });
            i += j;
            continue;
        }

        if matches!(
            first,
            b'{' | b'}'
                | b'('
                | b')'
                | b'['
                | b']'
                | b'.'
                | b','
                | b':'
                | b';'
                | b'='
                | b'<'
                | b'>'
                | b'&'
                | b'|'
                | b'+'
                | b'-'
                | b'*'
                | b'/'
                | b'!'
                | b'?'
        ) {
            let mut j = 1usize;
            while j < rest.len()
                && matches!(
                    rest.as_bytes()[j],
                    b'{' | b'}'
                        | b'('
                        | b')'
                        | b'['
                        | b']'
                        | b'.'
                        | b','
                        | b':'
                        | b';'
                        | b'='
                        | b'<'
                        | b'>'
                        | b'&'
                        | b'|'
                        | b'+'
                        | b'-'
                        | b'*'
                        | b'/'
                        | b'!'
                        | b'?'
                )
            {
                j += 1;
            }
            tokens.push(SyntaxToken {
                text: rest[..j].to_string(),
                kind: SyntaxTokenKind::Operator,
            });
            i += j;
            continue;
        }

        let ch = rest.chars().next().unwrap();
        let len = ch.len_utf8();
        if ch.is_whitespace() {
            let mut j = len;
            while j < rest.len() {
                let next_ch = rest[j..].chars().next().unwrap();
                if next_ch.is_whitespace() {
                    j += next_ch.len_utf8();
                } else {
                    break;
                }
            }
            tokens.push(SyntaxToken {
                text: rest[..j].to_string(),
                kind: SyntaxTokenKind::Plain,
            });
            i += j;
        } else {
            tokens.push(SyntaxToken {
                text: rest[..len].to_string(),
                kind: SyntaxTokenKind::Plain,
            });
            i += len;
        }
    }

    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenizes_rust_keywords_types_and_macros() {
        let toks = tokenize_line(
            "pub fn run(doc: String) { println!(\"hi\"); }",
            LanguageId::Rust,
        );
        assert!(
            toks.iter()
                .any(|t| t.text == "pub" && t.kind == SyntaxTokenKind::Keyword)
        );
        assert!(
            toks.iter()
                .any(|t| t.text == "String" && t.kind == SyntaxTokenKind::Type)
        );
        assert!(
            toks.iter()
                .any(|t| t.text == "println!" && t.kind == SyntaxTokenKind::Macro)
        );
        assert!(
            toks.iter()
                .any(|t| t.text == "\"hi\"" && t.kind == SyntaxTokenKind::String)
        );
    }
}
