use crate::app::{HexView, OxideApp};
use crate::icons::{LeIcon, render_icon};
use crate::theme_ext::color;
use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled, div, px,
};

/// 每行字节数（010Editor / WinHex 默认 16）。
pub const BYTES_PER_ROW: usize = 16;
const ROW_H: f32 = 21.0;
const OFFSET_W: f32 = 92.0;

fn hex2(b: u8) -> String {
    format!("{b:02X}")
}

fn printable(b: u8) -> char {
    if (0x20..0x7f).contains(&b) {
        b as char
    } else {
        '·'
    }
}

/// 计算当前可视的行窗口（按滚动偏移 + 视口高度，16 字节一行）。
fn visible_rows(handle: &gpui_kit::ScrollHandle, total_rows: usize) -> (usize, usize) {
    let viewport = f32::from(handle.bounds().size.height);
    let viewport = if viewport > 1.0 {
        viewport
    } else {
        ROW_H * 20.0
    };
    let offset = -f32::from(handle.offset().y);
    let first = ((offset / ROW_H).floor() as isize - 4).max(0) as usize;
    let first = first.min(total_rows.saturating_sub(1));
    let count = ((viewport / ROW_H).ceil() as usize + 8).min(total_rows - first);
    (first, count)
}

pub fn render_hex_view(app: &OxideApp, hex: &HexView, cx: &mut Context<OxideApp>) -> AnyElement {
    let p = app.palette();
    let total = hex.bytes.len();
    let rows = total.div_ceil(BYTES_PER_ROW);
    let (first, count) = visible_rows(&app.hex_scroll, rows);
    let padded_top = first as f32 * ROW_H;
    let padded_bottom = (rows.saturating_sub(first + count)) as f32 * ROW_H;
    let selected = hex.selected;
    let match_set = &hex.matches;
    let range = app.hex_range();
    let undo_len = hex.undo.len();

    div()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .flex()
        .flex_col()
        .bg(color(p.bg_editor))
        // 工具栏
        .child(
            div()
                .h(px(38.))
                .px_3()
                .flex()
                .items_center()
                .gap_3()
                .border_b_1()
                .border_color(color(p.border))
                .bg(color(p.bg_elevated))
                .text_size(px(12.))
                .child(render_icon(LeIcon::Braces, 14., p.accent))
                .child(
                    div()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(color(p.text_primary))
                        .child(format!("{} · 十六进制", hex.name)),
                )
                .child(
                    div()
                        .font_family(crate::fonts::mono())
                        .text_size(px(11.))
                        .text_color(color(p.text_muted))
                        .child(format!(
                            "{} 字节 / {} 行 · 偏移 {}",
                            total,
                            rows,
                            selected
                                .map(|o| format!("0x{o:08X}"))
                                .unwrap_or_else(|| "-".into())
                        )),
                )
                .when(hex.dirty, |el| {
                    el.child(
                        div()
                            .px_2()
                            .py(px(2.))
                            .rounded(px(3.))
                            .bg(color(p.warning))
                            .text_color(color(p.accent_fg))
                            .text_size(px(10.))
                            .child("已修改"),
                    )
                })
                .child(div().flex_1())
                .child(
                    div()
                        .id("hex-reload")
                        .cursor_pointer()
                        .px_2()
                        .py(px(3.))
                        .rounded(px(4.))
                        .border_1()
                        .border_color(color(p.border))
                        .text_size(px(11.))
                        .hover(|s| s.bg(color(p.bg_hover)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.reload_hex();
                            cx.notify();
                        }))
                        .child("重新载入"),
                )
                .child(div().w(px(180.)).child(Input::new(&app.hex_goto_input)))
                .child(div().w(px(240.)).child(Input::new(&app.hex_input)))
                .child(
                    div()
                        .font_family(crate::fonts::mono())
                        .text_size(px(10.5))
                        .text_color(color(p.text_muted))
                        .child(if hex.matches.is_empty() {
                            "无匹配".to_string()
                        } else {
                            format!("{}/{}", hex.match_index + 1, hex.matches.len())
                        }),
                )
                .child(
                    div()
                        .id("hex-prev")
                        .cursor_pointer()
                        .p_1()
                        .rounded(px(4.))
                        .hover(|s| s.bg(color(p.bg_hover)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.hex_search_step(false);
                            cx.notify();
                        }))
                        .child(render_icon(LeIcon::ChevronUp, 13., p.text_secondary)),
                )
                .child(
                    div()
                        .id("hex-next")
                        .cursor_pointer()
                        .p_1()
                        .rounded(px(4.))
                        .hover(|s| s.bg(color(p.bg_hover)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.hex_search_step(true);
                            cx.notify();
                        }))
                        .child(render_icon(LeIcon::ChevronDown, 13., p.text_secondary)),
                )
                .child(
                    div()
                        .id("hex-close")
                        .cursor_pointer()
                        .p_1()
                        .rounded(px(4.))
                        .hover(|s| s.bg(color(p.bg_hover)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.close_hex_view();
                            cx.notify();
                        }))
                        .child(render_icon(LeIcon::X, 14., p.text_muted)),
                ),
        )
        // 表头
        .child(
            div()
                .h(px(24.))
                .px_3()
                .flex()
                .items_center()
                .gap(px(10.))
                .border_b_1()
                .border_color(color(p.border))
                .font_family(crate::fonts::mono())
                .text_size(px(11.))
                .text_color(color(p.text_muted))
                .child(div().w(px(OFFSET_W)).child("Offset"))
                .child(
                    div()
                        .w(px(16. * 23.))
                        .child((0..16).map(|i| format!("{i:02X} ")).collect::<String>()),
                )
                .child("ASCII"),
        )
        // 十六进制主体
        .child(
            div()
                .id("hex-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&app.hex_scroll)
                .pt(px(4.))
                .font_family(crate::fonts::mono())
                .text_size(px(12.))
                .when(padded_top > 0.0, |el| el.child(div().h(px(padded_top)).flex_none()))
                .children((first..(first + count).min(rows)).map(|row| {
                    let base = row * BYTES_PER_ROW;
                    let end = (base + BYTES_PER_ROW).min(total);
                    let line = &hex.bytes[base..end];

                    let mut cells: Vec<AnyElement> = Vec::with_capacity(BYTES_PER_ROW);
                    for i in 0..BYTES_PER_ROW {
                        if base + i < end {
                            let off = base + i;
                            let b = hex.bytes[off];
                            let in_range = range.is_some_and(|(a, b)| off >= a && off <= b);
                            let is_sel = selected == Some(off);
                            let is_hit = match_set.contains(&off);
                            cells.push(
                                div()
                                    .id(SharedString::from(format!("hex-b-{off}")))
                                    .cursor_pointer()
                                    .w(px(23.))
                                    .justify_center()
                                    .flex()
                                    .items_center()
                                    .rounded(px(2.))
                                    .when(is_sel, |el| {
                                        el.bg(color(p.accent)).text_color(color(p.accent_fg))
                                    })
                                    .when(!is_sel && in_range, |el| {
                                        el.bg(color(p.accent_soft)).text_color(color(p.text_primary))
                                    })
                                    .when(!is_sel && is_hit, |el| {
                                        el.bg(color(p.mark_amber)).text_color(color(p.text_primary))
                                    })
                                    .when(!is_sel && !is_hit, |el| {
                                        el.text_color(color(if b == 0 {
                                            p.text_muted
                                        } else {
                                            p.text_primary
                                        }))
                                    })
                                    .hover(|s| s.bg(color(p.bg_hover)))
                                    .on_mouse_down(
                                        gpui_kit::MouseButton::Left,
                                        cx.listener(move |this, event: &gpui_kit::MouseDownEvent, window, cx| {
                                            this.focus_editor(window, cx);
                                            if event.modifiers.shift {
                                                this.hex_extend_to(off);
                                            } else {
                                                this.hex_select(off);
                                            }
                                            cx.notify();
                                        }),
                                    )
                                    .on_mouse_move(cx.listener(move |this, event: &gpui_kit::MouseMoveEvent, _, cx| {
                                        if event.pressed_button == Some(gpui_kit::MouseButton::Left) {
                                            this.hex_extend_to(off);
                                            cx.notify();
                                        }
                                    }))
                                    .child(hex2(b))
                                    .into_any_element(),
                            );
                        } else {
                            cells.push(div().w(px(23.)).child("  ").into_any_element());
                        }
                    }

                    let ascii: String = line.iter().map(|&b| printable(b)).collect();
                    let ascii_sel_start = selected
                        .filter(|off| *off >= base && *off < end)
                        .map(|off| off - base);

                    div()
                        .id(SharedString::from(format!("hex-row-{row}")))
                        .flex()
                        .items_center()
                        .flex_none()
                        .h(px(ROW_H))
                        .px_3()
                        .gap(px(10.))
                        .when(row % 2 == 1, |el| el.bg(color(p.bg_gutter)))
                        .child(
                            div()
                                .w(px(OFFSET_W))
                                .text_color(color(p.text_muted))
                                .child(format!("{base:08X}")),
                        )
                        .child(div().flex().items_center().gap(px(0.)).children(cells))
                        .child(
                            div()
                                .text_color(color(p.text_secondary))
                                .flex()
                                .children(ascii.chars().enumerate().map(|(i, ch)| {
                                    div()
                                        .when(ascii_sel_start == Some(i), |el| {
                                            el.bg(color(p.accent)).text_color(color(p.accent_fg))
                                        })
                                        .child(ch.to_string())
                                })),
                        )
                }))
                .when(padded_bottom > 0.0, |el| el.child(div().h(px(padded_bottom)).flex_none())),
        )
        // 状态提示
        .child(
            div()
                .h(px(22.))
                .px_3()
                .flex()
                .items_center()
                .gap_3()
                .border_t_1()
                .border_color(color(p.border))
                .text_size(px(10.5))
                .text_color(color(p.text_muted))
                .child(format!(
                    "点击/拖拽选择字节，输入两位十六进制原位改写；Ctrl+C 复制、Ctrl+Z 撤销（{} 步）；搜索支持 `4D 5A` 或文本",
                    undo_len
                ))
                .child(div().flex_1())
                .child(
                    div()
                        .font_family(crate::fonts::mono())
                        .child(match (range, selected) {
                            (Some((a, b)), _) if b > a => {
                                format!("选区 0x{a:08X}..0x{b:08X} （{} 字节）", b - a + 1)
                            }
                            (_, Some(off)) => format!("0x{off:08X}  ({})", hex.bytes[off]),
                            _ => "未选中".to_string(),
                        }),
                ),
        )
        .into_any_element()
}
