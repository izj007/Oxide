use crate::app::{OxideApp, StatusMenuKind};
use crate::icons::{LeIcon, render_icon};
use crate::theme_ext::color;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled, div, px,
};
use oxide_ai_mcp::DiagnosticSeverity;
use oxide_core::{BottomPanelTab, FileEncoding, LanguageId, LineEnding};

pub fn render_status_bar(app: &OxideApp, cx: &mut Context<OxideApp>) -> impl IntoElement {
    let p = app.palette();
    let pane = app.active_pane();
    let active_doc = app.active_doc();

    let error_count = app
        .diagnostics
        .iter()
        .filter(|d| d.severity == DiagnosticSeverity::Error)
        .count();
    let warn_count = app
        .diagnostics
        .iter()
        .filter(|d| d.severity == DiagnosticSeverity::Warning)
        .count();

    div()
        .h(px(28.))
        .w_full()
        .px_3()
        .flex()
        .items_center()
        .justify_between()
        .border_t_1()
        .border_color(color(p.border))
        .bg(color(p.bg_surface))
        .text_size(px(11.))
        .text_color(color(p.text_secondary))
        .relative()
        // Left: Git Branch, Diagnostics, Terminal, Lazy LSP
        .child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .id("status-branch")
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap_1()
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .hover(|s| s.bg(color(p.bg_hover)))
                        .text_color(color(p.text_primary))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.bottom_tab = BottomPanelTab::Terminal;
                            this.bottom_panel_open = true;
                            this.terminal_active = true;
                            cx.notify();
                        }))
                        .child(render_icon(LeIcon::GitBranch, 12., p.accent))
                        .child(div().font_family(crate::fonts::mono()).child(app.branch.clone())),
                )
                .child(
                    div()
                        .id("status-problems")
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap_1()
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .hover(|s| s.bg(color(p.bg_hover)))
                        .font_family(crate::fonts::mono())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.bottom_tab = BottomPanelTab::Problems;
                            this.bottom_panel_open = true;
                            this.terminal_active = false;
                            cx.notify();
                        }))
                        .child(render_icon(
                            LeIcon::AlertTriangle,
                            12.,
                            if error_count > 0 {
                                p.danger
                            } else if warn_count > 0 {
                                p.warning
                            } else {
                                p.text_muted
                            },
                        ))
                        .child(format!("{error_count} 错误 · {warn_count} 警告")),
                )
                .child(
                    div()
                        .id("status-terminal")
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap_1()
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .hover(|s| s.bg(color(p.bg_hover)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let opening = !this.bottom_panel_open || this.bottom_tab != BottomPanelTab::Terminal;
                            this.bottom_tab = BottomPanelTab::Terminal;
                            this.bottom_panel_open = opening;
                            this.terminal_active = opening;
                            cx.notify();
                        }))
                        .child(render_icon(LeIcon::Terminal, 12., p.text_secondary))
                        .child("终端"),
                )
                .child(
                    div()
                        .id("status-lsp")
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap_1()
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .hover(|s| s.bg(color(p.bg_hover)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            // 真启动/停止：启动失败会在输出面板里写原因
                            if this.lsp_started {
                                this.stop_lsp(cx);
                            } else {
                                this.start_lsp(cx);
                            }
                            cx.notify();
                        }))
                        .child(render_icon(
                            LeIcon::Cpu,
                            12.,
                            if app.lsp_started { p.success } else { p.text_muted },
                        ))
                        .child(if app.lsp_started { "LSP: 运行中" } else { "LSP: 按需待机" }),
                )
                // 插件 / 命令的一次性提示：4 秒后自行消失，不占底部面板
                .when_some(app.status_message.clone(), |el, (msg, _)| {
                    el.child(
                        div()
                            .id("status-message")
                            .flex()
                            .items_center()
                            .gap_1()
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(4.))
                            .bg(color(p.accent_soft))
                            .text_color(color(p.accent))
                            .child(render_icon(LeIcon::Sparkles, 12., p.accent))
                            .child(msg),
                    )
                }),
        )
        // Right: Cursor, Tab Size, Encoding, EOL, Language, Theme
        .child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .when_some(active_doc, |el, doc| {
                    let doc_id = doc.id.clone();
                    let enc_dirty = doc.saved_encoding.is_some_and(|s| s != doc.encoding);
                    let enc_label = format!(
                        "{}{}",
                        doc.encoding.label(),
                        if enc_dirty { " *" } else { "" }
                    );
                    let cursor_text = if pane.selection_count > 0 {
                        format!(
                            "行 {}, 列 {} ({} 已选)",
                            pane.cursor_line, pane.cursor_col, pane.selection_count
                        )
                    } else {
                        format!("行 {}, 列 {}", pane.cursor_line, pane.cursor_col)
                    };
                    let doc_id_enc = doc_id.clone();
                    let doc_id_eol = doc_id.clone();
                    let doc_id_lang = doc_id.clone();

                    el.child(
                        div()
                            .id("status-cursor")
                            .cursor_pointer()
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(4.))
                            .font_family(crate::fonts::mono())
                            .hover(|s| s.bg(color(p.bg_hover)))
                            // 点行列数字直接开行定位（Ctrl+G 的等价入口）
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.execute_command("search.goto_line", window, cx);
                                cx.notify();
                            }))
                            .child(cursor_text),
                    )
                    .child(
                        div()
                            .px(px(6.))
                            .py(px(2.))
                            .font_family(crate::fonts::mono())
                            .child(format!("空格: {}", app.settings.tab_size)),
                    )
                    // Encoding Picker Popover
                    .child(
                        div()
                            .relative()
                            .child(
                                div()
                                    .id("status-encoding-btn")
                                    .cursor_pointer()
                                    .px(px(6.))
                                    .py(px(2.))
                                    .rounded(px(4.))
                                    .font_family(crate::fonts::mono())
                                    .hover(|s| s.bg(color(p.bg_hover)).text_color(color(p.text_primary)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.open_status_menu = if this.open_status_menu == Some(StatusMenuKind::Encoding) {
                                            None
                                        } else {
                                            Some(StatusMenuKind::Encoding)
                                        };
                                        cx.notify();
                                    }))
                                    .child(enc_label),
                            )
                            .when(app.open_status_menu == Some(StatusMenuKind::Encoding), |pop| {
                                pop.child(
                                    div()
                                        .absolute()
                                        .right_0()
                                        .bottom(px(26.))
                                        .w(px(256.))
                                        .rounded(px(6.))
                                        .border_1()
                                        .border_color(color(p.border_strong))
                                        .bg(color(p.bg_surface))
                                        .shadow_lg()
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .p(px(6.))
                                                .border_b_1()
                                                .border_color(color(p.border))
                                                .bg(color(p.bg_elevated))
                                                .flex()
                                                .gap_1()
                                                .child(
                                                    div()
                                                        .id("status-enc-mode-convert")
                                                        .cursor_pointer()
                                                        .flex_1()
                                                        .py_1()
                                                        .rounded(px(4.))
                                                        .flex()
                                                        .justify_center()
                                                        .text_size(px(11.))
                                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                                        .when(!app.status_encoding_mode_reopen, |b| {
                                                            b.bg(color(p.accent)).text_color(color(p.accent_fg))
                                                        })
                                                        .when(app.status_encoding_mode_reopen, |b| {
                                                            b.text_color(color(p.text_secondary))
                                                        })
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.status_encoding_mode_reopen = false;
                                                            cx.notify();
                                                        }))
                                                        .child("转换编码"),
                                                )
                                                .child(
                                                    div()
                                                        .id("status-enc-mode-reopen")
                                                        .cursor_pointer()
                                                        .flex_1()
                                                        .py_1()
                                                        .rounded(px(4.))
                                                        .flex()
                                                        .justify_center()
                                                        .text_size(px(11.))
                                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                                        .when(app.status_encoding_mode_reopen, |b| {
                                                            b.bg(color(p.accent)).text_color(color(p.accent_fg))
                                                        })
                                                        .when(!app.status_encoding_mode_reopen, |b| {
                                                            b.text_color(color(p.text_secondary))
                                                        })
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.status_encoding_mode_reopen = true;
                                                            cx.notify();
                                                        }))
                                                        .child("重新打开"),
                                                ),
                                        )
                                        .child(div().py_1().children(FileEncoding::ALL.iter().map(|&enc| {
                                            let is_cur = doc.encoding == enc;
                                            let did = doc_id_enc.clone();
                                            div()
                                                .id(SharedString::from(format!("st-enc-{}", enc.label())))
                                                .cursor_pointer()
                                                .px_3()
                                                .py(px(6.))
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .gap_2()
                                                .hover(|s| s.bg(color(p.accent_soft)))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    let reopen = this.status_encoding_mode_reopen;
                                                    this.change_doc_encoding(&did, enc, reopen);
                                                    this.open_status_menu = None;
                                                    cx.notify();
                                                }))
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_col()
                                                        .child(
                                                            div()
                                                                .font_family(crate::fonts::mono())
                                                                .text_size(px(12.))
                                                                .text_color(if is_cur { color(p.accent) } else { color(p.text_primary) })
                                                                .child(enc.label()),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_size(px(10.))
                                                                .text_color(color(p.text_muted))
                                                                .child(enc.hint()),
                                                        ),
                                                )
                                                .when(is_cur, |el| el.child(render_icon(LeIcon::Check, 14., p.accent)))
                                        }))),
                                )
                            }),
                    )
                    // EOL Picker Popover
                    .child(
                        div()
                            .relative()
                            .child(
                                div()
                                    .id("status-eol-btn")
                                    .cursor_pointer()
                                    .px(px(6.))
                                    .py(px(2.))
                                    .rounded(px(4.))
                                    .font_family(crate::fonts::mono())
                                    .hover(|s| s.bg(color(p.bg_hover)).text_color(color(p.text_primary)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.open_status_menu = if this.open_status_menu == Some(StatusMenuKind::Eol) {
                                            None
                                        } else {
                                            Some(StatusMenuKind::Eol)
                                        };
                                        cx.notify();
                                    }))
                                    .child(doc.line_ending.label()),
                            )
                            .when(app.open_status_menu == Some(StatusMenuKind::Eol), |pop| {
                                pop.child(
                                    div()
                                        .absolute()
                                        .right_0()
                                        .bottom(px(26.))
                                        .w(px(112.))
                                        .py_1()
                                        .rounded(px(6.))
                                        .border_1()
                                        .border_color(color(p.border_strong))
                                        .bg(color(p.bg_surface))
                                        .shadow_lg()
                                        .children([LineEnding::Lf, LineEnding::Crlf, LineEnding::Cr].iter().map(|&eol| {
                                            let is_cur = doc.line_ending == eol;
                                            let did = doc_id_eol.clone();
                                            div()
                                                .id(SharedString::from(format!("st-eol-{}", eol.label())))
                                                .cursor_pointer()
                                                .px_3()
                                                .py_1()
                                                .font_family(crate::fonts::mono())
                                                .text_size(px(12.))
                                                .text_color(if is_cur { color(p.accent) } else { color(p.text_primary) })
                                                .hover(|s| s.bg(color(p.accent_soft)))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    if let Some(d) = this.doc_by_id_mut(&did) {
                                                        d.line_ending = eol;
                                                        let name = d.name.clone();
                                                        this.append_log(format!("[filesystem] {name} 换行符切换为 {}", eol.label()));
                                                    }
                                                    this.open_status_menu = None;
                                                    cx.notify();
                                                }))
                                                .child(eol.label())
                                        })),
                                )
                            }),
                    )
                    // Language Picker Popover
                    .child(
                        div()
                            .relative()
                            .child(
                                div()
                                    .id("status-lang-btn")
                                    .cursor_pointer()
                                    .px(px(6.))
                                    .py(px(2.))
                                    .rounded(px(4.))
                                    .text_color(color(p.text_primary))
                                    .hover(|s| s.bg(color(p.bg_hover)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.open_status_menu = if this.open_status_menu == Some(StatusMenuKind::Language) {
                                            None
                                        } else {
                                            Some(StatusMenuKind::Language)
                                        };
                                        cx.notify();
                                    }))
                                    .child(doc.language.label()),
                            )
                            .when(app.open_status_menu == Some(StatusMenuKind::Language), |pop| {
                                let langs = [
                                    LanguageId::Markdown,
                                    LanguageId::Rust,
                                    LanguageId::Typescript,
                                    LanguageId::Json,
                                    LanguageId::Toml,
                                    LanguageId::Plaintext,
                                ];
                                pop.child(
                                    div()
                                        .absolute()
                                        .right_0()
                                        .bottom(px(26.))
                                        .w(px(164.))
                                        .py_1()
                                        .rounded(px(6.))
                                        .border_1()
                                        .border_color(color(p.border_strong))
                                        .bg(color(p.bg_surface))
                                        .shadow_lg()
                                        .children(langs.iter().map(|&lang| {
                                            let is_cur = doc.language == lang;
                                            let did = doc_id_lang.clone();
                                            div()
                                                .id(SharedString::from(format!("st-lang-{lang:?}")))
                                                .cursor_pointer()
                                                .px_3()
                                                .py_1()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .text_size(px(12.))
                                                .text_color(if is_cur { color(p.accent) } else { color(p.text_primary) })
                                                .hover(|s| s.bg(color(p.accent_soft)))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    if let Some(d) = this.doc_by_id_mut(&did) {
                                                        d.language = lang;
                                                        let name = d.name.clone();
                                                        this.append_log(format!("[editor] {name} 语言模式切换为 {}", lang.label()));
                                                    }
                                                    this.open_status_menu = None;
                                                    cx.notify();
                                                }))
                                                .child(lang.label())
                                                .when(is_cur, |el| el.child(render_icon(LeIcon::Check, 12., p.accent)))
                                        })),
                                )
                            }),
                    )
                })
                .child(
                    div()
                        .id("status-theme-btn")
                        .cursor_pointer()
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .hover(|s| s.bg(color(p.bg_hover)))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.cycle_theme(window, cx);
                        }))
                        .child(app.settings.theme.label()),
                ),
        )
}
