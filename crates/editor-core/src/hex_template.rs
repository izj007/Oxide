//! 十六进制结构体模板：把一段字节按声明"拆成字段"。
//!
//! 语法刻意做得像 C 的结构体声明，但只保留"能落在字节上"的部分：
//!
//! ```text
//! le:                  // le / be 指定字节序，缺省 le（小端）
//! u16 magic            // 2 字节无符号
//! u32 count
//! bytes[4] tag
//! ascii[8] name
//! @0x10 u8 flags       // @offset 可以跳到指定偏移
//! ```
//!
//! 支持的类型：`u8 u16 u32 u64 i8 i16 i32 i64 f32 f64 bytes[N] ascii[N]`。
//! 不支持的类型直接报错并指出第几个字段——模板写错了却静默跳过，比报错难查得多。

/// 字段类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    U8,
    U16,
    U32,
    U64,
    I8,
    I16,
    I32,
    I64,
    F32,
    F64,
    /// 原始字节（按十六进制显示）
    Bytes(usize),
    /// ASCII 可见字符（不可见字符显示为 `.`）
    Ascii(usize),
}

impl FieldKind {
    pub fn size(self) -> usize {
        match self {
            FieldKind::U8 | FieldKind::I8 => 1,
            FieldKind::U16 | FieldKind::I16 => 2,
            FieldKind::U32 | FieldKind::I32 | FieldKind::F32 => 4,
            FieldKind::U64 | FieldKind::I64 | FieldKind::F64 => 8,
            FieldKind::Bytes(n) | FieldKind::Ascii(n) => n,
        }
    }

