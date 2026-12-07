use crate::app::OxideApp;
use crate::icons::{LeIcon, render_icon};
use crate::theme_ext::color;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled, TextRun, Window, div, font, px, rgb,
};
use oxide_ai_mcp::DiagnosticSeverity;
use oxide_core::BottomPanelTab;
use oxide_terminal::{Attr, Color};

pub fn render_bottom_panel(
    app: &mut OxideApp,
    window: &mut Window,
    cx: &mut Context<OxideApp>,
) -> impl IntoElement {
    let p = app.palette();

    // 用字体实测单字符宽度，算出 ConPTY 的列数；行高固定 16px。
    let run = TextRun {
        len: 10,
        font: font(crate::fonts::mono()),
        color: Hsla::default(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let layout = window
        .text_system()
        .layout_line("MMMMMMMMMM", px(12.), &[run], None);
    let cell_w = (f32::from(layout.width) / 10.0).max(4.0);
    app.terminal_cell_w = cell_w;
    // 终端正文宽度 = 窗口宽 - 左右两侧常驻面板 - 面板内边距（p_3 两侧各 12）。
    // 算准列数很重要：列数偏大时 shell 会按错误的宽度折行，提示符会错位。
    let zen = app.settings.zen_mode;
    let mut chrome = 24.0;
    if app.settings.show_activity_bar && !zen {
        chrome += 44.0;
    }
    if app.sidebar_open && !zen {
        chrome += 272.0;
    }
    if app.ai_panel_open && !zen {
        chrome += 360.0;
    }
    let available_w = (f32::from(window.bounds().size.width) - chrome).max(160.0);
    let cols = ((available_w / cell_w) as usize).clamp(20, 300);
    // 面板高 220，减去标签栏 34 与上下内边距 24，行高 16。
    let rows = ((220.0 - 34.0 - 24.0) / 16.0) as usize;

    // 先按当前尺寸对齐 Screen / PTY，再决定是否拉 shell，避免先用默认 24 行启动再缩。
    app.sync_terminal_size(cols, rows);

    let tabs: &[(BottomPanelTab, &'static str, LeIcon)] = &[
        (BottomPanelTab::Terminal, "终端 (PTY)", LeIcon::Terminal),
        (BottomPanelTab::Problems, "问题诊断", LeIcon::AlertCircle),
        (BottomPanelTab::Output, "运行输出", LeIcon::FileCode2),
        (
            BottomPanelTab::SearchResults,
            "查找结果 (F7)",
            LeIcon::Search,
        ),
        (BottomPanelTab::Performance, "性能预算", LeIcon::Cpu),
    ];

    div()
        .h(px(220.))
        .w_full()
        .flex()
        .flex_col()
        .border_t_1()
        .border_color(color(p.border))
        .bg(color(p.bg_surface))
        // Tab bar
        .child(
            div()
                .h(px(34.))
                .px_3()
                .flex()
                .items_center()
                .justify_between()
                .border_b_1()
                .border_color(color(p.border))
                .child(
                    div().flex().items_center().gap_1().children(tabs.iter().map(
                        |&(tab, label, icon)| {
                            let active = app.bottom_tab == tab;
                            let suffix = match tab {
                                BottomPanelTab::Problems => format!(" ({})", app.diagnostics.len()),
                                BottomPanelTab::SearchResults if !app.bottom_search_matches.is_empty() => {
                                    format!(" ({})", app.bottom_search_matches.len())
                                }
                                _ => String::new(),
                            };
                            div()
                                .id(SharedString::from(format!("bottom-tab-{tab:?}")))
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .px(px(10.))
                                .py_1()
                                .rounded(px(4.))
                                .text_size(px(11.5))
                                .when(active, |el| {
                                    el.bg(color(p.bg_active))
                                        .text_color(color(p.text_primary))
                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                })
                                .when(!active, |el| el.text_color(color(p.text_secondary)))
                                .hover(|s| s.bg(color(p.bg_hover)))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.bottom_tab = tab;
                                    // 切到终端页就把输入交给 shell，切走就还给编辑器
                                    this.terminal_active = tab == BottomPanelTab::Terminal;
                                    if this.terminal_active {
                                        // 焦点必须回到根视图：按键先到 handle_key_down，
                                        // 再由 terminal_active 决定送给 PTY 还是编辑器。
                                        // 否则焦点若停在某个 Input 上，按键会被它吃掉。
                                        this.focus_handle.focus(window, cx);
                                    }
                                    cx.notify();
                                }))
                                .child(render_icon(icon, 13., if active { p.accent } else { p.text_muted }))
                                .child(format!("{label}{suffix}"))
                        },
                    )),
                )
                // 终端输入状态一目了然：出问题截图就能定位是激活、焦点还是 IME 的锅
                .when(app.bottom_tab == BottomPanelTab::Terminal, |el| {
                    el.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_size(px(10.5))
                            .text_color(color(p.text_muted))
                            .child(format!(
                                "输入 {} · 焦点 {} · IME {}",
                                if app.terminal_active { "终端" } else { "编辑器" },
                                if app.terminal_has_focus(window) { "终端" } else { "无" },
                                if app.terminal_ime_registered { "已注册" } else { "未注册" },
                            )),
                    )
                })
                .child(
                    div()
                        .id("close-bottom-panel")
                        .cursor_pointer()
                        .p_1()
                        .rounded(px(4.))
                        .hover(|s| s.bg(color(p.bg_hover)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.bottom_panel_open = false;
                            this.terminal_active = false;
                            cx.notify();
                        }))
                        .child(render_icon(LeIcon::X, 14., p.text_muted)),
                ),
        )
        // Content Body
        .child(
            div()
                .id("bottom-panel-scroll")
                .flex_1()
                .min_h_0()
                .when(app.bottom_tab != BottomPanelTab::Terminal, |el| {
                    el.overflow_y_scroll().track_scroll(&app.bottom_scroll)
                })
                .p_3()
                .map(|el| match app.bottom_tab {
                    BottomPanelTab::Terminal => {
                        // 输入状态变化时记一条日志，用户复现后可以直接按时间线看
                        let state = (
                            app.terminal_active,
                            app.terminal_has_focus(window),
                            app.terminal_ime_registered,
                        );
                        if app.terminal_last_state != Some(state) {
                            app.terminal_last_state = Some(state);
                            crate::app::OxideApp::trace_input(&format!(
                                "[state] active={} focused={} ime={}",
                                state.0, state.1, state.2
                            ));
                        }
                        // 打开终端面板即拉起 shell，并把输入目标切到终端：
                        // 开面板这个动作本身已经表达了"我要用终端"，不需要再点一下。
                        if !app.terminal_running && app.ensure_terminal() {
                            // 只切输入目标，不在绘制阶段抢焦点（窗口本来的焦点就在主视图上）。
                            app.terminal_active = true;
                        }
                        let screen = &app.terminal_state.screen;
                        let cursor = screen.cursor;
                        let visible = screen.visible_rows(app.terminal_view_offset);
                        let show_cursor = app.terminal_view_offset == 0 && cursor.visible;
                        // 选区用绝对行号；可见行按"回滚取多少 + 网格偏移"换算回绝对行。
                        let selection = app.terminal_selection();
                        let sel_bg = blend(p.accent.to_rgba_u32(), p.bg_editor.to_rgba_u32(), 0.35);
                        let sb = screen.scrollback_len();
                        let take = app.terminal_view_offset.min(rows).min(sb);
                        el.child(
                            div()
                                .id("terminal-body")
                                .flex()
                                .flex_col()
                                .h_full()
                                .font_family(crate::fonts::mono())
                                .text_size(px(12.))
                                .line_height(px(16.))
                                .bg(color(p.bg_editor))
                                .track_focus(&app.terminal_focus)
                                // 滚动句柄只为拿到正文的真实边界，给鼠标命中测试用；
                                // 内容正好铺满，不会真的滚动。
                                .overflow_y_scroll()
                                .track_scroll(&app.terminal_scroll)
                                // 点终端任意位置都把焦点交给终端（shell 自己处理行编辑）
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.terminal_active = true;
                                    this.terminal_focus.focus(window, cx);
                                    cx.notify();
                                }))
                                // 左键按下：开始框选（双击选词、三击选整行）
                                .on_mouse_down(
                                    gpui_kit::MouseButton::Left,
                                    cx.listener(
                                        |this, event: &gpui_kit::MouseDownEvent, window, cx| {
                                            let Some((line, col)) = this.terminal_hit(event.position)
                                            else {
                                                return;
                                            };
                                            this.terminal_begin_selection(line, col, event.click_count);
                                            this.terminal_focus.focus(window, cx);
                                            cx.notify();
                                        },
                                    ),
                                )
                                // 拖动：持续更新选区活动端；在别处松开鼠标时用按键状态兜底
                                .on_mouse_move(cx.listener(
                                    |this, event: &gpui_kit::MouseMoveEvent, _, cx| {
                                        if !this.terminal_dragging {
                                            return;
                                        }
                                        if event.pressed_button != Some(gpui_kit::MouseButton::Left) {
                                            this.terminal_dragging = false;
                                            cx.notify();
                                            return;
                                        }
                                        if let Some((line, col)) = this.terminal_hit(event.position) {
                                            this.terminal_extend_selection(line, col);
                                            cx.notify();
                                        }
                                    },
                                ))
                                .on_mouse_up(
                                    gpui_kit::MouseButton::Left,
                                    cx.listener(|this, _: &gpui_kit::MouseUpEvent, _, cx| {
                                        if this.terminal_dragging {
                                            this.terminal_dragging = false;
                                            cx.notify();
                                        }
                                    }),
                                )
                                .on_scroll(cx.listener(|this, event: &gpui_kit::ScrollEvent, _, cx| {
                                    let dy = match event.delta {
                                        gpui_kit::ScrollDelta::Lines(pt) => pt.y,
                                        gpui_kit::ScrollDelta::Pixels(pt) => f32::from(pt.y) / 16.0,
                                    };
                                    let next = this.terminal_view_offset as isize + dy as isize;
                                    this.terminal_view_offset = next.clamp(0, 5000) as usize;
                                    cx.notify();
                                }))
                                .children(visible.iter().enumerate().map(|(row_idx, cells)| {
                                    let is_cursor_line = show_cursor && cursor.row == row_idx;
                                    let abs = if row_idx < take {
                                        sb - take + row_idx
                                    } else {
                                        sb + (row_idx - take)
                                    };
                                    let mut runs: Vec<(String, Attr, bool)> = Vec::new();
                                    for (col, cell) in cells.iter().enumerate() {
                                        if cell.wide_cont {
                                            continue;
                                        }
                                        let mut attr = cell.attr;
                                        if is_cursor_line && col == cursor.col {
                                            // 光标统一画成反色块，不受原有反色属性影响
                                            attr.reverse = true;
                                        }
                                        let selected = selection.is_some_and(|((sl, sc), (el, ec))| {
                                            (abs > sl || (abs == sl && col >= sc))
                                                && (abs < el || (abs == el && col <= ec))
                                        });
                                        let ch = if cell.ch == '\0' { ' ' } else { cell.ch };
                                        if let Some((last, last_attr, last_sel)) = runs.last_mut()
                                            && *last_attr == attr
                                            && *last_sel == selected
                                        {
                                            last.push(ch);
                                        } else {
                                            runs.push((ch.to_string(), attr, selected));
                                        }
                                    }
                                    div()
                                        .id(SharedString::from(format!("term-row-{row_idx}")))
                                        .flex()
                                        .h(px(16.))
                                        .whitespace_nowrap()
                                        .children(runs.into_iter().map(|(text, attr, selected)| {
                                            let fg = ansi_rgba(attr.fg);
                                            let bg = ansi_rgba(attr.bg);
                                            let (fg, bg) = if attr.reverse { (bg, fg) } else { (fg, bg) };
                                            let has_bg = !matches!(if attr.reverse { attr.fg } else { attr.bg }, Color::Default);
                                            let fg = if matches!(if attr.reverse { attr.bg } else { attr.fg }, Color::Default) {
                                                color(p.text_primary)
                                            } else {
                                                fg
                                            };
                                            div()
                                                .text_color(fg)
                                                .when(selected, |el| el.bg(rgb(sel_bg)))
                                                .when(!selected && has_bg, |el| el.bg(bg))
                                                .when(attr.bold, |el| el.font_weight(gpui_kit::FontWeight::BOLD))
                                                .when(attr.italic, |el| el.italic())
                                                .when(attr.underline, |el| el.underline())
                                                .when(attr.strike, |el| el.line_through())
                                                .child(text)
                                        }))
                                }))
                                // 输入法承接点：中文输入直接送进 PTY
                                .child(crate::ime::ImeElement::new_terminal(
                                    cx.entity(),
                                    app.terminal_focus.clone(),
                                ))
                        )
                    },
                    BottomPanelTab::Problems => el.child(
                        div().flex().flex_col().gap_1().children(app.diagnostics.iter().map(|d| {
                            let doc_id = d.doc_id.clone();
                            let line = d.line;
                            let sev_color = match d.severity {
                                DiagnosticSeverity::Error => p.danger,
                                DiagnosticSeverity::Warning => p.warning,
                                DiagnosticSeverity::Info => p.accent,
                            };
                            div()
                                .id(SharedString::from(format!("diag-{}", d.id)))
                                .cursor_pointer()
                                .px_2()
                                .py(px(6.))
                                .rounded(px(4.))
                                .hover(|s| s.bg(color(p.bg_hover)))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.open_document(&doc_id, Some(line), None);
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(render_icon(LeIcon::AlertTriangle, 14., sev_color))
                                        .child(div().text_size(px(12.)).text_color(color(p.text_primary)).child(d.message.clone())),
                                )
                                .child(
                                    div()
                                        .font_family(crate::fonts::mono())
                                        .text_size(px(11.))
                                        .text_color(color(p.text_muted))
                                        .child(format!("{}:{}:{}", d.path, d.line, d.col)),
                                )
                        })),
                    ),
                    BottomPanelTab::Output => el.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .font_family(crate::fonts::mono())
                            .text_size(px(11.5))
                            .children(app.output_logs.iter().map(|log| {
                                div().text_color(color(p.text_secondary)).child(log.clone())
                            })),
                    ),
                    BottomPanelTab::SearchResults => el.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .when(app.bottom_search_matches.is_empty(), |d| {
                                d.child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(color(p.text_muted))
                                        .child("在查找栏或工作区搜索中点击“发送至结果面板”即可在此汇总跳转。"),
                                )
                            })
                            .children(app.bottom_search_matches.iter().enumerate().map(|(idx, m)| {
                                let did = m.doc_id.clone();
                                let ln = m.line;
                                div()
                                    .id(SharedString::from(format!("res-match-{idx}")))
                                    .cursor_pointer()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.))
                                    .hover(|s| s.bg(color(p.bg_hover)))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.open_document(&did, Some(ln), None);
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .font_family(crate::fonts::mono())
                                            .text_size(px(11.5))
                                            .child(div().text_color(color(p.accent)).child(format!("{}:{}", m.file_name, m.line)))
                                            .child(div().text_color(color(p.text_primary)).child(m.line_text.clone())),
                                    )
                            })),
                    ),
                    BottomPanelTab::Performance => {
                        let active_plugins = app
                            .plugins
                            .iter()
                            .filter(|pl| pl.lifecycle == oxide_ai_mcp::PluginLifecycle::Active)
                            .count();
                        let mcp_connected = app
                            .mcp_servers
                            .iter()
                            .filter(|s| s.status == oxide_ai_mcp::McpStatus::Connected)
                            .count();
                        // 真实埋点：堆占用、按键→重绘、语法解析、文件加载
                        let heap_mb = app.perf.heap_bytes as f32 / (1024.0 * 1024.0);
                        let input_ms = app.perf.input_ms;
                        let perf = app.perf.clone();
                        let cards = [
                            (
                                "堆占用",
                                format!("{heap_mb:.1} MB"),
                                format!("{} 次重绘 · 预算 <= 256 MB", perf.frames),
                            ),
                            (
                                "按键 → 重绘",
                                format!("{input_ms:.2} ms"),
                                "预算 <= 16 ms (60Hz)".to_string(),
                            ),
                            (
                                "语法解析",
                                format!("{:.2} ms", perf.highlight_ms),
                                "tree-sitter：整篇重解析（版本变化才触发）".to_string(),
                            ),
                            (
                                "文件加载",
                                format!("{:.0} ms", perf.load_ms),
                                format!("插件 {active_plugins} · MCP {mcp_connected}"),
                            ),
                        ];
                        el.child(
                            div().flex().gap_3().children(cards.into_iter().map(|(k, v, hint)| {
                                div()
                                    .flex_1()
                                    .p_3()
                                    .rounded(px(6.))
                                    .border_1()
                                    .border_color(color(p.border))
                                    .bg(color(p.bg_elevated))
                                    .child(div().text_size(px(11.)).text_color(color(p.text_muted)).child(k))
                                    .child(div().mt_1().font_family(crate::fonts::mono()).text_size(px(14.)).font_weight(gpui_kit::FontWeight::SEMIBOLD).text_color(color(p.success)).child(v))
                                    .child(div().mt_1().text_size(px(11.)).text_color(color(p.text_secondary)).child(hint))
                            })),
                        )
                    }
                }),
        )
}

