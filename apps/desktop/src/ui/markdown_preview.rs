use crate::app::OxideApp;
use crate::icons::{LeIcon, render_icon};
use crate::theme_ext::color;
use gpui_kit::component::text::{TextView, TextViewStyle};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled, div, px,
};
use oxide_markdown::{MarkdownBlock, extract_markdown_stats, parse_markdown_document};

pub fn render_markdown_preview(
    app: &OxideApp,
    doc_id: &str,
    content: &str,
    _read_only: bool,
    cx: &mut Context<OxideApp>,
) -> impl IntoElement {
    let p = app.palette();
    let blocks = parse_markdown_document(content);
    let stats = extract_markdown_stats(content, &blocks);

    let headings: Vec<(u8, String, usize)> = blocks
        .iter()
        .filter_map(|b| match b {
            MarkdownBlock::Heading {
                level, text, line, ..
            } => Some((*level, text.clone(), *line)),
            _ => None,
        })
        .collect();

    let doc_id_owned = doc_id.to_string();

    div()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .flex()
        .flex_col()
        .overflow_hidden()
        .bg(color(p.bg_editor))
        // Info & Outline header strip
        .child(
            div()
                .h(px(32.))
                .px_4()
                .flex()
                .items_center()
                .justify_between()
                .border_b_1()
                .border_color(color(p.border))
                .bg(color(p.bg_surface))
                .text_size(px(11.))
                .text_color(color(p.text_muted))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .font_family(crate::fonts::mono())
                        .child(div().text_color(color(p.text_secondary)).font_weight(gpui_kit::FontWeight::MEDIUM).child("Markdown 实时预览"))
                        .child("·")
                        .child(format!("{} 字符 · {} 标题 · 约 {} 分钟阅读", stats.chars, stats.headings, stats.read_minutes)),
                )
                .when(!headings.is_empty(), |el| {
                    el.child(
                        div()
                            .id("md-outline-toggle")
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .gap_1()
                            .px_2()
                            .py(px(2.))
                            .rounded(px(4.))
                            .when(app.markdown_outline_open, |b| b.bg(color(p.bg_active)).text_color(color(p.text_primary)))
                            .hover(|s| s.bg(color(p.bg_hover)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.markdown_outline_open = !this.markdown_outline_open;
                                cx.notify();
                            }))
                            .child(render_icon(LeIcon::ListTree, 13., p.text_secondary))
                            .child(format!("目录 ({})", headings.len())),
                    )
                }),
        )
        // Collapsible outline
        .when(app.markdown_outline_open && !headings.is_empty(), |el| {
            let did = doc_id_owned.clone();
            el.child(
                div()
                    .px_4()
                    .py_2()
                    .border_b_1()
                    .border_color(color(p.border))
                    .bg(color(p.bg_elevated))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .children(headings.iter().enumerate().map(|(i, &(lvl, ref txt, ln))| {
                        let d = did.clone();
                        div()
                            .id(SharedString::from(format!("md-toc-{i}")))
                            .cursor_pointer()
                            .pl(px(((lvl.saturating_sub(1)) as f32) * 12. + 6.))
                            .py(px(3.))
                            .rounded(px(4.))
                            .text_size(px(12.))
                            .text_color(color(p.text_secondary))
                            .hover(|s| s.bg(color(p.bg_hover)).text_color(color(p.text_primary)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open_document(&d, Some(ln), None);
                                cx.notify();
                            }))
                            .child(txt.clone())
                    })),
            )
        })
        // Rendered body
        .child(
            div()
                .id("md-preview-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&app.markdown_scroll)
                .px_6()
                .py_6()
                .child(
                    div()
                        .max_w(px(740.))
                        .mx_auto()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .when(blocks.is_empty(), |d| {
                            d.child(
                                div()
                                    .py_12()
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .text_size(px(13.))
                                    .text_color(color(p.text_muted))
                                    .child("当前 Markdown 文档为空，请在源码区输入内容即可实时查看渲染效果。"),
                            )
                        })
                        .child(
                            // 用组件库的 TextView 渲染：支持鼠标拖拽选择、Ctrl+C 复制
                            div()
                                .text_size(px(13.5))
                                .child(
                                    TextView::markdown(
                                        SharedString::from(format!("md-preview-{doc_id_owned}")),
                                        content.to_string(),
                                    )
                                    .selectable(true)
                                    .style(TextViewStyle::default().paragraph_gap(gpui_kit::rems(0.6))),
                                ),
                        ),
                ),
        )
}
