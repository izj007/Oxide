use encoding_rs::{
    BIG5, Encoding, GB18030, GBK, SHIFT_JIS, UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1252,
};
use oxide_core::{EditorDocument, FileEncoding, LineEnding};
use std::fs;
use std::io::Write;
use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum FsError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("unmappable characters when encoding to {0:?}")]
    Unmappable(FileEncoding),
}

pub fn encoding_to_rs(enc: FileEncoding) -> &'static Encoding {
    match enc {
        FileEncoding::Utf8 | FileEncoding::Utf8Bom => UTF_8,
        FileEncoding::Gb18030 => GB18030,
        FileEncoding::Gbk => GBK,
        FileEncoding::Utf16Le => UTF_16LE,
        FileEncoding::Utf16Be => UTF_16BE,
        FileEncoding::Big5 => BIG5,
        FileEncoding::ShiftJis => SHIFT_JIS,
        FileEncoding::Iso88591 => WINDOWS_1252,
    }
}

pub fn detect_bom(bytes: &[u8]) -> Option<(FileEncoding, usize)> {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        Some((FileEncoding::Utf8Bom, 3))
    } else if bytes.starts_with(&[0xFF, 0xFE]) {
        Some((FileEncoding::Utf16Le, 2))
    } else if bytes.starts_with(&[0xFE, 0xFF]) {
        Some((FileEncoding::Utf16Be, 2))
    } else {
        None
    }
}

pub fn detect_line_ending(text: &str) -> LineEnding {
    if text.contains("\r\n") {
        LineEnding::Crlf
    } else if text.contains('\r') {
        LineEnding::Cr
    } else {
        LineEnding::Lf
    }
}

pub fn decode_bytes(bytes: &[u8], hint: Option<FileEncoding>) -> (String, FileEncoding) {
    if let Some((bom_enc, offset)) = detect_bom(bytes) {
        let rs_enc = encoding_to_rs(bom_enc);
        let (cow, _, _) = rs_enc.decode(&bytes[offset..]);
        return (cow.into_owned(), bom_enc);
    }

    if let Some(enc) = hint {
        let (cow, _, _) = encoding_to_rs(enc).decode(bytes);
        return (cow.into_owned(), enc);
    }

    if let Ok(utf8) = std::str::from_utf8(bytes) {
        return (utf8.to_string(), FileEncoding::Utf8);
    }

    let (cow, _, _) = GB18030.decode(bytes);
    (cow.into_owned(), FileEncoding::Gb18030)
}

pub fn encode_text(content: &str, enc: FileEncoding) -> Vec<u8> {
    match enc {
        FileEncoding::Utf8 => content.as_bytes().to_vec(),
        FileEncoding::Utf8Bom => {
            let mut out = Vec::with_capacity(3 + content.len());
            out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
            out.extend_from_slice(content.as_bytes());
            out
        }
        FileEncoding::Utf16Le => {
            let mut out = Vec::with_capacity(2 + content.len() * 2);
            out.extend_from_slice(&[0xFF, 0xFE]);
            for unit in content.encode_utf16() {
                out.extend_from_slice(&unit.to_le_bytes());
            }
            out
        }
        FileEncoding::Utf16Be => {
            let mut out = Vec::with_capacity(2 + content.len() * 2);
            out.extend_from_slice(&[0xFE, 0xFF]);
            for unit in content.encode_utf16() {
                out.extend_from_slice(&unit.to_be_bytes());
            }
            out
        }
        _ => {
            let (cow, _, _) = encoding_to_rs(enc).encode(content);
            cow.into_owned()
        }
    }
}

pub fn estimate_encoded_byte_length(content: &str, encoding: FileEncoding) -> usize {
    encode_text(content, encoding).len()
}

pub fn load_file(
    path: &Path,
    override_encoding: Option<FileEncoding>,
) -> Result<(String, FileEncoding, LineEnding), FsError> {
    let raw = fs::read(path)?;
    let (decoded, enc) = decode_bytes(&raw, override_encoding);
    let eol = detect_line_ending(&decoded);
    Ok((decoded.replace("\r\n", "\n"), enc, eol))
}

/// Atomic save using temp sibling file + sync + rename.
pub fn atomic_save_file(
    path: &Path,
    content: &str,
    encoding: FileEncoding,
    eol: LineEnding,
) -> Result<(), FsError> {
    let normalized = match eol {
        LineEnding::Lf => content.replace("\r\n", "\n"),
        LineEnding::Crlf => content.replace("\r\n", "\n").replace('\n', "\r\n"),
        LineEnding::Cr => content.replace("\r\n", "\n").replace('\n', "\r"),
    };
    let bytes = encode_text(&normalized, encoding);
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let tmp_name = format!(
        ".{}.tmp",
        path.file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("light-editor")
    );
    let tmp_path = path.with_file_name(tmp_name);
    {
        let mut f = fs::File::create(&tmp_path)?;
        f.write_all(&bytes)?;
        f.sync_all()?;
    }
    fs::rename(&tmp_path, path)?;
    Ok(())
}

pub fn apply_document_encoding(
    doc: &mut EditorDocument,
    encoding: FileEncoding,
    reopen_only: bool,
) {
    doc.apply_encoding(encoding, reopen_only);
}

