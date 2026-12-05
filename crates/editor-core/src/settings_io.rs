//! `light-editor.toml` 的读写：设置持久化。
//!
//! 不引入 toml 依赖——文件结构是我们自己定的扁平的 `[section] key = value`，
//! 手写解析更能容忍用户手改出来的格式噪音（注释、空行、未知键）。

use crate::document::{EditorSettings, FileEncoding};
use oxide_theme::ThemeMode;

fn parse_bool(v: &str) -> Option<bool> {
    match v.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

fn encoding_from_str(v: &str) -> Option<FileEncoding> {
    match v.trim().to_ascii_lowercase().replace('_', "-").as_str() {
        "utf-8" | "utf8" => Some(FileEncoding::Utf8),
        "utf-8-bom" | "utf8bom" | "utf-8 bom" => Some(FileEncoding::Utf8Bom),
        "gb18030" => Some(FileEncoding::Gb18030),
        "gbk" | "ansi" => Some(FileEncoding::Gbk),
        "utf-16le" | "utf16le" => Some(FileEncoding::Utf16Le),
        "utf-16be" | "utf16be" => Some(FileEncoding::Utf16Be),
        "big5" => Some(FileEncoding::Big5),
        "shift-jis" | "shiftjis" | "sjis" => Some(FileEncoding::ShiftJis),
        "iso-8859-1" | "latin1" => Some(FileEncoding::Iso88591),
        _ => None,
    }
}

fn encoding_key(e: FileEncoding) -> &'static str {
    match e {
        FileEncoding::Utf8 => "utf-8",
        FileEncoding::Utf8Bom => "utf-8-bom",
        FileEncoding::Gb18030 => "gb18030",
        FileEncoding::Gbk => "gbk",
        FileEncoding::Utf16Le => "utf-16le",
        FileEncoding::Utf16Be => "utf-16be",
        FileEncoding::Big5 => "big5",
        FileEncoding::ShiftJis => "shift-jis",
        FileEncoding::Iso88591 => "iso-8859-1",
    }
}

fn theme_from_str(v: &str) -> Option<ThemeMode> {
    match v.trim().to_ascii_lowercase().as_str() {
        "light" => Some(ThemeMode::Light),
        "dark" => Some(ThemeMode::Dark),
        "high-contrast" | "highcontrast" | "hc" => Some(ThemeMode::HighContrast),
        _ => None,
    }
}

fn theme_key(t: ThemeMode) -> &'static str {
    match t {
        ThemeMode::Light => "light",
        ThemeMode::Dark => "dark",
        ThemeMode::HighContrast => "high-contrast",
    }
}

/// 序列化成 TOML 文本（覆盖式写入，带注释头）。
pub fn to_toml(s: &EditorSettings) -> String {
    let mut out = String::new();
    out.push_str("# Oxide 配置（本文件由应用自动读写，可手动编辑）\n\n");
    out.push_str("[editor]\n");
    out.push_str(&format!("font_size = {}\n", s.font_size));
    out.push_str(&format!("line_height = {:.2}\n", s.line_height));
    out.push_str(&format!("tab_size = {}\n", s.tab_size));
    out.push_str(&format!("insert_spaces = {}\n", s.insert_spaces));
    out.push_str(&format!("word_wrap = {}\n", s.word_wrap));
    out.push_str(&format!("minimap = {}\n", s.minimap));
    out.push_str(&format!("line_numbers = {}\n", s.line_numbers));
    out.push_str(&format!("indent_guides = {}\n", s.indent_guides));
    out.push_str(&format!("show_whitespace = {}\n", s.show_whitespace));
    out.push_str(&format!("sync_split_scroll = {}\n", s.sync_split_scroll));
    out.push_str(&format!("animations = {}\n", s.animations));
    out.push_str(&format!("show_activity_bar = {}\n", s.show_activity_bar));
    out.push_str(&format!(
        "large_file_threshold_mb = {}\n",
        s.large_file_threshold_mb
    ));

    out.push_str("\n[files]\n");
    out.push_str(&format!(
        "default_encoding = \"{}\"\n",
        encoding_key(s.default_encoding)
    ));
    out.push_str(&format!("auto_save = {}\n", s.auto_save));

    out.push_str("\n[theme]\n");
    out.push_str(&format!("mode = \"{}\"\n", theme_key(s.theme)));

    out.push_str("\n[security]\n");
    out.push_str(&format!(
        "require_edit_approval = {}\n",
        s.require_edit_approval
    ));
    out.push_str(&format!("allow_remote_mcp = {}\n", s.allow_remote_mcp));

    out.push_str("\n[layout]\n");
    out.push_str(&format!("zen_mode = {}\n", s.zen_mode));

    out.push_str("\n[update]\n");
    out.push_str(&format!("check_on_start = {}\n", s.update_on_start));
    out.push_str(&format!("api = \"{}\"\n", s.update_api));
    out.push_str(&format!("mirror = \"{}\"\n", s.update_mirror));
    out
}

