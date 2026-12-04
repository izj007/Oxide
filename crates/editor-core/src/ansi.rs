//! 极简 ANSI 转义剥离。
//!
//! 终端面板是"行式"渲染，没有 VT 屏幕缓冲区，所以颜色/光标控制序列必须去掉，
//! 否则用户看到的是满屏 `[32m` 之类的垃圾。这里只做剥离，不做渲染。

/// 去掉 CSI / OSC / 单字符转义序列，保留可读文本。
pub fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch != '\u{1b}' {
            // 顺带把 \r 去掉：行式渲染不需要回车
            if ch != '\r' {
                out.push(ch);
            }
            continue;
        }
        match chars.peek().copied() {
            // CSI: ESC [ ... 终止字节 0x40..=0x7E
            Some('[') => {
                chars.next();
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            }
            // OSC: ESC ] ... BEL 或 ESC \
            Some(']') => {
                chars.next();
                while let Some(c) = chars.next() {
                    if c == '\u{7}' {
                        break;
                    }
                    if c == '\u{1b}' {
                        if chars.peek() == Some(&'\\') {
                            chars.next();
                        }
                        break;
                    }
                }
            }
            // 其它两字符转义（ESC ( B 之类）
            Some(_) => {
                chars.next();
            }
            None => {}
        }
    }
    out
}

/// 把一行输出清洗成可直接显示的文本。
pub fn clean_line(line: &str) -> String {
    let stripped = strip_ansi(line);
    stripped.trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_color_codes() {
        assert_eq!(strip_ansi("\u{1b}[32mOK\u{1b}[0m done"), "OK done");
        assert_eq!(strip_ansi("\u{1b}[1;31merror\u{1b}[m"), "error");
    }

    #[test]
    fn removes_cursor_and_clear_sequences() {
        let raw = "\u{1b}[2J\u{1b}[H\u{1b}[3;5Htext";
        assert_eq!(strip_ansi(raw), "text");
    }

    #[test]
    fn removes_osc_titles() {
        assert_eq!(strip_ansi("\u{1b}]0;window title\u{7}body"), "body");
    }

    #[test]
    fn keeps_plain_text_and_drops_carriage_return() {
        assert_eq!(strip_ansi("普通文本\r\n"), "普通文本\n");
        assert_eq!(clean_line("  padded  \r"), "  padded");
    }
}
