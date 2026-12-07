use crate::app::{LoadingJob, OxideApp, SETTINGS_DOC_ID, human_bytes};
use crate::icons::{LeIcon, render_icon};
use crate::theme_ext::color;
use crate::ui::markdown_preview::render_markdown_preview;
use crate::ui::settings_view::render_settings_view;
use crate::ui::wrap;
use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, Context, Focusable as _, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled, div, px,
};
use oxide_core::{
    EditorDocument, EditorPaneState, FindBarMode, MarkColor, MarkdownViewMode, PaneId,
    SplitDirection,
};
use oxide_search::find_matches_in_text;
use oxide_syntax::SyntaxTokenKind;

/// 计算当前需要绘制的行窗口（虚拟化）：大文件只画可视区域附近的几十行。
///
/// 单位是**视觉行**——开了自动换行之后一个逻辑行可能占好几行，
/// 滚动位置、行高、内边距全部按视觉行算，逻辑行只在取文本和显示行号时才出现。
fn visible_row_window(
    handle: &gpui_kit::ScrollHandle,
    row_h: f32,
    total_rows: usize,
) -> (usize, usize) {
    if total_rows <= 400 {
        return (0, total_rows);
    }
    let row_h = row_h.max(1.0);
    let viewport = f32::from(handle.bounds().size.height);
    // 首帧拿不到容器高度时，先按 60 行渲染，滚动后自然收敛。
    let viewport = if viewport > 1.0 {
        viewport
    } else {
        row_h * 60.0
    };
    let offset = -f32::from(handle.offset().y);
    let first = ((offset / row_h).floor() as isize - 8).max(0) as usize;
    let first = first.min(total_rows.saturating_sub(1));
    let count = ((viewport / row_h).ceil() as usize + 16).min(total_rows - first);
    (first, count)
}

/// 拖着选区拖到视口上下边界之外时，一次该滚多少像素。
///
/// 越界越远滚得越快（最多 5 行），让"拖着不放"能快速跨过一屏；
/// 在视口内返回 0。抽成纯函数是为了能单测——GUI 里的事件注入在沙箱里不可靠。
pub fn drag_scroll_step(pointer_y: f32, top: f32, bottom: f32, row_h: f32) -> f32 {
    let row_h = row_h.max(1.0);
    if pointer_y < top {
        -((top - pointer_y) / row_h).clamp(1.0, 5.0) * row_h
    } else if pointer_y > bottom {
        ((pointer_y - bottom) / row_h).clamp(1.0, 5.0) * row_h
    } else {
        0.0
    }
}

/// 把目标偏移夹到 `[0, 内容高 - 视口高]`。
pub fn clamp_scroll_offset(current: f32, step: f32, content_h: f32, viewport_h: f32) -> f32 {
    let max_offset = (content_h - viewport_h).max(0.0);
    (current + step).clamp(0.0, max_offset)
}

/// 按字符区间切一段 token。渲染只画 token 里的字，所以切完还要把区间外的丢掉。
fn slice_tokens(
    toks: &[oxide_syntax::SyntaxToken],
    start: usize,
    end: usize,
) -> Vec<oxide_syntax::SyntaxToken> {
    let mut out = Vec::new();
    let mut cursor = 0usize;
    for tok in toks {
        let len = tok.text.chars().count();
        let from = cursor.max(start);
        let to = (cursor + len).min(end);
        if from < to {
            let text: String = tok
                .text
                .chars()
                .skip(from - cursor)
                .take(to - from)
                .collect();
            out.push(oxide_syntax::SyntaxToken {
                text,
                kind: tok.kind,
            });
        }
        cursor += len;
        if cursor >= end {
            break;
        }
    }
    out
}

/// 渲染几何：行号槽宽度、行内左内边距、正文顶部内边距。
/// 这三个常量同时用于绘制与鼠标命中测试，必须与 JSX 里的样式完全一致。
pub const GUTTER_W: f32 = 52.0;
pub const ROW_PAD_X: f32 = 8.0;
pub const PAD_TOP: f32 = 8.0;

fn token_color(kind: SyntaxTokenKind, p: &oxide_theme::LeThemePalette) -> oxide_theme::RgbaColor {
    match kind {
        SyntaxTokenKind::Plain => p.text_primary,
        SyntaxTokenKind::Keyword => p.syntax.keyword,
        SyntaxTokenKind::Type => p.syntax.ty,
        SyntaxTokenKind::Function => p.syntax.function,
        SyntaxTokenKind::String => p.syntax.string,
        SyntaxTokenKind::Number => p.syntax.number,
        SyntaxTokenKind::Comment => p.syntax.comment,
        SyntaxTokenKind::Macro => p.syntax.macro_call,
        SyntaxTokenKind::Operator => p.syntax.operator,
        SyntaxTokenKind::Property => p.syntax.property,
    }
}

/// 把一行拆成"同色 + 同选区状态"的片段，并在字符位置插入光标。
///
/// `caret` / `sel` 都是以 0 起始的**字符**下标；光标用负边距抵消自身宽度，不会推挤后面的文字。
fn render_line_content(
    toks: Vec<oxide_syntax::SyntaxToken>,
    carets: &[usize],
    sels: &[(usize, usize)],
    bracket: Option<(usize, usize)>,
    caret_color: gpui_kit::Rgba,
    caret_h: f32,
    sel_bg: gpui_kit::Rgba,
    p: &oxide_theme::LeThemePalette,
) -> Vec<AnyElement> {
    let mut chars: Vec<char> = Vec::new();
    let mut colors: Vec<oxide_theme::RgbaColor> = Vec::new();
    for tok in toks {
        let c = token_color(tok.kind, p);
        for ch in tok.text.chars() {
            chars.push(ch);
            colors.push(c);
        }
    }

    let mut out: Vec<AnyElement> = Vec::new();
    let mut buf = String::new();
    let mut buf_color: Option<oxide_theme::RgbaColor> = None;
    let mut buf_sel = false;
    let mut buf_bracket = false;
    // 括号配对用"强调底色"，与选区底色区分开（选区是主色淡底，这里是描边那种淡灰蓝）
    let bracket_bg = color(p.accent_soft);

    let caret_element = |color: gpui_kit::Rgba, h: f32| {
        div()
            .flex_none()
            .w(px(2.))
            .ml(px(-2.))
            .h(px(h))
            .bg(color)
            .into_any_element()
    };

    let has_caret = |i: usize| carets.contains(&i);
    let in_sel = |i: usize| sels.iter().any(|&(s, e)| i >= s && i < e);
    let on_bracket = |i: usize| bracket.is_some_and(|(s, e)| i >= s && i < e);
    for (i, ch) in chars.iter().enumerate() {
        if has_caret(i) {
            if !buf.is_empty() {
                let mut el = div()
                    .text_color(color(buf_color.unwrap_or(p.text_primary)))
                    .child(buf.clone());
                if buf_bracket {
                    el = el.bg(bracket_bg);
                } else if buf_sel {
                    el = el.bg(sel_bg);
                }
                out.push(el.into_any_element());
                buf.clear();
                buf_color = None;
            }
            out.push(caret_element(caret_color, caret_h));
        }
        let c = colors[i];
        let selected = in_sel(i);
        let bracketed = on_bracket(i);
        if buf_color != Some(c) || buf_sel != selected || buf_bracket != bracketed {
            if !buf.is_empty() {
                let mut el = div()
                    .text_color(color(buf_color.unwrap_or(p.text_primary)))
                    .child(buf.clone());
                if buf_bracket {
                    el = el.bg(bracket_bg);
                } else if buf_sel {
                    el = el.bg(sel_bg);
                }
                out.push(el.into_any_element());
                buf.clear();
            }
            buf_color = Some(c);
            buf_sel = selected;
            buf_bracket = bracketed;
        }
        buf.push(*ch);
    }

    if !buf.is_empty() {
        let mut el = div()
            .text_color(color(buf_color.unwrap_or(p.text_primary)))
            .child(buf);
        if buf_bracket {
            el = el.bg(bracket_bg);
        } else if buf_sel {
            el = el.bg(sel_bg);
        }
        out.push(el.into_any_element());
    }
    if has_caret(chars.len()) {
        out.push(caret_element(caret_color, caret_h));
    }
    out
}

