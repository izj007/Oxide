use crate::app::OxideApp;
use crate::theme_ext::color;
use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled, div, px,
};
use oxide_core::FileEncoding;
use oxide_theme::ThemeMode;

fn render_toggle_row(
    app: &OxideApp,
    cx: &mut Context<OxideApp>,
    id: &'static str,
    title: &'static str,
    desc: &'static str,
    value: bool,
    on_toggle: fn(&mut OxideApp),
) -> impl IntoElement {
    let p = app.palette();
    div()
        .p_3()
        .rounded(px(6.))
        .border_1()
        .border_color(color(p.border))
        .bg(color(p.bg_surface))
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                        .text_color(color(p.text_primary))
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(color(p.text_muted))
                        .child(desc),
                ),
        )
        .child(
            div()
                .id(SharedString::from(format!("set-tgl-{id}")))
                .cursor_pointer()
                .px(px(10.))
                .py_1()
                .rounded(px(4.))
                .text_size(px(11.5))
                .font_family(crate::fonts::mono())
                .bg(if value {
                    color(p.accent)
                } else {
                    color(p.bg_elevated)
                })
                .text_color(if value {
                    color(p.accent_fg)
                } else {
                    color(p.text_secondary)
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    on_toggle(this);
                    cx.notify();
                }))
                .child(if value { "已启用" } else { "已关闭" }),
        )
}

