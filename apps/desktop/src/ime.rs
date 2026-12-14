//! 平台输入法（IME）桥接：实现 `EntityInputHandler`，让中文/日文输入法可以上屏。
//!
//! 关键点：
//! - Windows 后端把 `WM_CHAR` 与 `WM_IME_COMPOSITION` 都转换成 `InputHandler` 调用，
//!   所以**普通字符也走这里**（`replace_text_in_range`），键盘处理里不再自己插字符；
//! - 组字（preedit）会临时写进文档并记录范围（`ime_marked`），提交或取消时再替换掉；
//! - 候选窗位置由 `bounds_for_range` 给出：用光标所在行的排版宽度换算成窗口坐标。

use std::ops::Range;

use gpui_kit::{
    App, Bounds, Context, Element, ElementId, ElementInputHandler, Entity, EntityInputHandler,
    FocusHandle, GlobalElementId, InspectorElementId, LayoutId, Pixels, Point, Style,
    UTF16Selection, Window, px, size,
};
use oxide_core::{
    TextPos, insert_text, line_range_at, pos_to_utf16, utf16_to_byte, utf16_to_pos, word_range_at,
};

use crate::app::OxideApp;

/// 组字内容在文档中的位置与长度（字符数）。
#[derive(Clone, Copy, Debug)]
pub struct ImeMark {
    pub start: TextPos,
    pub chars: usize,
}

impl OxideApp {
    /// 取当前可编辑文档的正文（只读文档/大文件视图不接收输入）。
    fn ime_content(&self) -> Option<String> {
        // 十六进制视图占满编辑区时，字符不应该被塞到背后的文档里
        if self.hex.is_some() {
            return None;
        }
        let doc = self.active_doc()?;
        if doc.read_only || doc.is_large() {
            return None;
        }
        Some(doc.content.clone())
    }

    fn ime_caret(&self) -> TextPos {
        TextPos::new(
            self.active_pane().cursor_line.max(1),
            self.active_pane().cursor_col.max(1),
        )
    }

    fn write_ime_content(&mut self, content: String, caret: TextPos, with_undo: bool) {
        let Some(doc_id) = self.active_doc_id().map(ToOwned::to_owned) else {
            return;
        };
        if let Some(doc) = self.doc_by_id_mut(&doc_id) {
            if with_undo {
                let _ = doc.apply_edit(content);
            } else {
                // 组字过程中的中间态不进撤销栈，避免每敲一个拼音都留一条历史
                doc.content = content;
                doc.version += 1;
            }
        }
        self.active_pane_mut().cursor_line = caret.line.max(1);
        self.active_pane_mut().cursor_col = caret.col.max(1);
    }

    /// 撤销当前组字内容（不留撤销记录），光标回到组字起点。
    fn clear_ime_mark(&mut self) {
        let Some(mark) = self.ime_marked.take() else {
            return;
        };
        let Some(content) = self.ime_content() else {
            return;
        };
        let end = TextPos::new(mark.start.line, mark.start.col + mark.chars);
        let (next, caret) = oxide_core::delete_range(&content, mark.start, end);
        self.write_ime_content(next, caret, false);
    }

    /// 提交输入：替换选区/组字后插入文本。
    pub(crate) fn commit_text(&mut self, text: &str) {
        // 排查输入法问题时用：设置 OXIDE_TRACE_INPUT=1 会把每次提交写到临时文件。
        if std::env::var_os("OXIDE_TRACE_INPUT").is_some() {
            use std::io::Write as _;
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(std::env::temp_dir().join("oxide-input.log"))
            {
                let _ = writeln!(f, "commit {text:?}");
            }
        }
        let Some(content) = self.ime_content() else {
            self.append_log("[ime] 当前文档只读，忽略输入".to_string());
            return;
        };
        let mut base = content;
        let mut caret = self.ime_caret();

        // 先删选区
        if let Some(sel) = self.selection.clone().filter(|s| !s.is_empty()) {
            let (a, b) = sel.ordered();
            let (next, at) = oxide_core::delete_range(&base, a, b);
            base = next;
            caret = at;
            self.selection = None;
        }
        if text.is_empty() {
            self.write_ime_content(base, caret, true);
            return;
        }
        let (next, at) = insert_text(&base, caret, text);
        self.write_ime_content(next, at, true);
    }