/// 点击换算的临时跟踪：`OXIDE_TRACE_CLICK=1` 时把收到的坐标、量出来的字宽、
/// 命中的字符边界写进 `%TEMP%\oxide-click.log`。
///
/// 定位"点这儿光标却落在下一个字符"这类差一问题时，光看代码没用——
/// 得知道窗口实际塞进来的是哪个坐标，以及它和字形位置差了多少。
pub(crate) fn trace_click(msg: &str) {
    if std::env::var_os("OXIDE_TRACE_CLICK").is_none() {
        return;
    }
    use std::io::Write as _;
    let path = std::env::temp_dir().join("oxide-click.log");
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(f, "{msg}");
    }
}

/// 把窗口坐标换算成文本位置：先按行高算出所在行，再用文本系统量出该行的字符宽度定位列。
///
/// 这里只对**被点到的那一行**做一次排版测量，拖拽时每帧最多一次，代价可以忽略。
pub fn caret_from_point(
    doc: &EditorDocument,
    font_size: f32,
    line_height: f32,
    window: &gpui_kit::Window,
    viewport: gpui_kit::Bounds<gpui_kit::Pixels>,
    scroll_offset_y: f32,
    scroll_offset_x: f32,
    layout: Option<&wrap::WrapLayout>,
    pos: gpui_kit::Point<gpui_kit::Pixels>,
) -> oxide_core::TextPos {
    let total = layout.map_or_else(|| doc.line_count().max(1), |l| l.total_rows().max(1));
    caret_from_point_segments(
        total,
        |idx| {
            // 没换行时"视觉行 == 逻辑行"；换行时查表拿到 (逻辑行, 段起, 段止)
            layout
                .and_then(|l| l.rows.get(idx))
                .map(|r| (r.line, r.start, r.end))
                .unwrap_or((idx, 0, usize::MAX))
        },
        |idx| {
            if doc.is_large() {
                doc.large_lines(idx, 1)
                    .pop()
                    .map(|(_, t)| t)
                    .unwrap_or_default()
            } else {
                doc.content.split('\n').nth(idx).unwrap_or("").to_string()
            }
        },
        font_size,
        line_height,
        window,
        viewport,
        scroll_offset_y,
        scroll_offset_x,
        pos,
    )
}

