use ignore::WalkBuilder;
use oxide_core::EditorDocument;
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchOptions {
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
    pub include_glob: String,
    pub respect_gitignore: bool,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            case_sensitive: false,
            whole_word: false,
            regex: false,
            include_glob: String::new(),
            respect_gitignore: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InlineMatch {
    pub line: usize,
    pub start_col: usize,
    pub end_col: usize,
    pub start_offset: usize,
    pub end_offset: usize,
    pub match_text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchMatch {
    pub doc_id: String,
    pub path: String,
    pub file_name: String,
    pub line: usize,
    pub column: usize,
    pub line_text: String,
    pub match_text: String,
}

pub fn build_search_regex(query: &str, options: &SearchOptions) -> Result<Regex, String> {
    if query.is_empty() {
        return Err("empty query".into());
    }
    let mut pattern = if options.regex {
        query.to_string()
    } else {
        regex::escape(query)
    };
    if options.whole_word {
        pattern = format!(r"\b(?:{pattern})\b");
    }
    RegexBuilder::new(&pattern)
        .case_insensitive(!options.case_sensitive)
        .build()
        .map_err(|e| format!("无效的正则表达式语法: {e}"))
}

fn match_glob(path: &str, glob_pattern: &str) -> bool {
    let trimmed = glob_pattern.trim();
    if trimmed.is_empty() {
        return true;
    }
    trimmed
        .split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .any(|part| {
            let escaped = regex::escape(part)
                .replace(r"\*\*", ".*")
                .replace(r"\*", "[^/]*");
            let rx = RegexBuilder::new(&format!("^{escaped}$"))
                .case_insensitive(true)
                .build();
            match rx {
                Ok(r) => {
                    r.is_match(path)
                        || path
                            .to_lowercase()
                            .contains(&part.replace('*', "").to_lowercase())
                }
                Err(_) => true,
            }
        })
}

pub fn find_matches_in_text(
    content: &str,
    query: &str,
    options: &SearchOptions,
) -> Result<Vec<InlineMatch>, String> {
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let rx = build_search_regex(query, options)?;
    let mut matches = Vec::new();
    let mut line_start_offset = 0usize;

    for (line_idx, line_text) in content.split('\n').enumerate() {
        for m in rx.find_iter(line_text) {
            if m.as_str().is_empty() {
                continue;
            }
            let start_chars = line_text[..m.start()].chars().count();
            let match_chars = m.as_str().chars().count();
            matches.push(InlineMatch {
                line: line_idx + 1,
                start_col: start_chars + 1,
                end_col: start_chars + match_chars + 1,
                start_offset: line_start_offset + m.start(),
                end_offset: line_start_offset + m.end(),
                match_text: m.as_str().to_string(),
            });
            if matches.len() >= 1000 {
                return Ok(matches);
            }
        }
        line_start_offset += line_text.len() + 1;
    }

    Ok(matches)
}

pub fn replace_in_document_content(
    content: &str,
    query: &str,
    replacement: &str,
    options: &SearchOptions,
) -> (String, usize) {
    let Ok(rx) = build_search_regex(query, options) else {
        return (content.to_string(), 0);
    };
    let mut count = 0usize;
    let next = rx
        .replace_all(content, |caps: &regex::Captures| {
            count += 1;
            if options.regex {
                let mut expanded = String::new();
                caps.expand(replacement, &mut expanded);
                expanded
            } else {
                replacement.to_string()
            }
        })
        .into_owned();
    (next, count)
}

pub fn replace_next_match(
    content: &str,
    query: &str,
    replacement: &str,
    options: &SearchOptions,
    from_offset: usize,
) -> (String, Option<InlineMatch>, usize) {
    let Ok(matches) = find_matches_in_text(content, query, options) else {
        return (content.to_string(), None, from_offset);
    };
    if matches.is_empty() {
        return (content.to_string(), None, from_offset);
    }
    let target = matches
        .iter()
        .find(|m| m.start_offset >= from_offset)
        .unwrap_or(&matches[0])
        .clone();

    let replaced_text = if options.regex {
        build_search_regex(query, options)
            .ok()
            .and_then(|rx| {
                rx.captures(&target.match_text).map(|caps| {
                    let mut s = String::new();
                    caps.expand(replacement, &mut s);
                    s
                })
            })
            .unwrap_or_else(|| replacement.to_string())
    } else {
        replacement.to_string()
    };

    let mut next_content = String::with_capacity(content.len());
    next_content.push_str(&content[..target.start_offset]);
    next_content.push_str(&replaced_text);
    next_content.push_str(&content[target.end_offset..]);
    let next_offset = target.start_offset + replaced_text.len();
    (next_content, Some(target), next_offset)
}

pub fn search_workspace_documents(
    docs: &[EditorDocument],
    query: &str,
    options: &SearchOptions,
) -> Result<Vec<SearchMatch>, String> {
    if query.trim().is_empty() {
        return Ok(Vec::new());
    }
    let rx = build_search_regex(query, options)?;
    let mut matches = Vec::new();

    for doc in docs {
        if options.respect_gitignore
            && (doc.path.starts_with("target/") || doc.path.contains(".env"))
        {
            continue;
        }
        if !options.include_glob.is_empty() && !match_glob(&doc.path, &options.include_glob) {
            continue;
        }

        for (i, line_text) in doc.content.split('\n').enumerate() {
            for m in rx.find_iter(line_text) {
                if m.as_str().is_empty() {
                    continue;
                }
                let col = line_text[..m.start()].chars().count() + 1;
                matches.push(SearchMatch {
                    doc_id: doc.id.clone(),
                    path: doc.path.clone(),
                    file_name: doc.name.clone(),
                    line: i + 1,
                    column: col,
                    line_text: line_text.trim().to_string(),
                    match_text: m.as_str().to_string(),
                });
                if matches.len() >= 200 {
                    return Ok(matches);
                }
            }
        }
    }
    Ok(matches)
}

/// Optional real filesystem workspace ripgrep-like walker obeying `.gitignore`.
pub fn search_disk_workspace(
    root: &Path,
    query: &str,
    options: &SearchOptions,
) -> Result<Vec<SearchMatch>, String> {
    if query.trim().is_empty() {
        return Ok(Vec::new());
    }
    let rx = build_search_regex(query, options)?;
    let mut matches = Vec::new();
    let walker = WalkBuilder::new(root)
        .git_ignore(options.respect_gitignore)
        .hidden(true)
        .build();

    for entry in walker.flatten() {
        if !entry.file_type().is_some_and(|ft| ft.is_file()) {
            continue;
        }
        let rel = entry
            .path()
            .strip_prefix(root)
            .unwrap_or(entry.path())
            .to_string_lossy()
            .replace('\\', "/");
        if !options.include_glob.is_empty() && !match_glob(&rel, &options.include_glob) {
            continue;
        }
        let Ok(content) = fs::read_to_string(entry.path()) else {
            continue;
        };
        let file_name = entry
            .path()
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        for (i, line_text) in content.split('\n').enumerate() {
            for m in rx.find_iter(line_text) {
                if m.as_str().is_empty() {
                    continue;
                }
                let col = line_text[..m.start()].chars().count() + 1;
                matches.push(SearchMatch {
                    doc_id: rel.clone(),
                    path: rel.clone(),
                    file_name: file_name.clone(),
                    line: i + 1,
                    column: col,
                    line_text: line_text.trim().to_string(),
                    match_text: m.as_str().to_string(),
                });
                if matches.len() >= 200 {
                    return Ok(matches);
                }
            }
        }
    }
    Ok(matches)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regex_search_and_replace_captures() {
        let opts = SearchOptions {
            regex: true,
            case_sensitive: false,
            ..Default::default()
        };
        let src = "fn alpha_1() {}\nfn beta_2() {}";
        let hits = find_matches_in_text(src, r"fn\s+(\w+)", &opts).unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].match_text, "fn alpha_1");

        let (replaced, count) = replace_in_document_content(src, r"fn\s+(\w+)", "pub fn $1", &opts);
        assert_eq!(count, 2);
        assert!(replaced.contains("pub fn alpha_1()"));
    }

    #[test]
    fn whole_word_and_case_sensitivity() {
        let opts = SearchOptions {
            case_sensitive: true,
            whole_word: true,
            regex: false,
            include_glob: String::new(),
            respect_gitignore: true,
        };
        let hits = find_matches_in_text("Document document Documents", "Document", &opts).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].start_col, 1);
    }
}