    /// 双击选词 / 三击选行。
    pub fn select_word_at(&mut self, doc_id: &str, pos: TextPos) {
        let Some(line) = self.doc_by_id(doc_id).and_then(|d| {
            d.content
                .split('\n')
                .nth(pos.line.saturating_sub(1))
                .map(ToOwned::to_owned)
        }) else {
            return;
        };
        let (start, end) = word_range_at(&line, pos.col);
        self.selection = Some(crate::app::Selection {
            doc_id: doc_id.to_string(),
            anchor: TextPos::new(pos.line, start),
            head: TextPos::new(pos.line, end),
        });
        self.dragging_selection = false;
        self.set_caret(TextPos::new(pos.line, end));
    }

    pub fn select_line_at(&mut self, doc_id: &str, line_no: usize) {
        let Some(line) = self.doc_by_id(doc_id).and_then(|d| {
            d.content
                .split('\n')
                .nth(line_no.saturating_sub(1))
                .map(ToOwned::to_owned)
        }) else {
            return;
        };
        let (start, end) = line_range_at(&line);
        self.selection = Some(crate::app::Selection {
            doc_id: doc_id.to_string(),
            anchor: TextPos::new(line_no, start),
            head: TextPos::new(line_no, end),
        });
        self.dragging_selection = false;
        self.set_caret(TextPos::new(line_no, end));
    }

    /// 组字范围对应的 UTF-16 区间。
    fn ime_mark_utf16(&self) -> Option<(usize, usize)> {
        let mark = self.ime_marked?;
        let content = self.ime_content()?;
        let start = pos_to_utf16(&content, mark.start);
        let end_pos = TextPos::new(mark.start.line, mark.start.col + mark.chars);
        Some((start, pos_to_utf16(&content, end_pos)))
    }
}