/// 按**视觉行**命中：`row_at` 把视觉行下标换成 (逻辑行, 段起字符, 段止字符)。
///
/// 自动换行时一个逻辑行会占很多视觉行，点击必须先定位到"哪一段"，
/// 再在段内做最近字符边界的吸附，最后的列号要加上段起点。
pub fn caret_from_point_segments(
    total_rows: usize,
    row_at: impl Fn(usize) -> (usize, usize, usize),
    line_at: impl Fn(usize) -> String,
    font_size: f32,
    line_height: f32,
    window: &gpui_kit::Window,
    viewport: gpui_kit::Bounds<gpui_kit::Pixels>,
    scroll_offset_y: f32,
    scroll_offset_x: f32,
    pos: gpui_kit::Point<gpui_kit::Pixels>,
) -> oxide_core::TextPos {
    let row_h = (font_size * line_height).max(1.0);
    // scroll_offset_y 是"内容往上滚了多少"（= -offset.y，正数）。
    // 之前这里是减号，滚动之后点哪儿都算成第 1 行 —— 纵向选择直接失效。
    let content_y = f32::from(pos.y) - f32::from(viewport.top()) + scroll_offset_y - PAD_TOP;
    let total = total_rows.max(1);
    let idx = ((content_y / row_h).floor().max(0.0) as usize).min(total - 1);

    let (line_idx, seg_start, seg_end) = row_at(idx);
    let full = line_at(line_idx);
    let line_len = full.chars().count();
    let start = seg_start.min(line_len);
    let end = if seg_end == usize::MAX {
        line_len
    } else {
        seg_end.min(line_len)
    };
    let text: String = full.chars().skip(start).take(end - start).collect();

    // 关掉换行时内容可以横向滚动，屏幕上的字比"内容坐标"左移了 -offset.x
    let local_x =
        f32::from(pos.x) - f32::from(viewport.left()) - ROW_PAD_X - GUTTER_W - scroll_offset_x;
    if local_x <= 0.0 || text.is_empty() {
        return oxide_core::TextPos::new(line_idx + 1, start + 1);
    }

    let font = gpui_kit::font(crate::fonts::mono());
    let run = gpui_kit::TextRun {
        len: text.len(),
        font,
        color: gpui_kit::Hsla::default(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let layout = window
        .text_system()
        .layout_line(text.clone(), px(font_size), &[run], None);

    // 取最近的字符边界，点字符左半边落在它前面，右半边落在它后面。
    let mut best_byte = 0usize;
    let mut best_dist = f32::MAX;
    for (byte, _) in text.char_indices() {
        let dx = (f32::from(layout.x_for_index(byte)) - local_x).abs();
        if dx < best_dist {
            best_dist = dx;
            best_byte = byte;
        }
    }
    let end_dx = (f32::from(layout.width) - local_x).abs();
    if end_dx < best_dist {
        best_byte = text.len();
    }

    let col = start + text[..best_byte].chars().count() + 1;
    trace_click(&format!(
        "hit font={} pos=({:.1},{:.1}) viewport=({:.1},{:.1}) scroll_y={:.1} row_h={:.1} line={} local_x={:.2} width={:.2} x_first={:.2} x_second={:.2} best_byte={} col={}",
        crate::fonts::mono(),
        f32::from(pos.x),
        f32::from(pos.y),
        f32::from(viewport.left()),
        f32::from(viewport.top()),
        scroll_offset_y,
        row_h,
        line_idx + 1,
        local_x,
        f32::from(layout.width),
        text.char_indices()
            .next()
            .map(|(b, _)| f32::from(layout.x_for_index(b)))
            .unwrap_or(0.0),
        text.char_indices()
            .nth(1)
            .map(|(b, _)| f32::from(layout.x_for_index(b)))
            .unwrap_or(0.0),
        best_byte,
        col
    ));
    oxide_core::TextPos::new(line_idx + 1, col)
}

fn render_source_canvas(
    app: &OxideApp,
    pane: &EditorPaneState,
    doc: &EditorDocument,
    cx: &mut Context<OxideApp>,
) -> AnyElement {
    let p = app.palette();
    let pane_id = pane.id;
    let is_focused = app.focused_pane == pane_id;
    let doc_id = doc.id.clone();
    let scroll_handle = match pane_id {
        PaneId::Primary => &app.editor_scroll_primary,
        PaneId::Secondary => &app.editor_scroll_secondary,
    };
    let row_h = (app.settings.font_size as f32) * app.settings.line_height;
    let total_lines = doc.line_count();

    // 自动换行：大文件映射视图不参与（全文扫描代价太高，一行一段按需取窗口）
    let wrap_cols = if app.settings.word_wrap && !doc.is_large() {
        app.wrap_cols(f32::from(scroll_handle.bounds().size.width))
    } else {
        0
    };
    let wrap_layout = (wrap_cols > 0).then(|| app.wrap_layout(doc, wrap_cols));
    let total_rows = wrap_layout.as_ref().map_or(total_lines, |l| l.total_rows());
    let (first_row, visible_rows) = visible_row_window(scroll_handle, row_h, total_rows);

    // 本帧要画的视觉行：换行时来自布局，否则一行一段（end = MAX 表示整行）
    let rows: Vec<wrap::Row> = match &wrap_layout {
        Some(layout) => layout
            .rows
            .iter()
            .skip(first_row)
            .take(visible_rows)
            .copied()
            .collect(),
        None => (first_row..(first_row + visible_rows).min(total_lines))
            .map(|idx| wrap::Row {
                line: idx,
                start: 0,
                end: usize::MAX,
            })
            .collect(),
    };

    // 只取本帧真正要用到的逻辑行文本（大文件走映射视图的按需读取）
    let first_needed = rows.first().map_or(0, |r| r.line);
    let last_needed = rows.last().map_or(first_needed, |r| r.line);
    let needed = last_needed + 1 - first_needed;
    let line_texts: Vec<String> = if doc.is_large() {
        doc.large_lines(first_needed, needed)
            .into_iter()
            .map(|(_, text)| text)
            .collect()
    } else {
        doc.content
            .split('\n')
            .skip(first_needed)
            .take(needed)
            .map(|line| line.to_string())
            .collect()
    };
    let line_text = |line: usize| -> &str {
        line_texts
            .get(line.saturating_sub(first_needed))
            .map(|text| text.as_str())
            .unwrap_or("")
    };

    let mark_rules = app.mark_rules_by_doc.get(&doc.id);
    let mut marked_lines: Vec<(usize, MarkColor)> = Vec::new();
    if let Some(rules) = mark_rules
        && !doc.is_large()
    {
        for rule in rules {
            let opts = oxide_search::SearchOptions {
                case_sensitive: rule.case_sensitive,
                whole_word: rule.whole_word,
                regex: rule.regex,
                include_glob: String::new(),
                respect_gitignore: false,
            };
            if let Ok(hits) = find_matches_in_text(&doc.content, &rule.query, &opts) {
                for h in hits {
                    marked_lines.push((h.line, rule.color));
                }
            }
        }
    }

    let padded_top = first_row as f32 * row_h;
    let padded_bottom = (total_rows.saturating_sub(first_row + rows.len())) as f32 * row_h;
    let caret_active = is_focused && !doc.read_only;
    let caret_color = color(p.accent);
    let sel_color = color(p.bg_selection);
    let caret_h = (row_h - 4.0).max(10.0);
    let selection = app
        .selection_for_doc(&doc.id)
        .filter(|s| !s.is_empty())
        .map(|s| s.ordered());

    let font_size = app.settings.font_size as f32;
    let line_height = app.settings.line_height;

    // 关掉换行时长行会被裁掉，需要横向滚动：撑开内容宽度并让容器可横向滚。
    // max_cols 来自同一份布局（cols=0 表示不折行，只统计列数），按版本缓存。
    let horizontal = wrap_cols == 0 && !doc.is_large();
    let content_width = if horizontal {
        let metrics = app.wrap_layout(doc, 0);
        ROW_PAD_X + GUTTER_W + metrics.max_cols as f32 * crate::fonts::cell_width(font_size) + 16.0
    } else {
        0.0
    };
    let handle_down = scroll_handle.clone();
    let handle_move = scroll_handle.clone();
    let handle_right = scroll_handle.clone();
    let doc_down = doc.id.clone();
    let doc_move = doc.id.clone();
    let doc_right = doc.id.clone();

    div()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .flex()
        .overflow_hidden()
        .child(
            div()
                .id(SharedString::from(format!("code-scroll-{pane_id:?}")))
                .flex_1()
                // min_w_0 不能少：flex 项的自动最小尺寸是内容宽度，缺了它内容会把容器撑大，
                // 而换行宽度又是从容器宽度算的 —— 就变成"越撑越宽/越挤越窄"的自反馈。
                .min_w_0()
                .min_h_0()
                .overflow_y_scroll()
                .when(horizontal, |el| el.overflow_x_scroll())
                .track_scroll(scroll_handle)
                .pt(px(PAD_TOP))
                .font_family(crate::fonts::mono())
                .text_size(px(font_size))
                // 左键按下：定位光标 + 开始新选区（可拖动框选）
                .on_mouse_down(
                    gpui_kit::MouseButton::Left,
                    cx.listener(move |this, event: &gpui_kit::MouseDownEvent, window, cx| {
                        let caret = match this.doc_by_id(&doc_down) {
                            Some(d) => {
                                // 换行布局：视口宽度决定一屏能放多少列
                                let cols = if this.settings.word_wrap && !d.is_large() {
                                    this.wrap_cols(f32::from(handle_down.bounds().size.width))
                                } else {
                                    0
                                };
                                let layout = (cols > 0).then(|| this.wrap_layout(d, cols));
                                caret_from_point(
                                    d,
                                    font_size,
                                    line_height,
                                    window,
                                    handle_down.bounds(),
                                    -f32::from(handle_down.offset().y),
                                    f32::from(handle_down.offset().x),
                                    layout.as_deref(),
                                    event.position,
                                )
                            }
                            None => return,
                        };
                        this.focused_pane = pane_id;
                        // 点回编辑区就把输入目标从终端切回来
                        this.terminal_active = false;
                        this.focus_editor(window, cx);
                        this.close_context_menu();
                        // Alt/Ctrl + 点击：加一个额外光标（多光标编辑）
                        if event.modifiers.alt
                            || event.modifiers.control
                            || event.modifiers.platform
                        {
                            this.dragging_selection = false;
                            this.selection = None;
                            this.add_extra_cursor(caret);
                            this.set_caret(caret);
                            cx.notify();
                            return;
                        }
                        if !this.extra_cursors.is_empty() {
                            // 普通单击：回到单光标编辑
                            this.extra_cursors.clear();
                        }
                        // 三击选整行、双击选词；其余情况重新开始选区。
                        if event.click_count >= 3 {
                            this.select_line_at(&doc_down, caret.line);
                            cx.notify();
                            return;
                        }
                        if event.click_count == 2 {
                            this.select_word_at(&doc_down, caret);
                            cx.notify();
                            return;
                        }
                        // Shift + 点击：从原锚点扩展选区；否则重新开始一个选区。
                        if event.modifiers.shift && this.has_selection() {
                            this.extend_selection(caret);
                            this.dragging_selection = true;
                        } else {
                            this.begin_selection(&doc_down, caret);
                        }
                        cx.notify();
                    }),
                )
                // 拖动：持续更新选区活动端
                .on_mouse_move(cx.listener(
                    move |this, event: &gpui_kit::MouseMoveEvent, window, cx| {
                        if !this.dragging_selection {
                            return;
                        }
                        // 在编辑器外松开鼠标时收不到 mouse_up，这里用按键状态兜底收尾。
                        if event.pressed_button != Some(gpui_kit::MouseButton::Left) {
                            this.finish_selection();
                            cx.notify();
                            return;
                        }
                        // 拖出视口上下边界就自动滚动：否则拖到窗口外也选不到后面的内容
                        // （之前光标会被夹在最后一行，`ensure_cursor_visible` 认为它可见，于是永远不滚）。
                        let bounds = handle_move.bounds();
                        let viewport_h = f32::from(bounds.size.height);
                        let pointer_y = f32::from(event.position.y);
                        let overshoot = if pointer_y < f32::from(bounds.top()) {
                            f32::from(bounds.top()) - pointer_y
                        } else if pointer_y > f32::from(bounds.bottom()) {
                            pointer_y - f32::from(bounds.bottom())
                        } else {
                            0.0
                        };
                        if overshoot > 0.0 && viewport_h > 1.0 {
                            let step = drag_scroll_step(
                                pointer_y,
                                f32::from(bounds.top()),
                                f32::from(bounds.bottom()),
                                row_h,
                            );
                            let current = -f32::from(handle_move.offset().y);
                            // 内容总高按视觉行算：换行之后行数比逻辑行多
                            let total_rows = this
                                .doc_by_id(&doc_move)
                                .map(|d| {
                                    if this.settings.word_wrap && !d.is_large() {
                                        let cols = this.wrap_cols(f32::from(bounds.size.width));
                                        if cols > 0 {
                                            return this.wrap_layout(d, cols).total_rows();
                                        }
                                    }
                                    d.line_count()
                                })
                                .unwrap_or(0);
                            let next = clamp_scroll_offset(
                                current,
                                step,
                                total_rows as f32 * row_h,
                                viewport_h,
                            );
                            if (next - current).abs() > 0.01 {
                                handle_move.set_offset(gpui_kit::point(px(0.), px(-next)));
                            }
                        }
                        let caret = match this.doc_by_id(&doc_move) {
                            Some(d) => {
                                // 换行布局：视口宽度决定一屏能放多少列
                                let cols = if this.settings.word_wrap && !d.is_large() {
                                    this.wrap_cols(f32::from(handle_move.bounds().size.width))
                                } else {
                                    0
                                };
                                let layout = (cols > 0).then(|| this.wrap_layout(d, cols));
                                caret_from_point(
                                    d,
                                    font_size,
                                    line_height,
                                    window,
                                    handle_move.bounds(),
                                    -f32::from(handle_move.offset().y),
                                    f32::from(handle_move.offset().x),
                                    layout.as_deref(),
                                    event.position,
                                )
                            }
                            None => return,
                        };
                        this.extend_selection(caret);
                        this.ensure_cursor_visible();
                        cx.notify();
                    },
                ))
                .on_mouse_up(
                    gpui_kit::MouseButton::Left,
                    cx.listener(|this, _: &gpui_kit::MouseUpEvent, _, cx| {
                        if this.dragging_selection {
                            this.finish_selection();
                            cx.notify();
                        }
                    }),
                )
                // 右键：打开编辑菜单
                .on_mouse_down(
                    gpui_kit::MouseButton::Right,
                    cx.listener(move |this, event: &gpui_kit::MouseDownEvent, window, cx| {
                        this.focused_pane = pane_id;
                        this.focus_editor(window, cx);
                        if !this.has_selection()
                            && let Some(d) = this.doc_by_id(&doc_right)
                        {
                            let cols = if this.settings.word_wrap && !d.is_large() {
                                this.wrap_cols(f32::from(handle_right.bounds().size.width))
                            } else {
                                0
                            };
                            let layout = (cols > 0).then(|| this.wrap_layout(d, cols));
                            let caret = caret_from_point(
                                d,
                                font_size,
                                line_height,
                                window,
                                handle_right.bounds(),
                                -f32::from(handle_right.offset().y),
                                f32::from(handle_right.offset().x),
                                layout.as_deref(),
                                event.position,
                            );
                            this.clear_selection();
                            this.set_caret(caret);
                        }
                        this.open_context_menu(
                            f32::from(event.position.x)
                                .min((f32::from(window.bounds().size.width) - 212.).max(0.)),
                            f32::from(event.position.y)
                                .min((f32::from(window.bounds().size.height) - 250.).max(0.)),
                        );
                        cx.notify();
                    }),
                )
                .when(padded_top > 0.0, |el| {
                    el.child(div().h(px(padded_top)).flex_none())
                })
                .children(rows.into_iter().enumerate().map(|(offset, row)| {
                    let ln = row.line + 1;
                    let row_index = first_row + offset;
                    // 行号钉在左边。横向滚动时还要把行号槽向左扩到 x=0，
                    // 否则滚过去的文字会从槽左边 8px 的缝里露出来。
                    let (gutter_left, gutter_w) = if horizontal {
                        (-f32::from(scroll_handle.offset().x), GUTTER_W + ROW_PAD_X)
                    } else {
                        (ROW_PAD_X, GUTTER_W)
                    };
                    let text = line_text(row.line);
                    let line_len = text.chars().count();
                    // 换行段的字符区间；不换行时 end == usize::MAX 表示整行
                    let start = row.start.min(line_len);
                    let end = if row.end == usize::MAX {
                        line_len
                    } else {
                        row.end.min(line_len)
                    };
                    // 行号只画在该逻辑行的第一段上
                    let first_segment = start == 0;
                    let is_cur_line = pane.cursor_line == ln;
                    let is_bookmarked = doc.bookmarks.contains(&ln);
                    let mark_bg =
                        marked_lines
                            .iter()
                            .find(|(l, _)| *l == ln)
                            .map(|(_, c)| match c {
                                MarkColor::Amber => p.mark_amber,
                                MarkColor::Sky => p.mark_sky,
                                MarkColor::Emerald => p.mark_emerald,
                                MarkColor::Rose => p.mark_rose,
                            });
                    let did_bm = doc_id.clone();
                    let display_line = if app.settings.show_whitespace {
                        format!("{}↵", text.replace(' ', "·").replace('\t', "⇥"))
                    } else {
                        text.to_string()
                    };
                    // 整行的 token 按字符区间切片：语法着色仍然按整行判定，折行不会把字符串截断成两种颜色
                    let toks = slice_tokens(
                        &app.line_tokens(&doc.id, ln, &display_line, doc.language),
                        start,
                        end,
                    );
                    let mut toks = toks;
                    // 空白标记的 ↵ 只补在整行最后一段
                    if app.settings.show_whitespace && end == line_len {
                        toks.push(oxide_syntax::SyntaxToken {
                            text: "↵".to_string(),
                            kind: SyntaxTokenKind::Plain,
                        });
                    }

                    let mut carets: Vec<usize> = Vec::new();
                    if caret_active && is_cur_line {
                        let caret_col = pane.cursor_col.saturating_sub(1);
                        // 折行点上的光标归到下一段开头，避免两段各画一根
                        if caret_col >= start
                            && (caret_col < end || (caret_col == end && end == line_len))
                        {
                            carets.push(caret_col - start);
                        }
                    }
                    let mut sels: Vec<(usize, usize)> = Vec::new();
                    // 本段与选区的交集（段内 0 基字符区间，右端开区间）
                    if let Some((a, b)) = selection
                        && ln >= a.line
                        && ln <= b.line
                    {
                        let sel_start = if ln == a.line {
                            a.col.saturating_sub(1)
                        } else {
                            0
                        };
                        let sel_end = if ln == b.line {
                            b.col.saturating_sub(1)
                        } else {
                            line_len
                        };
                        let lo = sel_start.max(start);
                        let hi = sel_end.min(end);
                        if lo < hi {
                            sels.push((lo - start, hi - start));
                        }
                    }
                    // 额外光标：本行上的插入点或选区
                    for extra in app.extra_cursors.iter() {
                        let (a, b) = if extra.anchor <= extra.head {
                            (extra.anchor, extra.head)
                        } else {
                            (extra.head, extra.anchor)
                        };
                        if ln < a.line || ln > b.line {
                            continue;
                        }
                        let lo_col = if ln == a.line {
                            a.col.saturating_sub(1)
                        } else {
                            0
                        };
                        let hi_col = if ln == b.line {
                            b.col.saturating_sub(1)
                        } else {
                            line_len
                        };
                        if a == b {
                            if lo_col >= start
                                && (lo_col < end || (lo_col == end && end == line_len))
                            {
                                carets.push(lo_col - start);
                            }
                        } else {
                            let lo = lo_col.max(start);
                            let hi = hi_col.min(end);
                            if lo < hi {
                                sels.push((lo - start, hi - start));
                            }
                        }
                    }
                    carets.sort_unstable();
                    carets.dedup();
                    // 光标贴着的括号（相邻高亮）：只画在本段里
                    let bracket = app.bracket_match.and_then(|(a, b)| {
                        let col = if ln == a.line {
                            Some(a.col.saturating_sub(1))
                        } else if ln == b.line {
                            Some(b.col.saturating_sub(1))
                        } else {
                            None
                        };
                        col.filter(|c| *c >= start && *c < end)
                            .map(|c| (c - start, c - start + 1))
                    });

                    div()
                        .id(SharedString::from(format!(
                            "ed-row-{pane_id:?}-{row_index}"
                        )))
                        .relative()
                        .flex()
                        .items_center()
                        .flex_none()
                        .h(px(row_h))
                        .when(horizontal, |el| el.min_w(px(content_width)))
                        .pl(px(ROW_PAD_X))
                        .when_some(mark_bg, |el, mbg| el.bg(color(mbg)))
                        .when(mark_bg.is_none() && is_bookmarked, |el| {
                            el.bg(color(p.bookmark_bg))
                        })
                        .when(mark_bg.is_none() && !is_bookmarked && is_cur_line, |el| {
                            el.bg(color(p.bg_line_active))
                        })
                        // 语法着色 + 选区高亮 + 插入光标
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .items_center()
                                // gutter 是绝对定位的，这里补回它的宽度
                                .pl(px(GUTTER_W))
                                .children(render_line_content(
                                    toks,
                                    &carets,
                                    &sels,
                                    bracket,
                                    caret_color,
                                    caret_h,
                                    sel_color,
                                    &p,
                                )),
                        )
                        // Gutter：绝对定位钉在左边，且**最后**声明——横向滚动时它画在文字之上，
                        // 文字从它下面滑过去，不会和行号叠在一起。
                        .child(
                            div()
                                .id(SharedString::from(format!("bm-gutter-{pane_id:?}-{ln}")))
                                .absolute()
                                .top_0()
                                .left(px(gutter_left))
                                .h(px(row_h))
                                .bg(color(p.bg_gutter))
                                .cursor_pointer()
                                .w(px(gutter_w))
                                .pr_3()
                                .flex()
                                .items_center()
                                .justify_end()
                                .gap(px(4.))
                                .text_size(px(11.5))
                                .text_color(if is_cur_line {
                                    color(p.text_primary)
                                } else {
                                    color(p.text_muted)
                                })
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.focus_editor(window, cx);
                                    this.toggle_bookmark_on_line(&did_bm, ln);
                                    cx.notify();
                                }))
                                .when(is_bookmarked, |g| {
                                    g.child(
                                        div()
                                            .w(px(7.))
                                            .h(px(7.))
                                            .rounded(px(4.))
                                            .bg(color(p.accent)),
                                    )
                                })
                                .when(app.settings.line_numbers && first_segment, |g| {
                                    g.child(ln.to_string())
                                }),
                        )
                }))
                .when(padded_bottom > 0.0, |el| {
                    el.child(div().h(px(padded_bottom)).flex_none())
                }),
        )
        .when(app.settings.minimap && !doc.is_large(), |el| {
            el.child(
                div()
                    .w(px(64.))
                    .h_full()
                    .border_l_1()
                    .border_color(color(p.border))
                    .bg(color(p.bg_gutter))
                    .p_1()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .children(doc.content.lines().take(60).map(|l| {
                        let w = ((l.len().min(60) as f32) / 60.) * 50. + 4.;
                        div()
                            .h(px(2.))
                            .w(px(w))
                            .rounded(px(1.))
                            .bg(color(p.border_strong))
                    })),
            )
        })
        .into_any_element()
}