pub fn render_settings_view(app: &OxideApp, cx: &mut Context<OxideApp>) -> impl IntoElement {
    let p = app.palette();

    div()
        .id("settings-scroll")
        .size_full()
        .overflow_y_scroll()
        .bg(color(p.bg_editor))
        .p_6()
        .child(
            div()
                .max_w(px(760.))
                .mx_auto()
                .flex()
                .flex_col()
                .gap_5()
                .child(
                    div()
                        .pb_3()
                        .border_b_1()
                        .border_color(color(p.border))
                        .child(div().text_size(px(18.)).font_weight(gpui_kit::FontWeight::SEMIBOLD).text_color(color(p.text_primary)).child("Oxide 首选项与设置"))
                        .child(div().mt_1().text_size(px(12.)).text_color(color(p.text_muted)).child("配置保存于 oxide.toml，支持主题、轻量布局、文件编码、系统集成与 AI/MCP 安全边界。")),
                )
                // Theme selector
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(div().text_size(px(13.)).font_weight(gpui_kit::FontWeight::SEMIBOLD).text_color(color(p.text_primary)).child("界面主题 (Theme)"))
                        .child(
                            div().flex().gap_2().children([ThemeMode::Dark, ThemeMode::Light, ThemeMode::HighContrast].into_iter().map(|mode| {
                                let active = app.settings.theme == mode;
                                div()
                                    .id(SharedString::from(format!("set-theme-{mode:?}")))
                                    .cursor_pointer()
                                    .px_3()
                                    .py(px(6.))
                                    .rounded(px(6.))
                                    .border_1()
                                    .border_color(if active { color(p.accent) } else { color(p.border) })
                                    .bg(if active { color(p.accent_soft) } else { color(p.bg_surface) })
                                    .text_size(px(12.))
                                    .text_color(if active { color(p.accent) } else { color(p.text_primary) })
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.set_theme(mode, window, cx);
                                    }))
                                    .child(mode.label())
                            })),
                        ),
                )
                // 系统集成：右键菜单注册（不依赖安装包）
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(color(p.text_primary))
                                .child("系统集成 (System Integration)"),
                        )
                        .child(
                            div()
                                .p_3()
                                .rounded(px(6.))
                                .border_1()
                                .border_color(color(p.border))
                                .bg(color(p.bg_surface))
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_3()
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(2.))
                                                .child(
                                                    div()
                                                        .text_size(px(12.5))
                                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                                        .text_color(color(p.text_primary))
                                                        .child("资源管理器右键菜单"),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.5))
                                                        .text_color(color(p.text_muted))
                                                        .child("在文件/文件夹右键里加「用 Oxide 打开」。只写 HKCU，零管理员权限，不装安装包也能用"),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .id("set-context-menu")
                                                .cursor_pointer()
                                                .px(px(10.))
                                                .py_1()
                                                .rounded(px(4.))
                                                .text_size(px(11.5))
                                                .font_family(crate::fonts::mono())
                                                .bg(if app.shell_registered { color(p.accent) } else { color(p.bg_elevated) })
                                                .text_color(if app.shell_registered { color(p.accent_fg) } else { color(p.text_secondary) })
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.toggle_context_menu(cx);
                                                }))
                                                .child(if app.shell_registered { "已启用，点击移除" } else { "未启用，点击注册" }),
                                        ),
                                )
                                // 当前程序路径：移动过 exe 之后"注册指向旧路径"是最常见的坑
                                .child(
                                    div()
                                        .font_family(crate::fonts::mono())
                                        .text_size(px(10.5))
                                        .text_color(color(p.text_muted))
                                        .child(format!(
                                            "当前程序：{}",
                                            std::env::current_exe()
                                                .map(|p| p.display().to_string())
                                                .unwrap_or_else(|_| "未知".to_string())
                                        )),
                                )
                                .when_some(app.shell_command.clone(), |el, cmd| {
                                    el.child(
                                        div()
                                            .font_family(crate::fonts::mono())
                                            .text_size(px(10.5))
                                            .text_color(color(if app.shell_target_current { p.text_muted } else { p.warning }))
                                            .child(format!("已注册指向：{cmd}")),
                                    )
                                })
                                .when(app.shell_registered && !app.shell_target_current, |el| {
                                    el.child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap_2()
                                            .p_2()
                                            .rounded(px(4.))
                                            .bg(color(p.bg_elevated))
                                            .child(
                                                div()
                                                    .text_size(px(11.))
                                                    .text_color(color(p.warning))
                                                    .child("注册项指向的不是当前这个 exe（程序被移动或改过名），点右侧按当前路径重新写一遍"),
                                            )
                                            .child(
                                                div()
                                                    .id("set-context-menu-refresh")
                                                    .cursor_pointer()
                                                    .px_2()
                                                    .py(px(2.))
                                                    .rounded(px(4.))
                                                    .bg(color(p.accent_soft))
                                                    .text_color(color(p.accent))
                                                    .text_size(px(11.))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.install_context_menu();
                                                        this.notify_status("已按当前路径重新注册右键菜单", cx);
                                                        cx.notify();
                                                    }))
                                                    .child("重新注册"),
                                            ),
                                    )
                                }),
                        ),
                )
                // 更新：检查 GitHub Releases、下载并替换当前程序
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(color(p.text_primary))
                                .child("更新 (Updates)"),
                        )
                        .child(
                            div()
                                .p_3()
                                .rounded(px(6.))
                                .border_1()
                                .border_color(color(p.border))
                                .bg(color(p.bg_surface))
                                .flex()
                                .flex_col()
                                .gap_2()
                                // 版本 + 状态
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_3()
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(2.))
                                                .child(
                                                    div()
                                                        .text_size(px(12.5))
                                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                                        .text_color(color(p.text_primary))
                                                        .child(format!("当前版本 v{}", env!("CARGO_PKG_VERSION"))),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.5))
                                                        .text_color(color(if app.update_state.has_update() { p.accent } else { p.text_muted }))
                                                        .child(app.update_state.label()),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .id("set-check-update")
                                                .cursor_pointer()
                                                .px(px(10.))
                                                .py_1()
                                                .rounded(px(4.))
                                                .text_size(px(11.5))
                                                .bg(color(p.bg_elevated))
                                                .text_color(color(p.text_secondary))
                                                .hover(|s| s.bg(color(p.bg_hover)))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.check_update(cx);
                                                    cx.notify();
                                                }))
                                                .child("检查更新"),
                                        ),
                                )
                                // 安装按钮：只有发现新版本时才高亮
                                .when(app.update_state.has_update(), |el| {
                                    el.child(
                                        div()
                                            .id("set-apply-update")
                                            .cursor_pointer()
                                            .px_3()
                                            .py(px(5.))
                                            .rounded(px(4.))
                                            .bg(color(p.accent))
                                            .text_color(color(p.accent_fg))
                                            .text_size(px(11.5))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.apply_update(cx);
                                                cx.notify();
                                            }))
                                            .child("下载并安装（完成后自动重启）"),
                                    )
                                })
                                // 更新源
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(color(p.text_secondary))
                                                .child("GitHub API 地址"),
                                        )
                                        .child(Input::new(&app.update_api_input)),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(color(p.text_secondary))
                                                .child("下载镜像前缀（GitHub 访问慢时用，例如 https://ghfast.top/）"),
                                        )
                                        .child(Input::new(&app.update_mirror_input)),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.5))
                                        .text_color(color(p.text_muted))
                                        .child("镜像只影响下载地址；API 地址换成镜像的 API 代理可加速版本检查。留空表示直连 GitHub。"),
                                ),
                        ),
                )
                // Font size
                .child(
                    div()
                        .p_3()
                        .rounded(px(6.))
                        .border_1()
                        .border_color(color(p.border))
                        .bg(color(p.bg_surface))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_size(px(12.5)).text_color(color(p.text_primary)).child("编辑器字号 (px)"))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .id("font-dec")
                                        .cursor_pointer()
                                        .px_2()
                                        .py_1()
                                        .rounded(px(4.))
                                        .bg(color(p.bg_elevated))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.settings.font_size = this.settings.font_size.saturating_sub(1).max(11);
                                            cx.notify();
                                        }))
                                        .child("-"),
                                )
                                .child(div().font_family(crate::fonts::mono()).text_size(px(12.5)).child(format!("{} px", app.settings.font_size)))
                                .child(
                                    div()
                                        .id("font-inc")
                                        .cursor_pointer()
                                        .px_2()
                                        .py_1()
                                        .rounded(px(4.))
                                        .bg(color(p.bg_elevated))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.settings.font_size = (this.settings.font_size + 1).min(24);
                                            cx.notify();
                                        }))
                                        .child("+"),
                                ),
                        ),
                )
                // Default Encoding
                .child(
                    div()
                        .p_3()
                        .rounded(px(6.))
                        .border_1()
                        .border_color(color(p.border))
                        .bg(color(p.bg_surface))
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(div().text_size(px(12.5)).text_color(color(p.text_primary)).child("新建文件默认字符编码"))
                        .child(div().flex().flex_wrap().gap_1().children(FileEncoding::ALL.iter().map(|&enc| {
                            let active = app.settings.default_encoding == enc;
                            div()
                                .id(SharedString::from(format!("def-enc-{}", enc.label())))
                                .cursor_pointer()
                                .px_2()
                                .py(px(3.))
                                .rounded(px(4.))
                                .border_1()
                                .border_color(if active { color(p.accent) } else { color(p.border) })
                                .bg(if active { color(p.accent_soft) } else { color(p.bg_elevated) })
                                .font_family(crate::fonts::mono())
                                .text_size(px(11.))
                                .text_color(if active { color(p.accent) } else { color(p.text_secondary) })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.settings.default_encoding = enc;
                                    cx.notify();
                                }))
                                .child(enc.label())
                        }))),
                )
                .child(render_toggle_row(app, cx, "activitybar", "显示最左侧活动栏 (Activity Bar)", "默认隐藏以保持轻量工作区；开启后在最左侧显示垂直图标导航", app.settings.show_activity_bar, |a| a.settings.show_activity_bar = !a.settings.show_activity_bar))
                .child(render_toggle_row(app, cx, "wordwrap", "自动换行 (Word Wrap)", "超出视口宽度时自动折行显示", app.settings.word_wrap, |a| a.settings.word_wrap = !a.settings.word_wrap))
                .child(render_toggle_row(app, cx, "minimap", "代码缩略图 (Minimap)", "在编辑区右侧展示全局代码位置概览", app.settings.minimap, |a| a.settings.minimap = !a.settings.minimap))
                .child(render_toggle_row(app, cx, "whitespace", "显示空白字符与换行符", "可视化空格 (·)、制表符 (⇥) 与行尾标记", app.settings.show_whitespace, |a| a.settings.show_whitespace = !a.settings.show_whitespace))
                .child(render_toggle_row(app, cx, "approval", "AI / MCP 编辑需用户 Diff 审批", "强制所有 AI ProposedEdit 与外部 MCP 编辑进入审批弹窗", app.settings.require_edit_approval, |a| a.settings.require_edit_approval = !a.settings.require_edit_approval)),
        )
}