/// 扫描工作区目录，生成资源管理器用的文件树。
///
/// - 目录优先、同级按名称排序；
/// - 跳过 `.git` / `target` / `node_modules` 等噪音目录；
/// - `max_depth` 与 `limit` 防止误开巨型目录把 UI 拖死。
pub fn scan_workspace(
    root: &Path,
    max_depth: usize,
    limit: usize,
) -> Vec<oxide_core::FileTreeNode> {
    const SKIP_DIRS: [&str; 9] = [
        ".git",
        "target",
        "node_modules",
        "dist",
        "build",
        ".workbuddy",
        ".idea",
        ".vs",
        "__pycache__",
    ];

    fn walk(
        dir: &Path,
        rel: &str,
        depth: usize,
        max_depth: usize,
        limit: usize,
        count: &mut usize,
    ) -> Vec<oxide_core::FileTreeNode> {
        if depth > max_depth || *count >= limit {
            return Vec::new();
        }
        let Ok(entries) = fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut dirs: Vec<(String, std::path::PathBuf)> = Vec::new();
        let mut files: Vec<(String, std::path::PathBuf)> = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') && name != ".env" {
                continue;
            }
            let path = entry.path();
            if path.is_dir() {
                if SKIP_DIRS.contains(&name.as_str()) {
                    continue;
                }
                dirs.push((name, path));
            } else {
                files.push((name, path));
            }
        }
        dirs.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
        files.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));

        let mut out = Vec::new();
        for (name, path) in dirs {
            if *count >= limit {
                break;
            }
            *count += 1;
            let child_rel = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            let children = walk(&path, &child_rel, depth + 1, max_depth, limit, count);
            out.push(oxide_core::FileTreeNode {
                id: format!("dir-{child_rel}"),
                name,
                path: path.to_string_lossy().to_string(),
                is_folder: true,
                doc_id: None,
                git_status: None,
                children,
            });
        }
        for (name, path) in files {
            if *count >= limit {
                break;
            }
            *count += 1;
            let child_rel = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            out.push(oxide_core::FileTreeNode {
                id: format!("file-{child_rel}"),
                name,
                path: path.to_string_lossy().to_string(),
                is_folder: false,
                doc_id: None,
                git_status: None,
                children: Vec::new(),
            });
        }
        out
    }

    let mut count = 0;
    walk(root, "", 0, max_depth, limit, &mut count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_utf8_bom_utf16_and_gb18030() {
        let text = "Oxide 中文编码测试";
        for enc in [
            FileEncoding::Utf8,
            FileEncoding::Utf8Bom,
            FileEncoding::Utf16Le,
            FileEncoding::Utf16Be,
            FileEncoding::Gb18030,
            FileEncoding::Gbk,
        ] {
            let encoded = encode_text(text, enc);
            let (decoded, detected) = decode_bytes(
                &encoded,
                if matches!(enc, FileEncoding::Gb18030 | FileEncoding::Gbk) {
                    Some(enc)
                } else {
                    None
                },
            );
            assert_eq!(decoded, text);
            assert_eq!(detected, enc);
        }
    }

    #[test]
    fn empty_bom_byte_lengths_match_spec() {
        assert_eq!(estimate_encoded_byte_length("", FileEncoding::Utf8Bom), 3);
        assert_eq!(estimate_encoded_byte_length("", FileEncoding::Utf16Le), 2);
        assert_eq!(estimate_encoded_byte_length("", FileEncoding::Utf8), 0);
    }
}

/// 二进制嗅探（只读前 8 KB）。
///
/// 判据刻意保守，避免把正常文本误判成二进制：
/// - 有 BOM 的一律当文本（UTF-16 的正文天然带 NUL）；
/// - 出现 NUL 字节 → 二进制；
/// - 控制字符（除 \t \r \n）占比超过 30% → 二进制。
///
/// 返回 `Some(原因)` 时调用方应当直接进十六进制视图，而不是尝试当文本解码。
pub fn sniff_binary(path: &Path) -> Option<&'static str> {
    use std::io::Read as _;
    let mut file = fs::File::open(path).ok()?;
    let mut buf = vec![0u8; 8192];
    let n = file.read(&mut buf).ok()?;
    let buf = &buf[..n];
    if buf.is_empty() {
        return None;
    }
    if detect_bom(buf).is_some() {
        return None;
    }
    if buf.contains(&0) {
        return Some("包含 NUL 字节");
    }
    let control = buf
        .iter()
        .filter(|&&b| b < 0x20 && !matches!(b, b'\t' | b'\n' | b'\r' | 0x0C))
        .count();
    if control * 100 / buf.len() > 30 {
        return Some("控制字符占比过高");
    }
    None
}

#[cfg(test)]
mod sniff_tests {
    use super::*;
    use std::io::Write as _;

    fn temp(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("oxide-sniff-{name}-{}", std::process::id()));
        let mut f = std::fs::File::create(&path).unwrap();
        f.write_all(bytes).unwrap();
        path
    }

    #[test]
    fn text_is_not_binary() {
        let p = temp("text", "fn main() {\n    println!(\"hi\");\n}\n".as_bytes());
        assert_eq!(sniff_binary(&p), None);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn nul_bytes_are_binary() {
        let p = temp("bin", &[0x4D, 0x5A, 0x00, 0x00, 0x03]);
        assert!(sniff_binary(&p).is_some());
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn utf16_with_bom_is_text() {
        let mut bytes = vec![0xFF, 0xFE];
        for b in "hello".encode_utf16() {
            bytes.extend_from_slice(&b.to_le_bytes());
        }
        let p = temp("utf16", &bytes);
        assert_eq!(sniff_binary(&p), None);
        let _ = std::fs::remove_file(&p);
    }
}
