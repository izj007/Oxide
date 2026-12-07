use crate::app::OxideApp;
use crate::icons::{LeIcon, render_icon};
use crate::theme_ext::color;
use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled, div, px,
};
use oxide_ai_mcp::{AI_PROVIDERS, CONTEXT_MODES, ChatRole, ProposedEditStatus};
use oxide_core::{DiffLineKind, compute_line_diff};

pub fn render_ai_panel(app: &OxideApp, cx: &mut Context<OxideApp>) -> impl IntoElement {
    let p = app.palette();

    div()
        .w(px(360.))
        .h_full()
        .flex()
        .flex_col()
        .border_l_1()
        .border_color(color(p.border))
        .bg(color(p.bg_surface))
        // Header
        .child(
            div()
                .h(px(36.))
                .px_3()
                .flex()
                .items_center()
                .justify_between()
                .border_b_1()
                .border_color(color(p.border))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(render_icon(LeIcon::Sparkles, 14., p.accent))
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(color(p.text_primary))
                                .child("AI Native Engine"),
                        )
                        .child(
                            div()
                                .px(px(6.))
                                .py(px(1.))
                                .rounded(px(4.))
                                .bg(color(p.bg_elevated))
                                .font_family(crate::fonts::mono())
                                .text_size(px(10.))
                                .text_color(color(p.text_secondary))
                                .child(app.agent_state.label()),
                        ),
                )
                .child(
                    div()
                        .id("close-ai-panel")
                        .cursor_pointer()
                        .p_1()
                        .rounded(px(4.))
                        .hover(|s| s.bg(color(p.bg_hover)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.ai_panel_open = false;
                            cx.notify();
                        }))
                        .child(render_icon(LeIcon::X, 14., p.text_muted)),
                ),
        )
        // Model & Context Controls
        .child(
            div()
                .p(px(10.))
                .border_b_1()
                .border_color(color(p.border))
                .bg(color(p.bg_elevated))
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .id("cycle-ai-provider")
                        .cursor_pointer()
                        .px_2()
                        .py_1()
                        .rounded(px(4.))
                        .border_1()
                        .border_color(color(p.border))
                        .bg(color(p.bg_surface))
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(11.5))
                        .text_color(color(p.text_primary))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.ai_provider_idx = (this.ai_provider_idx + 1) % AI_PROVIDERS.len();
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(render_icon(LeIcon::Bot, 13., p.accent))
                                .child(AI_PROVIDERS[app.ai_provider_idx]),
                        )
                        .child(render_icon(LeIcon::ChevronDown, 12., p.text_muted)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_1()
                        .child(
                            div()
                                .flex()
                                .gap_1()
                                .children(CONTEXT_MODES.iter().enumerate().map(|(i, label)| {
                                    let active = app.ai_context_idx == i;
                                    div()
                                        .id(SharedString::from(format!("ai-ctx-{i}")))
                                        .cursor_pointer()
                                        .px(px(6.))
                                        .py(px(2.))
                                        .rounded(px(4.))
                                        .text_size(px(10.5))
                                        .when(active, |el| {
                                            el.bg(color(p.accent_soft)).text_color(color(p.accent))
                                        })
                                        .when(!active, |el| el.text_color(color(p.text_muted)))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.ai_context_idx = i;
                                            cx.notify();
                                        }))
                                        .child(*label)
                                })),
                        )
                        .child(
                            div()
                                .id("ai-agent-toggle")
                                .cursor_pointer()
                                .px(px(6.))
                                .py(px(2.))
                                .rounded(px(4.))
                                .text_size(px(10.5))
                                .bg(if app.ai_agent_mode {
                                    color(p.accent_soft)
                                } else {
                                    color(p.bg_surface)
                                })
                                .text_color(if app.ai_agent_mode {
                                    color(p.accent)
                                } else {
                                    color(p.text_muted)
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.ai_agent_mode = !this.ai_agent_mode;
                                    cx.notify();
                                }))
                                .child(if app.ai_agent_mode {
                                    "Agent: ON"
                                } else {
                                    "Chat Only"
                                }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(10.5))
                        .text_color(color(p.text_muted))
                        .child(render_icon(LeIcon::ShieldCheck, 12., p.success))
                        .child("默认跳过 .env/.ssh · 所有写入需 ProposedEdit Diff 审批"),
                ),
        )
        // Messages Stream
        .child(
            div()
                .id("ai-messages-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&app.ai_scroll)
                .p_3()
                .flex()
                .flex_col()
                .gap_3()
                .children(app.ai_messages.iter().map(|msg| {
                    let is_user = msg.role == ChatRole::User;
                    let msg_id = msg.id.clone();
                    div()
                        .p(px(10.))
                        .rounded(px(6.))
                        .border_1()
                        .border_color(color(p.border))
                        .bg(if is_user {
                            color(p.bg_elevated)
                        } else {
                            color(p.bg_editor)
                        })
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_size(px(10.5))
                                .text_color(color(p.text_muted))
                                .child(if is_user {
                                    "你".to_string()
                                } else {
                                    msg.provider
                                        .clone()
                                        .unwrap_or_else(|| "AI Assistant".into())
                                })
                                .child(msg.timestamp.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(color(p.text_primary))
                                .child(msg.content.clone()),
                        )
                        .when_some(msg.proposed_edit.as_ref(), |el, edit| {
                            let diff_lines =
                                compute_line_diff(&edit.before_snippet, &edit.after_snippet);
                            let mid_accept = msg_id.clone();
                            let mid_reject = msg_id.clone();
                            el.child(
                                div()
                                    .mt_1()
                                    .rounded(px(6.))
                                    .border_1()
                                    .border_color(color(p.border_strong))
                                    .bg(color(p.bg_surface))
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .px_2()
                                            .py_1()
                                            .border_b_1()
                                            .border_color(color(p.border))
                                            .bg(color(p.bg_elevated))
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .text_size(px(11.))
                                            .child(
                                                div()
                                                    .font_family(crate::fonts::mono())
                                                    .text_color(color(p.text_primary))
                                                    .child(edit.file_path.clone()),
                                            )
                                            .child(
                                                div()
                                                    .text_color(color(p.text_muted))
                                                    .child(format!("v{}", edit.base_version)),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .p_2()
                                            .font_family(crate::fonts::mono())
                                            .text_size(px(11.))
                                            .children(diff_lines.into_iter().map(|dl| {
                                                let (bg, fg, prefix) = match dl.kind {
                                                    DiffLineKind::Add => {
                                                        (p.diff_add_bg, p.success, "+ ")
                                                    }
                                                    DiffLineKind::Del => {
                                                        (p.diff_del_bg, p.danger, "- ")
                                                    }
                                                    DiffLineKind::Context => {
                                                        (p.bg_surface, p.text_secondary, "  ")
                                                    }
                                                };
                                                div()
                                                    .px_1()
                                                    .bg(color(bg))
                                                    .text_color(color(fg))
                                                    .child(format!("{prefix}{}", dl.text))
                                            })),
                                    )
                                    .child(
                                        div()
                                            .px_2()
                                            .py(px(6.))
                                            .border_t_1()
                                            .border_color(color(p.border))
                                            .flex()
                                            .items_center()
                                            .justify_end()
                                            .gap_2()
                                            .when(
                                                edit.status == ProposedEditStatus::Pending,
                                                |btns| {
                                                    btns.child(
                                                        div()
                                                            .id(SharedString::from(format!(
                                                                "ai-rej-{mid_reject}"
                                                            )))
                                                            .cursor_pointer()
                                                            .px_2()
                                                            .py(px(3.))
                                                            .rounded(px(4.))
                                                            .border_1()
                                                            .border_color(color(p.border_strong))
                                                            .text_size(px(11.))
                                                            .text_color(color(p.text_secondary))
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    this.reject_ai_edit(
                                                                        &mid_reject,
                                                                    );
                                                                    cx.notify();
                                                                },
                                                            ))
                                                            .child("拒绝"),
                                                    )
                                                    .child(
                                                        div()
                                                            .id(SharedString::from(format!(
                                                                "ai-acc-{mid_accept}"
                                                            )))
                                                            .cursor_pointer()
                                                            .px_2()
                                                            .py(px(3.))
                                                            .rounded(px(4.))
                                                            .bg(color(p.accent))
                                                            .text_color(color(p.accent_fg))
                                                            .text_size(px(11.))
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    this.approve_ai_edit(
                                                                        &mid_accept,
                                                                    );
                                                                    cx.notify();
                                                                },
                                                            ))
                                                            .child("批准并写入缓冲区"),
                                                    )
                                                },
                                            )
                                            .when(
                                                edit.status == ProposedEditStatus::Applied,
                                                |btns| {
                                                    btns.child(
                                                        div()
                                                            .text_size(px(11.))
                                                            .text_color(color(p.success))
                                                            .child("已批准并应用"),
                                                    )
                                                },
                                            )
                                            .when(
                                                edit.status == ProposedEditStatus::Rejected,
                                                |btns| {
                                                    btns.child(
                                                        div()
                                                            .text_size(px(11.))
                                                            .text_color(color(p.text_muted))
                                                            .child("已拒绝"),
                                                    )
                                                },
                                            ),
                                    ),
                            )
                        })
                })),
        )
        // Quick Prompts & Input
        .child(
            div()
                .p(px(10.))
                .border_t_1()
                .border_color(color(p.border))
                .bg(color(p.bg_elevated))
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .gap_1()
                        .child(
                            div()
                                .id("ai-quick-explain")
                                .cursor_pointer()
                                .px_2()
                                .py(px(3.))
                                .rounded(px(4.))
                                .border_1()
                                .border_color(color(p.border))
                                .bg(color(p.bg_surface))
                                .text_size(px(11.))
                                .text_color(color(p.text_secondary))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.send_ai_prompt(Some("请解释当前文件核心结构"), cx);
                                    cx.notify();
                                }))
                                .child("解释代码"),
                        )
                        .child(
                            div()
                                .id("ai-quick-diff")
                                .cursor_pointer()
                                .px_2()
                                .py(px(3.))
                                .rounded(px(4.))
                                .border_1()
                                .border_color(color(p.border))
                                .bg(color(p.bg_surface))
                                .text_size(px(11.))
                                .text_color(color(p.text_secondary))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.send_ai_prompt(Some("为当前文件生成重构 Diff 建议"), cx);
                                    cx.notify();
                                }))
                                .child("重构 Diff"),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().flex_1().child(Input::new(&app.ai_input)))
                        .child(
                            div()
                                .id("ai-send-btn")
                                .cursor_pointer()
                                .px_2()
                                .py(px(6.))
                                .rounded(px(4.))
                                .bg(color(p.accent))
                                .text_color(color(p.accent_fg))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.send_ai_prompt(None, cx);
                                    this.ai_input
                                        .update(cx, |s, cx| s.set_value("", window, cx));
                                    cx.notify();
                                }))
                                .child(render_icon(LeIcon::Send, 14., p.accent_fg)),
                        ),
                ),
        )
}
