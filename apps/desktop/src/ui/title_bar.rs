use crate::app::{OxideApp, TitleMenuKind};
use crate::icons::{LeIcon, render_icon};
use crate::theme_ext::color;
use gpui_kit::base::Popup;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled, Window, WindowControlArea, div, px,
};
use oxide_core::{FileEncoding, MarkdownViewMode, SplitDirection};
use oxide_theme::ThemeMode;

#[derive(Clone, Copy)]
struct MenuAction {
    id: &'static str,
    label: &'static str,
    shortcut: &'static str,
    divider: bool,
    checked: bool,
    bullet: bool,
    encoding: Option<(FileEncoding, bool)>, // (encoding, reopen_only)
}

fn act(
    id: &'static str,
    label: &'static str,
    shortcut: &'static str,
    divider: bool,
    checked: bool,
) -> MenuAction {
    MenuAction {
        id,
        label,
        shortcut,
        divider,
        checked,
        bullet: false,
        encoding: None,
    }
}

fn enc_act(
    id: &'static str,
    label: &'static str,
    divider: bool,
    bullet: bool,
    encoding: FileEncoding,
    reopen_only: bool,
) -> MenuAction {
    MenuAction {
        id,
        label,
        shortcut: "",
        divider,
        checked: false,
        bullet,
        encoding: Some((encoding, reopen_only)),
    }
}

