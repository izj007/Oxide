use crate::app::{OxideApp, SETTINGS_DOC_ID};
use crate::icons::{LeIcon, render_icon};
use crate::theme_ext::color;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled, div, px,
};
use oxide_core::ActivityView;

pub fn render_activity_bar(app: &OxideApp, cx: &mut Context<OxideApp>) -> impl IntoElement {
    let p = app.palette();
    let changed_count = app.changed_files_count();

    let items: &[(ActivityView, &'static str, LeIcon)] = &[
        (ActivityView::Explorer, "文件浏览器", LeIcon::Files),
        (ActivityView::Search, "全局搜索与替换", LeIcon::Search),
        (ActivityView::Git, "Git 版本控制", LeIcon::GitBranch),
        (ActivityView::Plugins, "插件扩展", LeIcon::Blocks),
        (ActivityView::Symbols, "当前文件符号", LeIcon::Braces),
        (ActivityView::Mcp, "MCP 服务与权限", LeIcon::PlugZap),
    ];

    div()
        .w(px(44.))
        .h_full()
        .py_2()
        .flex()
        .flex_col()
        .items_center()
        .justify_between()
        .border_r_1()
        .border_color(color(p.border))
        .bg(color(p.bg_surface))
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_1()
                .children(items.iter().map(|&(view, _label, icon)| {
                    let is_active = app.sidebar_open && app.active_view == view;
                    div()
                        .id(SharedString::from(format!("actbar-{view:?}")))
                        .cursor_pointer()
                        .relative()
                        .w(px(36.))
                        .h(px(36.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.))
                        .when(is_active, |el| el.bg(color(p.accent_soft)))
                        .hover(|s| s.bg(color(p.bg_hover)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.sidebar_open && this.active_view == view {
                                this.sidebar_open = false;
                            } else {
                                this.active_view = view;
                                this.sidebar_open = true;
                            }
                            cx.notify();
                        }))
                        .child(render_icon(
                            icon,
                            18.,
                            if is_active { p.accent } else { p.text_muted },
                        ))
                        .when(view == ActivityView::Git && changed_count > 0, |el| {
                            el.child(
                                div()
                                    .absolute()
                                    .bottom(px(3.))
                                    .right(px(3.))
                                    .px_1()
                                    .rounded(px(3.))
                                    .bg(color(p.accent))
                                    .text_color(color(p.accent_fg))
                                    .font_family(crate::fonts::mono())
                                    .text_size(px(9.))
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .child(changed_count.to_string()),
                            )
                        })
                })),
        )
        .child(
            div()
                .id("actbar-settings")
                .cursor_pointer()
                .w(px(36.))
                .h(px(36.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .hover(|s| s.bg(color(p.bg_hover)))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.open_document(SETTINGS_DOC_ID, None, None);
                    cx.notify();
                }))
                .child(render_icon(LeIcon::Settings, 18., p.text_muted)),
        )
}