/// 从 TOML 文本读取设置；未知键与坏值一律忽略，保持默认值。
pub fn apply_toml(text: &str, settings: &mut EditorSettings) -> usize {
    let mut section = String::new();
    let mut applied = 0usize;

    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = rest.trim().to_ascii_lowercase();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        let value = value.trim().trim_matches('"').trim();
        let ok = match (section.as_str(), key.as_str()) {
            ("editor", "font_size") => value
                .parse::<u16>()
                .map(|v| settings.font_size = v.clamp(9, 32))
                .is_ok(),
            ("editor", "line_height") => value
                .parse::<f32>()
                .map(|v| settings.line_height = v.clamp(1.0, 3.0))
                .is_ok(),
            ("editor", "tab_size") => value
                .parse::<usize>()
                .map(|v| settings.tab_size = v.clamp(1, 8))
                .is_ok(),
            ("editor", "insert_spaces") => parse_bool(value)
                .map(|v| settings.insert_spaces = v)
                .is_some(),
            ("editor", "word_wrap") => parse_bool(value).map(|v| settings.word_wrap = v).is_some(),
            ("editor", "minimap") => parse_bool(value).map(|v| settings.minimap = v).is_some(),
            ("editor", "line_numbers") => parse_bool(value)
                .map(|v| settings.line_numbers = v)
                .is_some(),
            ("editor", "indent_guides") => parse_bool(value)
                .map(|v| settings.indent_guides = v)
                .is_some(),
            ("editor", "show_whitespace") => parse_bool(value)
                .map(|v| settings.show_whitespace = v)
                .is_some(),
            ("editor", "sync_split_scroll") => parse_bool(value)
                .map(|v| settings.sync_split_scroll = v)
                .is_some(),
            ("editor", "animations") => {
                parse_bool(value).map(|v| settings.animations = v).is_some()
            }
            ("editor", "show_activity_bar") => parse_bool(value)
                .map(|v| settings.show_activity_bar = v)
                .is_some(),
            ("editor", "large_file_threshold_mb") => value
                .parse::<u32>()
                .map(|v| settings.large_file_threshold_mb = v.clamp(1, 4096))
                .is_ok(),
            ("files", "default_encoding") => encoding_from_str(value)
                .map(|v| settings.default_encoding = v)
                .is_some(),
            ("files", "auto_save") => parse_bool(value).map(|v| settings.auto_save = v).is_some(),
            ("theme", "mode") => theme_from_str(value).map(|v| settings.theme = v).is_some(),
            ("security", "require_edit_approval") => parse_bool(value)
                .map(|v| settings.require_edit_approval = v)
                .is_some(),
            ("security", "allow_remote_mcp") => parse_bool(value)
                .map(|v| settings.allow_remote_mcp = v)
                .is_some(),
            ("layout", "zen_mode") => parse_bool(value).map(|v| settings.zen_mode = v).is_some(),
            ("update", "check_on_start") => parse_bool(value)
                .map(|v| settings.update_on_start = v)
                .is_some(),
            ("update", "api") => {
                // 空串会退化成"同目录相对路径"，直接忽略
                if value.is_empty() {
                    false
                } else {
                    settings.update_api = value.to_string();
                    true
                }
            }
            ("update", "mirror") => {
                settings.update_mirror = value.to_string();
                true
            }
            _ => false,
        };
        if ok {
            applied += 1;
        }
    }
    applied
}

/// 读写磁盘：路径通常是工作区根目录下的 `light-editor.toml`。
pub fn load_from(path: &std::path::Path, settings: &mut EditorSettings) -> bool {
    match std::fs::read_to_string(path) {
        Ok(text) => apply_toml(&text, settings) > 0,
        Err(_) => false,
    }
}

pub fn save_to(path: &std::path::Path, settings: &EditorSettings) -> std::io::Result<()> {
    std::fs::write(path, to_toml(settings))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_preserves_all_fields() {
        let mut s = EditorSettings::default();
        s.font_size = 17;
        s.line_height = 1.8;
        s.tab_size = 2;
        s.insert_spaces = false;
        s.theme = ThemeMode::Light;
        s.default_encoding = FileEncoding::Gbk;
        s.large_file_threshold_mb = 64;
        s.zen_mode = true;

        let text = to_toml(&s);
        let mut read_back = EditorSettings::default();
        let applied = apply_toml(&text, &mut read_back);

        assert!(applied >= 15, "只应用了 {applied} 项");
        assert_eq!(read_back.font_size, 17);
        assert!((read_back.line_height - 1.8).abs() < 1e-4);
        assert_eq!(read_back.tab_size, 2);
        assert!(!read_back.insert_spaces);
        assert_eq!(read_back.theme, ThemeMode::Light);
        assert_eq!(read_back.default_encoding, FileEncoding::Gbk);
        assert_eq!(read_back.large_file_threshold_mb, 64);
        assert!(read_back.zen_mode);
    }

    #[test]
    fn tolerates_noise_and_clamps_values() {
        let mut s = EditorSettings::default();
        let text = r#"
# 注释
[editor]
font_size = 999
tab_size = 0
unknown_key = 1
line_height = abc

[theme]
mode = "high-contrast"
"#;
        let applied = apply_toml(text, &mut s);
        assert_eq!(applied, 3); // font_size / tab_size / mode
        assert_eq!(s.font_size, 32); // 夹到上限
        assert_eq!(s.tab_size, 1); // 夹到下限
        assert_eq!(s.theme, ThemeMode::HighContrast);
    }
}
