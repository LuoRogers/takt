use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use alacritty_terminal::grid::Scroll;
use alacritty_terminal::index::{Column, Line, Point as TermPoint, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::TermMode;
use alacritty_terminal::vte::ansi::{ClearMode, Handler as _};
use gpui_kit::assets::IconName as LucideIcon;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::codec::{
    MouseBtn, MouseEvent, encode_keystroke, encode_mouse_event, format_paste_bytes,
};
use super::element::{TerminalElement, TerminalMetrics};
use super::search::{TermSearchState, recompute_matches, step_match};
use crate::config::TerminalConfig;
use crate::ssh::session::{SshSessionHandle, lock_term};
use crate::ssh::transport::{RepaintSignal, current_repaint_interval};
use crate::ui::theme::{bg_canvas, color_cyan};

#[derive(Debug, Clone)]
pub enum TerminalViewEvent {
    Copied,
    Cleared,
    Error(String),
    Focused,
}

pub struct TerminalView {
    session: Arc<SshSessionHandle>,
    focus_handle: FocusHandle,
    metrics: Rc<Cell<TerminalMetrics>>,
    term_config: TerminalConfig,
    font_size_delta: f32,
    user_zoom_delta: f32,
    search: TermSearchState,
    search_input: Entity<InputState>,
    marked_text: String,
    drag_selecting: bool,
    mouse_button_held: Option<MouseBtn>,
    _subscriptions: Vec<Subscription>,
    _repaint_task: Task<()>,
}

impl EventEmitter<TerminalViewEvent> for TerminalView {}

impl Focusable for TerminalView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TerminalView {
    pub fn new(
        session: Arc<SshSessionHandle>,
        repaint: RepaintSignal,
        term_config: TerminalConfig,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder("搜索终端内容..."));

        let sub =
            cx.subscribe_in(
                &search_input,
                window,
                |this, state, event, _window, cx| match event {
                    InputEvent::Change => {
                        this.search.query = state.read(cx).value().to_string();
                        recompute_matches(&this.session, &mut this.search, true);
                        cx.notify();
                    }
                    InputEvent::PressEnter { secondary, shift } => {
                        step_match(&this.session, &mut this.search, !(*secondary || *shift));
                        cx.notify();
                    }
                    InputEvent::Blur => {}
                    _ => {}
                },
            );

        let repaint_task = cx.spawn(async move |this, cx| {
            loop {
                repaint.notified().await;
                let alive = this
                    .update(cx, |view, cx| {
                        view.sync_search_if_stale();
                        cx.notify();
                    })
                    .is_ok();
                if !alive {
                    break;
                }
                let interval = current_repaint_interval();
                cx.background_executor().timer(interval).await;
            }
        });

        Self {
            session,
            focus_handle,
            metrics: Rc::new(Cell::new(TerminalMetrics::default())),
            term_config,
            font_size_delta: 0.0,
            user_zoom_delta: 0.0,
            search: TermSearchState::default(),
            search_input,
            marked_text: String::new(),
            drag_selecting: false,
            mouse_button_held: None,
            _subscriptions: vec![sub],
            _repaint_task: repaint_task,
        }
    }

    pub fn set_terminal_config(&mut self, cfg: TerminalConfig, font_size_delta: f32) {
        self.term_config = cfg;
        self.font_size_delta = font_size_delta;
    }

    pub fn current_size(&self) -> (u16, u16) {
        let m = self.metrics.get();
        (m.cols.max(2), m.rows.max(2))
    }

    pub fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.open_fresh();
        recompute_matches(&self.session, &mut self.search, true);
        self.search_input.update(cx, |input, cx| {
            input.focus(window, cx);
        });
        cx.notify();
    }

    pub fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.search.open {
            self.search.close();
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    pub fn copy_selection(&mut self, cx: &mut Context<Self>) -> bool {
        let selected = {
            let term = lock_term(self.session.term());
            term.selection_to_string()
        };
        if let Some(text) = selected
            && !text.is_empty()
        {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            cx.emit(TerminalViewEvent::Copied);
            return true;
        }
        false
    }

    pub fn paste_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else {
            return;
        };
        let Some(text) = item.text() else {
            return;
        };
        if text.is_empty() {
            return;
        }
        let bracketed = {
            let term = lock_term(self.session.term());
            term.mode().contains(TermMode::BRACKETED_PASTE)
        };
        let bytes = format_paste_bytes(&text, bracketed);
        self.scroll_to_bottom_internal();
        if let Err(err) = self.session.send_bytes(bytes) {
            cx.emit(TerminalViewEvent::Error(err));
        }
    }

    pub fn clear_screen(&mut self, cx: &mut Context<Self>) {
        {
            let mut term = lock_term(self.session.term());
            term.clear_screen(ClearMode::Saved);
            term.clear_screen(ClearMode::All);
            term.scroll_display(Scroll::Bottom);
        }
        self.session.bump_term_generation();
        self.sync_search_if_stale();
        cx.emit(TerminalViewEvent::Cleared);
        cx.notify();
    }

    fn sync_search_if_stale(&mut self) {
        if !self.search.open || self.search.query.is_empty() {
            return;
        }
        let term_gen = self.session.term_generation();
        let m = self.metrics.get();
        if term_gen != self.search.seen_generation
            || usize::from(m.cols) != self.search.seen_cols
            || usize::from(m.rows) != self.search.seen_rows
        {
            recompute_matches(&self.session, &mut self.search, false);
        }
    }

    fn scroll_to_bottom_internal(&self) {
        let mut term = lock_term(self.session.term());
        if term.grid().display_offset() > 0 {
            term.scroll_display(Scroll::Bottom);
        }
    }

    fn display_offset(&self) -> usize {
        lock_term(self.session.term()).grid().display_offset()
    }

    fn pixel_to_cell(&self, pos: Point<Pixels>) -> (usize, usize, Side) {
        let m = self.metrics.get();
        let rel_x = (f32::from(pos.x) - m.inner_x).max(0.0);
        let rel_y = (f32::from(pos.y) - m.inner_y).max(0.0);
        let col_f = rel_x / m.cell_width.max(1.0);
        let col = (col_f.floor() as usize).min(usize::from(m.cols).saturating_sub(1));
        let row = ((rel_y / m.cell_height.max(1.0)).floor() as usize)
            .min(usize::from(m.rows).saturating_sub(1));
        let side = if col_f.fract() < 0.5 {
            Side::Left
        } else {
            Side::Right
        };
        (col, row, side)
    }

    fn cell_to_term_point(&self, col: usize, row: usize) -> TermPoint {
        let offset = lock_term(self.session.term()).grid().display_offset() as i32;
        TermPoint::new(Line(row as i32 - offset), Column(col))
    }

    fn send_term_bytes(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        self.scroll_to_bottom_internal();
        if let Err(err) = self.session.send_bytes(bytes) {
            cx.emit(TerminalViewEvent::Error(err));
        }
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ks = &event.keystroke;
        let mods = ks.modifiers;

        // Let global / app-level shortcuts bubble up
        if is_app_shortcut(ks) {
            return;
        }

        if ks.key == "escape" && self.search.open {
            self.close_search(window, cx);
            cx.stop_propagation();
            return;
        }

        // Ctrl+Shift+C copies terminal selection
        if mods.control && mods.shift && !mods.alt && ks.key.eq_ignore_ascii_case("c") {
            self.copy_selection(cx);
            cx.stop_propagation();
            return;
        }

        // Ctrl+Shift+V pastes clipboard
        if mods.control && mods.shift && !mods.alt && ks.key.eq_ignore_ascii_case("v") {
            self.paste_clipboard(cx);
            cx.stop_propagation();
            return;
        }

        // Ctrl+Shift+K clears terminal screen
        if mods.control && mods.shift && !mods.alt && ks.key.eq_ignore_ascii_case("k") {
            self.clear_screen(cx);
            cx.stop_propagation();
            return;
        }

        // Ctrl+Shift+F opens terminal search
        if mods.control && mods.shift && !mods.alt && ks.key.eq_ignore_ascii_case("f") {
            self.open_search(window, cx);
            cx.stop_propagation();
            return;
        }

        // Ctrl+= / Ctrl+- / Ctrl+0 adjusts terminal font zoom
        if mods.control && !mods.alt && !mods.platform {
            match ks.key.as_str() {
                "=" | "+" => {
                    self.user_zoom_delta = (self.user_zoom_delta + 1.0).clamp(-4.0, 8.0);
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                "-" => {
                    self.user_zoom_delta = (self.user_zoom_delta - 1.0).clamp(-4.0, 8.0);
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                "0" => {
                    if self.user_zoom_delta != 0.0 {
                        self.user_zoom_delta = 0.0;
                        cx.notify();
                    }
                    cx.stop_propagation();
                    return;
                }
                _ => {}
            }
        }

        // While IME is actively composing, let IME handle keys
        if !self.marked_text.is_empty() {
            return;
        }

        let app_cursor = lock_term(self.session.term())
            .mode()
            .contains(TermMode::APP_CURSOR);

        if let Some(bytes) = encode_keystroke(ks, app_cursor) {
            self.send_term_bytes(bytes, cx);
            cx.stop_propagation();
        }
    }

    fn handle_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        cx.emit(TerminalViewEvent::Focused);

        let (col, row, side) = self.pixel_to_cell(event.position);
        let (mouse_mode, sgr) = {
            let term = lock_term(self.session.term());
            let mode = *term.mode();
            (
                mode.intersects(TermMode::MOUSE_MODE),
                mode.contains(TermMode::SGR_MOUSE),
            )
        };

        if mouse_mode && !event.modifiers.shift {
            let btn = match event.button {
                MouseButton::Left => Some(MouseBtn::Left),
                MouseButton::Middle => Some(MouseBtn::Middle),
                MouseButton::Right => Some(MouseBtn::Right),
                _ => None,
            };
            if let Some(btn) = btn {
                self.mouse_button_held = Some(btn);
                if let Some(bytes) =
                    encode_mouse_event(MouseEvent::Press(btn), col, row, event.modifiers, sgr)
                {
                    self.send_term_bytes(bytes, cx);
                }
            }
            return;
        }

        match event.button {
            MouseButton::Left => {
                let pt = self.cell_to_term_point(col, row);
                let sel_type = match event.click_count {
                    2 => SelectionType::Semantic,
                    3 => SelectionType::Lines,
                    _ => SelectionType::Simple,
                };
                {
                    let mut term = lock_term(self.session.term());
                    term.selection = Some(Selection::new(sel_type, pt, side));
                }
                self.drag_selecting = true;
                cx.notify();
            }
            MouseButton::Right if self.term_config.right_click_paste => {
                self.paste_clipboard(cx);
            }
            _ => {}
        }
    }

    fn handle_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.drag_selecting && event.pressed_button == Some(MouseButton::Left) {
            let (col, row, side) = self.pixel_to_cell(event.position);
            let pt = self.cell_to_term_point(col, row);
            {
                let mut term = lock_term(self.session.term());
                if let Some(sel) = term.selection.as_mut() {
                    sel.update(pt, side);
                }
            }
            cx.notify();
            return;
        }

        let (mouse_motion, sgr) = {
            let term = lock_term(self.session.term());
            let mode = *term.mode();
            (
                mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION),
                mode.contains(TermMode::SGR_MOUSE),
            )
        };
        if mouse_motion && !event.modifiers.shift {
            let (col, row, _) = self.pixel_to_cell(event.position);
            if let Some(bytes) = encode_mouse_event(
                MouseEvent::Move(self.mouse_button_held),
                col,
                row,
                event.modifiers,
                sgr,
            ) {
                self.send_term_bytes(bytes, cx);
            }
        }
    }

    fn handle_mouse_up(
        &mut self,
        event: &MouseUpEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(btn) = self.mouse_button_held.take() {
            let (mouse_mode, sgr) = {
                let term = lock_term(self.session.term());
                let mode = *term.mode();
                (
                    mode.intersects(TermMode::MOUSE_MODE),
                    mode.contains(TermMode::SGR_MOUSE),
                )
            };
            if mouse_mode {
                let (col, row, _) = self.pixel_to_cell(event.position);
                if let Some(bytes) =
                    encode_mouse_event(MouseEvent::Release(btn), col, row, event.modifiers, sgr)
                {
                    self.send_term_bytes(bytes, cx);
                }
            }
        }

        if self.drag_selecting && event.button == MouseButton::Left {
            self.drag_selecting = false;
            if self.term_config.copy_on_select {
                self.copy_selection(cx);
            }
            cx.notify();
        }
    }

    fn handle_scroll_wheel(
        &mut self,
        event: &ScrollEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let delta_y = match event.delta {
            ScrollDelta::Lines(pt) => pt.y,
            ScrollDelta::Pixels(pt) => f32::from(pt.y) / self.metrics.get().cell_height.max(12.0),
        };
        if delta_y.abs() < 0.01 {
            return;
        }

        let (mouse_mode, sgr) = {
            let term = lock_term(self.session.term());
            let mode = *term.mode();
            (
                mode.intersects(TermMode::MOUSE_MODE),
                mode.contains(TermMode::SGR_MOUSE),
            )
        };
        if mouse_mode && !event.modifiers.shift {
            let (col, row, _) = self.pixel_to_cell(event.position);
            let ev = if delta_y > 0.0 {
                MouseEvent::WheelUp
            } else {
                MouseEvent::WheelDown
            };
            if let Some(bytes) = encode_mouse_event(ev, col, row, event.modifiers, sgr) {
                self.send_term_bytes(bytes, cx);
            }
            return;
        }

        let lines = (delta_y.round() as i32) * 3;
        if lines != 0 {
            let mut term = lock_term(self.session.term());
            term.scroll_display(Scroll::Delta(lines));
            cx.notify();
        }
    }
}