/// 顶部加载进度条：文件名 + 已扫描/总字节 + 模式 + 取消。
fn render_loading_banner(
    app: &OxideApp,
    job: &LoadingJob,
    cx: &mut Context<OxideApp>,
) -> AnyElement {
    let p = app.palette();
    let progress = job.progress();
    let bar_w = 180.0f32;
    div()
        .w_full()
        .h(px(30.))
        .px_3()
        .flex()
        .items_center()
        .gap_2()
        .border_b_1()
        .border_color(color(p.border))
        .bg(color(p.bg_elevated))
        .text_size(px(11.))
        .child(render_icon(LeIcon::Download, 13., p.accent))
        .child(
            div()
                .font_family(crate::fonts::mono())
                .text_color(color(p.text_primary))
                .child(format!("加载中 {}", job.name)),
        )
        .child(
            div()
                .w(px(bar_w))
                .h(px(4.))
                .rounded(px(2.))
                .bg(color(p.border))
                .overflow_hidden()
                .child(div().h_full().w(px(bar_w * progress)).bg(color(p.accent))),
        )
        .child(
            div()
                .font_family(crate::fonts::mono())
                .text_color(color(p.text_secondary))
                .child(format!(
                    "{} / {} · {} · {:.1}s",
                    human_bytes(job.scanned_bytes),
                    human_bytes(job.total_bytes),
                    if job.mapped {
                        "mmap 只读"
                    } else {
                        "读入内存"
                    },
                    job.started.elapsed().as_secs_f32()
                )),
        )
        .child(div().flex_1())
        .child(
            div()
                .id("cancel-loading")
                .cursor_pointer()
                .px_2()
                .py(px(2.))
                .rounded(px(3.))
                .border_1()
                .border_color(color(p.border))
                .text_color(color(p.text_secondary))
                .hover(|s| s.bg(color(p.bg_hover)))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.cancel_loading();
                    cx.notify();
                }))
                .child("取消"),
        )
        .into_any_element()
}

