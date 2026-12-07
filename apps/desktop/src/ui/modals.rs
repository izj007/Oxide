use crate::app::OxideApp;
use crate::icons::{LeIcon, render_icon};
use crate::theme_ext::color;
use gpui_kit::component::input::Input;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled, div, px, rgba,
};
use oxide_core::{DiffLineKind, FileEncoding, compute_line_diff};
use oxide_fs::estimate_encoded_byte_length;

pub fn render_active_modals(app: &OxideApp, cx: &mut Context<OxideApp>) -> Vec<AnyElement> {
    let p = app.palette();
    let mut overlays = Vec::new();

    // 1. Command Palette (Ctrl+K)
    if app.palette_open {
        let q = app.palette_input.read(cx).value().to_string();
        let trimmed = q.trim();
        let cmd_mode = trimmed.starts_with('>');
        let cmd_query = trimmed.strip_prefix('>').unwrap_or(trimmed).trim();
        // 内置命令 + 插件命令：都走 `OxideApp::palette_commands`，
        // 面板渲染与"回车执行第一项"共用同一份行表，顺序不会错位。
        let commands = app.palette_commands(cmd_query);
        let cmd_total = commands.len();
        // 与"回车执行"共用同一份过滤（`OxideApp::palette_documents`），
        // 否则会出现"看到的是第一条、执行的是第二条"。
        let matching_docs = app.palette_documents(trimmed, cmd_mode);

        overlays.push(
            div()
                .id("modal-palette-backdrop")
                .absolute()
                .inset_0()
                .bg(rgba(0x00000088))
                .flex()
                .items_start()
                .justify_center()
                .pt(px(64.))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.palette_open = false;
                    cx.notify();
                }))
                .child(
                    div()
                        .id("modal-palette-card")
                        .w(px(600.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(color(p.border_strong))
                        .bg(color(p.bg_surface))
                        .shadow_xl()
                        .overflow_hidden()
                        .on_click(|_, _, _| {})
                        .child(
                            div()
                                .p_3()
                                .border_b_1()
                                .border_color(color(p.border))
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(render_icon(LeIcon::Command, 16., p.accent))
                                .child(div().flex_1().child(Input::new(&app.palette_input)))
                                .child(
                                    div()
                                        .id("close-palette")
                                        .cursor_pointer()
                                        .p_1()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.palette_open = false;
                                            cx.notify();
                                        }))
                                        .child(render_icon(LeIcon::X, 14., p.text_muted)),
                                ),
                        )
                        .child(
                            div()
                                .id("palette-list-scroll")
                                .max_h(px(360.))
                                .overflow_y_scroll()
                                .track_scroll(&app.modal_scroll)
                                .p_2()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .children(matching_docs.into_iter().map(|d| {
                                    let did = d.id.clone();
                                    div()
                                        .id(SharedString::from(format!("pal-doc-{}", d.id)))
                                        .cursor_pointer()
                                        .px_3()
                                        .py(px(6.))
                                        .rounded(px(4.))
                                        .hover(|s| s.bg(color(p.accent_soft)))
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.open_document(&did, None, None);
                                            this.palette_open = false;
                                            cx.notify();
                                        }))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_2()
                                                .child(render_icon(
                                                    LeIcon::FileCode2,
                                                    14.,
                                                    p.accent,
                                                ))
                                                .child(d.name),
                                        )
                                        .child(
                                            div()
                                                .font_family(crate::fonts::mono())
                                                .text_size(px(11.))
                                                .text_color(color(p.text_muted))
                                                .child(d.path),
                                        )
                                }))
                                .children(commands.into_iter().take(18).map(|cmd| {
                                    let cid = cmd.id.clone();
                                    div()
                                        .id(SharedString::from(format!("pal-cmd-{cid}")))
                                        .cursor_pointer()
                                        .px_3()
                                        .py(px(6.))
                                        .rounded(px(4.))
                                        .hover(|s| s.bg(color(p.accent_soft)))
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.palette_open = false;
                                            this.run_palette_entry(&cid, window, cx);
                                        }))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_2()
                                                .child(
                                                    div()
                                                        .text_size(px(10.5))
                                                        .px(px(5.))
                                                        .py(px(1.))
                                                        .rounded(px(3.))
                                                        .bg(color(p.bg_elevated))
                                                        .text_color(color(p.text_muted))
                                                        .child(cmd.category.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(12.))
                                                        .text_color(color(p.text_primary))
                                                        .child(cmd.title),
                                                ),
                                        )
                                        .when_some(cmd.shortcut.clone(), |el, sc| {
                                            el.child(
                                                div()
                                                    .font_family(crate::fonts::mono())
                                                    .text_size(px(11.))
                                                    .text_color(color(p.text_muted))
                                                    .child(sc),
                                            )
                                        })
                                })),
                        )
                        // 键盘用法与命中数量：屏幕小的时候 18 条装不下，得让用户知道还有多少
                        .child(
                            div()
                                .px_3()
                                .py(px(5.))
                                .border_t_1()
                                .border_color(color(p.border))
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_size(px(10.5))
                                .text_color(color(p.text_muted))
                                .child("Enter 执行第一项 · Esc 关闭 · 输入 > 只看命令")
                                .child(format!("命中 {cmd_total} 条（含插件命令）")),
                        ),
                )
                .into_any_element(),
        );
    }

    // 2. Encoding Picker & Converter Modal
    if app.encoding_modal_open {
        let active_doc = app.active_doc().cloned();
        overlays.push(
            div()
                .id("modal-encoding-backdrop")
                .absolute()
                .inset_0()
                .bg(rgba(0x0000008c))
                .flex()
                .items_center()
                .justify_center()
                .p_4()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.encoding_modal_open = false;
                    cx.notify();
                }))
                .child(
                    div()
                        .id("modal-encoding-card")
                        .w(px(512.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(color(p.border_strong))
                        .bg(color(p.bg_surface))
                        .shadow_xl()
                        .overflow_hidden()
                        .on_click(|_, _, _| {})
                        .child(
                            div()
                                .px_4()
                                .py_3()
                                .border_b_1()
                                .border_color(color(p.border))
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(render_icon(LeIcon::FileCode2, 16., p.accent))
                                        .child(
                                            div()
                                                .text_size(px(14.))
                                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                                .child("文件编码管理"),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("close-enc-modal")
                                        .cursor_pointer()
                                        .p_1()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.encoding_modal_open = false;
                                            cx.notify();
                                        }))
                                        .child(render_icon(LeIcon::X, 14., p.text_muted)),
                                ),
                        )
                        .when_some(active_doc, |el, doc| {
                            let cur_bytes =
                                estimate_encoded_byte_length(&doc.content, doc.encoding);
                            el.child(
                                div()
                                    .px_4()
                                    .py_3()
                                    .border_b_1()
                                    .border_color(color(p.border))
                                    .bg(color(p.bg_elevated))
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .font_family(crate::fonts::mono())
                                            .text_size(px(11.5))
                                            .child(doc.path.clone())
                                            .child(format!(
                                                "当前: {} · {cur_bytes} B",
                                                doc.encoding.label()
                                            )),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .id("enc-modal-convert")
                                                    .cursor_pointer()
                                                    .flex_1()
                                                    .py(px(6.))
                                                    .rounded(px(4.))
                                                    .border_1()
                                                    .border_color(
                                                        if !app.modal_encoding_mode_reopen {
                                                            color(p.accent)
                                                        } else {
                                                            color(p.border)
                                                        },
                                                    )
                                                    .bg(if !app.modal_encoding_mode_reopen {
                                                        color(p.accent_soft)
                                                    } else {
                                                        color(p.bg_surface)
                                                    })
                                                    .flex()
                                                    .justify_center()
                                                    .text_size(px(12.))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.modal_encoding_mode_reopen = false;
                                                        cx.notify();
                                                    }))
                                                    .child("转换为目标编码"),
                                            )
                                            .child(
                                                div()
                                                    .id("enc-modal-reopen")
                                                    .cursor_pointer()
                                                    .flex_1()
                                                    .py(px(6.))
                                                    .rounded(px(4.))
                                                    .border_1()
                                                    .border_color(
                                                        if app.modal_encoding_mode_reopen {
                                                            color(p.accent)
                                                        } else {
                                                            color(p.border)
                                                        },
                                                    )
                                                    .bg(if app.modal_encoding_mode_reopen {
                                                        color(p.accent_soft)
                                                    } else {
                                                        color(p.bg_surface)
                                                    })
                                                    .flex()
                                                    .justify_center()
                                                    .text_size(px(12.))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.modal_encoding_mode_reopen = true;
                                                        cx.notify();
                                                    }))
                                                    .child("按指定编码重新打开"),
                                            ),
                                    ),
                            )
                            .child(
                                div().max_h(px(300.)).overflow_y_scrollbar().children(
                                    FileEncoding::ALL.iter().map(|&enc| {
                                        let is_cur = doc.encoding == enc;
                                        let bytes = estimate_encoded_byte_length(&doc.content, enc);
                                        let did = doc.id.clone();
                                        div()
                                            .id(SharedString::from(format!(
                                                "enc-opt-{}",
                                                enc.label()
                                            )))
                                            .cursor_pointer()
                                            .px_4()
                                            .py_2()
                                            .border_b_1()
                                            .border_color(color(p.border))
                                            .when(is_cur, |d| d.bg(color(p.bg_elevated)))
                                            .hover(|s| s.bg(color(p.accent_soft)))
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let reopen = this.modal_encoding_mode_reopen;
                                                this.change_doc_encoding(&did, enc, reopen);
                                                this.encoding_modal_open = false;
                                                cx.notify();
                                            }))
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_2()
                                                    .child(
                                                        div()
                                                            .font_family(crate::fonts::mono())
                                                            .text_size(px(12.))
                                                            .font_weight(
                                                                gpui_kit::FontWeight::SEMIBOLD,
                                                            )
                                                            .child(enc.label()),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(11.))
                                                            .text_color(color(p.text_secondary))
                                                            .child(enc.hint()),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_2()
                                                    .font_family(crate::fonts::mono())
                                                    .text_size(px(11.))
                                                    .text_color(color(p.text_muted))
                                                    .child(format!("{bytes} B"))
                                                    .when(is_cur, |d| {
                                                        d.child(render_icon(
                                                            LeIcon::Check,
                                                            14.,
                                                            p.accent,
                                                        ))
                                                    }),
                                            )
                                    }),
                                ),
                            )
                        }),
                )
                .into_any_element(),
        );
    }

    // 2.5 打开文件（Ctrl+O）：输入路径回车即可，支持异步加载 4GB+ 大文件
    if app.open_path_open {
        let recents = app.recent_paths.clone();
        overlays.push(
            div()
                .id("modal-open-path-backdrop")
                .absolute()
                .inset_0()
                .bg(rgba(0x00000077))
                .flex()
                .items_start()
                .justify_center()
                .pt(px(80.))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.open_path_open = false;
                    cx.notify();
                }))
                .child(
                    div()
                        .id("modal-open-path-card")
                        .w(px(560.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(color(p.border_strong))
                        .bg(color(p.bg_surface))
                        .shadow_xl()
                        .overflow_hidden()
                        .on_click(|_, _, _| {})
                        .child(
                            div()
                                .px_3()
                                .py_2()
                                .border_b_1()
                                .border_color(color(p.border))
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .text_size(px(12.5))
                                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                        .child(render_icon(LeIcon::FolderOpen, 14., p.accent))
                                        .child("打开文件 (Open File)"),
                                )
                                .child(
                                    div()
                                        .id("close-open-path")
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.open_path_open = false;
                                            cx.notify();
                                        }))
                                        .child(render_icon(LeIcon::X, 14., p.text_muted)),
                                ),
                        )
                        .child(
                            div()
                                .p_3()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(div().flex_1().child(Input::new(&app.open_path_input)))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .child(
                                            div()
                                                .font_family(crate::fonts::mono())
                                                .text_size(px(10.5))
                                                .text_color(color(p.text_muted))
                                                .child(format!(
                                                    ">{} MB 走 mmap 只读虚拟化视图 · 其余读入内存可编辑 · 回车打开",
                                                    app.settings.large_file_threshold_mb
                                                )),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_2()
                                                .child(
                                                    div()
                                                        .id("open-folder-confirm")
                                                        .cursor_pointer()
                                                        .px_3()
                                                        .py(px(6.))
                                                        .rounded(px(4.))
                                                        .border_1()
                                                        .border_color(color(p.border_strong))
                                                        .bg(color(p.bg_elevated))
                                                        .text_color(color(p.text_primary))
                                                        .text_size(px(12.))
                                                        .hover(|s| s.bg(color(p.bg_hover)))
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            let path = this.open_path_input.read(cx).value().to_string();
                                                            this.open_path_open = false;
                                                            this.open_folder_async(path, cx);
                                                            cx.notify();
                                                        }))
                                                        .child("打开文件夹"),
                                                )
                                                .child(
                                                    div()
                                                        .id("open-path-confirm")
                                                        .cursor_pointer()
                                                        .px_3()
                                                        .py(px(6.))
                                                        .rounded(px(4.))
                                                        .bg(color(p.accent))
                                                        .text_color(color(p.accent_fg))
                                                        .text_size(px(12.))
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            let path = this.open_path_input.read(cx).value().to_string();
                                                            this.open_path_open = false;
                                                            this.open_file_async(path, cx);
                                                            cx.notify();
                                                        }))
                                                        .child("打开文件"),
                                                ),
                                        ),
                                )
                                .when(!recents.is_empty(), |el| {
                                    el.child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap_1()
                                            .pt_2()
                                            .border_t_1()
                                            .border_color(color(p.border))
                                            .child(
                                                div()
                                                    .text_size(px(10.5))
                                                    .text_color(color(p.text_muted))
                                                    .child("最近打开"),
                                            )
                                            .children(recents.into_iter().map(|path| {
                                                let p_click = path.clone();
                                                let p_text = path.clone();
                                                div()
                                                    .id(SharedString::from(format!("recent-{path}")))
                                                    .cursor_pointer()
                                                    .px_2()
                                                    .py(px(4.))
                                                    .rounded(px(4.))
                                                    .font_family(crate::fonts::mono())
                                                    .text_size(px(11.))
                                                    .text_color(color(p.text_secondary))
                                                    .hover(|s| s.bg(color(p.bg_hover)).text_color(color(p.text_primary)))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.open_path_open = false;
                                                        this.open_file_async(p_click.clone(), cx);
                                                        cx.notify();
                                                    }))
                                                    .child(p_text)
                                            })),
                                    )
                                }),
                        ),
                )
                .into_any_element(),
        );
    }

    // 3. Go To Line Modal (Ctrl+G)
    if app.goto_line_open {
        let cur = app.active_pane().cursor_line;
        let total = app.active_doc().map(|d| d.line_count()).unwrap_or(1);
        overlays.push(
            div()
                .id("modal-goto-backdrop")
                .absolute()
                .inset_0()
                .bg(rgba(0x00000077))
                .flex()
                .items_start()
                .justify_center()
                .pt(px(80.))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.goto_line_open = false;
                    cx.notify();
                }))
                .child(
                    div()
                        .id("modal-goto-card")
                        .w(px(360.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(color(p.border_strong))
                        .bg(color(p.bg_surface))
                        .shadow_xl()
                        .overflow_hidden()
                        .on_click(|_, _, _| {})
                        .child(
                            div()
                                .px_3()
                                .py_2()
                                .border_b_1()
                                .border_color(color(p.border))
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .text_size(px(12.5))
                                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                        .child(render_icon(LeIcon::Hash, 14., p.accent))
                                        .child("行定位 (Go to Line)"),
                                )
                                .child(
                                    div()
                                        .id("close-goto")
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.goto_line_open = false;
                                            cx.notify();
                                        }))
                                        .child(render_icon(LeIcon::X, 14., p.text_muted)),
                                ),
                        )
                        .child(
                            div()
                                .p_3()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .font_family(crate::fonts::mono())
                                        .text_size(px(11.))
                                        .text_color(color(p.text_muted))
                                        .child(format!("当前行: {cur}"))
                                        .child(format!("有效范围: 1 - {total}")),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(div().flex_1().child(Input::new(&app.goto_input)))
                                        .child(
                                            div()
                                                .id("goto-jump-btn")
                                                .cursor_pointer()
                                                .px_3()
                                                .py(px(6.))
                                                .rounded(px(4.))
                                                .bg(color(p.accent))
                                                .text_color(color(p.accent_fg))
                                                .text_size(px(12.))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    let raw = this
                                                        .goto_input
                                                        .read(cx)
                                                        .value()
                                                        .trim()
                                                        .to_string();
                                                    let target = raw
                                                        .parse::<usize>()
                                                        .unwrap_or(cur)
                                                        .clamp(1, total);
                                                    this.active_pane_mut().cursor_line = target;
                                                    this.active_pane_mut().cursor_col = 1;
                                                    this.goto_line_open = false;
                                                    cx.notify();
                                                }))
                                                .child("跳转"),
                                        ),
                                ),
                        ),
                )
                .into_any_element(),
        );
    }

    // 3.9 格式化选项面板（按内容识别，选择后立即格式化）
    if app.format_menu_open {
        use oxide_core::format::FormatKind;
        let detected = app.detected_format_kind();
        let detected_label = detected.label();
        overlays.push(
            div()
                .id("modal-format-backdrop")
                .absolute()
                .inset_0()
                .bg(rgba(0x00000080))
                .flex()
                .items_center()
                .justify_center()
                .p_4()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.format_menu_open = false;
                    cx.notify();
                }))
                .child(
                    div()
                        .id("modal-format-card")
                        .w(px(440.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(color(p.border_strong))
                        .bg(color(p.bg_surface))
                        .shadow_xl()
                        .p_4()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .on_click(|_, _, _| {})
                        .child(
                            div()
                                .text_size(px(14.))
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(color(p.text_primary))
                                .child("格式化当前内容"),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(color(p.text_muted))
                                .child(format!(
                                    "不依赖文件后缀：按内容识别为「{detected_label}」，也可以手动换一个格式化器。"
                                )),
                        )
                        .child(
                            div()
                                .id("format-auto-btn")
                                .cursor_pointer()
                                .px_3()
                                .py_2()
                                .rounded(px(6.))
                                .bg(color(p.accent))
                                .text_color(color(p.accent_fg))
                                .flex()
                                .items_center()
                                .justify_between()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.format_active_doc_as(FormatKind::Auto, cx);
                                }))
                                .child(div().text_size(px(12.5)).child("自动识别并格式化"))
                                .child(
                                    div()
                                        .font_family(crate::fonts::mono())
                                        .text_size(px(11.))
                                        .child(detected_label),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .children(FormatKind::ALL.into_iter().enumerate().map(|(idx, kind)| {
                                    let is_detected = kind == detected;
                                    div()
                                        .id(SharedString::from(format!("format-kind-{idx}")))
                                        .cursor_pointer()
                                        .px_3()
                                        .py(px(6.))
                                        .rounded(px(5.))
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .hover(|s| s.bg(color(p.accent_soft)))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.format_active_doc_as(kind, cx);
                                        }))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(1.))
                                                .child(
                                                    div()
                                                        .text_size(px(12.5))
                                                        .text_color(color(p.text_primary))
                                                        .child(kind.label()),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(10.5))
                                                        .text_color(color(p.text_muted))
                                                        .child(kind.hint()),
                                                ),
                                        )
                                        .when(is_detected, |el| {
                                            el.child(
                                                div()
                                                    .text_size(px(10.))
                                                    .text_color(color(p.accent))
                                                    .child("识别结果"),
                                            )
                                        })
                                })),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(color(p.text_muted))
                                .child("快捷键 Shift+Alt+F · Esc 关闭"),
                        ),
                )
                .into_any_element(),
        );
    }

    // 4. Document Summary Modal
    if app.summary_modal_open
        && let Some(doc) = app.active_doc()
    {
        let est = estimate_encoded_byte_length(&doc.content, doc.encoding);
        let summary = doc.summary(est);
        let stats = [
            ("总行数".to_string(), summary.lines.to_string()),
            ("非空行数".to_string(), summary.non_empty_lines.to_string()),
            ("词数 (Words)".to_string(), summary.words.to_string()),
            ("总字符数".to_string(), summary.chars.to_string()),
            (
                "非空白字符".to_string(),
                summary.non_space_chars.to_string(),
            ),
            (
                format!("字节大小 ({})", doc.encoding.label()),
                format!("{} B", summary.bytes),
            ),
        ];
        overlays.push(
            div()
                .id("modal-summary-backdrop")
                .absolute()
                .inset_0()
                .bg(rgba(0x00000080))
                .flex()
                .items_center()
                .justify_center()
                .p_4()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.summary_modal_open = false;
                    cx.notify();
                }))
                .child(
                    div()
                        .id("modal-summary-card")
                        .w(px(440.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(color(p.border_strong))
                        .bg(color(p.bg_surface))
                        .shadow_xl()
                        .p_4()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .on_click(|_, _, _| {})
                        .child(
                            div()
                                .text_size(px(14.))
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .child("文档统计摘要"),
                        )
                        .child(
                            div()
                                .font_family(crate::fonts::mono())
                                .text_size(px(11.))
                                .text_color(color(p.text_secondary))
                                .child(format!(
                                    "{} · {} · {}",
                                    doc.path,
                                    doc.encoding.label(),
                                    doc.line_ending.label()
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_2()
                                .children(stats.into_iter().map(|(label, val)| {
                                    div()
                                        .w(px(196.))
                                        .p_2()
                                        .rounded(px(6.))
                                        .border_1()
                                        .border_color(color(p.border))
                                        .bg(color(p.bg_elevated))
                                        .child(
                                            div()
                                                .text_size(px(11.))
                                                .text_color(color(p.text_muted))
                                                .child(label.to_string()),
                                        )
                                        .child(
                                            div()
                                                .mt_1()
                                                .font_family(crate::fonts::mono())
                                                .text_size(px(14.))
                                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                                .child(val),
                                        )
                                })),
                        )
                        .child(
                            div().flex().justify_end().child(
                                div()
                                    .id("close-summary-btn")
                                    .cursor_pointer()
                                    .px_3()
                                    .py(px(5.))
                                    .rounded(px(4.))
                                    .bg(color(p.accent))
                                    .text_color(color(p.accent_fg))
                                    .text_size(px(12.))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.summary_modal_open = false;
                                        cx.notify();
                                    }))
                                    .child("确定"),
                            ),
                        ),
                )
                .into_any_element(),
        );
    }

    // 5. MCP Approval Modal
    if let Some(req) = app.mcp_approval.clone() {
        let diff_lines = compute_line_diff(&req.before_snippet, &req.after_snippet);
        overlays.push(
            div()
                .id("modal-mcp-backdrop")
                .absolute()
                .inset_0()
                .bg(rgba(0x0000008c))
                .flex()
                .items_center()
                .justify_center()
                .p_4()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.mcp_approval = None;
                    cx.notify();
                }))
                .child(
                    div()
                        .id("modal-mcp-card")
                        .w(px(640.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(color(p.border_strong))
                        .bg(color(p.bg_surface))
                        .shadow_xl()
                        .overflow_hidden()
                        .on_click(|_, _, _| {})
                        .child(
                            div()
                                .px_4()
                                .py_3()
                                .border_b_1()
                                .border_color(color(p.border))
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(render_icon(LeIcon::ShieldAlert, 16., p.warning))
                                        .child(
                                            div()
                                                .text_size(px(14.))
                                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                                .child("MCP 工具执行请求 · 等待审批"),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(color(p.text_muted))
                                        .child(req.actor.clone()),
                                ),
                        )
                        .child(
                            div()
                                .p_4()
                                .flex()
                                .flex_col()
                                .gap_3()
                                .child(
                                    div()
                                        .p(px(10.))
                                        .rounded(px(6.))
                                        .border_1()
                                        .border_color(color(p.border))
                                        .bg(color(p.bg_elevated))
                                        .text_size(px(12.))
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .child(format!(
                                            "调用工具: {} · 目标文件: {}",
                                            req.tool, req.file_path
                                        ))
                                        .child(format!("操作影响: {}", req.summary)),
                                )
                                .child(
                                    div()
                                        .rounded(px(6.))
                                        .border_1()
                                        .border_color(color(p.border))
                                        .bg(color(p.bg_editor))
                                        .p(px(10.))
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
                                                    (p.bg_editor, p.text_secondary, "  ")
                                                }
                                            };
                                            div()
                                                .px_1()
                                                .bg(color(bg))
                                                .text_color(color(fg))
                                                .child(format!("{prefix}{}", dl.text))
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .px_4()
                                .py_3()
                                .border_t_1()
                                .border_color(color(p.border))
                                .bg(color(p.bg_elevated))
                                .flex()
                                .justify_end()
                                .gap_2()
                                .child(
                                    div()
                                        .id("mcp-reject-btn")
                                        .cursor_pointer()
                                        .px_3()
                                        .py(px(6.))
                                        .rounded(px(4.))
                                        .border_1()
                                        .border_color(color(p.border_strong))
                                        .text_size(px(12.))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.append_log("[mcp-server] 已拒绝外部 MCP 编辑请求");
                                            this.mcp_approval = None;
                                            cx.notify();
                                        }))
                                        .child("拒绝"),
                                )
                                .child(
                                    div()
                                        .id("mcp-approve-btn")
                                        .cursor_pointer()
                                        .px_3()
                                        .py(px(6.))
                                        .rounded(px(4.))
                                        .bg(color(p.accent))
                                        .text_color(color(p.accent_fg))
                                        .text_size(px(12.))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if let Some(new_content) = &req.proposed_new_content
                                                && let Some(doc) = this.doc_by_id_mut(&req.doc_id)
                                            {
                                                let _ = doc.apply_edit(new_content.clone());
                                            }
                                            this.open_document(&req.doc_id, None, None);
                                            this.append_log(format!(
                                                "[mcp-server] 已批准外部调用 {} -> {}",
                                                req.tool, req.file_path
                                            ));
                                            this.mcp_approval = None;
                                            cx.notify();
                                        }))
                                        .child("批准后执行"),
                                ),
                        ),
                )
                .into_any_element(),
        );
    }

    // 6. 编辑器右键菜单
    if let Some((x, y)) = app.context_menu {
        let has_sel = app.has_selection();
        let items: [(&str, &str, bool); 6] = [
            ("剪切", "Ctrl+X", has_sel),
            ("复制", "Ctrl+C", has_sel),
            (
                "粘贴",
                "Ctrl+V",
                !app.active_doc()
                    .is_some_and(|d| d.read_only || d.is_large()),
            ),
            ("全选", "Ctrl+A", true),
            ("撤销", "Ctrl+Z", true),
            ("重做", "Ctrl+Y", true),
        ];
        overlays.push(
            div()
                .id("context-menu-backdrop")
                .absolute()
                .inset_0()
                .on_mouse_down(
                    gpui_kit::MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.close_context_menu();
                        cx.notify();
                    }),
                )
                .on_mouse_down(
                    gpui_kit::MouseButton::Right,
                    cx.listener(|this, _, _, cx| {
                        this.close_context_menu();
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .id("context-menu-list")
                        .absolute()
                        .left(px(x))
                        .top(px(y))
                        .w(px(196.))
                        .py_1()
                        .rounded(px(6.))
                        .border_1()
                        .border_color(color(p.border_strong))
                        .bg(color(p.bg_surface))
                        .shadow_lg()
                        .on_mouse_down(gpui_kit::MouseButton::Left, |_, _, cx| {
                            // 菜单内的点击不再冒泡到背景，否则会在执行前先被关掉。
                            cx.stop_propagation();
                        })
                        .on_mouse_down(gpui_kit::MouseButton::Right, |_, _, cx| {
                            cx.stop_propagation();
                        })
                        .children(items.into_iter().enumerate().map(
                            |(idx, (label, shortcut, enabled))| {
                                div()
                                    .id(SharedString::from(format!("ctx-item-{idx}")))
                                    .when(enabled, |el| el.cursor_pointer())
                                    .px_3()
                                    .py(px(5.))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .text_size(px(12.))
                                    .text_color(if enabled {
                                        color(p.text_primary)
                                    } else {
                                        color(p.text_muted)
                                    })
                                    .when(enabled, |el| el.hover(|s| s.bg(color(p.accent_soft))))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if !enabled {
                                            return;
                                        }
                                        this.close_context_menu();
                                        match idx {
                                            0 => {
                                                this.cut_selection(cx);
                                            }
                                            1 => {
                                                this.copy_selection(cx);
                                            }
                                            2 => this.paste_clipboard(cx),
                                            3 => this.select_all(),
                                            4 => {
                                                if let Some(id) =
                                                    this.active_doc_id().map(ToOwned::to_owned)
                                                    && let Some(doc) = this.doc_by_id_mut(&id)
                                                {
                                                    let _ = doc.undo();
                                                }
                                            }
                                            _ => {
                                                if let Some(id) =
                                                    this.active_doc_id().map(ToOwned::to_owned)
                                                    && let Some(doc) = this.doc_by_id_mut(&id)
                                                {
                                                    let _ = doc.redo();
                                                }
                                            }
                                        }
                                        cx.notify();
                                    }))
                                    .child(label)
                                    .child(
                                        div()
                                            .font_family(crate::fonts::mono())
                                            .text_size(px(10.5))
                                            .text_color(color(p.text_muted))
                                            .child(shortcut),
                                    )
                            },
                        )),
                )
                .into_any_element(),
        );
    }

    // F1：快捷键总览（从 COMMAND_REGISTRY 生成，永远不会和实现脱节）
    if app.shortcuts_open {
        let rows: Vec<_> = oxide_core::COMMAND_REGISTRY
            .iter()
            .filter(|c| c.shortcut.is_some())
            .collect();
        overlays.push(
            div()
                .id("modal-shortcuts-backdrop")
                .absolute()
                .inset_0()
                .bg(rgba(0x00000088))
                .flex()
                .items_center()
                .justify_center()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.shortcuts_open = false;
                    cx.notify();
                }))
                .child(
                    div()
                        .id("modal-shortcuts-card")
                        .w(px(620.))
                        .max_h(px(560.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(color(p.border_strong))
                        .bg(color(p.bg_surface))
                        .shadow_xl()
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .on_click(|_, _, _| {})
                        .child(
                            div()
                                .px_3()
                                .py_2()
                                .border_b_1()
                                .border_color(color(p.border))
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(render_icon(LeIcon::Command, 14., p.accent))
                                        .child("快捷键总览")
                                        .child(
                                            div()
                                                .text_size(px(10.5))
                                                .text_color(color(p.text_muted))
                                                .child(format!("{} 条命令", rows.len())),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("close-shortcuts")
                                        .cursor_pointer()
                                        .p_1()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.shortcuts_open = false;
                                            cx.notify();
                                        }))
                                        .child(render_icon(LeIcon::X, 14., p.text_muted)),
                                ),
                        )
                        .child(
                            div()
                                .id("shortcuts-scroll")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .track_scroll(&app.modal_scroll)
                                .p_2()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .children(rows.into_iter().map(|cmd| {
                                    div()
                                        .px_2()
                                        .py(px(3.))
                                        .rounded(px(4.))
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_2()
                                                .child(
                                                    div()
                                                        .text_size(px(10.))
                                                        .px(px(5.))
                                                        .py(px(1.))
                                                        .rounded(px(3.))
                                                        .bg(color(p.bg_elevated))
                                                        .text_color(color(p.text_muted))
                                                        .child(cmd.category),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.5))
                                                        .text_color(color(p.text_primary))
                                                        .child(cmd.title),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .font_family(crate::fonts::mono())
                                                .text_size(px(10.5))
                                                .text_color(color(p.accent))
                                                .child(cmd.shortcut.unwrap_or("")),
                                        )
                                })),
                        ),
                )
                .into_any_element(),
        );
    }

    // git diff 弹窗
    if let Some(diff) = app.git_diff.as_ref() {
        overlays.push(
            div()
                .id("modal-git-diff-backdrop")
                .absolute()
                .inset_0()
                .bg(rgba(0x00000088))
                .flex()
                .items_center()
                .justify_center()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.git_diff = None;
                    cx.notify();
                }))
                .child(
                    div()
                        .id("modal-git-diff-card")
                        .w(px(820.))
                        .max_h(px(600.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(color(p.border_strong))
                        .bg(color(p.bg_surface))
                        .shadow_xl()
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .on_click(|_, _, _| {})
                        .child(
                            div()
                                .px_3()
                                .py_2()
                                .border_b_1()
                                .border_color(color(p.border))
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(render_icon(LeIcon::GitBranch, 14., p.accent))
                                        .child(format!("git diff · {}", diff.title)),
                                )
                                .child(
                                    div()
                                        .id("close-git-diff")
                                        .cursor_pointer()
                                        .p_1()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.git_diff = None;
                                            cx.notify();
                                        }))
                                        .child(render_icon(LeIcon::X, 14., p.text_muted)),
                                ),
                        )
                        .child(
                            div()
                                .id("git-diff-scroll")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .track_scroll(&app.modal_scroll)
                                .p_2()
                                .font_family(crate::fonts::mono())
                                .text_size(px(11.))
                                .flex()
                                .flex_col()
                                .children(diff.rows.iter().map(|(prefix, text)| {
                                    let fg = match prefix {
                                        '+' => p.success,
                                        '-' => p.danger,
                                        '@' => p.accent,
                                        'd' => p.text_muted,
                                        _ => p.text_secondary,
                                    };
                                    div()
                                        .whitespace_nowrap()
                                        .text_color(color(fg))
                                        .child(text.clone())
                                })),
                        ),
                )
                .into_any_element(),
        );
    }

    // LSP 补全浮层（不挡编辑：没有背景遮罩，鼠标点到别处即失效）
    if let Some(popup) = app.completion.as_ref() {
        let items: Vec<_> = popup.items.iter().take(40).cloned().collect();
        overlays.push(
            div()
                .id("completion-popup")
                .absolute()
                .left(px(96.))
                .top(px(160.))
                .w(px(380.))
                .max_h(px(300.))
                .overflow_y_scroll()
                .rounded(px(6.))
                .border_1()
                .border_color(color(p.border_strong))
                .bg(color(p.bg_surface))
                .shadow_lg()
                .p_1()
                .flex()
                .flex_col()
                .gap(px(1.))
                .children(items.into_iter().enumerate().map(|(i, item)| {
                    let selected = i == popup.selected;
                    div()
                        .id(SharedString::from(format!("cmp-{i}")))
                        .cursor_pointer()
                        .px_2()
                        .py(px(3.))
                        .rounded(px(3.))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .when(selected, |el| el.bg(color(p.accent_soft)))
                        .hover(|s| s.bg(color(p.accent_soft)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(popup) = this.completion.as_mut() {
                                popup.selected = i;
                            }
                            this.apply_completion(cx);
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(if selected {
                                            color(p.accent)
                                        } else {
                                            color(p.text_primary)
                                        })
                                        .child(item.label.clone()),
                                )
                                .when(!item.detail.is_empty(), |el| {
                                    el.child(
                                        div()
                                            .text_size(px(10.))
                                            .text_color(color(p.text_muted))
                                            .child(item.detail.clone()),
                                    )
                                }),
                        )
                }))
                .into_any_element(),
        );
    }

    // 十六进制结构体模板
    if app.hex_template_open {
        let fields = app.hex_fields.clone().unwrap_or_default();
        overlays.push(
            div()
                .id("modal-hex-template-backdrop")
                .absolute()
                .inset_0()
                .bg(rgba(0x00000088))
                .flex()
                .items_start()
                .justify_center()
                .pt(px(80.))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.hex_template_open = false;
                    cx.notify();
                }))
                .child(
                    div()
                        .id("modal-hex-template-card")
                        .w(px(640.))
                        .max_h(px(560.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(color(p.border_strong))
                        .bg(color(p.bg_surface))
                        .shadow_xl()
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .on_click(|_, _, _| {})
                        .child(
                            div()
                                .px_3()
                                .py_2()
                                .border_b_1()
                                .border_color(color(p.border))
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(render_icon(LeIcon::Braces, 14., p.accent))
                                        .child("结构体模板"),
                                )
                                .child(
                                    div()
                                        .id("close-hex-template")
                                        .cursor_pointer()
                                        .p_1()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.hex_template_open = false;
                                            cx.notify();
                                        }))
                                        .child(render_icon(LeIcon::X, 14., p.text_muted)),
                                ),
                        )
                        .child(
                            div()
                                .p_3()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(Input::new(&app.hex_template_input))
                                .child(
                                    div()
                                        .text_size(px(10.5))
                                        .text_color(color(p.text_muted))
                                        .child("语法：le / be 定字节序 · u8 u16 u32 u64 i* f32 f64 · bytes[N] ascii[N] · @0x10 跳偏移。从光标处开始解析"),
                                )
                                .when_some(app.hex_template_error.clone(), |el, err| {
                                    el.child(
                                        div()
                                            .text_size(px(11.))
                                            .text_color(color(p.danger))
                                            .child(err),
                                    )
                                })
                                .child(
                                    div()
                                        .id("hex-template-apply")
                                        .cursor_pointer()
                                        .px_3()
                                        .py(px(4.))
                                        .rounded(px(4.))
                                        .bg(color(p.accent))
                                        .text_color(color(p.accent_fg))
                                        .text_size(px(11.5))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.apply_hex_template(cx);
                                        }))
                                        .child("解析（回车）"),
                                ),
                        )
                        .when(!fields.is_empty(), |el| {
                            el.child(
                                div()
                                    .id("hex-fields-scroll")
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .track_scroll(&app.modal_scroll)
                                    .border_t_1()
                                    .border_color(color(p.border))
                                    .children(fields.into_iter().map(|field| {
                                        let off = field.offset;
                                        div()
                                            .id(SharedString::from(format!("hex-field-{off}")))
                                            .cursor_pointer()
                                            .px_3()
                                            .py(px(3.))
                                            .flex()
                                            .items_center()
                                            .gap_3()
                                            .text_size(px(11.))
                                            .hover(|s| s.bg(color(p.bg_hover)))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.hex_select(off);
                                                this.hex_template_open = false;
                                                cx.notify();
                                            }))
                                            .child(
                                                div()
                                                    .font_family(crate::fonts::mono())
                                                    .w(px(96.))
                                                    .text_color(color(p.text_muted))
                                                    .child(format!("0x{off:08X}")),
                                            )
                                            .child(
                                                div()
                                                    .font_family(crate::fonts::mono())
                                                    .w(px(88.))
                                                    .text_color(color(p.accent))
                                                    .child(field.kind),
                                            )
                                            .child(
                                                div()
                                                    .w(px(120.))
                                                    .text_color(color(p.text_primary))
                                                    .child(field.name),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .font_family(crate::fonts::mono())
                                                    .text_color(color(p.text_secondary))
                                                    .child(field.value),
                                            )
                                    })),
                            )
                        }),
                )
                .into_any_element(),
        );
    }

    overlays
}