/// ANSI 16 色 / 256 色 / 真彩色映射到 GPUI 颜色。
fn ansi_rgba(c: Color) -> gpui_kit::Rgba {
    let (r, g, b) = match c {
        Color::Default => (0, 0, 0),
        Color::Indexed(i) if i < 16 => ANSI_PALETTE[i as usize],
        // 256 色：16-231 是 6×6×6 色立方，232-255 是 24 级灰阶
        Color::Indexed(i) if i < 232 => {
            let n = i - 16;
            let steps = [0u8, 95, 135, 175, 215, 255];
            (
                steps[(n / 36) as usize],
                steps[((n % 36) / 6) as usize],
                steps[(n % 6) as usize],
            )
        }
        Color::Indexed(i) => {
            let v = 8 + (i - 232) * 10;
            (v, v, v)
        }
        Color::Rgb(r, g, b) => (r, g, b),
    };
    rgb(((r as u32) << 16) | ((g as u32) << 8) | b as u32)
}

const ANSI_PALETTE: [(u8, u8, u8); 16] = [
    (28, 32, 38),
    (220, 50, 47),
    (85, 170, 68),
    (203, 150, 60),
    (65, 105, 225),
    (175, 90, 180),
    (50, 160, 175),
    (200, 205, 215),
    (88, 94, 105),
    (255, 85, 85),
    (103, 214, 111),
    (255, 203, 84),
    (105, 145, 255),
    (220, 130, 220),
    (95, 220, 225),
    (245, 246, 250),
];

/// 把 `over` 按比例 `t` 叠到 `base` 上，用于选区底色（不依赖透明度通道）。
fn blend(over: u32, base: u32, t: f32) -> u32 {
    let channel = |c: u32, shift: u32| ((c >> shift) & 0xff) as f32;
    let mix = |shift: u32| {
        (channel(over, shift) * t + channel(base, shift) * (1.0 - t))
            .round()
            .clamp(0.0, 255.0) as u32
    };
    (mix(16) << 16) | (mix(8) << 8) | mix(0)
}