fn render_editor_pane(
    app: &OxideApp,
    pane: &EditorPaneState,
    cx: &mut Context<OxideApp>,
) -> AnyElement {
    let p = app.palette();
    let is_focused = app.focused_pane == pane.id;
    let is_settings = pane.active_doc_id.as_deref() == Some(SETTINGS_DOC_ID);
    // 兜底：没有标签页时一律按空状态渲染，即使 active_doc_id 是脏数据
    let active_doc = if pane.tabs.is_empty() {
        None
    } else {
        pane.active_doc_id
            .as_deref()
            .filter(|&id| id != SETTINGS_DOC_ID)
            .and_then(|id| app.doc_by_id(id))
    };

    let pane_id = pane.id;

    let find_query = app.find_input.read(cx).value().to_string();
    let inline_matches = if app.find_open && !find_query.is_empty() {
        active_doc
            .and_then(|d| find_matches_in_text(&d.content, &find_query, &app.find_options).ok())
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    div()
        .id(SharedString::from(format!("pane-{pane_id:?}")))
        .flex_1()
        .min_w_0()
        .min_h_0()
        .flex()
        .flex_col()
        .overflow_hidden()
        .bg(color(p.bg_editor))
        .on_click(cx.listener(move |this, _, window, cx| {
            this.focused_pane = pane_id;
            this.focus_editor(window, cx);
            cx.notify();
        }))
        // 1. Tab Strip —— 没有标签页时整条不渲染，避免空出一条空白栏
        .when(!pane.tabs.is_empty(), |el| {
            el.child(
                div()
                    .h(px(36.))
                    .px_2()
                    .flex()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(color(p.border))
                    .bg(color(p.bg_surface))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .overflow_hidden()
                            .children(pane.tabs.iter().map(|tab| {
                                let is_cur =
                                    pane.active_doc_id.as_deref() == Some(tab.doc_id.as_str());
                                let is_set_tab = tab.doc_id == SETTINGS_DOC_ID;
                                let doc_opt = app.doc_by_id(&tab.doc_id);
                                let title = if is_set_tab {
                                    "设置 (Settings)".to_string()
                                } else {
                                    doc_opt
                                        .map(|d| d.name.clone())
                                        .unwrap_or_else(|| tab.doc_id.clone())
                                };
                                let dirty = doc_opt.is_some_and(|d| d.is_dirty());
                                let read_only = doc_opt.is_some_and(|d| d.read_only);
                                let did_sel = tab.doc_id.clone();
                                let did_close = tab.doc_id.clone();
                                let did_pin = tab.doc_id.clone();
                                let did_drag_down = tab.doc_id.clone();
                                let did_drag_up = tab.doc_id.clone();

                                div()
                                    .id(SharedString::from(format!(
                                        "tab-{pane_id:?}-{}",
                                        tab.doc_id
                                    )))
                                    .cursor_pointer()
                                    .h(px(28.))
                                    .px(px(10.))
                                    .rounded(px(4.))
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .text_size(px(12.))
                                    .when(is_cur, |el| {
                                        el.bg(color(p.bg_editor))
                                            .border_1()
                                            .border_color(if is_focused {
                                                color(p.border_strong)
                                            } else {
                                                color(p.border)
                                            })
                                            .text_color(color(p.text_primary))
                                    })
                                    .when(!is_cur, |el| {
                                        el.text_color(color(p.text_secondary))
                                            .hover(|s| s.bg(color(p.bg_hover)))
                                    })
                                    .on_mouse_down(
                                        gpui_kit::MouseButton::Left,
                                        cx.listener(move |this, _, _, cx| {
                                            this.drag_tab = Some((pane_id, did_drag_down.clone()));
                                            cx.notify();
                                        }),
                                    )
                                    .on_mouse_up(
                                        gpui_kit::MouseButton::Left,
                                        cx.listener(move |this, _, _, cx| {
                                            if let Some((pane, from)) = this.drag_tab.take()
                                                && (pane != pane_id || from != did_drag_up)
                                            {
                                                this.move_tab_across(
                                                    pane,
                                                    &from,
                                                    pane_id,
                                                    &did_drag_up,
                                                );
                                                cx.notify();
                                            }
                                        }),
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.focused_pane = pane_id;
                                        match pane_id {
                                            PaneId::Primary => {
                                                this.primary_pane.active_doc_id =
                                                    Some(did_sel.clone())
                                            }
                                            PaneId::Secondary => {
                                                this.secondary_pane.active_doc_id =
                                                    Some(did_sel.clone())
                                            }
                                        }
                                        cx.notify();
                                    }))
                                    .when(tab.pinned, |el| {
                                        el.child(render_icon(LeIcon::Pin, 11., p.accent))
                                    })
                                    .when(read_only, |el| {
                                        el.child(render_icon(LeIcon::Lock, 11., p.warning))
                                    })
                                    .child(title)
                                    .when(dirty, |el| {
                                        el.child(
                                            div()
                                                .w(px(6.))
                                                .h(px(6.))
                                                .rounded(px(3.))
                                                .bg(color(p.accent)),
                                        )
                                    })
                                    .child(
                                        div()
                                            .id(SharedString::from(format!(
                                                "tab-pin-{pane_id:?}-{}",
                                                tab.doc_id
                                            )))
                                            .cursor_pointer()
                                            .p(px(2.))
                                            .rounded(px(3.))
                                            .hover(|s| s.bg(color(p.bg_hover)))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                // 不要让点击冒泡到标签本身，否则父级会把 active_doc_id 又设回来
                                                cx.stop_propagation();
                                                this.toggle_pin_tab(pane_id, &did_pin);
                                                cx.notify();
                                            }))
                                            .child(render_icon(LeIcon::Pin, 10., p.text_muted)),
                                    )
                                    .child(
                                        div()
                                            .id(SharedString::from(format!(
                                                "tab-close-{pane_id:?}-{}",
                                                tab.doc_id
                                            )))
                                            .cursor_pointer()
                                            .p(px(2.))
                                            .rounded(px(3.))
                                            .hover(|s| s.bg(color(p.bg_hover)))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                // 关闭按钮必须先截断冒泡：父级标签的 on_click 会把
                                                // active_doc_id 重新指回刚关掉的文档，导致"无标签但仍有内容"
                                                cx.stop_propagation();
                                                this.close_tab(pane_id, &did_close);
                                                cx.notify();
                                            }))
                                            .child(render_icon(LeIcon::X, 11., p.text_muted)),
                                    )
                            })),
                    )
                    // 标签栏空白处也能拖动窗口（VS Code 习惯），与标题栏同款控制区
                    .child(
                        div()
                            .id("tabstrip-drag")
                            .flex_1()
                            .h_full()
                            .window_control_area(gpui_kit::WindowControlArea::Drag),
                    )
                    .when_some(active_doc, |el, doc| {
                        let did = doc.id.clone();
                        let is_md = doc.is_markdown();
                        let md_mode = app
                            .markdown_mode_by_doc
                            .get(&doc.id)
                            .copied()
                            .unwrap_or(MarkdownViewMode::Split);

                        el.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .when(is_md, |bar| {
                                    let did_src = did.clone();
                                    let did_spl = did.clone();
                                    let did_prv = did.clone();
                                    bar.child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .rounded(px(4.))
                                            .border_1()
                                            .border_color(color(p.border))
                                            .bg(color(p.bg_elevated))
                                            .p(px(2.))
                                            .child(
                                                div()
                                                    .id("md-mode-source")
                                                    .cursor_pointer()
                                                    .px(px(6.))
                                                    .py(px(2.))
                                                    .rounded(px(3.))
                                                    .text_size(px(11.))
                                                    .when(
                                                        md_mode == MarkdownViewMode::Source,
                                                        |b| {
                                                            b.bg(color(p.accent))
                                                                .text_color(color(p.accent_fg))
                                                        },
                                                    )
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.markdown_mode_by_doc.insert(
                                                            did_src.clone(),
                                                            MarkdownViewMode::Source,
                                                        );
                                                        cx.notify();
                                                    }))
                                                    .child("源码"),
                                            )
                                            .child(
                                                div()
                                                    .id("md-mode-split")
                                                    .cursor_pointer()
                                                    .px(px(6.))
                                                    .py(px(2.))
                                                    .rounded(px(3.))
                                                    .text_size(px(11.))
                                                    .when(md_mode == MarkdownViewMode::Split, |b| {
                                                        b.bg(color(p.accent))
                                                            .text_color(color(p.accent_fg))
                                                    })
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.markdown_mode_by_doc.insert(
                                                            did_spl.clone(),
                                                            MarkdownViewMode::Split,
                                                        );
                                                        cx.notify();
                                                    }))
                                                    .child("分栏"),
                                            )
                                            .child(
                                                div()
                                                    .id("md-mode-preview")
                                                    .cursor_pointer()
                                                    .px(px(6.))
                                                    .py(px(2.))
                                                    .rounded(px(3.))
                                                    .text_size(px(11.))
                                                    .when(
                                                        md_mode == MarkdownViewMode::Preview,
                                                        |b| {
                                                            b.bg(color(p.accent))
                                                                .text_color(color(p.accent_fg))
                                                        },
                                                    )
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.markdown_mode_by_doc.insert(
                                                            did_prv.clone(),
                                                            MarkdownViewMode::Preview,
                                                        );
                                                        cx.notify();
                                                    }))
                                                    .child("纯预览"),
                                            ),
                                    )
                                })
                                .child(
                                    div()
                                        .id(SharedString::from(format!("tb-undo-{pane_id:?}")))
                                        .cursor_pointer()
                                        .p_1()
                                        .rounded(px(4.))
                                        .hover(|s| s.bg(color(p.bg_hover)))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.execute_command("editor.undo", window, cx);
                                        }))
                                        .child(render_icon(LeIcon::Undo2, 14., p.text_secondary)),
                                )
                                .child(
                                    div()
                                        .id(SharedString::from(format!("tb-redo-{pane_id:?}")))
                                        .cursor_pointer()
                                        .p_1()
                                        .rounded(px(4.))
                                        .hover(|s| s.bg(color(p.bg_hover)))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.execute_command("editor.redo", window, cx);
                                        }))
                                        .child(render_icon(LeIcon::Redo2, 14., p.text_secondary)),
                                )
                                .child(
                                    div()
                                        .id(SharedString::from(format!("tb-fmt-{pane_id:?}")))
                                        .cursor_pointer()
                                        .p_1()
                                        .rounded(px(4.))
                                        .hover(|s| s.bg(color(p.bg_hover)))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.format_active_doc();
                                            cx.notify();
                                        }))
                                        .child(render_icon(LeIcon::Wand2, 14., p.text_secondary)),
                                )
                                .child(
                                    div()
                                        .id(SharedString::from(format!("tb-save-{pane_id:?}")))
                                        .cursor_pointer()
                                        .p_1()
                                        .rounded(px(4.))
                                        .hover(|s| s.bg(color(p.bg_hover)))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.save_doc(&did);
                                            cx.notify();
                                        }))
                                        .child(render_icon(
                                            LeIcon::Save,
                                            14.,
                                            if doc.is_dirty() {
                                                p.accent
                                            } else {
                                                p.text_secondary
                                            },
                                        )),
                                ),
                        )
                    }),
            )
        })
        // 1.5 大文件异步加载进度条
        .when_some(app.loading.as_ref(), |el, job| {
            el.child(render_loading_banner(app, job, cx))
        })
        // 1.6 外部修改提示：本地有未保存改动时不自作主张
        .when_some(app.external_change.clone(), |el, path| {
            let name = std::path::Path::new(&path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.clone());
            el.child(
                div()
                    .h(px(30.))
                    .px_3()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .border_b_1()
                    .border_color(color(p.warning))
                    .bg(color(p.bg_elevated))
                    .text_size(px(11.5))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(render_icon(LeIcon::AlertTriangle, 13., p.warning))
                            .child(format!("{name} 已被外部修改，本地还有未保存的改动")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .id("external-reload")
                                    .cursor_pointer()
                                    .px_2()
                                    .py(px(2.))
                                    .rounded(px(4.))
                                    .bg(color(p.accent_soft))
                                    .text_color(color(p.accent))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.accept_external_change(cx);
                                        cx.notify();
                                    }))
                                    .child("用磁盘版本"),
                            )
                            .child(
                                div()
                                    .id("external-keep")
                                    .cursor_pointer()
                                    .px_2()
                                    .py(px(2.))
                                    .rounded(px(4.))
                                    .text_color(color(p.text_secondary))
                                    .hover(|s| s.bg(color(p.bg_hover)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.external_change = None;
                                        cx.notify();
                                    }))
                                    .child("保留我的修改"),
                            ),
                    ),
            )
        })
        // 2. Find / Replace / Mark Toolbar (when active)
        .when(app.find_open && is_focused, |el| {
            let modes = [
                (FindBarMode::Find, "查找"),
                (FindBarMode::Replace, "替换"),
                (FindBarMode::Mark, "标记"),
            ];
            let active_id = app.active_doc_id().unwrap_or("").to_string();
            el.child(
                div()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(color(p.border))
                    .bg(color(p.bg_elevated))
                    .flex()
                    .flex_col()
                    .gap_2()
                    // Tab 在"查找"与"替换"输入框之间切换（输入框会吃掉 Tab，所以在捕获阶段拦）
                    .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key != "tab" {
                            return;
                        }
                        let on_replace = this
                            .replace_input
                            .read(cx)
                            .focus_handle(cx)
                            .is_focused(window);
                        let handle = if on_replace {
                            this.find_input.read(cx).focus_handle(cx)
                        } else {
                            this.replace_input.read(cx).focus_handle(cx)
                        };
                        handle.focus(window, cx);
                        cx.stop_propagation();
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(div().flex().items_center().gap_1().children(
                                modes.into_iter().map(|(m, label)| {
                                    let active = app.find_mode == m;
                                    div()
                                        .id(SharedString::from(format!("fbar-mode-{m:?}")))
                                        .cursor_pointer()
                                        .px_2()
                                        .py(px(3.))
                                        .rounded(px(4.))
                                        .text_size(px(11.5))
                                        .when(active, |b| {
                                            b.bg(color(p.accent)).text_color(color(p.accent_fg))
                                        })
                                        .when(!active, |b| {
                                            b.bg(color(p.bg_surface))
                                                .text_color(color(p.text_secondary))
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.find_mode = m;
                                            cx.notify();
                                        }))
                                        .child(label)
                                }),
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .max_w(px(280.))
                                    .child(Input::new(&app.find_input)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        div()
                                            .id("fbar-case")
                                            .cursor_pointer()
                                            .px(px(6.))
                                            .py(px(2.))
                                            .rounded(px(4.))
                                            .font_family(crate::fonts::mono())
                                            .text_size(px(11.))
                                            .bg(if app.find_options.case_sensitive {
                                                color(p.accent_soft)
                                            } else {
                                                color(p.bg_surface)
                                            })
                                            .text_color(if app.find_options.case_sensitive {
                                                color(p.accent)
                                            } else {
                                                color(p.text_muted)
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.find_options.case_sensitive =
                                                    !this.find_options.case_sensitive;
                                                cx.notify();
                                            }))
                                            .child("Aa"),
                                    )
                                    .child(
                                        div()
                                            .id("fbar-word")
                                            .cursor_pointer()
                                            .px(px(6.))
                                            .py(px(2.))
                                            .rounded(px(4.))
                                            .font_family(crate::fonts::mono())
                                            .text_size(px(11.))
                                            .bg(if app.find_options.whole_word {
                                                color(p.accent_soft)
                                            } else {
                                                color(p.bg_surface)
                                            })
                                            .text_color(if app.find_options.whole_word {
                                                color(p.accent)
                                            } else {
                                                color(p.text_muted)
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.find_options.whole_word =
                                                    !this.find_options.whole_word;
                                                cx.notify();
                                            }))
                                            .child("ab"),
                                    )
                                    .child(
                                        div()
                                            .id("fbar-regex")
                                            .cursor_pointer()
                                            .px(px(6.))
                                            .py(px(2.))
                                            .rounded(px(4.))
                                            .font_family(crate::fonts::mono())
                                            .text_size(px(11.))
                                            .bg(if app.find_options.regex {
                                                color(p.accent_soft)
                                            } else {
                                                color(p.bg_surface)
                                            })
                                            .text_color(if app.find_options.regex {
                                                color(p.accent)
                                            } else {
                                                color(p.text_muted)
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.find_options.regex = !this.find_options.regex;
                                                cx.notify();
                                            }))
                                            .child(".*"),
                                    )
                                    .child(
                                        div()
                                            .font_family(crate::fonts::mono())
                                            .text_size(px(11.))
                                            .text_color(color(p.text_muted))
                                            .px_1()
                                            .child(format!("{} 处", inline_matches.len())),
                                    )
                                    .child(
                                        div()
                                            .id("fbar-prev")
                                            .cursor_pointer()
                                            .p_1()
                                            .rounded(px(4.))
                                            .hover(|s| s.bg(color(p.bg_hover)))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.find_next(false, cx);
                                                cx.notify();
                                            }))
                                            .child(render_icon(
                                                LeIcon::ChevronUp,
                                                13.,
                                                p.text_secondary,
                                            )),
                                    )
                                    .child(
                                        div()
                                            .id("fbar-next")
                                            .cursor_pointer()
                                            .p_1()
                                            .rounded(px(4.))
                                            .hover(|s| s.bg(color(p.bg_hover)))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.find_next(true, cx);
                                                cx.notify();
                                            }))
                                            .child(render_icon(
                                                LeIcon::ChevronDown,
                                                13.,
                                                p.text_secondary,
                                            )),
                                    )
                                    .child(
                                        div()
                                            .id("fbar-close")
                                            .cursor_pointer()
                                            .p_1()
                                            .rounded(px(4.))
                                            .hover(|s| s.bg(color(p.bg_hover)))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.find_open = false;
                                                cx.notify();
                                            }))
                                            .child(render_icon(LeIcon::X, 13., p.text_muted)),
                                    ),
                            ),
                    )
                    .when(app.find_mode == FindBarMode::Replace, |sub| {
                        sub.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .flex_1()
                                        .max_w(px(280.))
                                        .child(Input::new(&app.replace_input)),
                                )
                                .child(
                                    div()
                                        .id("fbar-rep-one")
                                        .cursor_pointer()
                                        .px_2()
                                        .py(px(4.))
                                        .rounded(px(4.))
                                        .border_1()
                                        .border_color(color(p.border))
                                        .bg(color(p.bg_surface))
                                        .text_size(px(11.5))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.replace_next(cx);
                                            cx.notify();
                                        }))
                                        .child("替换下一处"),
                                )
                                .child(
                                    div()
                                        .id("fbar-rep-all")
                                        .cursor_pointer()
                                        .px_2()
                                        .py(px(4.))
                                        .rounded(px(4.))
                                        .bg(color(p.accent))
                                        .text_color(color(p.accent_fg))
                                        .text_size(px(11.5))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.replace_all_in_active(cx);
                                            cx.notify();
                                        }))
                                        .child("全部替换"),
                                ),
                        )
                    })
                    .when(app.find_mode == FindBarMode::Mark, |sub| {
                        let did_m = active_id.clone();
                        let did_c = active_id.clone();
                        sub.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .children(
                                    [
                                        MarkColor::Amber,
                                        MarkColor::Sky,
                                        MarkColor::Emerald,
                                        MarkColor::Rose,
                                    ]
                                    .into_iter()
                                    .map(|mc| {
                                        let sel = app.mark_color == mc;
                                        div()
                                            .id(SharedString::from(format!("mk-col-{mc:?}")))
                                            .cursor_pointer()
                                            .px_2()
                                            .py(px(2.))
                                            .rounded(px(4.))
                                            .border_1()
                                            .border_color(if sel {
                                                color(p.accent)
                                            } else {
                                                color(p.border)
                                            })
                                            .text_size(px(11.))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.mark_color = mc;
                                                cx.notify();
                                            }))
                                            .child(mc.label())
                                    }),
                                )
                                .child(
                                    div()
                                        .id("mk-also-bm")
                                        .cursor_pointer()
                                        .px_2()
                                        .py(px(2.))
                                        .rounded(px(4.))
                                        .bg(if app.mark_also_bookmark {
                                            color(p.accent_soft)
                                        } else {
                                            color(p.bg_surface)
                                        })
                                        .text_size(px(11.))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.mark_also_bookmark = !this.mark_also_bookmark;
                                            cx.notify();
                                        }))
                                        .child("同步书签"),
                                )
                                .child(
                                    div()
                                        .id("mk-apply-btn")
                                        .cursor_pointer()
                                        .px_2()
                                        .py(px(4.))
                                        .rounded(px(4.))
                                        .bg(color(p.accent))
                                        .text_color(color(p.accent_fg))
                                        .text_size(px(11.5))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if !did_m.is_empty() {
                                                this.apply_mark_rule(&did_m, cx);
                                            }
                                            cx.notify();
                                        }))
                                        .child("标记全部"),
                                )
                                .child(
                                    div()
                                        .id("mk-clear-btn")
                                        .cursor_pointer()
                                        .px_2()
                                        .py(px(4.))
                                        .rounded(px(4.))
                                        .border_1()
                                        .border_color(color(p.border))
                                        .text_size(px(11.5))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.mark_rules_by_doc.remove(&did_c);
                                            cx.notify();
                                        }))
                                        .child("清除标记"),
                                ),
                        )
                    }),
            )
        })
        // 2.9 IME 输入处理器桥（0 尺寸元素，只在 paint 阶段注册，不影响布局）
        .child(crate::ime::ImeElement::new(
            cx.entity(),
            app.focus_handle.clone(),
        ))
        // 3. Body: Settings | Markdown Split/Preview | Code Editor Buffer | Empty Quick Mode
        .child(if is_settings {
            render_settings_view(app, cx).into_any_element()
        } else if let Some(doc) = active_doc {
            let md_mode = if doc.is_markdown() {
                app.markdown_mode_by_doc
                    .get(&doc.id)
                    .copied()
                    .unwrap_or(MarkdownViewMode::Split)
            } else {
                MarkdownViewMode::Source
            };
            if doc.is_markdown() && md_mode == MarkdownViewMode::Preview {
                render_markdown_preview(app, &doc.id, &doc.content, doc.read_only, cx)
                    .into_any_element()
            } else if doc.is_markdown() && md_mode == MarkdownViewMode::Split {
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .overflow_hidden()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .flex()
                            .border_r_1()
                            .border_color(color(p.border))
                            .child(render_source_canvas(app, pane, doc, cx)),
                    )
                    .child(render_markdown_preview(
                        app,
                        &doc.id,
                        &doc.content,
                        doc.read_only,
                        cx,
                    ))
                    .into_any_element()
            } else {
                render_source_canvas(app, pane, doc, cx).into_any_element()
            }
        } else {
            // Empty Quick Mode
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .child(render_icon(LeIcon::BrandLogo, 40., p.accent))
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .child("Oxide · Quick Mode"),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(color(p.text_muted))
                        .child("按 Ctrl+N 新建空白文件，或按 Ctrl+K 搜索工作区文件与命令。"),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            div()
                                .id("quick-new-file")
                                .cursor_pointer()
                                .px_3()
                                .py(px(6.))
                                .rounded(px(6.))
                                .bg(color(p.accent))
                                .text_color(color(p.accent_fg))
                                .text_size(px(12.))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.create_blank_file();
                                    cx.notify();
                                }))
                                .child("新建空白文件"),
                        )
                        .child(
                            div()
                                .id("quick-open-file")
                                .cursor_pointer()
                                .px_3()
                                .py(px(6.))
                                .rounded(px(6.))
                                .border_1()
                                .border_color(color(p.border_strong))
                                .bg(color(p.bg_surface))
                                .text_size(px(12.))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.pick_files_native(cx);
                                    cx.notify();
                                }))
                                .child("打开文件 (Ctrl+O)"),
                        )
                        .child(
                            div()
                                .id("quick-open-palette")
                                .cursor_pointer()
                                .px_3()
                                .py(px(6.))
                                .rounded(px(6.))
                                .border_1()
                                .border_color(color(p.border_strong))
                                .bg(color(p.bg_surface))
                                .text_size(px(12.))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.palette_open = true;
                                    cx.notify();
                                }))
                                .child("打开命令面板 (Ctrl+K)"),
                        ),
                )
                .into_any_element()
        })
        .into_any_element()
}

