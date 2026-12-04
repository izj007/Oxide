use crate::document::LanguageId;
use regex::Regex;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SymbolKind {
    Fn,
    Struct,
    Trait,
    Enum,
    Impl,
    Const,
    Key,
}

impl SymbolKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Fn => "fn",
            Self::Struct => "struct",
            Self::Trait => "trait",
            Self::Enum => "enum",
            Self::Impl => "impl",
            Self::Const => "const",
            Self::Key => "key",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeSymbol {
    pub name: String,
    pub kind: SymbolKind,
    pub line: usize,
}

pub fn extract_code_symbols(content: &str, language: LanguageId) -> Vec<CodeSymbol> {
    let mut symbols = Vec::new();
    let rust_fn =
        Regex::new(r"^(?:pub(?:\([^)]+\))?\s+)?(?:async\s+)?fn\s+([a-zA-Z_]\w*)").unwrap();
    let rust_struct = Regex::new(r"^(?:pub(?:\([^)]+\))?\s+)?struct\s+([a-zA-Z_]\w*)").unwrap();
    let rust_trait = Regex::new(r"^(?:pub(?:\([^)]+\))?\s+)?trait\s+([a-zA-Z_]\w*)").unwrap();
    let rust_enum = Regex::new(r"^(?:pub(?:\([^)]+\))?\s+)?enum\s+([a-zA-Z_]\w*)").unwrap();
    let rust_impl = Regex::new(r"^impl(?:<[^>]+>)?\s+([a-zA-Z_][\w:<>]*)").unwrap();
    let ts_fn = Regex::new(r"^(?:export\s+)?(?:async\s+)?function\s+([a-zA-Z_$][\w$]*)").unwrap();
    let ts_iface = Regex::new(r"^(?:export\s+)?(?:interface|type)\s+([a-zA-Z_$][\w$]*)").unwrap();
    let json_key = Regex::new(r#"^"([a-zA-Z0-9_.-]+)"\s*:"#).unwrap();
    let toml_sec = Regex::new(r"^\[([a-zA-Z0-9_.-]+)\]").unwrap();
    let md_head = Regex::new(r"^(#{1,3})\s+(.+)").unwrap();

    for (i, raw_line) in content.lines().enumerate() {
        let line = raw_line.trim();
        let line_num = i + 1;
        match language {
            LanguageId::Rust => {
                if let Some(c) = rust_fn.captures(line) {
                    symbols.push(CodeSymbol {
                        name: c[1].into(),
                        kind: SymbolKind::Fn,
                        line: line_num,
                    });
                } else if let Some(c) = rust_struct.captures(line) {
                    symbols.push(CodeSymbol {
                        name: c[1].into(),
                        kind: SymbolKind::Struct,
                        line: line_num,
                    });
                } else if let Some(c) = rust_trait.captures(line) {
                    symbols.push(CodeSymbol {
                        name: c[1].into(),
                        kind: SymbolKind::Trait,
                        line: line_num,
                    });
                } else if let Some(c) = rust_enum.captures(line) {
                    symbols.push(CodeSymbol {
                        name: c[1].into(),
                        kind: SymbolKind::Enum,
                        line: line_num,
                    });
                } else if let Some(c) = rust_impl.captures(line) {
                    symbols.push(CodeSymbol {
                        name: c[1].into(),
                        kind: SymbolKind::Impl,
                        line: line_num,
                    });
                }
            }
            LanguageId::Typescript => {
                if let Some(c) = ts_fn.captures(line) {
                    symbols.push(CodeSymbol {
                        name: c[1].into(),
                        kind: SymbolKind::Fn,
                        line: line_num,
                    });
                } else if let Some(c) = ts_iface.captures(line) {
                    symbols.push(CodeSymbol {
                        name: c[1].into(),
                        kind: SymbolKind::Struct,
                        line: line_num,
                    });
                }
            }
            LanguageId::Json => {
                if let Some(c) = json_key.captures(line) {
                    symbols.push(CodeSymbol {
                        name: c[1].into(),
                        kind: SymbolKind::Key,
                        line: line_num,
                    });
                }
            }
            LanguageId::Toml => {
                if let Some(c) = toml_sec.captures(line) {
                    symbols.push(CodeSymbol {
                        name: format!("[{}]", &c[1]),
                        kind: SymbolKind::Struct,
                        line: line_num,
                    });
                }
            }
            LanguageId::Markdown => {
                if let Some(c) = md_head.captures(line) {
                    symbols.push(CodeSymbol {
                        name: c[2].into(),
                        kind: SymbolKind::Key,
                        line: line_num,
                    });
                }
            }
            LanguageId::Plaintext => {}
        }
    }
    symbols
}
