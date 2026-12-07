use crate::app::{OxideApp, SETTINGS_DOC_ID};
use crate::icons::{LeIcon, render_icon};
use crate::theme_ext::color;
use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled, div, px,
};
use oxide_ai_mcp::{McpStatus, PluginLifecycle, PluginRuntime};
use oxide_core::{ActivityView, FileTreeNode, extract_code_symbols};

fn render_tree_nodes(
    app: &OxideApp,
    nodes: &[FileTreeNode],
    depth: usize,
    cx: &mut Context<OxideApp>,
) -> Vec<AnyElement> {
    let p = app.palette();
    let active_doc_id = app.active_doc_id();
    let mut out = Vec::new();

    for node in nodes {
        let pad_left = px((depth as f32) * 12. + 8.);
        if node.is_folder {
            let folder_path = node.path.clone();
            let expanded = app.expanded_folders.contains(&folder_path);
            out.push(
                div()
                    .id(SharedString::from(format!("tree-dir-{}", node.id)))
                    .cursor_pointer()
                    .w_full()
                    .pl(pad_left)
                    .pr_2()
                    .py_1()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(12.))
                    .text_color(color(p.text_secondary))
                    .hover(|s| s.bg(color(p.bg_hover)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.expanded_folders.contains(&folder_path) {
                            this.expanded_folders.remove(&folder_path);
                        } else {
                            this.expanded_folders.insert(folder_path.clone());
                        }
                        cx.notify();
                    }))
                    .child(render_icon(
                        if expanded {
                            LeIcon::ChevronDown
                        } else {
                            LeIcon::ChevronRight
                        },
                        13.,
                        p.text_muted,
                    ))
                    .child(render_icon(
                        if expanded {
                            LeIcon::FolderOpen
                        } else {
                            LeIcon::Folder
                        },
                        14.,
                        p.accent,
                    ))
                    .child(node.name.clone())
                    .into_any_element(),
            );
            if expanded {
                out.extend(render_tree_nodes(app, &node.children, depth + 1, cx));
            }
        } else if !node.is_folder {
            // 真实工作区文件没有常驻 doc_id，点开时按绝对路径异步加载。
            let doc_id = node.doc_id.clone().unwrap_or_default();
            let node_path = node.path.clone();
            let is_active = !doc_id.is_empty() && active_doc_id == Some(doc_id.as_str());
            let status_code = (if doc_id.is_empty() {
                None
            } else {
                app.doc_by_id(&doc_id)
            })
            .and_then(|d| {
                if d.is_dirty() {
                    Some("M")
                } else {
                    d.git_status.map(|g| g.code())
                }
            })
            .or_else(|| node.git_status.map(|g| g.code()));
            out.push(
                div()
                    .id(SharedString::from(format!("tree-file-{}", node.id)))
                    .cursor_pointer()
                    .w_full()
                    .pl(pad_left + px(16.))
                    .pr_2()
                    .py_1()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .text_size(px(12.))
                    .when(is_active, |el| {
                        el.bg(color(p.accent_soft)).text_color(color(p.accent))
                    })
                    .when(!is_active, |el| el.text_color(color(p.text_primary)))
                    .hover(|s| s.bg(color(p.bg_hover)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !doc_id.is_empty() && this.doc_by_id(&doc_id).is_some() {
                            this.open_document(&doc_id, None, None);
                        } else {
                            this.open_file_async(node_path.clone(), cx);
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(render_icon(
                                LeIcon::FileCode2,
                                14.,
                                if is_active { p.accent } else { p.text_muted },
                            ))
                            .child(node.name.clone()),
                    )
                    .when_some(status_code, |el, code| {
                        el.child(
                            div()
                                .font_family(crate::fonts::mono())
                                .text_size(px(10.))
                                .text_color(if code == "U" {
                                    color(p.success)
                                } else {
                                    color(p.warning)
                                })
                                .child(code),
                        )
                    })
                    .into_any_element(),
            );
        }
    }
    out
}

