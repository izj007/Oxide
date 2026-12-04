//! 十六进制视图的纯逻辑：查询解析、匹配搜索。
//!
//! 与 UI 解耦，便于单元测试（视图层只负责绘制与事件）。

/// 解析搜索串：
/// - 带分隔符 / `0x` 前缀，或 4 位以上偶数长度的十六进制串 → 按字节数组匹配；
/// - 其余（含中文、普通单词）→ 按 UTF-8 文本匹配。
pub fn parse_hex_query(raw: &str) -> Vec<u8> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let has_separator = trimmed.contains(' ')
        || trimmed.contains(',')
        || trimmed.contains(';')
        || trimmed.contains('-')
        || trimmed.contains("0x")
        || trimmed.contains("0X");
    let all_hex = trimmed.chars().all(|c| c.is_ascii_hexdigit());
    let as_hex = has_separator || (all_hex && trimmed.len() >= 4 && trimmed.len() % 2 == 0);

    if as_hex {
        // 无分隔符的连续写法（4D5A90）按两位一组切分
        if !has_separator && all_hex && trimmed.len() % 2 == 0 {
            let bytes: Vec<u8> = trimmed
                .as_bytes()
                .chunks(2)
                .filter_map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
                .collect();
            if !bytes.is_empty() {
                return bytes;
            }
        }
        let cleaned: String = trimmed
            .replace("0x", " ")
            .replace("0X", " ")
            .chars()
            .map(|c| {
                if c == ',' || c == ';' || c == '-' {
                    ' '
                } else {
                    c
                }
            })
            .collect();
        let bytes: Vec<u8> = cleaned
            .split_whitespace()
            .filter(|t| t.len() <= 2 && t.chars().all(|c| c.is_ascii_hexdigit()))
            .filter_map(|t| u8::from_str_radix(t, 16).ok())
            .collect();
        if !bytes.is_empty() {
            return bytes;
        }
    }
    trimmed.as_bytes().to_vec()
}

/// 在 `haystack` 中查找所有匹配的起始偏移，最多返回 `limit` 条。
pub fn find_all(haystack: &[u8], needle: &[u8], limit: usize) -> Vec<usize> {
    if needle.is_empty() || needle.len() > haystack.len() || limit == 0 {
        return Vec::new();
    }
    let mut hits = Vec::new();
    let last = haystack.len() - needle.len();
    let mut i = 0usize;
    while i <= last {
        if haystack[i..i + needle.len()] == *needle {
            hits.push(i);
            if hits.len() >= limit {
                break;
            }
        }
        i += 1;
    }
    hits
}

/// 解析用户输入的偏移：支持 `0x400` / `400`（十进制）/ 纯十六进制。
pub fn parse_offset(raw: &str) -> Option<usize> {
    let text = raw.trim().replace('_', "");
    if text.is_empty() {
        return None;
    }
    if let Some(hex) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        return usize::from_str_radix(hex, 16).ok();
    }
    if let Ok(dec) = text.parse::<usize>() {
        return Some(dec);
    }
    usize::from_str_radix(&text, 16).ok()
}

/// 把字节格式化成一行 16 字节的经典十六进制文本（含 ASCII 列）。
pub fn format_row(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(16 * 3);
    let mut ascii = String::with_capacity(16);
    for i in 0..16 {
        match bytes.get(i) {
            Some(&b) => {
                hex.push_str(&format!("{b:02X} "));
                ascii.push(if (0x20..0x7f).contains(&b) {
                    b as char
                } else {
                    '·'
                });
            }
            None => {
                hex.push_str("   ");
                ascii.push(' ');
            }
        }
    }
    format!("{hex}|{ascii}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_query_with_separators() {
        assert_eq!(parse_hex_query("4D 5A 90"), vec![0x4D, 0x5A, 0x90]);
        assert_eq!(parse_hex_query("0x4d,0x5a"), vec![0x4D, 0x5A]);
    }

    #[test]
    fn hex_query_contiguous() {
        assert_eq!(parse_hex_query("4D5A90"), vec![0x4D, 0x5A, 0x90]);
        assert_eq!(parse_hex_query("deadbeef"), vec![0xDE, 0xAD, 0xBE, 0xEF]);
    }

    #[test]
    fn plain_text_query_stays_text() {
        assert_eq!(parse_hex_query("ab"), b"ab".to_vec());
        assert_eq!(
            parse_hex_query("Hello 世界"),
            "Hello 世界".as_bytes().to_vec()
        );
        assert_eq!(parse_hex_query("MZ"), b"MZ".to_vec());
    }

    #[test]
    fn find_all_reports_every_hit() {
        let hay = b"..MZ..MZ..";
        assert_eq!(find_all(hay, b"MZ", 10), vec![2, 6]);
        assert_eq!(find_all(hay, b"MZ", 1), vec![2]);
        assert!(find_all(hay, b"ZZ", 10).is_empty());
        assert!(find_all(hay, b"", 10).is_empty());
    }

    #[test]
    fn offset_parsing_variants() {
        assert_eq!(parse_offset("0x400"), Some(1024));
        assert_eq!(parse_offset("1024"), Some(1024));
        assert_eq!(parse_offset("4_096"), Some(4096));
        assert_eq!(parse_offset("   "), None);
    }

    #[test]
    fn row_formatting_pads_short_rows() {
        let row = format_row(&[0x4D, 0x5A, 0x00]);
        assert!(row.starts_with("4D 5A 00 "));
        let ascii = row.rsplit('|').next().unwrap();
        assert_eq!(ascii, "MZ·             ");
    }
}