pub fn render_editor_area(app: &OxideApp, cx: &mut Context<OxideApp>) -> impl IntoElement {
    let p = app.palette();
    let container = div().flex_1().min_w_0().min_h_0().flex().overflow_hidden();

    if let Some(hex) = app.hex.as_ref() {
        return container.child(crate::ui::hex_view::render_hex_view(app, hex, cx));
    }

    match app.split_direction {
        SplitDirection::None => container.child(render_editor_pane(app, &app.primary_pane, cx)),
        SplitDirection::Vertical => container
            .flex_row()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .border_r_1()
                    .border_color(color(p.border))
                    .child(render_editor_pane(app, &app.primary_pane, cx)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .child(render_editor_pane(app, &app.secondary_pane, cx)),
            ),
        SplitDirection::Horizontal => container
            .flex_col()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .border_b_1()
                    .border_color(color(p.border))
                    .child(render_editor_pane(app, &app.primary_pane, cx)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .child(render_editor_pane(app, &app.secondary_pane, cx)),
            ),
    }
}

/// IME 用的命中测试包装：只依赖文档正文纯文本。
pub fn caret_from_point_for_ime(
    content: &str,
    font_size: f32,
    line_height: f32,
    window: &gpui_kit::Window,
    viewport: gpui_kit::Bounds<gpui_kit::Pixels>,
    scroll_offset_y: f32,
    scroll_offset_x: f32,
    layout: Option<&wrap::WrapLayout>,
    pos: gpui_kit::Point<gpui_kit::Pixels>,
) -> oxide_core::TextPos {
    let lines = content.split('\n').count().max(1);
    let total = layout.map_or(lines, |l| l.total_rows().max(1));
    caret_from_point_segments(
        total,
        |idx| {
            layout
                .and_then(|l| l.rows.get(idx))
                .map(|r| (r.line, r.start, r.end))
                .unwrap_or((idx, 0, usize::MAX))
        },
        |idx| content.split('\n').nth(idx).unwrap_or("").to_string(),
        font_size,
        line_height,
        window,
        viewport,
        scroll_offset_y,
        scroll_offset_x,
        pos,
    )
}

