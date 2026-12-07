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

/// 14px 下一个字符的推进宽度（等宽字体所有 ASCII 都一样）。
/// 换行要按"一屏多少列"切，而 render 里拿不到窗口，只能量一次、按字号线性缩放。
static CELL_AT_14: OnceLock<f32> = OnceLock::new();

const CELL_PROBE_SIZE: f32 = 14.0;

/// 启动时调用一次（拿到窗口就能问字体表）。重复调用无副作用。
pub fn init(window: &gpui_kit::Window) {
    let family = MONO.get_or_init(|| resolve(window));
    CELL_AT_14.get_or_init(|| measure_cell(window, family));
}

fn measure_cell(window: &gpui_kit::Window, family: &str) -> f32 {
    let run = gpui_kit::TextRun {
        len: 10,
        font: gpui_kit::font(family),
        color: gpui_kit::Hsla::default(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let layout = window.text_system().layout_line(
        "0000000000".to_string(),
        gpui_kit::px(CELL_PROBE_SIZE),
        &[run],
        None,
    );
    let width = f32::from(layout.width) / 10.0;
    if width.is_finite() && width > 1.0 {
        width
    } else {
        // 量不出来就按等宽字体常见的 0.6em 估
        CELL_PROBE_SIZE * 0.6
    }
}

/// 当前字号下一个字符占的像素宽度。
pub fn cell_width(font_size: f32) -> f32 {
    let base = CELL_AT_14.get().copied().unwrap_or(CELL_PROBE_SIZE * 0.6);
    (base * font_size / CELL_PROBE_SIZE).max(1.0)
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