impl EntityInputHandler for TerminalView {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let utf16_len = self.marked_text.encode_utf16().count();
        let start = range.start.min(utf16_len);
        let end = range.end.min(utf16_len);
        *adjusted_range = Some(start..end);
        let slice: Vec<u16> = self
            .marked_text
            .encode_utf16()
            .skip(start)
            .take(end - start)
            .collect();
        String::from_utf16(&slice).ok()
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let len = self.marked_text.encode_utf16().count();
        Some(UTF16Selection {
            range: len..len,
            reversed: false,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        if self.marked_text.is_empty() {
            None
        } else {
            Some(0..self.marked_text.encode_utf16().count())
        }
    }

    fn unmark_text(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.marked_text.is_empty() {
            self.marked_text.clear();
            cx.notify();
        }
    }

    fn replace_text_in_range(
        &mut self,
        _range: Option<Range<usize>>,
        text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.marked_text.clear();
        if !text.is_empty() {
            self.send_term_bytes(text.as_bytes().to_vec(), cx);
        }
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
        self.marked_text = new_text.to_string();
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let m = self.metrics.get();
        let x = f32::from(element_bounds.origin.x)
            + super::element::TERM_PAD_X
            + m.cursor_col as f32 * m.cell_width;
        let y = f32::from(element_bounds.origin.y)
            + super::element::TERM_PAD_Y
            + m.cursor_row as f32 * m.cell_height;
        Some(Bounds {
            origin: point(px(x), px(y)),
            size: size(px(m.cell_width), px(m.cell_height)),
        })
    }

    fn character_index_for_point(
        &mut self,
        _point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.marked_text.encode_utf16().count())
    }
}

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let has_focus = self.focus_handle.is_focused(window);
        let font_size = (self.term_config.font_size + self.font_size_delta + self.user_zoom_delta)
            .clamp(9.0, 28.0);
        let search_snapshot = TermSearchState {
            open: self.search.open,
            query: self.search.query.clone(),
            case_sensitive: self.search.case_sensitive,
            matches: self.search.matches.clone(),
            current_idx: self.search.current_idx,
            seen_generation: self.search.seen_generation,
            seen_cols: self.search.seen_cols,
            seen_rows: self.search.seen_rows,
        };

        let term_el = TerminalElement::new(
            cx.entity().clone(),
            self.focus_handle.clone(),
            Arc::clone(&self.session),
            Rc::clone(&self.metrics),
            SharedString::new_static("Cascadia Mono"),
            font_size,
            self.term_config.line_height,
            self.term_config.cursor_style,
            has_focus,
            self.marked_text.clone(),
            search_snapshot,
        );

        let scrolled_back = self.display_offset() > 0;
        let search_open = self.search.open;
        let match_label = if self.search.query.is_empty() {
            String::new()
        } else if self.search.matches.is_empty() {
            "0/0".to_string()
        } else {
            format!(
                "{}/{}",
                self.search.current_idx + 1,
                self.search.matches.len()
            )
        };
        let case_sensitive = self.search.case_sensitive;

        let theme = cx.theme();
        let popover_bg = theme.popover;
        let popover_border = theme.border;
        let muted = theme.muted_foreground;

        let right_click_paste = self.term_config.right_click_paste;
        let view_entity = cx.entity().clone();

        let base = div()
            .id("takt-terminal-view")
            .relative()
            .size_full()
            .bg(bg_canvas())
            .key_context("Terminal")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::handle_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::handle_mouse_down))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::handle_mouse_down))
            .on_mouse_move(cx.listener(Self::handle_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::handle_mouse_up))
            .on_mouse_up(MouseButton::Right, cx.listener(Self::handle_mouse_up))
            .on_mouse_up(MouseButton::Middle, cx.listener(Self::handle_mouse_up))
            .on_scroll(cx.listener(Self::handle_scroll_wheel))
            .child(term_el)
            .when(search_open, |this| {
                this.child(
                    div()
                        .absolute()
                        .top(px(10.0))
                        .right(px(12.0))
                        .w(px(360.0))
                        .p(px(8.0))
                        .rounded(px(8.0))
                        .bg(popover_bg)
                        .border_1()
                        .border_color(popover_border)
                        .shadow_lg()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            h_flex()
                                .gap(px(6.0))
                                .items_center()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .child(Input::new(&self.search_input).small()),
                                )
                                .when(!match_label.is_empty(), |row| {
                                    row.child(
                                        div()
                                            .text_xs()
                                            .text_color(muted)
                                            .px(px(4.0))
                                            .child(match_label),
                                    )
                                })
                                .child(
                                    Button::new("term-search-case")
                                        .ghost()
                                        .xsmall()
                                        .label("Aa")
                                        .when(case_sensitive, |b| b.text_color(color_cyan()))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.search.case_sensitive =
                                                !this.search.case_sensitive;
                                            recompute_matches(
                                                &this.session,
                                                &mut this.search,
                                                true,
                                            );
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Button::new("term-search-prev")
                                        .ghost()
                                        .xsmall()
                                        .icon(LucideIcon::ChevronUp)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            step_match(&this.session, &mut this.search, false);
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Button::new("term-search-next")
                                        .ghost()
                                        .xsmall()
                                        .icon(LucideIcon::ChevronDown)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            step_match(&this.session, &mut this.search, true);
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Button::new("term-search-close")
                                        .ghost()
                                        .xsmall()
                                        .icon(LucideIcon::X)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.close_search(window, cx);
                                        })),
                                ),
                        ),
                )
            })
            .when(scrolled_back, |this| {
                this.child(
                    div()
                        .absolute()
                        .bottom(px(14.0))
                        .right(px(16.0))
                        .shadow_md()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            Button::new("term-scroll-bottom")
                                .outline()
                                .small()
                                .icon(LucideIcon::ArrowDown)
                                .label("回到底部")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.scroll_to_bottom_internal();
                                    cx.notify();
                                })),
                        ),
                )
            });

        if right_click_paste {
            base.into_any_element()
        } else {
            let v1 = view_entity.clone();
            let v2 = view_entity.clone();
            let v3 = view_entity.clone();
            let v4 = view_entity;
            base.context_menu(move |menu, _, _| {
                let c1 = v1.clone();
                let c2 = v2.clone();
                let c3 = v3.clone();
                let c4 = v4.clone();
                menu.item(
                    PopupMenuItem::new("复制选区")
                        .icon(LucideIcon::Copy)
                        .on_click(move |_, _, cx| {
                            c1.update(cx, |v, cx| {
                                v.copy_selection(cx);
                            });
                        }),
                )
                .item(
                    PopupMenuItem::new("粘贴")
                        .icon(LucideIcon::ClipboardPaste)
                        .on_click(move |_, _, cx| {
                            c2.update(cx, |v, cx| v.paste_clipboard(cx));
                        }),
                )
                .separator()
                .item(
                    PopupMenuItem::new("搜索终端")
                        .icon(LucideIcon::Search)
                        .on_click(move |_, window, cx| {
                            c3.update(cx, |v, cx| v.open_search(window, cx));
                        }),
                )
                .item(
                    PopupMenuItem::new("清屏")
                        .icon(LucideIcon::Eraser)
                        .on_click(move |_, _, cx| {
                            c4.update(cx, |v, cx| v.clear_screen(cx));
                        }),
                )
            })
            .into_any_element()
        }
    }
}

