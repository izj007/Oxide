//! 等宽字体解析。
//!
//! 之前全项目硬编码 `"JetBrains Mono"`。这台机器上并没装它，GPUI 会静默退化成
//! **比例字体**——`-` 5.6px、`a` 7.12px、`0` 7.55px，字符不再是等宽格子。
//! 于是点击换算里"离哪个字符边界最近"就变得很不直观：鼠标停在某个字母上，
//! 光标却跳到下一个字母的起点，看起来像整体偏了一个字符。
//!
//! 这里在启动时按顺序挑一个**确实存在**的等宽字体，渲染、点击换算、IME 定位
//! 三处共用同一个结果，保证"量出来的字宽"和"画出来的字"是同一套。

use std::sync::OnceLock;

/// 候选字体，按优先级排列。前几个比较好看，后面的是各平台的自带等宽字体。
const CANDIDATES: &[&str] = &[
    "JetBrains Mono",
    "Cascadia Mono",
    "Cascadia Code",
    "Consolas",
    "SF Mono",
    "Menlo",
    "DejaVu Sans Mono",
    "Liberation Mono",
    "Courier New",
];

/// 兜底：系统一定会把 `monospace` 映射到某个等宽字体。
const FALLBACK: &str = "monospace";

static MONO: OnceLock<&'static str> = OnceLock::new();

/// 启动时调用一次（拿到窗口就能问字体表）。重复调用无副作用。
pub fn init(window: &gpui_kit::Window) {
    MONO.get_or_init(|| resolve(window));
}

fn resolve(window: &gpui_kit::Window) -> &'static str {
    let installed = window.text_system().all_font_names();
    for candidate in CANDIDATES {
        if installed
            .iter()
            .any(|name| name.eq_ignore_ascii_case(candidate))
        {
            return candidate;
        }
    }
    FALLBACK
}

/// 当前使用的等宽字体名。`init` 之前调用会拿到兜底值。
pub fn mono() -> &'static str {
    MONO.get().copied().unwrap_or(FALLBACK)
}