impl EntityInputHandler for OxideApp {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let content = self.ime_content()?;
        let start = utf16_to_byte(&content, range.start);
        let end = utf16_to_byte(&content, range.end).max(start);
        *adjusted_range = Some(range);
        Some(content[start..end].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let content = self.ime_content()?;
        let doc_id = self.active_doc_id()?.to_string();
        if let Some(sel) = self
            .selection
            .as_ref()
            .filter(|s| s.doc_id == doc_id && !s.is_empty())
        {
            let (a, b) = sel.ordered();
            return Some(UTF16Selection {
                range: pos_to_utf16(&content, a)..pos_to_utf16(&content, b),
                reversed: sel.head < sel.anchor,
            });
        }
        let caret = pos_to_utf16(&content, self.ime_caret());
        Some(UTF16Selection {
            range: caret..caret,
            reversed: false,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.ime_mark_utf16().map(|(s, e)| s..e)
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        // 组字完成：内容留在文档里，只清掉标记
        self.ime_marked = None;
    }

    fn replace_text_in_range(
        &mut self,
        _range: Option<Range<usize>>,
        text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // 终端聚焦时，平台输入的字符（含中文）直接写进 PTY
        if self.terminal_active && self.terminal_has_focus(_window) {
            self.terminal_ime_composing = false;
            // 单个 ASCII 可打印字符已经由键盘事件送进 PTY，这里再送就会重复上屏。
            // 多字符（粘贴 / 输入法成句提交）与非 ASCII（中文）仍然走这里。
            let single_ascii = {
                let mut chars = text.chars();
                matches!(
                    (chars.next(), chars.next()),
                    (Some(c), None) if c.is_ascii() && !c.is_control()
                )
            };
            if !text.is_empty() && !single_ascii {
                let ok = self.terminal_send(text.as_bytes());
                crate::app::OxideApp::trace_input(&format!("[ime] {text:?} ok={ok}"));
            }
            cx.notify();
            return;
        }
        // 十六进制视图 / 只读文档不接收文本输入
        if self.hex.is_some() {
            return;
        }
        // 多光标：一次输入在每个光标处都插入（各自替换自己的选区）
        if !self.extra_cursors.is_empty() && !text.is_empty() {
            self.apply_multi_cursor_edit(oxide_core::EditOp::Insert(text.to_string()));
            self.clear_ime_mark();
            cx.notify();
            return;
        }
        // 单字符括号 / 引号：自动补全或跳越
        if self.try_auto_pair(text) {
            self.clear_ime_mark();
            cx.notify();
            return;
        }
        // 平台给的 range 我们不复用：组字与选区都由内部状态决定，更稳。
        self.clear_ime_mark();
        self.commit_text(text);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _range: Option<Range<usize>>,
        new_text: &str,
        _new_selected_range: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // 终端由 shell 自己管理行编辑；组字中间态不入 PTY，提交时再一次性写入。
        // 这里记下"正在组字"，键盘层据此暂缓把拼音字母直接写给 shell。
        if self.terminal_active && self.terminal_has_focus(_window) {
            self.terminal_ime_composing = !new_text.is_empty();
            cx.notify();
            return;
        }
        self.clear_ime_mark();
        let Some(content) = self.ime_content() else {
            return;
        };
        if new_text.is_empty() {
            cx.notify();
            return;
        }
        let start = self.ime_caret();
        let (next, caret) = insert_text(&content, start, new_text);
        self.write_ime_content(next, caret, false);
        self.ime_marked = Some(ImeMark {
            start,
            chars: new_text.chars().count(),
        });
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _element_bounds: Bounds<Pixels>,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        if self.terminal_active && self.terminal_has_focus(window) {
            let bounds = window.bounds();
            let row_h = 16.0;
            let cell_w = 7.2;
            let cursor = self.terminal_state.screen.cursor;
            let x = 12.0 + cursor.col as f32 * cell_w;
            let y = f32::from(bounds.bottom()) - 174.0 + cursor.row as f32 * row_h;
            return Some(Bounds::new(
                Point::new(px(x), px(y)),
                size(px(2.), px(row_h)),
            ));
        }
        let content = self.active_doc()?.content.clone();
        let pos = utf16_to_pos(&content, range_utf16.start);
        let line_text = content
            .split('\n')
            .nth(pos.line.saturating_sub(1))
            .unwrap_or("")
            .to_string();

        let row_h = (self.settings.font_size as f32) * self.settings.line_height;
        let handle = match self.focused_pane {
            oxide_core::PaneId::Primary => &self.editor_scroll_primary,
            oxide_core::PaneId::Secondary => &self.editor_scroll_secondary,
        };
        let viewport = handle.bounds();
        let offset_y = f32::from(handle.offset().y);

        // 换行时：候选框要贴在这一段上，前缀只取段内的字
        let (row_index, seg_start) = match self
            .active_doc()
            .filter(|doc| self.settings.word_wrap && !doc.is_large())
            .map(|doc| {
                let cols = self.wrap_cols(f32::from(viewport.size.width));
                (doc, cols)
            })
            .filter(|(_, cols)| *cols > 0)
            .map(|(doc, cols)| {
                let layout = self.wrap_layout(doc, cols);
                let index =
                    layout.row_index_for(pos.line.saturating_sub(1), pos.col.saturating_sub(1));
                (index, layout.rows[index].start)
            }) {
            Some((index, start)) => (index, start),
            None => (pos.line.saturating_sub(1), 0),
        };
        let prefix: String = line_text
            .chars()
            .skip(seg_start)
            .take(pos.col.saturating_sub(1).saturating_sub(seg_start))
            .collect();

        let font = gpui_kit::font(crate::fonts::mono());
        let run = gpui_kit::TextRun {
            len: prefix.len(),
            font,
            color: gpui_kit::Hsla::default(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let width = if prefix.is_empty() {
            0.0
        } else {
            let layout = window.text_system().layout_line(
                prefix,
                px(self.settings.font_size as f32),
                &[run],
                None,
            );
            f32::from(layout.width)
        };

        let x = f32::from(viewport.left())
            + crate::ui::editor_area::GUTTER_W
            + crate::ui::editor_area::ROW_PAD_X
            + width;
        let y = f32::from(viewport.top())
            + crate::ui::editor_area::PAD_TOP
            + row_index as f32 * row_h
            + offset_y;
        Some(Bounds::new(
            Point::new(px(x), px(y)),
            size(px(2.), px(row_h)),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let content = self.active_doc()?.content.clone();
        let handle = match self.focused_pane {
            oxide_core::PaneId::Primary => &self.editor_scroll_primary,
            oxide_core::PaneId::Secondary => &self.editor_scroll_secondary,
        };
        let layout = self
            .active_doc()
            .filter(|doc| self.settings.word_wrap && !doc.is_large())
            .map(|doc| {
                let cols = self.wrap_cols(f32::from(handle.bounds().size.width));
                (doc, cols)
            })
            .filter(|(_, cols)| *cols > 0)
            .map(|(doc, cols)| self.wrap_layout(doc, cols));
        let pos = crate::ui::editor_area::caret_from_point_for_ime(
            &content,
            self.settings.font_size as f32,
            self.settings.line_height,
            window,
            handle.bounds(),
            -f32::from(handle.offset().y),
            f32::from(handle.offset().x),
            layout.as_deref(),
            point,
        );
        Some(pos_to_utf16(&content, pos))
    }

    fn accepts_text_input(&self, window: &mut Window, _cx: &mut Context<Self>) -> bool {
        if self.terminal_active && self.terminal_has_focus(window) {
            return true;
        }
        self.hex.is_none()
            && self
                .active_doc()
                .is_some_and(|d| !d.read_only && !d.is_large())
    }
}

/// 把输入处理器挂到窗口上的零尺寸元素：GPUI 要求在 paint 阶段调用 `handle_input`。
pub struct ImeElement {
    view: Entity<OxideApp>,
    focus: FocusHandle,
    terminal: bool,
}

impl ImeElement {
    pub fn new(view: Entity<OxideApp>, focus: FocusHandle) -> Self {
        Self {
            view,
            focus,
            terminal: false,
        }
    }

    pub fn new_terminal(view: Entity<OxideApp>, focus: FocusHandle) -> Self {
        Self {
            view,
            focus,
            terminal: true,
        }
    }
}

impl Element for ImeElement {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let layout_id = window.request_layout(Style::default(), [], cx);
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        _window: &mut Window,
        _cx: &mut App,
    ) -> () {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        _prepaint: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        window.handle_input(
            &self.focus,
            ElementInputHandler::new(bounds, self.view.clone()),
            cx,
        );
        // 记下"处理器已注册"，键盘侧据此决定是否走兜底字符插入
        let registered = if self.terminal {
            self.view.read(cx).terminal_ime_registered
        } else {
            self.view.read(cx).ime_registered
        };
        if !registered {
            self.view.update(cx, |view, _| {
                if self.terminal {
                    view.terminal_ime_registered = true;
                } else {
                    view.ime_registered = true;
                }
            });
            if std::env::var_os("OXIDE_TRACE_INPUT").is_some() {
                use std::io::Write as _;
                if let Ok(mut f) = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(std::env::temp_dir().join("oxide-input.log"))
                {
                    let _ = writeln!(
                        f,
                        "ime handler registered (focused={})",
                        self.focus.is_focused(window)
                    );
                }
            }
        }
    }
}