fn is_app_shortcut(ks: &Keystroke) -> bool {
    let m = ks.modifiers;
    if ks.key == "f11" && !m.control && !m.alt && !m.shift {
        return true;
    }
    if m.control && !m.alt && !m.platform {
        if !m.shift && matches!(ks.key.as_str(), "k" | "," | "t" | "w" | "tab") {
            return true;
        }
        if m.shift && matches!(ks.key.as_str(), "l" | "g" | "j" | "tab") {
            return true;
        }
    }
    m.alt && !m.control && !m.platform && ks.key.eq_ignore_ascii_case("g")
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Keystroke, Modifiers};

    use super::is_app_shortcut;

    fn ks(key: &str, modifiers: Modifiers) -> Keystroke {
        Keystroke {
            modifiers,
            key: key.to_string(),
            key_char: None,
        }
    }

    #[test]
    fn terminal_ctrl_keys_stay_in_terminal() {
        let ctrl = Modifiers::control();
        assert!(!is_app_shortcut(&ks("l", ctrl)));
        assert!(!is_app_shortcut(&ks("c", ctrl)));
        assert!(!is_app_shortcut(&ks("f", ctrl)));
    }

    #[test]
    fn app_shortcuts_bubble_out_of_terminal() {
        let ctrl_shift = Modifiers {
            control: true,
            shift: true,
            ..Modifiers::none()
        };
        assert!(is_app_shortcut(&ks("l", ctrl_shift)));
        assert!(is_app_shortcut(&ks("g", ctrl_shift)));
        assert!(is_app_shortcut(&ks("j", ctrl_shift)));
        assert!(is_app_shortcut(&ks("tab", ctrl_shift)));
        assert!(is_app_shortcut(&ks("g", Modifiers::alt())));
        assert!(is_app_shortcut(&ks("f11", Modifiers::none())));
    }
}