pub fn render_title_bar(
    app: &OxideApp,
    _window: &mut Window,
    cx: &mut Context<OxideApp>,
) -> impl IntoElement {
    let p = app.palette();
    let active_doc = app.active_doc();
    let active_enc = active_doc.map(|d| d.encoding);
    let is_ro = active_doc.is_some_and(|d| d.read_only);
    let is_md = active_doc.is_some_and(|d| d.is_markdown());
    let md_mode = active_doc
        .and_then(|d| app.markdown_mode_by_doc.get(&d.id).copied())
        .unwrap_or(MarkdownViewMode::Split);

    let theme_icon = match app.settings.theme {
        ThemeMode::Dark => LeIcon::Moon,
        ThemeMode::Light => LeIcon::Sun,
        ThemeMode::HighContrast => LeIcon::Contrast,
    };

    let menus: &[(TitleMenuKind, &'static str)] = &[
        (TitleMenuKind::File, "文件"),
        (TitleMenuKind::Edit, "编辑"),
        (TitleMenuKind::Search, "搜索"),
        (TitleMenuKind::View, "视图"),
        (TitleMenuKind::Encoding, "编码"),
        (TitleMenuKind::Tools, "工具"),
        (TitleMenuKind::Ai, "AI"),
    ];

    let dropdown_items: Vec<MenuAction> = match app.open_title_menu {
        Some(TitleMenuKind::File) => {
            let mut items = vec![
                act(
                    "file.new_blank",
                    "新建空白文本 (Quick Mode)",
                    "Ctrl+N",
                    false,
                    false,
                ),
                act(
                    "file.open_path",
                    "打开文件...（系统对话框）",
                    "Ctrl+O",
                    false,
                    false,
                ),
                act(
                    "file.open_folder",
                    "打开文件夹作为工作区...",
                    "Ctrl+Shift+O",
                    false,
                    false,
                ),
                act(
                    "file.open_path_manual",
                    "按路径打开（手输绝对路径）...",
                    "",
                    false,
                    false,
                ),
                act(
                    "file.open_hex",
                    "十六进制视图（查看 / 搜索 / 改写）",
                    "Ctrl+Shift+H",
                    true,
                    false,
                ),
                act(
                    "shell.register_context_menu",
                    "注册右键菜单（设置页也能开关）",
                    "",
                    false,
                    false,
                ),
                act(
                    "shell.unregister_context_menu",
                    "移除右键菜单项",
                    "",
                    true,
                    false,
                ),
                act("file.save", "保存当前文档", "Ctrl+S", true, false),
                act("file.save_as", "另存为...", "Ctrl+Shift+S", false, false),
                act("file.save_all", "保存全部修改", "Ctrl+Alt+S", false, false),
                act("file.close_tab", "关闭当前标签页", "Ctrl+W", true, false),
                act("file.close_other_tabs", "关闭其他标签页", "", false, false),
                act("file.close_all_tabs", "关闭全部标签页", "", false, false),
                act(
                    "file.open_path_manual",
                    "最近打开...（含最近文件列表）",
                    "",
                    true,
                    false,
                ),
                act("file.clear_recent", "清空「最近打开」列表", "", true, false),
                act(
                    "workspace.save",
                    "保存工作区...（标签 + 光标 + 滚动 + 分屏）",
                    "",
                    false,
                    false,
                ),
                act("workspace.open", "打开工作区...", "", false, false),
                act("editor.copy_filepath", "复制当前文件路径", "", true, false),
                act("view.open_settings", "首选项与设置", "Ctrl+,", true, false),
            ];
            // 只在与当前状态相关时出现，避免菜单里挂一堆永远点不动的条目
            if app.hex.is_some() {
                items.push(act(
                    "hex.template",
                    "结构体模板...（拆字段看）",
                    "",
                    true,
                    false,
                ));
                items.push(act(
                    "hex.insert_byte",
                    "插入字节 (Insert)",
                    "Insert",
                    false,
                    false,
                ));
                items.push(act(
                    "hex.delete_bytes",
                    "删除选中字节 (Delete)",
                    "Delete",
                    false,
                    false,
                ));
                items.push(act("hex.reload", "重新加载十六进制视图", "", true, false));
                items.push(act("hex.close", "关闭十六进制视图", "", false, false));
            }
            if app.loading.is_some() {
                items.push(act(
                    "file.cancel_loading",
                    "取消正在加载的大文件",
                    "",
                    true,
                    false,
                ));
            }
            items
        }
        Some(TitleMenuKind::Edit) => vec![
            act("edit.copy", "复制", "Ctrl+C", false, false),
            act("edit.cut", "剪切", "Ctrl+X", false, false),
            act("edit.paste", "粘贴", "Ctrl+V", false, false),
            act("edit.select_all", "全选", "Ctrl+A", false, false),
            act(
                "edit.select_next_occurrence",
                "选中下一个出现（多光标）",
                "Ctrl+D",
                true,
                false,
            ),
            act("editor.undo", "撤销事务", "Ctrl+Z", false, false),
            act("editor.redo", "重做事务", "Ctrl+Y", false, false),
            act(
                "editor.toggle_comment",
                "注释 / 取消行注释",
                "Ctrl+/",
                true,
                false,
            ),
            act(
                "editor.format_document",
                "格式化当前文档",
                "Shift+Alt+F",
                false,
                false,
            ),
            act(
                "editor.duplicate_line",
                "复制当前行 (Duplicate)",
                "Ctrl+Shift+D",
                true,
                false,
            ),
            act("editor.delete_line", "删除当前行", "", false, false),
            act("editor.move_line_up", "上移当前行", "Alt+Up", false, false),
            act(
                "editor.move_line_down",
                "下移当前行",
                "Alt+Down",
                false,
                false,
            ),
            act("editor.join_lines", "合并当前行与下一行", "", false, false),
            act(
                "editor.sort_lines_asc",
                "升序排列所有行 (A -> Z)",
                "",
                true,
                false,
            ),
            act(
                "editor.sort_lines_desc",
                "降序排列所有行 (Z -> A)",
                "",
                false,
                false,
            ),
            act(
                "editor.remove_empty_lines",
                "删除所有空行",
                "",
                false,
                false,
            ),
            act(
                "editor.uppercase",
                "转为全部大写 (UPPERCASE)",
                "",
                true,
                false,
            ),
            act(
                "editor.lowercase",
                "转为全部小写 (lowercase)",
                "",
                false,
                false,
            ),
            act(
                "editor.titlecase",
                "转为首字母大写 (Title Case)",
                "",
                false,
                false,
            ),
            act(
                "editor.invertcase",
                "大小写反转 (iNVERT cASE)",
                "",
                false,
                false,
            ),
            act(
                "editor.trim_trailing",
                "清除行尾空格 / Tab",
                "",
                true,
                false,
            ),
            act(
                "editor.tabs_to_spaces",
                "Tab 制表符转为空格",
                "",
                false,
                false,
            ),
            act(
                "editor.toggle_readonly",
                if is_ro {
                    "清除只读保护标记"
                } else {
                    "设为只读保护"
                },
                "",
                true,
                is_ro,
            ),
        ],
        Some(TitleMenuKind::Search) => vec![
            act("editor.find", "查找...", "Ctrl+F", false, false),
            act("search.find_next", "查找下一个", "F3", false, false),
            act("search.find_prev", "查找上一个", "Shift+F3", false, false),
            act("editor.replace", "替换...", "Ctrl+H", false, false),
            act(
                "editor.replace_all",
                "全部替换（当前文件）",
                "",
                false,
                false,
            ),
            act("editor.mark", "标记高亮文本...", "Ctrl+M", true, false),
            act(
                "search.find_in_workspace",
                "在工作区 / 文件中查找...",
                "Ctrl+Shift+F",
                true,
                false,
            ),
            act("sidebar.search", "打开查找侧栏", "", false, false),
            act("search.open_results", "寻找结果面板", "F7", false, false),
            act("search.goto_line", "行定位...", "Ctrl+G", true, false),
            act(
                "search.matching_bracket",
                "转到匹配的括号",
                "Ctrl+Shift+B",
                false,
                false,
            ),
            act(
                "search.toggle_bookmark",
                "切换当前行书签",
                "Ctrl+F2",
                true,
                false,
            ),
            act("search.next_bookmark", "下一个书签", "F2", false, false),
            act(
                "search.prev_bookmark",
                "上一个书签",
                "Shift+F2",
                false,
                false,
            ),
            act(
                "search.copy_bookmarked_lines",
                "复制所有书签行",
                "",
                false,
                false,
            ),
            act(
                "search.remove_bookmarked_lines",
                "删除所有带书签行",
                "",
                false,
                false,
            ),
            act("search.clear_bookmarks", "清除所有书签", "", false, false),
            act("search.clear_marks", "清除所有格式标记", "", true, false),
        ],
        Some(TitleMenuKind::View) => vec![
            act(
                "view.toggle_zen",
                "沉浸专注模式",
                "F11",
                false,
                app.settings.zen_mode,
            ),
            act(
                "view.toggle_sidebar",
                "切换左侧边栏",
                "Ctrl+B",
                false,
                app.sidebar_open,
            ),
            act(
                "view.toggle_activity_bar",
                "显示 / 隐藏最左侧活动栏",
                "",
                false,
                app.settings.show_activity_bar,
            ),
            act(
                "view.toggle_split",
                "切换分屏编辑",
                "Ctrl+\\",
                true,
                app.split_direction != SplitDirection::None,
            ),
            act(
                "markdown.toggle_split_preview",
                "Markdown 分栏实时预览",
                "Ctrl+Shift+V",
                false,
                is_md && md_mode == MarkdownViewMode::Split,
            ),
            act(
                "markdown.toggle_pure_preview",
                "Markdown 纯预览模式",
                "",
                false,
                is_md && md_mode == MarkdownViewMode::Preview,
            ),
            act(
                "view.toggle_sync_scroll",
                "分屏垂直同步滚动",
                "",
                false,
                app.settings.sync_split_scroll,
            ),
            act(
                "view.toggle_word_wrap",
                "自动换行 (Word Wrap)",
                "Alt+Z",
                true,
                app.settings.word_wrap,
            ),
            act(
                "view.toggle_whitespace",
                "显示空白字符与换行符",
                "",
                false,
                app.settings.show_whitespace,
            ),
            act(
                "view.toggle_minimap",
                "开关缩略图 (Minimap)",
                "",
                false,
                app.settings.minimap,
            ),
            act("view.zoom_in", "放大字号", "Ctrl+=", true, false),
            act("view.zoom_out", "缩小字号", "Ctrl+-", false, false),
            act("view.zoom_reset", "恢复默认字号", "", false, false),
            act("view.document_summary", "文档统计摘要...", "", true, false),
            act(
                "view.toggle_terminal",
                "切换底部终端面板",
                "Ctrl+`",
                false,
                app.bottom_panel_open,
            ),
            act("terminal.clear", "终端清屏（Ctrl+L）", "", false, false),
            act("terminal.restart", "重启终端 shell", "", false, false),
            act("theme.cycle", "循环切换主题", "", true, false),
            act("view.open_performance", "性能预算面板", "", false, false),
        ],
        Some(TitleMenuKind::Encoding) => vec![
            enc_act(
                "enc.reopen.utf8",
                "使用 UTF-8 编码",
                false,
                active_enc == Some(FileEncoding::Utf8),
                FileEncoding::Utf8,
                true,
            ),
            enc_act(
                "enc.reopen.utf8bom",
                "使用 UTF-8-BOM 编码",
                false,
                active_enc == Some(FileEncoding::Utf8Bom),
                FileEncoding::Utf8Bom,
                true,
            ),
            enc_act(
                "enc.reopen.gb18030",
                "使用 GB18030 编码",
                false,
                active_enc == Some(FileEncoding::Gb18030),
                FileEncoding::Gb18030,
                true,
            ),
            enc_act(
                "enc.reopen.gbk",
                "使用 ANSI / GBK 编码",
                false,
                active_enc == Some(FileEncoding::Gbk),
                FileEncoding::Gbk,
                true,
            ),
            enc_act(
                "enc.reopen.utf16be",
                "使用 UTF-16 Big Endian 编码",
                false,
                active_enc == Some(FileEncoding::Utf16Be),
                FileEncoding::Utf16Be,
                true,
            ),
            enc_act(
                "enc.reopen.utf16le",
                "使用 UTF-16 Little Endian 编码",
                false,
                active_enc == Some(FileEncoding::Utf16Le),
                FileEncoding::Utf16Le,
                true,
            ),
            enc_act(
                "enc.convert.utf8",
                "转为 UTF-8 编码",
                true,
                false,
                FileEncoding::Utf8,
                false,
            ),
            enc_act(
                "enc.convert.utf8bom",
                "转为 UTF-8-BOM 编码",
                false,
                false,
                FileEncoding::Utf8Bom,
                false,
            ),
            enc_act(
                "enc.convert.gb18030",
                "转为 GB18030 编码",
                false,
                false,
                FileEncoding::Gb18030,
                false,
            ),
            enc_act(
                "enc.convert.gbk",
                "转为 ANSI / GBK 编码",
                false,
                false,
                FileEncoding::Gbk,
                false,
            ),
            enc_act(
                "enc.convert.utf16be",
                "转为 UTF-16 Big Endian 编码",
                false,
                false,
                FileEncoding::Utf16Be,
                false,
            ),
            enc_act(
                "enc.convert.utf16le",
                "转为 UTF-16 Little Endian 编码",
                false,
                false,
                FileEncoding::Utf16Le,
                false,
            ),
            act("file.export_html", "导出为 HTML...", "", false, false),
            act(
                "file.change_encoding",
                "更多编码字符集与字节估算...",
                "",
                true,
                false,
            ),
        ],
        Some(TitleMenuKind::Tools) => vec![
            act(
                "sidebar.search",
                "查找面板（工作区搜索 / 替换）",
                "",
                false,
                false,
            ),
            act("sidebar.symbols", "文档符号 / 函数列表", "", false, false),
            act("sidebar.git", "Git 状态面板", "", false, false),
            act("lsp.completion", "LSP 补全", "Ctrl+Space", true, false),
            act("lsp.goto_definition", "LSP 跳转定义", "F12", false, false),
            act("git.diff", "查看当前文件 diff", "", true, false),
            act("git.refresh", "刷新 Git 状态", "", false, false),
            act(
                "sidebar.plugins",
                "插件管理器 (QuickJS / Rust)",
                "",
                true,
                false,
            ),
            act("plugin.rescan", "重新扫描插件目录", "", false, false),
            act("plugin.open_folder", "打开插件目录", "", false, false),
            act("plugin.install", "从文件夹安装插件...", "", false, false),
            act("sidebar.mcp", "MCP Client & Server 管理", "", false, false),
            act(
                "mcp.simulate_approval",
                "测试 MCP 工具审批流",
                "",
                true,
                false,
            ),
            act(
                "palette.open",
                "命令面板",
                "Ctrl+K / Ctrl+Shift+P",
                false,
                false,
            ),
            act("help.check_update", "检查更新...", "", false, false),
            act("help.apply_update", "下载并安装更新", "", true, false),
        ],
        Some(TitleMenuKind::Ai) => vec![
            act(
                "view.toggle_ai",
                "打开 / 隐藏 AI 助手面板",
                "Ctrl+L",
                false,
                app.ai_panel_open,
            ),
            act("ai.explain", "AI 解释当前代码", "", false, false),
            act("ai.refactor", "AI 生成重构 Diff 建议", "", false, false),
        ],
        None => Vec::new(),
    };

    div()
        .h(px(40.))
        .w_full()
        .px_3()
        .flex()
        .items_center()
        .justify_between()
        .border_b_1()
        .border_color(color(p.border))
        .bg(color(p.bg_surface))
        .relative()
        // Left: Brand + Native Menu
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .id("titlebar-drag-brand")
                        .flex()
                        .items_center()
                        .gap_2()
                        .pr_1()
                        // 自绘标题栏：品牌区即窗口拖拽区（双击最大化由系统处理）。
                        .window_control_area(WindowControlArea::Drag)
                        .on_mouse_down(
                            gpui_kit::MouseButton::Left,
                            cx.listener(|_this, _: &gpui_kit::MouseDownEvent, window, _cx| {
                                window.start_window_move();
                            }),
                        )
                        .child(render_icon(LeIcon::BrandLogo, 18., p.accent))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(color(p.text_primary))
                                .child("Oxide"),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(2.))
                        .children(menus.iter().map(|&(kind, label)| {
                            let is_open = app.open_title_menu == Some(kind);
                            let trigger = div()
                                .id(SharedString::from(format!("menu-btn-{label}")))
                                .cursor_pointer()
                                .px_2()
                                .py_1()
                                .rounded(px(4.))
                                .text_size(px(12.))
                                .when(is_open, |el| {
                                    el.bg(color(p.bg_hover)).text_color(color(p.text_primary))
                                })
                                .when(!is_open, |el| el.text_color(color(p.text_secondary)))
                                .hover(|s| {
                                    s.bg(color(p.bg_hover)).text_color(color(p.text_primary))
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.open_title_menu = if this.open_title_menu == Some(kind) {
                                        None
                                    } else {
                                        Some(kind)
                                    };
                                    cx.notify();
                                }))
                                .child(label);

                            // GPUI 没有 z-index：下拉菜单必须走延迟绘制（Popup），才能浮在编辑器之上。
                            Popup::new(
                                SharedString::from(format!("menu-dropdown-{label}")),
                                trigger,
                            )
                            .offset(px(4.))
                            .when(is_open, |popup| {
                                popup.content(
                                    div()
                                        .w(px(264.))
                                        .py_1()
                                        .rounded(px(6.))
                                        .border_1()
                                        .border_color(color(p.border_strong))
                                        .bg(color(p.bg_surface))
                                        .shadow_lg()
                                        .children(dropdown_items.iter().enumerate().map(
                                            |(idx, item)| {
                                                let cmd_id = item.id;
                                                let enc_action = item.encoding;
                                                div()
                                                .flex()
                                                .flex_col()
                                                .when(item.divider, |d| {
                                                    d.child(
                                                        div()
                                                            .my_1()
                                                            .border_t_1()
                                                            .border_color(color(p.border)),
                                                    )
                                                })
                                                .child(
                                                    div()
                                                        .id(SharedString::from(format!(
                                                            "menu-item-{idx}-{cmd_id}"
                                                        )))
                                                        .cursor_pointer()
                                                        .px_3()
                                                        .py(px(5.))
                                                        .flex()
                                                        .items_center()
                                                        .justify_between()
                                                        .gap_2()
                                                        .text_size(px(12.))
                                                        .text_color(color(p.text_primary))
                                                        .hover(|s| s.bg(color(p.accent_soft)))
                                                        .on_click(cx.listener(
                                                            move |this, _, window, cx| {
                                                                this.open_title_menu = None;
                                                                if let Some((enc, reopen_only)) =
                                                                    enc_action
                                                                {
                                                                    if let Some(doc_id) = this
                                                                        .active_doc_id()
                                                                        .map(ToOwned::to_owned)
                                                                    {
                                                                        this.change_doc_encoding(
                                                                            &doc_id,
                                                                            enc,
                                                                            reopen_only,
                                                                        );
                                                                    }
                                                                } else {
                                                                    this.execute_command(
                                                                        cmd_id, window, cx,
                                                                    );
                                                                }
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .items_center()
                                                                .gap_2()
                                                                .child(
                                                                    div()
                                                                        .w(px(14.))
                                                                        .flex()
                                                                        .items_center()
                                                                        .justify_center()
                                                                        .when(item.checked, |el| {
                                                                            el.child(render_icon(
                                                                                LeIcon::Check,
                                                                                12.,
                                                                                p.accent,
                                                                            ))
                                                                        })
                                                                        .when(
                                                                            !item.checked
                                                                                && item.bullet,
                                                                            |el| {
                                                                                el.text_size(px(
                                                                                    10.,
                                                                                ))
                                                                                .text_color(color(
                                                                                    p.accent,
                                                                                ))
                                                                                .child("●")
                                                                            },
                                                                        ),
                                                                )
                                                                .child(item.label),
                                                        )
                                                        .when(!item.shortcut.is_empty(), |el| {
                                                            el.child(
                                                                div()
                                                                    .font_family(
                                                                        crate::fonts::mono(),
                                                                    )
                                                                    .text_size(px(11.))
                                                                    .text_color(color(p.text_muted))
                                                                    .child(item.shortcut),
                                                            )
                                                        }),
                                                )
                                            },
                                        )),
                                )
                            })
                        })),
                ),
        )
        // 可拖拽的弹性空白（左）
        .child(titlebar_drag_spacer(cx, "left"))
        // Center: Workspace Switcher & Command Palette Trigger
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .flex_1()
                .max_w(px(440.))
                .child(
                    div()
                        .id("workspace-mode-btn")
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(10.))
                        .py_1()
                        .rounded(px(4.))
                        .border_1()
                        .border_color(color(p.border))
                        .bg(color(p.bg_elevated))
                        .hover(|s| s.bg(color(p.bg_hover)))
                        .text_size(px(12.))
                        .text_color(color(p.text_secondary))
                        // 工作区切换：直接开系统目录选择框（以前这里会造几个演示标签页）
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.pick_folder_native(cx);
                            cx.notify();
                        }))
                        .child(render_icon(LeIcon::FolderGit2, 14., p.accent))
                        .child(
                            app.workspace_root
                                .as_ref()
                                .and_then(|root| root.file_name())
                                .map(|name| name.to_string_lossy().into_owned())
                                .unwrap_or_else(|| "打开工作区...".to_string()),
                        )
                        .child(render_icon(LeIcon::ChevronDown, 12., p.text_muted)),
                )
                .child(
                    div()
                        .id("command-palette-trigger")
                        .cursor_pointer()
                        .flex_1()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .px(px(10.))
                        .py_1()
                        .rounded(px(4.))
                        .border_1()
                        .border_color(color(p.border))
                        .bg(color(p.bg_elevated))
                        .hover(|s| s.border_color(color(p.border_strong)))
                        .text_size(px(12.))
                        .text_color(color(p.text_muted))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.palette_open = true;
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(render_icon(LeIcon::Search, 14., p.text_muted))
                                .child("搜索文件或执行命令..."),
                        )
                        .child(
                            div()
                                .font_family(crate::fonts::mono())
                                .text_size(px(10.))
                                .px_1()
                                .py(px(1.))
                                .rounded(px(3.))
                                .border_1()
                                .border_color(color(p.border))
                                .bg(color(p.bg_surface))
                                .text_color(color(p.text_secondary))
                                .child("Ctrl+K"),
                        ),
                ),
        )
        .child(titlebar_drag_spacer(cx, "right"))
        // Right: Layout toggles + AI Entry + Theme Switch
        .child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .id("toggle-sidebar-btn")
                        .cursor_pointer()
                        .p(px(6.))
                        .rounded(px(4.))
                        .when(app.sidebar_open, |el| el.bg(color(p.bg_active)))
                        .hover(|s| s.bg(color(p.bg_hover)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.sidebar_open = !this.sidebar_open;
                            cx.notify();
                        }))
                        .child(render_icon(
                            LeIcon::PanelLeft,
                            16.,
                            if app.sidebar_open {
                                p.text_primary
                            } else {
                                p.text_muted
                            },
                        )),
                )
                .child(
                    div()
                        .id("toggle-split-btn")
                        .cursor_pointer()
                        .p(px(6.))
                        .rounded(px(4.))
                        .when(app.split_direction != SplitDirection::None, |el| {
                            el.bg(color(p.bg_active))
                        })
                        .hover(|s| s.bg(color(p.bg_hover)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_split();
                            cx.notify();
                        }))
                        .child(render_icon(
                            LeIcon::Columns2,
                            16.,
                            if app.split_direction != SplitDirection::None {
                                p.text_primary
                            } else {
                                p.text_muted
                            },
                        )),
                )
                .child(
                    div()
                        .id("toggle-bottom-btn")
                        .cursor_pointer()
                        .p(px(6.))
                        .rounded(px(4.))
                        .when(app.bottom_panel_open, |el| el.bg(color(p.bg_active)))
                        .hover(|s| s.bg(color(p.bg_hover)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.bottom_panel_open = !this.bottom_panel_open;
                            cx.notify();
                        }))
                        .child(render_icon(
                            LeIcon::PanelBottom,
                            16.,
                            if app.bottom_panel_open {
                                p.text_primary
                            } else {
                                p.text_muted
                            },
                        )),
                )
                .child(div().w(px(1.)).h(px(16.)).mx_1().bg(color(p.border)))
                .child(
                    div()
                        .id("toggle-ai-btn")
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(10.))
                        .py_1()
                        .rounded(px(4.))
                        .text_size(px(12.))
                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                        .when(app.ai_panel_open, |el| {
                            el.bg(color(p.accent)).text_color(color(p.accent_fg))
                        })
                        .when(!app.ai_panel_open, |el| {
                            el.bg(color(p.bg_elevated))
                                .border_1()
                                .border_color(color(p.border))
                                .text_color(color(p.text_primary))
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.ai_panel_open = !this.ai_panel_open;
                            cx.notify();
                        }))
                        .child(render_icon(
                            LeIcon::Sparkles,
                            14.,
                            if app.ai_panel_open {
                                p.accent_fg
                            } else {
                                p.text_primary
                            },
                        ))
                        .child("AI 助手"),
                )
                .child(
                    div()
                        .id("cycle-theme-btn")
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_2()
                        .py_1()
                        .rounded(px(4.))
                        .text_size(px(12.))
                        .text_color(color(p.text_secondary))
                        .hover(|s| s.bg(color(p.bg_hover)).text_color(color(p.text_primary)))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.cycle_theme(window, cx);
                        }))
                        .child(render_icon(theme_icon, 14., p.text_secondary))
                        .child(app.settings.theme.label()),
                )
                // 窗口控制：无边框窗口由应用自绘最小化 / 最大化 / 关闭
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(2.))
                        .ml_2()
                        .child(
                            div()
                                .id("window-minimize")
                                .w(px(30.))
                                .h(px(24.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(4.))
                                .hover(|s| s.bg(color(p.bg_hover)))
                                .window_control_area(WindowControlArea::Min)
                                .on_click(cx.listener(|_this, _, window, _cx| {
                                    window.minimize_window();
                                }))
                                .child(render_icon(LeIcon::Minus, 13., p.text_secondary)),
                        )
                        .child(
                            div()
                                .id("window-maximize")
                                .w(px(30.))
                                .h(px(24.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(4.))
                                .hover(|s| s.bg(color(p.bg_hover)))
                                .window_control_area(WindowControlArea::Max)
                                .on_click(cx.listener(|_this, _, window, _cx| {
                                    window.zoom_window();
                                }))
                                .child(
                                    div()
                                        .w(px(9.))
                                        .h(px(9.))
                                        .rounded(px(1.))
                                        .border_1()
                                        .border_color(color(p.text_secondary)),
                                ),
                        )
                        .child(
                            div()
                                .id("window-close")
                                .w(px(30.))
                                .h(px(24.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(4.))
                                .hover(|s| s.bg(color(p.danger)).text_color(color(p.accent_fg)))
                                .window_control_area(WindowControlArea::Close)
                                .on_click(cx.listener(|_this, _, window, _cx| {
                                    window.remove_window();
                                }))
                                .child(render_icon(LeIcon::X, 13., p.text_secondary)),
                        ),
                ),
        )
}

/// 标题栏里的可拖拽空白：既是系统拖拽区（HTCAPTION），也有 GPUI 侧的兜底移动。
fn titlebar_drag_spacer(cx: &mut Context<OxideApp>, side: &'static str) -> impl IntoElement {
    div()
        .id(SharedString::from(format!("titlebar-drag-{side}")))
        .flex_1()
        .min_w(px(8.))
        .h_full()
        .window_control_area(WindowControlArea::Drag)
        .on_mouse_down(
            gpui_kit::MouseButton::Left,
            cx.listener(|_this, _: &gpui_kit::MouseDownEvent, window, _cx| {
                window.start_window_move();
            }),
        )
}