pub fn render_sidebar(app: &OxideApp, cx: &mut Context<OxideApp>) -> impl IntoElement {
    let p = app.palette();
    let changed_count = app.changed_files_count();

    let compact_tabs: &[(ActivityView, LeIcon)] = &[
        (ActivityView::Explorer, LeIcon::Files),
        (ActivityView::Search, LeIcon::Search),
        (ActivityView::Git, LeIcon::GitBranch),
        (ActivityView::Symbols, LeIcon::Braces),
        (ActivityView::Plugins, LeIcon::Blocks),
        (ActivityView::Mcp, LeIcon::PlugZap),
    ];

    let view_title = match app.active_view {
        ActivityView::Explorer => "工作区资源管理器",
        ActivityView::Search => "工作区全局搜索 (Ctrl+Shift+F)",
        ActivityView::Git => "源代码管理 (Git)",
        ActivityView::Plugins => "插件管理 (QuickJS / Rust IPC)",
        ActivityView::Symbols => "当前文件符号大纲",
        ActivityView::Mcp => "MCP 服务与权限边界",
        ActivityView::Settings => "编辑器设置",
    };

    div()
        .w(px(272.))
        .h_full()
        .flex()
        .flex_col()
        .border_r_1()
        .border_color(color(p.border))
        .bg(color(p.bg_surface))
        // Compact view switcher when Activity Bar is hidden (default lightweight mode)
        .when(!app.settings.show_activity_bar, |el| {
            el.child(
                div()
                    .h(px(34.))
                    .px_2()
                    .flex()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(color(p.border))
                    .child(div().flex().items_center().gap(px(2.)).children(compact_tabs.iter().map(|&(view, icon)| {
                        let active = app.active_view == view;
                        div()
                            .id(SharedString::from(format!("sb-tab-{view:?}")))
                            .cursor_pointer()
                            .relative()
                            .w(px(28.))
                            .h(px(26.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.))
                            .when(active, |b| b.bg(color(p.accent_soft)))
                            .hover(|s| s.bg(color(p.bg_hover)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.active_view = view;
                                cx.notify();
                            }))
                            .child(render_icon(icon, 14., if active { p.accent } else { p.text_muted }))
                            .when(view == ActivityView::Git && changed_count > 0, |b| {
                                b.child(
                                    div()
                                        .absolute()
                                        .top(px(1.))
                                        .right(px(1.))
                                        .w(px(6.))
                                        .h(px(6.))
                                        .rounded(px(3.))
                                        .bg(color(p.accent)),
                                )
                            })
                    })))
                    .child(
                        div()
                            .id("sb-open-settings")
                            .cursor_pointer()
                            .w(px(26.))
                            .h(px(26.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.))
                            .hover(|s| s.bg(color(p.bg_hover)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_document(SETTINGS_DOC_ID, None, None);
                                cx.notify();
                            }))
                            .child(render_icon(LeIcon::Settings, 14., p.text_muted)),
                    ),
            )
        })
        // Section Header
        .child(
            div()
                .h(px(32.))
                .px_3()
                .flex()
                .items_center()
                .justify_between()
                .border_b_1()
                .border_color(color(p.border))
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(color(p.text_secondary))
                        .child(view_title),
                )
                .when(app.active_view == ActivityView::Explorer, |el| {
                    el.child(
                        div()
                            .id("sb-new-file")
                            .cursor_pointer()
                            .p_1()
                            .rounded(px(4.))
                            .hover(|s| s.bg(color(p.bg_hover)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.create_blank_file();
                                cx.notify();
                            }))
                            .child(render_icon(LeIcon::FilePlus, 14., p.text_secondary)),
                    )
                }),
        )
        // Body
        .child(
            div()
                .id("sidebar-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&app.sidebar_scroll)
                .map(|el| match app.active_view {
                    ActivityView::Explorer => {
                        if app.tree.is_empty() {
                            el.px_3().py_4()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(color(p.text_secondary))
                                        .child("还没有打开工作区"),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(color(p.text_muted))
                                        .child("Ctrl+Shift+O 打开文件夹，或 Ctrl+O 直接打开一个文件。"),
                                )
                                .child(
                                    div()
                                        .id("explorer-open-folder")
                                        .cursor_pointer()
                                        .mt_1()
                                        .px_2()
                                        .py(px(5.))
                                        .rounded(px(4.))
                                        .bg(color(p.accent_soft))
                                        .text_color(color(p.accent))
                                        .text_size(px(11.5))
                                        .hover(|s| s.bg(color(p.bg_hover)))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.execute_command("file.open_folder", window, cx);
                                            cx.notify();
                                        }))
                                        .child("打开文件夹..."),
                                )
                        } else {
                            el.py_1().children(render_tree_nodes(app, &app.tree, 0, cx))
                        }
                    }
                    ActivityView::Search => el.p(px(10.)).flex().flex_col().gap_2()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(
                                    div()
                                        .id("ws-toggle-replace")
                                        .cursor_pointer()
                                        .p_1()
                                        .rounded(px(4.))
                                        .hover(|s| s.bg(color(p.bg_hover)))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.show_workspace_replace = !this.show_workspace_replace;
                                            cx.notify();
                                        }))
                                        .child(render_icon(
                                            if app.show_workspace_replace { LeIcon::ChevronDown } else { LeIcon::ChevronRight },
                                            13.,
                                            p.text_muted,
                                        )),
                                )
                                .child(div().flex_1().child(Input::new(&app.ws_search_input))),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(
                                    div()
                                        .id("ws-opt-case")
                                        .cursor_pointer()
                                        .px(px(6.))
                                        .py(px(2.))
                                        .rounded(px(4.))
                                        .font_family(crate::fonts::mono())
                                        .text_size(px(11.))
                                        .bg(if app.workspace_search_options.case_sensitive { color(p.accent_soft) } else { color(p.bg_elevated) })
                                        .text_color(if app.workspace_search_options.case_sensitive { color(p.accent) } else { color(p.text_muted) })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.workspace_search_options.case_sensitive = !this.workspace_search_options.case_sensitive;
                                            this.refresh_workspace_search(cx);
                                        }))
                                        .child("Aa"),
                                )
                                .child(
                                    div()
                                        .id("ws-opt-word")
                                        .cursor_pointer()
                                        .px(px(6.))
                                        .py(px(2.))
                                        .rounded(px(4.))
                                        .font_family(crate::fonts::mono())
                                        .text_size(px(11.))
                                        .bg(if app.workspace_search_options.whole_word { color(p.accent_soft) } else { color(p.bg_elevated) })
                                        .text_color(if app.workspace_search_options.whole_word { color(p.accent) } else { color(p.text_muted) })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.workspace_search_options.whole_word = !this.workspace_search_options.whole_word;
                                            this.refresh_workspace_search(cx);
                                        }))
                                        .child("ab"),
                                )
                                .child(
                                    div()
                                        .id("ws-opt-regex")
                                        .cursor_pointer()
                                        .px(px(6.))
                                        .py(px(2.))
                                        .rounded(px(4.))
                                        .font_family(crate::fonts::mono())
                                        .text_size(px(11.))
                                        .bg(if app.workspace_search_options.regex { color(p.accent_soft) } else { color(p.bg_elevated) })
                                        .text_color(if app.workspace_search_options.regex { color(p.accent) } else { color(p.text_muted) })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.workspace_search_options.regex = !this.workspace_search_options.regex;
                                            this.refresh_workspace_search(cx);
                                        }))
                                        .child(".*"),
                                ),
                        )
                        .when(app.show_workspace_replace, |el2| {
                            el2.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(div().flex_1().child(Input::new(&app.ws_replace_input)))
                                    .child(
                                        div()
                                            .id("ws-replace-all")
                                            .cursor_pointer()
                                            .px_2()
                                            .py(px(5.))
                                            .rounded(px(4.))
                                            .bg(color(p.accent))
                                            .text_color(color(p.accent_fg))
                                            .text_size(px(11.))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.replace_all_in_workspace(cx);
                                            }))
                                            .child("全部替换"),
                                    ),
                            )
                        })
                        .child(Input::new(&app.ws_glob_input))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_size(px(11.))
                                .text_color(color(p.text_muted))
                                .child(format!("{} 处匹配", app.workspace_search_matches.len()))
                                .child(
                                    div()
                                        .id("ws-send-results")
                                        .cursor_pointer()
                                        .text_color(color(p.accent))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let q = this.ws_search_input.read(cx).value().to_string();
                                            let opts = this.workspace_search_options.clone();
                                            this.send_find_to_results_panel(&q, &opts);
                                            cx.notify();
                                        }))
                                        .child("输出到 F7 面板"),
                                ),
                        )
                        .when_some(app.workspace_search_error.as_ref(), |el2, err| {
                            el2.child(div().text_size(px(11.)).text_color(color(p.danger)).child(err.clone()))
                        })
                        .children(app.workspace_search_matches.iter().enumerate().map(|(i, m)| {
                            let did = m.doc_id.clone();
                            let ln = m.line;
                            div()
                                .id(SharedString::from(format!("ws-hit-{i}")))
                                .cursor_pointer()
                                .p(px(6.))
                                .rounded(px(4.))
                                .hover(|s| s.bg(color(p.bg_hover)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.open_document(&did, Some(ln), None);
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .font_family(crate::fonts::mono())
                                        .text_size(px(11.))
                                        .text_color(color(p.accent))
                                        .child(format!("{}:{}", m.file_name, m.line)),
                                )
                                .child(
                                    div()
                                        .font_family(crate::fonts::mono())
                                        .text_size(px(11.))
                                        .text_color(color(p.text_secondary))
                                        .child(m.line_text.clone()),
                                )
                        })),
                    ActivityView::Git => {
                        // 真实 git status：直接渲染 (状态码, 相对路径)
                        let changes: Vec<(String, String)> = app.git_changed.clone();
                        let root = app.workspace_root.clone();
                        el.p(px(10.)).flex().flex_col().gap_2()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.))
                                    .bg(color(p.bg_elevated))
                                    .text_size(px(11.5))
                                    .child(
                                        div()
                                            .id("git-branch-btn")
                                            .cursor_pointer()
                                            .flex()
                                            .items_center()
                                            .gap_1()
                                            .px_1()
                                            .rounded(px(4.))
                                            .hover(|s| s.bg(color(p.bg_hover)))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.git_branch_menu = !this.git_branch_menu;
                                                if this.git_branch_menu && this.git_branches.is_empty() {
                                                    this.refresh_git(cx);
                                                }
                                                cx.notify();
                                            }))
                                            .child(render_icon(LeIcon::GitBranch, 13., p.accent))
                                            .child(app.branch.clone())
                                            .child(render_icon(LeIcon::ChevronDown, 11., p.text_muted)),
                                    )
                                    .child(
                                        div()
                                            .id("git-refresh")
                                            .cursor_pointer()
                                            .text_color(color(p.accent))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.refresh_git(cx);
                                                cx.notify();
                                            }))
                                            .child(if app.git_refreshing { "刷新中..." } else { "刷新" }),
                                    ),
                            )
                            .when(app.git_branch_menu && !app.git_branches.is_empty(), |el| {
                                el.child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.))
                                        .p_1()
                                        .rounded(px(4.))
                                        .border_1()
                                        .border_color(color(p.border))
                                        .bg(color(p.bg_surface))
                                        .children(app.git_branches.iter().enumerate().map(|(i, name)| {
                                            let target = name.clone();
                                            let is_cur = *name == app.branch;
                                            div()
                                                .id(SharedString::from(format!("git-branch-{i}")))
                                                .cursor_pointer()
                                                .px_2()
                                                .py_1()
                                                .rounded(px(3.))
                                                .text_size(px(11.5))
                                                .text_color(if is_cur { color(p.accent) } else { color(p.text_primary) })
                                                .hover(|s| s.bg(color(p.accent_soft)))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    if !is_cur {
                                                        this.git_checkout_branch(&target, cx);
                                                    } else {
                                                        this.git_branch_menu = false;
                                                    }
                                                    cx.notify();
                                                }))
                                                .child(name.clone())
                                        })),
                                )
                            })
                            .when(app.workspace_root.is_none(), |el| {
                                el.child(
                                    div()
                                        .px_2()
                                        .text_size(px(11.))
                                        .text_color(color(p.text_muted))
                                        .child("先用 Ctrl+Shift+O 打开一个工作区目录"),
                                )
                            })
                            .when(app.branch == "no-git", |el| {
                                el.child(
                                    div()
                                        .px_2()
                                        .text_size(px(11.))
                                        .text_color(color(p.text_muted))
                                        .child("当前工作区不是 git 仓库（git 不可用或未初始化）"),
                                )
                            })
                            .child(Input::new(&app.git_commit_input))
                            .child(
                                div()
                                    .id("git-commit-btn")
                                    .cursor_pointer()
                                    .py(px(5.))
                                    .rounded(px(4.))
                                    .bg(color(p.accent))
                                    .text_color(color(p.accent_fg))
                                    .flex()
                                    .justify_center()
                                    .text_size(px(11.5))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.commit_git_changes(window, cx);
                                    }))
                                    .child(format!("暂存并提交 ({})", changes.len())),
                            )
                            .when(changes.is_empty(), |el| {
                                el.child(
                                    div()
                                        .px_2()
                                        .py_2()
                                        .text_size(px(11.))
                                        .text_color(color(p.text_muted))
                                        .child("工作区干净，没有未提交的变更"),
                                )
                            })
                            .children(changes.into_iter().enumerate().map(|(i, (code, path))| {
                                let open_path = root
                                    .as_ref()
                                    .map(|r| r.join(&path).to_string_lossy().to_string())
                                    .unwrap_or_else(|| path.clone());
                                let code_color = if code.contains('D') {
                                    p.danger
                                } else if code.contains('A') || code.contains('?') {
                                    p.success
                                } else {
                                    p.warning
                                };
                                div()
                                    .id(SharedString::from(format!("git-change-{i}")))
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
                                        this.open_file_async(open_path.clone(), cx);
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .flex_1()
                                            .overflow_hidden()
                                            .text_size(px(11.5))
                                            .text_color(color(p.text_primary))
                                            // 后面还要给按钮克隆路径，这里不能把 path move 掉
                                            .child(path.clone()),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(4.))
                                            // diff
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!("git-diff-{i}")))
                                                    .cursor_pointer()
                                                    .px_1()
                                                    .rounded(px(3.))
                                                    .text_size(px(10.))
                                                    .text_color(color(p.text_secondary))
                                                    .hover(|s| s.bg(color(p.bg_surface)))
                                                    .on_click(cx.listener({
                                                        let p_diff = path.clone();
                                                        move |this, _, _, cx| {
                                                            this.git_show_diff(Some(p_diff.clone()), cx);
                                                            cx.notify();
                                                        }
                                                    }))
                                                    .child("diff"),
                                            )
                                            // 暂存
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!("git-stage-{i}")))
                                                    .cursor_pointer()
                                                    .px_1()
                                                    .rounded(px(3.))
                                                    .text_size(px(10.))
                                                    .text_color(color(p.accent))
                                                    .hover(|s| s.bg(color(p.bg_surface)))
                                                    .on_click(cx.listener({
                                                        let p_stage = path.clone();
                                                        move |this, _, _, cx| {
                                                            this.git_stage_file(&p_stage, cx);
                                                            cx.notify();
                                                        }
                                                    }))
                                                    .child("暂存"),
                                            )
                                            // 还原
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!("git-restore-{i}")))
                                                    .cursor_pointer()
                                                    .px_1()
                                                    .rounded(px(3.))
                                                    .text_size(px(10.))
                                                    .text_color(color(p.danger))
                                                    .hover(|s| s.bg(color(p.bg_surface)))
                                                    .on_click(cx.listener({
                                                        let p_restore = path.clone();
                                                        move |this, _, _, cx| {
                                                            this.git_restore_file(&p_restore, cx);
                                                            cx.notify();
                                                        }
                                                    }))
                                                    .child("还原"),
                                            )
                                            .child(
                                                div()
                                                    .font_family(crate::fonts::mono())
                                                    .text_size(px(10.5))
                                                    .text_color(color(code_color))
                                                    .child(code),
                                            ),
                                    )
                            }))
                    }
                    ActivityView::Symbols => {
                        let symbols = app
                            .active_doc()
                            .map(|d| extract_code_symbols(&d.content, d.language))
                            .unwrap_or_default();
                        el.p(px(10.)).flex().flex_col().gap_1().children(symbols.into_iter().enumerate().map(|(i, sym)| {
                            let ln = sym.line;
                            let doc_id = app.active_doc_id().unwrap_or("").to_string();
                            div()
                                .id(SharedString::from(format!("sym-{i}")))
                                .cursor_pointer()
                                .px_2()
                                .py_1()
                                .rounded(px(4.))
                                .hover(|s| s.bg(color(p.bg_hover)))
                                .flex()
                                .items_center()
                                .justify_between()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if !doc_id.is_empty() {
                                        this.open_document(&doc_id, Some(ln), None);
                                    }
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .child(div().font_family(crate::fonts::mono()).text_size(px(10.5)).text_color(color(p.accent)).child(sym.kind.label()))
                                        .child(div().text_size(px(12.)).text_color(color(p.text_primary)).child(sym.name)),
                                )
                                .child(div().font_family(crate::fonts::mono()).text_size(px(10.5)).text_color(color(p.text_muted)).child(format!(":{ln}")))
                        }))
                    }
                    ActivityView::Plugins => {
                        let active = app
                            .plugins
                            .iter()
                            .filter(|pl| pl.lifecycle == PluginLifecycle::Active)
                            .count();
                        let total = app.plugins.len();
                        el.p(px(10.))
                            .flex()
                            .flex_col()
                            .gap_2()
                            // 顶部操作：重新扫描 / 打开目录
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .id("plugins-rescan")
                                            .cursor_pointer()
                                            .px_2()
                                            .py(px(4.))
                                            .rounded(px(4.))
                                            .border_1()
                                            .border_color(color(p.border))
                                            .flex()
                                            .items_center()
                                            .gap_1()
                                            .text_size(px(11.))
                                            .text_color(color(p.text_secondary))
                                            .hover(|s| s.bg(color(p.bg_hover)))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.rescan_plugins(cx);
                                                cx.notify();
                                            }))
                                            .child(render_icon(LeIcon::Blocks, 12., p.text_muted))
                                            .child("重新扫描"),
                                    )
                                    .child(
                                        div()
                                            .id("plugins-install")
                                            .cursor_pointer()
                                            .px_2()
                                            .py(px(4.))
                                            .rounded(px(4.))
                                            .border_1()
                                            .border_color(color(p.border))
                                            .flex()
                                            .items_center()
                                            .gap_1()
                                            .text_size(px(11.))
                                            .text_color(color(p.text_secondary))
                                            .hover(|s| s.bg(color(p.bg_hover)))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.install_plugin_from_folder(cx);
                                                cx.notify();
                                            }))
                                            .child(render_icon(LeIcon::Download, 12., p.text_muted))
                                            .child("安装"),
                                    )
                                    .child(
                                        div()
                                            .id("plugins-open-dir")
                                            .cursor_pointer()
                                            .px_2()
                                            .py(px(4.))
                                            .rounded(px(4.))
                                            .border_1()
                                            .border_color(color(p.border))
                                            .flex()
                                            .items_center()
                                            .gap_1()
                                            .text_size(px(11.))
                                            .text_color(color(p.text_secondary))
                                            .hover(|s| s.bg(color(p.bg_hover)))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.open_plugins_folder();
                                                cx.notify();
                                            }))
                                            .child(render_icon(LeIcon::FolderOpen, 12., p.text_muted))
                                            .child("插件目录"),
                                    )
                                    .child(
                                        div()
                                            .ml_auto()
                                            .font_family(crate::fonts::mono())
                                            .text_size(px(10.5))
                                            .text_color(color(p.text_muted))
                                            .child(format!("{active}/{total} 启用")),
                                    ),
                            )
                            .when(app.plugins.is_empty(), |el| {
                                el.child(
                                    div()
                                        .p_2()
                                        .rounded(px(6.))
                                        .border_1()
                                        .border_color(color(p.border))
                                        .text_size(px(11.5))
                                        .text_color(color(p.text_muted))
                                        .child("还没有插件。点「插件目录」放一个 plugin.json + index.js 进去，再点「重新扫描」（首次启动会自动写入一个示例插件）。"),
                                )
                            })
                            .children(app.plugins.iter().map(|pl| {
                                let pid = pl.id.clone();
                                let pid_reload = pl.id.clone();
                                let is_active = pl.lifecycle == PluginLifecycle::Active;
                                let is_error = pl.lifecycle == PluginLifecycle::Error;
                                let badge_text = match pl.lifecycle {
                                    PluginLifecycle::Active => "ACTIVE",
                                    PluginLifecycle::Disabled => "DISABLED",
                                    PluginLifecycle::Error => "ERROR",
                                };
                                let badge_fg = if is_error {
                                    p.danger
                                } else if is_active {
                                    p.success
                                } else {
                                    p.text_muted
                                };
                                div()
                                    .p(px(10.))
                                    .rounded(px(6.))
                                    .border_1()
                                    .border_color(color(if is_error { p.danger } else { p.border }))
                                    .bg(color(p.bg_elevated))
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(6.))
                                                    .min_w_0()
                                                    .child(render_icon(LeIcon::PlugZap, 13., if is_error { p.danger } else { p.accent }))
                                                    .child(div().text_size(px(12.)).font_weight(gpui_kit::FontWeight::SEMIBOLD).text_color(color(p.text_primary)).child(pl.name.clone())),
                                            )
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!("pl-tgl-{}", pl.id)))
                                                    .cursor_pointer()
                                                    .px(px(6.))
                                                    .py(px(2.))
                                                    .rounded(px(4.))
                                                    .text_size(px(10.5))
                                                    .bg(if is_active { color(p.accent_soft) } else { color(p.bg_surface) })
                                                    .text_color(color(badge_fg))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.toggle_plugin(&pid);
                                                        cx.notify();
                                                    }))
                                                    .child(badge_text),
                                            ),
                                    )
                                    .when(!pl.description.is_empty(), |el| {
                                        el.child(div().text_size(px(11.)).text_color(color(p.text_secondary)).child(pl.description.clone()))
                                    })
                                    .child(
                                        div()
                                            .font_family(crate::fonts::mono())
                                            .text_size(px(10.))
                                            .text_color(color(p.text_muted))
                                            .child(format!(
                                                "{} · v{} · {} 个命令 · {:.1} MB",
                                                if pl.runtime == PluginRuntime::RustIpc { "Rust IPC" } else { "QuickJS" },
                                                pl.version,
                                                pl.commands,
                                                pl.memory_mb
                                            )),
                                    )
                                    // 失败原因直接摊开：插件"消失"比报错更难查
                                    .when_some(pl.error.clone(), |el, err| {
                                        el.child(
                                            div()
                                                .p_1()
                                                .rounded(px(4.))
                                                .bg(color(p.bg_surface))
                                                .text_size(px(10.5))
                                                .text_color(color(p.danger))
                                                .child(err),
                                        )
                                    })
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!("pl-reload-{}", pl.id)))
                                                    .cursor_pointer()
                                                    .px_2()
                                                    .py(px(2.))
                                                    .rounded(px(4.))
                                                    .text_size(px(10.5))
                                                    .text_color(color(p.accent))
                                                    .hover(|s| s.bg(color(p.bg_hover)))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.reload_plugin(&pid_reload);
                                                        cx.notify();
                                                    }))
                                                    .child("重新加载"),
                                            )
                                            .when(!pl.capabilities.is_empty(), |el| {
                                                el.child(
                                                    div()
                                                        .font_family(crate::fonts::mono())
                                                        .text_size(px(9.5))
                                                        .text_color(color(p.text_muted))
                                                        .child(pl.capabilities.join(" · ")),
                                                )
                                            })
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!("pl-uninstall-{}", pl.id)))
                                                    .cursor_pointer()
                                                    .px_2()
                                                    .py(px(2.))
                                                    .rounded(px(4.))
                                                    .text_size(px(10.5))
                                                    // 第一次点只进入确认态，再点才真删
                                                    .text_color(if app.pending_uninstall.as_deref() == Some(pl.id.as_str()) {
                                                        color(p.danger)
                                                    } else {
                                                        color(p.text_muted)
                                                    })
                                                    .hover(|s| s.bg(color(p.bg_hover)))
                                                    .on_click(cx.listener({
                                                        let pid_un = pl.id.clone();
                                                        move |this, _, _, cx| {
                                                            this.request_uninstall_plugin(&pid_un, cx);
                                                            cx.notify();
                                                        }
                                                    }))
                                                    .child(if app.pending_uninstall.as_deref() == Some(pl.id.as_str()) {
                                                        "确认卸载"
                                                    } else {
                                                        "卸载"
                                                    }),
                                            ),
                                    )
                            }))
                    }
                    ActivityView::Mcp => el.p(px(10.)).flex().flex_col().gap_2()
                        .child(
                            div()
                                .id("mcp-test-approval-btn")
                                .cursor_pointer()
                                .p_2()
                                .rounded(px(6.))
                                .border_1()
                                .border_color(color(p.accent))
                                .bg(color(p.accent_soft))
                                .flex()
                                .items_center()
                                .justify_center()
                                .gap(px(6.))
                                .text_size(px(11.5))
                                .text_color(color(p.accent))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.trigger_mcp_approval();
                                    cx.notify();
                                }))
                                .child(render_icon(LeIcon::ShieldAlert, 14., p.accent))
                                .child("触发 MCP Diff 审批演示"),
                        )
                        .children(app.mcp_servers.iter().map(|srv| {
                            let sid = srv.id.clone();
                            let connected = srv.status == McpStatus::Connected;
                            div()
                                .p(px(10.))
                                .rounded(px(6.))
                                .border_1()
                                .border_color(color(p.border))
                                .bg(color(p.bg_elevated))
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(div().text_size(px(12.)).font_weight(gpui_kit::FontWeight::SEMIBOLD).text_color(color(p.text_primary)).child(srv.name.clone()))
                                        .child(
                                            div()
                                                .id(SharedString::from(format!("mcp-tgl-{}", srv.id)))
                                                .cursor_pointer()
                                                .px(px(6.))
                                                .py(px(2.))
                                                .rounded(px(4.))
                                                .text_size(px(10.))
                                                .bg(if connected { color(p.accent_soft) } else { color(p.bg_surface) })
                                                .text_color(if connected { color(p.success) } else { color(p.text_muted) })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.toggle_mcp_server(&sid);
                                                    cx.notify();
                                                }))
                                                .child(if connected { "已连接" } else { "待机" }),
                                        ),
                                )
                                .child(div().font_family(crate::fonts::mono()).text_size(px(10.5)).text_color(color(p.text_muted)).child(format!("{} · {} tools", srv.endpoint, srv.tools_count)))
                                .child(div().font_family(crate::fonts::mono()).text_size(px(10.)).text_color(color(p.text_secondary)).child(format!(
                                    "read:allow · edit:{:?} · exec:{:?}",
                                    srv.permissions.edit, srv.permissions.execute
                                )))
                        })),
                    ActivityView::Settings => el.p_3().child("请在主编辑区查看完整设置视图。"),
                }),
        )
}