#[cfg(test)]
mod scroll_math_tests {
    use super::*;

    #[test]
    fn drag_inside_viewport_does_not_scroll() {
        assert_eq!(drag_scroll_step(300.0, 76.0, 668.0, 21.7), 0.0);
    }

    #[test]
    fn drag_below_viewport_scrolls_down_faster_the_further_out() {
        let near = drag_scroll_step(680.0, 76.0, 668.0, 21.7);
        let far = drag_scroll_step(760.0, 76.0, 668.0, 21.7);
        assert!(near > 0.0, "越界应当往下滚");
        assert!(far > near, "越远滚得越快");
        // 最多 5 行，避免一帧跳太远
        let capped = drag_scroll_step(900.0, 76.0, 668.0, 21.7);
        assert!((capped - 5.0 * 21.7).abs() < 0.01, "越界再远也最多 5 行");
    }

    #[test]
    fn drag_above_viewport_scrolls_up() {
        assert!(drag_scroll_step(60.0, 76.0, 668.0, 21.7) < 0.0);
    }

    #[test]
    fn scroll_offset_is_clamped_to_content() {
        assert_eq!(clamp_scroll_offset(0.0, -100.0, 4340.0, 592.0), 0.0);
        assert_eq!(clamp_scroll_offset(0.0, 100.0, 4340.0, 592.0), 100.0);
        // 内容比视口还短 → 只能停在 0
        assert_eq!(clamp_scroll_offset(0.0, 100.0, 200.0, 592.0), 0.0);
        // 到底了就不再往下
        assert_eq!(clamp_scroll_offset(3700.0, 100.0, 4340.0, 592.0), 3748.0);
    }
}