    pub fn label(self) -> String {
        match self {
            FieldKind::U8 => "u8".into(),
            FieldKind::U16 => "u16".into(),
            FieldKind::U32 => "u32".into(),
            FieldKind::U64 => "u64".into(),
            FieldKind::I8 => "i8".into(),
            FieldKind::I16 => "i16".into(),
            FieldKind::I32 => "i32".into(),
            FieldKind::I64 => "i64".into(),
            FieldKind::F32 => "f32".into(),
            FieldKind::F64 => "f64".into(),
            FieldKind::Bytes(n) => format!("bytes[{n}]"),
            FieldKind::Ascii(n) => format!("ascii[{n}]"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldSpec {
    /// 显式偏移（`@0x10`）；`None` 表示紧接上一个字段
    pub at: Option<usize>,
    pub kind: FieldKind,
    pub name: String,
}

/// 解析结果（含字节序）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Template {
    pub little_endian: bool,
    pub fields: Vec<FieldSpec>,
}

/// 解码出来的一个字段。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldValue {
    pub offset: usize,
    pub size: usize,
    pub name: String,
    pub kind: String,
    pub value: String,
}

pub fn parse_template(text: &str) -> Result<Template, String> {
    let mut little_endian = true;
    let mut fields = Vec::new();
    for (idx, raw) in text.lines().enumerate() {
        let line = raw
            .split("//")
            .next()
            .unwrap_or("")
            .trim()
            .trim_end_matches(';')
            .trim();
        if line.is_empty() {
            continue;
        }
        // 字节序指令
        let lower = line.to_ascii_lowercase();
        if lower == "le" || lower == "be" {
            little_endian = lower == "le";
            continue;
        }
        let (at, rest) = if let Some(stripped) = line.strip_prefix('@') {
            let mut parts = stripped.splitn(2, char::is_whitespace);
            let raw_off = parts.next().unwrap_or("");
            let rest = parts.next().unwrap_or("").trim();
            let off = parse_offset(raw_off)
                .ok_or_else(|| format!("第 {} 行：偏移 `{raw_off}` 不合法", idx + 1))?;
            (Some(off), rest)
        } else {
            (None, line)
        };

        let mut parts = rest.splitn(2, char::is_whitespace);
        let type_text = parts.next().unwrap_or("");
        let name = parts.next().unwrap_or("").trim().to_string();
        let kind = parse_kind(type_text)
            .ok_or_else(|| format!("第 {} 行：不认识的类型 `{type_text}`", idx + 1))?;
        fields.push(FieldSpec {
            at,
            kind,
            name: if name.is_empty() {
                format!("field{}", fields.len() + 1)
            } else {
                name
            },
        });
    }
    if fields.is_empty() {
        return Err("模板里没有任何字段".to_string());
    }
    Ok(Template {
        little_endian,
        fields,
    })
}

fn parse_offset(text: &str) -> Option<usize> {
    let text = text.trim();
    if let Some(hex) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        usize::from_str_radix(hex, 16).ok()
    } else {
        text.parse::<usize>().ok()
    }
}

fn parse_kind(text: &str) -> Option<FieldKind> {
    let lower = text.to_ascii_lowercase();
    let fixed = match lower.as_str() {
        "u8" | "byte" | "char" => Some(FieldKind::U8),
        "u16" | "word" => Some(FieldKind::U16),
        "u32" | "dword" => Some(FieldKind::U32),
        "u64" | "qword" => Some(FieldKind::U64),
        "i8" => Some(FieldKind::I8),
        "i16" => Some(FieldKind::I16),
        "i32" => Some(FieldKind::I32),
        "i64" => Some(FieldKind::I64),
        "f32" | "float" => Some(FieldKind::F32),
        "f64" | "double" => Some(FieldKind::F64),
        _ => None,
    };
    if fixed.is_some() {
        return fixed;
    }
    // bytes[N] / ascii[N]
    let (head, tail) = lower.split_once('[')?;
    let count = tail.trim_end_matches(']').trim().parse::<usize>().ok()?;
    if count == 0 || count > 4096 {
        return None;
    }
    match head {
        "bytes" => Some(FieldKind::Bytes(count)),
        "ascii" | "str" | "utf8" => Some(FieldKind::Ascii(count)),
        _ => None,
    }
}

/// 按模板解码；超出文件末尾的字段会被截断并标注 `(越界)`。
pub fn decode(bytes: &[u8], template: &Template, base: usize) -> Vec<FieldValue> {
    let mut out = Vec::with_capacity(template.fields.len());
    let mut cursor = base.min(bytes.len());
    for field in &template.fields {
        if let Some(at) = field.at {
            cursor = at;
        }
        let size = field.kind.size();
        let avail = bytes.len().saturating_sub(cursor);
        let value = if avail < size {
            format!("(越界，只剩 {avail} 字节)")
        } else {
            format_value(
                &bytes[cursor..cursor + size],
                field.kind,
                template.little_endian,
            )
        };
        out.push(FieldValue {
            offset: cursor,
            size,
            name: field.name.clone(),
            kind: field.kind.label(),
            value,
        });
        cursor = cursor.saturating_add(size);
    }
    out
}

fn format_value(data: &[u8], kind: FieldKind, little_endian: bool) -> String {
    // 注意不能顺手 `from_be_bytes` 一个 8 字节缓冲：2 字节的大端值要右对齐，
    // 补零在低位会得到 0x004D000000000000，取低 16 位就变成 0。
    let read_u64 = |n: usize| -> u64 {
        let mut value = 0u64;
        if little_endian {
            for (i, byte) in data[..n].iter().enumerate() {
                value |= (*byte as u64) << (8 * i);
            }
        } else {
            for byte in &data[..n] {
                value = (value << 8) | *byte as u64;
            }
        }
        value
    };
    match kind {
        FieldKind::U8 => format!("{} (0x{:02X})", data[0], data[0]),
        FieldKind::U16 => {
            let v = read_u64(2) as u16;
            format!("{v} (0x{v:04X})")
        }
        FieldKind::U32 => {
            let v = read_u64(4) as u32;
            format!("{v} (0x{v:08X})")
        }
        FieldKind::U64 => {
            let v = read_u64(8);
            format!("{v} (0x{v:016X})")
        }
        FieldKind::I8 => format!("{}", data[0] as i8),
        FieldKind::I16 => format!("{}", read_u64(2) as i16),
        FieldKind::I32 => format!("{}", read_u64(4) as i32),
        FieldKind::I64 => format!("{}", read_u64(8) as i64),
        FieldKind::F32 => {
            let v = f32::from_bits(read_u64(4) as u32);
            format!("{v}")
        }
        FieldKind::F64 => {
            let v = f64::from_bits(read_u64(8));
            format!("{v}")
        }
        FieldKind::Bytes(_) => data
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(" "),
        FieldKind::Ascii(_) => {
            let text: String = data
                .iter()
                .map(|&b| {
                    if (0x20..0x7f).contains(&b) {
                        b as char
                    } else {
                        '.'
                    }
                })
                .collect();
            format!("\"{text}\"")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_types_offsets_and_endianness() {
        let t = parse_template("be\n@0x0 u16 magic\nu32 count\nbytes[2] tag\nascii[4] name")
            .expect("模板应当有效");
        assert!(!t.little_endian);
        assert_eq!(t.fields.len(), 4);
        assert_eq!(t.fields[0].at, Some(0));
        assert_eq!(t.fields[0].kind, FieldKind::U16);
        assert_eq!(t.fields[1].kind, FieldKind::U32);
        assert_eq!(t.fields[2].kind, FieldKind::Bytes(2));
        assert_eq!(t.fields[3].name, "name");
    }

    #[test]
    fn rejects_bad_type_and_offset() {
        assert!(parse_template("u7 x").unwrap_err().contains("u7"));
        assert!(parse_template("@zz u8 x").unwrap_err().contains("偏移"));
        assert!(parse_template("   ").unwrap_err().contains("没有"));
    }

    #[test]
    fn decodes_little_endian_values() {
        // 0x1234 小端 = 34 12
        let bytes = [0x34, 0x12, 0xFF, 0x00, 0x00, 0x00];
        let t = parse_template("u16 magic\nu32 count").unwrap();
        let fields = decode(&bytes, &t, 0);
        assert_eq!(fields[0].value, "4660 (0x1234)");
        assert_eq!(fields[1].value, "255 (0x000000FF)");
    }

    #[test]
    fn decodes_big_endian_and_ascii() {
        let bytes = [0x00, 0x4D, 0x5A, 0x90, b'h', b'i', 0x00, b'!'];
        let t = parse_template("be\nu16 magic\nbytes[2] rest\nascii[4] text").unwrap();
        let fields = decode(&bytes, &t, 0);
        assert_eq!(fields[0].value, "77 (0x004D)");
        assert_eq!(fields[1].value, "5A 90");
        assert_eq!(fields[2].value, "\"hi.!\"");
    }

    #[test]
    fn out_of_range_is_marked() {
        let bytes = [1, 2];
        let t = parse_template("u32 too_big").unwrap();
        let fields = decode(&bytes, &t, 0);
        assert!(fields[0].value.contains("越界"), "{}", fields[0].value);
    }

    #[test]
    fn explicit_offset_seeks() {
        let bytes = [0, 1, 2, 3, 4, 5, 6, 7];
        let t = parse_template("@4 u8 fifth").unwrap();
        let fields = decode(&bytes, &t, 0);
        assert_eq!(fields[0].offset, 4);
        assert_eq!(fields[0].value, "4 (0x04)");
    }
}
