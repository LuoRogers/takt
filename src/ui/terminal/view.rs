use std::time::{Duration, Instant};

use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::TermMode;
use eframe::egui::{self, CursorIcon, EventFilter, FontId, ImeEvent, Key, Pos2, Rect, Sense};

use super::codec::{MouseBtn, MouseEvent, encode_key, encode_mouse_event, format_paste_bytes};
use super::render::{capture_snapshot, paint_snapshot};
use super::search::{
    TermSearchState, recompute_matches, show_scroll_bottom_pill, show_search_overlay,
};
use crate::config::{CursorStyle, TerminalConfig};
use crate::ssh::session::{SshSessionHandle, lock_term};
use crate::ui::widgets::menu_item;
use crate::ui::window::top_bar::{COLOR_ERROR, TEXT_MUTED, TEXT_PRIMARY};

const PADDING_X: f32 = 12.0;
const PADDING_Y: f32 = 10.0;
const COMPACT_PADDING_X: f32 = 6.0;
const COMPACT_PADDING_Y: f32 = 5.0;
const DEFAULT_FONT_SIZE: f32 = 14.0;
const MIN_FONT_SIZE: f32 = 9.0;
const MAX_FONT_SIZE: f32 = 28.0;
const RESIZE_DEBOUNCE: Duration = Duration::from_millis(150);

#[derive(Clone, Copy)]
pub struct TerminalRenderOpts {
    pub base_font_size: f32,
    pub line_height: f32,
    pub cursor_style: CursorStyle,
    pub copy_on_select: bool,
    pub right_click_paste: bool,
    pub font_delta: f32,
    pub compact_padding: bool,
    pub allow_keyboard: bool,
    pub show_overlays: bool,
}

impl TerminalRenderOpts {
    pub fn from_config(cfg: &TerminalConfig) -> Self {
        Self {
            base_font_size: cfg.font_size.clamp(10.0, 24.0),
            line_height: cfg.line_height.clamp(1.05, 1.60),
            cursor_style: cfg.cursor_style,
            copy_on_select: cfg.copy_on_select,
            right_click_paste: cfg.right_click_paste,
            font_delta: 0.0,
            compact_padding: false,
            allow_keyboard: true,
            show_overlays: true,
        }
    }
}

#[derive(Default)]
pub struct TerminalOutcome {
    pub copied: bool,
    pub cleared: bool,
    pub activated: bool,
    pub error: Option<String>,
}

pub struct TerminalView {
    cols: u16,
    rows: u16,
    zoom_delta: f32,
    last_base_font: f32,
    scroll_accum: f32,
    last_mouse_cell: Option<(usize, usize)>,
    pressed_mouse_btns: [bool; 3],
    pending_resize: Option<(u16, u16, Instant)>,
    search: TermSearchState,
    clipboard: Option<arboard::Clipboard>,
}

impl TerminalView {
    pub fn new(cols: u16, rows: u16) -> Self {
        Self {
            cols,
            rows,
            zoom_delta: 0.0,
            last_base_font: DEFAULT_FONT_SIZE,
            scroll_accum: 0.0,
            last_mouse_cell: None,
            pressed_mouse_btns: [false; 3],
            pending_resize: None,
            search: TermSearchState::default(),
            clipboard: arboard::Clipboard::new().ok(),
        }
    }

    pub fn size(&self) -> (u16, u16) {
        (self.cols, self.rows)
    }

    pub fn zoom_pct(&self) -> u32 {
        let base = self.last_base_font.max(10.0);
        (((base + self.zoom_delta).clamp(MIN_FONT_SIZE, MAX_FONT_SIZE) / base) * 100.0).round()
            as u32
    }

    pub fn reset_zoom(&mut self) {
        self.zoom_delta = 0.0;
    }

    pub fn open_search(&mut self) {
        self.search.open_and_focus();
    }

    pub fn is_search_open(&self) -> bool {
        self.search.open
    }

    pub fn clear_buffer(&self, session: &SshSessionHandle) {
        {
            let mut term = lock_term(session.term());
            term.grid_mut().clear_history();
            term.scroll_display(Scroll::Bottom);
        }
        session.bump_term_generation();
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        session: &SshSessionHandle,
        request_focus: bool,
        cfg: &TerminalConfig,
    ) -> TerminalOutcome {
        self.show_with_opts(
            ui,
            session,
            request_focus,
            TerminalRenderOpts::from_config(cfg),
        )
    }

    pub fn show_with_opts(
        &mut self,
        ui: &mut egui::Ui,
        session: &SshSessionHandle,
        request_focus: bool,
        opts: TerminalRenderOpts,
    ) -> TerminalOutcome {
        let mut outcome = TerminalOutcome::default();
        let avail = ui.available_size();
        let (rect, response) = ui.allocate_exact_size(avail, Sense::click_and_drag());
        let mouse_reporting = {
            let term = lock_term(session.term());
            term.mode().intersects(TermMode::MOUSE_MODE)
        };
        let shift_held = ui.input(|i| i.modifiers.shift);
        let cursor_icon = if mouse_reporting && !shift_held {
            CursorIcon::Default
        } else {
            CursorIcon::Text
        };
        let response = response.on_hover_cursor(cursor_icon);

        let pointer_activated = response.clicked()
            || response.secondary_clicked()
            || response.drag_started()
            || (response.hovered() && ui.input(|i| i.pointer.any_pressed()));
        if pointer_activated {
            outcome.activated = true;
        }
        if request_focus || pointer_activated {
            ui.ctx()
                .plugin::<egui::text_selection::LabelSelectionState>()
                .lock()
                .clear_selection();
            response.request_focus();
        }

        let label_selected = ui
            .ctx()
            .plugin::<egui::text_selection::LabelSelectionState>()
            .lock()
            .has_selection();
        let has_focus = opts.allow_keyboard && response.has_focus() && !label_selected;
        if has_focus {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    response.id,
                    EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                );
            });
            self.handle_zoom_shortcuts(ui);
        }

        self.last_base_font = opts.base_font_size;
        let effective_font = (opts.base_font_size + self.zoom_delta + opts.font_delta)
            .clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
        let line_ratio = if opts.compact_padding {
            (opts.line_height - 0.05).clamp(1.05, 1.55)
        } else {
            opts.line_height
        };
        let pad_x = if opts.compact_padding {
            COMPACT_PADDING_X
        } else {
            PADDING_X
        };
        let pad_y = if opts.compact_padding {
            COMPACT_PADDING_Y
        } else {
            PADDING_Y
        };

        let font_id = FontId::monospace(effective_font);
        let cell_width = ui.fonts_mut(|f| f.glyph_width(&font_id, 'M')).max(5.0);
        let cell_height = (effective_font * line_ratio).round().max(11.0);

        let inner_rect = Rect::from_min_max(
            Pos2::new(rect.min.x + pad_x, rect.min.y + pad_y),
            Pos2::new(
                (rect.max.x - pad_x).max(rect.min.x + pad_x + cell_width),
                (rect.max.y - pad_y).max(rect.min.y + pad_y + cell_height),
            ),
        );

        let new_cols = (inner_rect.width() / cell_width).floor().max(2.0) as u16;
        let new_rows = (inner_rect.height() / cell_height).floor().max(2.0) as u16;
        if new_cols != self.cols || new_rows != self.rows {
            let now = Instant::now();
            match self.pending_resize {
                Some((pc, pr, since)) if pc == new_cols && pr == new_rows => {
                    let elapsed = now.duration_since(since);
                    if elapsed >= RESIZE_DEBOUNCE {
                        self.cols = new_cols;
                        self.rows = new_rows;
                        self.pending_resize = None;
                        if let Err(err) = session.resize(new_cols, new_rows) {
                            outcome.error = Some(err);
                        }
                        session.bump_term_generation();
                    } else {
                        ui.ctx().request_repaint_after(RESIZE_DEBOUNCE - elapsed);
                    }
                }
                _ => {
                    self.pending_resize = Some((new_cols, new_rows, now));
                    ui.ctx().request_repaint_after(RESIZE_DEBOUNCE);
                }
            }
        } else {
            self.pending_resize = None;
        }

        self.handle_mouse(
            ui,
            &response,
            inner_rect,
            cell_width,
            cell_height,
            opts.copy_on_select,
            opts.right_click_paste,
            session,
            &mut outcome,
        );

        if has_focus {
            self.handle_keyboard(ui, session, &mut outcome);
        }

        if self.search.open {
            let resized = !self.search.query.is_empty() && {
                let term = lock_term(session.term());
                self.search.seen_cols != term.columns()
                    || self.search.seen_rows != term.screen_lines()
            };
            if resized || self.search.seen_generation != session.term_generation() {
                recompute_matches(session, &mut self.search, false);
            }
        }

        let snap = capture_snapshot(
            session,
            self.cols,
            self.rows,
            has_focus,
            opts.cursor_style,
            &self.search,
        );
        paint_snapshot(
            ui,
            rect,
            inner_rect,
            &font_id,
            cell_width,
            cell_height,
            self.rows,
            has_focus,
            opts.cursor_style,
            &snap,
        );

        if opts.show_overlays
            && (show_search_overlay(ui, rect, &mut self.search, session)
                || show_scroll_bottom_pill(ui, rect, snap.display_offset, session))
        {
            response.request_focus();
        }

        outcome
    }

    fn handle_zoom_shortcuts(&mut self, ui: &mut egui::Ui) {
        ui.ctx().input_mut(|i| {
            if i.consume_key(egui::Modifiers::CTRL, Key::Equals)
                || i.consume_key(egui::Modifiers::CTRL, Key::Plus)
            {
                self.zoom_delta = (self.zoom_delta + 1.0).min(12.0);
            } else if i.consume_key(egui::Modifiers::CTRL, Key::Minus) {
                self.zoom_delta = (self.zoom_delta - 1.0).max(-6.0);
            } else if i.consume_key(egui::Modifiers::CTRL, Key::Num0) {
                self.zoom_delta = 0.0;
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_mouse(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        inner_rect: Rect,
        cell_width: f32,
        cell_height: f32,
        copy_on_select: bool,
        right_click_paste: bool,
        session: &SshSessionHandle,
        outcome: &mut TerminalOutcome,
    ) {
        let (mode, tcols, trows) = {
            let term = lock_term(session.term());
            (*term.mode(), term.columns(), term.screen_lines())
        };
        let shift_held = ui.input(|i| i.modifiers.shift);

        if mode.intersects(TermMode::MOUSE_MODE) {
            if !shift_held {
                self.handle_remote_mouse(
                    ui,
                    response,
                    inner_rect,
                    cell_width,
                    cell_height,
                    tcols,
                    trows,
                    mode,
                    session,
                    outcome,
                );
                return;
            }
            // Shift bypass active: still flush any pending remote button Release events
            // so the remote TUI never gets stuck with a pressed button.
            self.flush_remote_mouse_releases(
                ui,
                inner_rect,
                cell_width,
                cell_height,
                tcols,
                trows,
                mode.contains(TermMode::SGR_MOUSE),
                session,
                outcome,
            );
        } else {
            self.last_mouse_cell = None;
            self.pressed_mouse_btns = [false; 3];
        }

        if response.hovered() {
            let scroll_y = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll_y.abs() > 0.01 {
                self.scroll_accum += scroll_y;
                let lines = (self.scroll_accum / cell_height).trunc() as i32;
                if lines != 0 {
                    self.scroll_accum -= (lines as f32) * cell_height;
                    if mode.contains(TermMode::ALT_SCREEN)
                        && mode.contains(TermMode::ALTERNATE_SCROLL)
                    {
                        let seq: &[u8] = if lines > 0 {
                            if mode.contains(TermMode::APP_CURSOR) {
                                b"\x1bOA"
                            } else {
                                b"\x1b[A"
                            }
                        } else if mode.contains(TermMode::APP_CURSOR) {
                            b"\x1bOB"
                        } else {
                            b"\x1b[B"
                        };
                        let count = lines.unsigned_abs().min(10);
                        let mut buf = Vec::with_capacity(seq.len() * count as usize);
                        for _ in 0..count {
                            buf.extend_from_slice(seq);
                        }
                        if let Err(err) = session.send_bytes(buf) {
                            outcome.error = Some(err);
                        }
                    } else {
                        let mut term = lock_term(session.term());
                        term.scroll_display(Scroll::Delta(lines));
                    }
                }
            } else {
                self.scroll_accum = 0.0;
            }
        }

        let pointer_pos = ui.input(|i| i.pointer.interact_pos());
        if response.drag_started_by(egui::PointerButton::Primary) {
            let start_pos = ui.input(|i| i.pointer.press_origin()).or(pointer_pos);
            if let Some(spos) = start_pos {
                let mut term = lock_term(session.term());
                let (tcols, trows) = (term.columns(), term.screen_lines());
                let display_offset = term.grid().display_offset() as i32;
                let (pt, side) = pos_to_point(
                    spos,
                    inner_rect,
                    cell_width,
                    cell_height,
                    tcols,
                    trows,
                    display_offset,
                );
                let mut sel = Selection::new(SelectionType::Simple, pt, side);
                if let Some(cur) = pointer_pos {
                    let (cpt, cside) = pos_to_point(
                        cur,
                        inner_rect,
                        cell_width,
                        cell_height,
                        tcols,
                        trows,
                        display_offset,
                    );
                    sel.update(cpt, cside);
                }
                term.selection = Some(sel);
            }
        } else if response.dragged_by(egui::PointerButton::Primary)
            && let Some(pos) = pointer_pos
        {
            let mut term = lock_term(session.term());
            let (tcols, trows) = (term.columns(), term.screen_lines());
            let display_offset = term.grid().display_offset() as i32;
            let (pt, side) = pos_to_point(
                pos,
                inner_rect,
                cell_width,
                cell_height,
                tcols,
                trows,
                display_offset,
            );
            if let Some(sel) = term.selection.as_mut() {
                sel.update(pt, side);
            }
        } else if response.drag_stopped_by(egui::PointerButton::Primary) {
            if copy_on_select {
                self.copy_selection(session, outcome);
            }
        } else if response.triple_clicked_by(egui::PointerButton::Primary)
            && let Some(pos) = pointer_pos
        {
            self.select_with_type(
                session,
                pos,
                inner_rect,
                cell_width,
                cell_height,
                SelectionType::Lines,
            );
            if copy_on_select {
                self.copy_selection(session, outcome);
            }
        } else if response.double_clicked_by(egui::PointerButton::Primary)
            && let Some(pos) = pointer_pos
        {
            self.select_with_type(
                session,
                pos,
                inner_rect,
                cell_width,
                cell_height,
                SelectionType::Semantic,
            );
            if copy_on_select {
                self.copy_selection(session, outcome);
            }
        } else if response.clicked_by(egui::PointerButton::Primary) {
            let mut term = lock_term(session.term());
            term.selection = None;
        }

        if right_click_paste {
            if response.clicked_by(egui::PointerButton::Secondary) {
                self.paste_from_clipboard(session, outcome);
            }
        } else {
            let has_selection = {
                let term = lock_term(session.term());
                term.selection_to_string().is_some_and(|s| !s.is_empty())
            };
            response.context_menu(|ui| {
                let copy_color = if has_selection {
                    TEXT_PRIMARY
                } else {
                    TEXT_MUTED
                };
                if ui
                    .add_enabled_ui(has_selection, |ui| menu_item(ui, "复制", copy_color, 148.0))
                    .inner
                    .clicked()
                {
                    self.copy_selection(session, outcome);
                    let mut term = lock_term(session.term());
                    term.selection = None;
                    ui.close();
                }
                if menu_item(ui, "粘贴", TEXT_PRIMARY, 148.0).clicked() {
                    self.paste_from_clipboard(session, outcome);
                    ui.close();
                }
                if menu_item(ui, "查找 (Ctrl+Shift+F)", TEXT_PRIMARY, 148.0).clicked() {
                    self.open_search();
                    ui.close();
                }
                ui.separator();
                if menu_item(ui, "清空缓冲", TEXT_PRIMARY, 148.0).clicked() {
                    self.clear_buffer(session);
                    outcome.cleared = true;
                    ui.close();
                }
                if menu_item(ui, "发送中断 (Ctrl+C)", COLOR_ERROR, 148.0).clicked() {
                    if let Err(err) = session.send_bytes(vec![0x03]) {
                        outcome.error = Some(err);
                    }
                    ui.close();
                }
            });
        }
    }

    fn paste_from_clipboard(&mut self, session: &SshSessionHandle, outcome: &mut TerminalOutcome) {
        match self.get_clipboard_text() {
            Ok(text) if !text.is_empty() => {
                if let Err(err) = send_paste(session, &text) {
                    outcome.error = Some(err);
                }
            }
            Ok(_) => {}
            Err(err) => outcome.error = Some(err),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_remote_mouse(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        inner_rect: Rect,
        cell_width: f32,
        cell_height: f32,
        cols: usize,
        rows: usize,
        mode: TermMode,
        session: &SshSessionHandle,
        outcome: &mut TerminalOutcome,
    ) {
        let sgr = mode.contains(TermMode::SGR_MOUSE);
        let rect = response.rect;

        let to_cell = |pos: Pos2| -> (usize, usize) {
            let col = (((pos.x - inner_rect.min.x) / cell_width).floor() as isize)
                .clamp(0, cols.saturating_sub(1) as isize) as usize;
            let row = (((pos.y - inner_rect.min.y) / cell_height).floor() as isize)
                .clamp(0, rows.saturating_sub(1) as isize) as usize;
            (col, row)
        };

        let events = ui.input(|i| i.events.clone());
        let mut out_bytes = Vec::new();
        for ev in &events {
            if let egui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers,
            } = ev
            {
                let (btn, btn_idx) = match button {
                    egui::PointerButton::Primary => (MouseBtn::Left, 0),
                    egui::PointerButton::Middle => (MouseBtn::Middle, 1),
                    egui::PointerButton::Secondary => (MouseBtn::Right, 2),
                    _ => continue,
                };
                let (col, row) = to_cell(*pos);
                let kind = if *pressed {
                    if !rect.contains(*pos) {
                        continue;
                    }
                    self.pressed_mouse_btns[btn_idx] = true;
                    self.last_mouse_cell = Some((col, row));
                    MouseEvent::Press(btn)
                } else {
                    if !self.pressed_mouse_btns[btn_idx] {
                        continue;
                    }
                    self.pressed_mouse_btns[btn_idx] = false;
                    self.last_mouse_cell = None;
                    MouseEvent::Release(btn)
                };
                if let Some(bytes) = encode_mouse_event(kind, col, row, *modifiers, sgr) {
                    out_bytes.extend_from_slice(&bytes);
                }
            }
        }

        if response.hovered() {
            let scroll_y = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll_y.abs() > 0.01 {
                self.scroll_accum += scroll_y;
                let lines = (self.scroll_accum / cell_height).trunc() as i32;
                if lines != 0 {
                    self.scroll_accum -= (lines as f32) * cell_height;
                    if let Some(pos) = ui.input(|i| i.pointer.hover_pos()) {
                        let (col, row) = to_cell(pos);
                        let mods = ui.input(|i| i.modifiers);
                        let kind = if lines > 0 {
                            MouseEvent::WheelUp
                        } else {
                            MouseEvent::WheelDown
                        };
                        for _ in 0..lines.unsigned_abs().min(8) {
                            if let Some(bytes) = encode_mouse_event(kind, col, row, mods, sgr) {
                                out_bytes.extend_from_slice(&bytes);
                            }
                        }
                    }
                }
            } else {
                self.scroll_accum = 0.0;
            }

            let held_btn = ui.input(|i| {
                if i.pointer.primary_down() {
                    Some(MouseBtn::Left)
                } else if i.pointer.middle_down() {
                    Some(MouseBtn::Middle)
                } else if i.pointer.secondary_down() {
                    Some(MouseBtn::Right)
                } else {
                    None
                }
            });
            let report_motion = mode.contains(TermMode::MOUSE_MOTION)
                || (mode.contains(TermMode::MOUSE_DRAG) && held_btn.is_some());
            if report_motion && let Some(pos) = ui.input(|i| i.pointer.hover_pos()) {
                let cell = to_cell(pos);
                if self.last_mouse_cell != Some(cell) {
                    self.last_mouse_cell = Some(cell);
                    let mods = ui.input(|i| i.modifiers);
                    if let Some(bytes) =
                        encode_mouse_event(MouseEvent::Move(held_btn), cell.0, cell.1, mods, sgr)
                    {
                        out_bytes.extend_from_slice(&bytes);
                    }
                }
            }
        }

        if !out_bytes.is_empty()
            && let Err(err) = session.send_bytes(out_bytes)
        {
            outcome.error = Some(err);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn flush_remote_mouse_releases(
        &mut self,
        ui: &egui::Ui,
        inner_rect: Rect,
        cell_width: f32,
        cell_height: f32,
        cols: usize,
        rows: usize,
        sgr: bool,
        session: &SshSessionHandle,
        outcome: &mut TerminalOutcome,
    ) {
        if !self.pressed_mouse_btns.iter().any(|&p| p) {
            return;
        }
        let events = ui.input(|i| i.events.clone());
        let mut out_bytes = Vec::new();
        for ev in &events {
            if let egui::Event::PointerButton {
                pos,
                button,
                pressed: false,
                modifiers,
            } = ev
            {
                let (btn, btn_idx) = match button {
                    egui::PointerButton::Primary => (MouseBtn::Left, 0),
                    egui::PointerButton::Middle => (MouseBtn::Middle, 1),
                    egui::PointerButton::Secondary => (MouseBtn::Right, 2),
                    _ => continue,
                };
                if !self.pressed_mouse_btns[btn_idx] {
                    continue;
                }
                self.pressed_mouse_btns[btn_idx] = false;
                self.last_mouse_cell = None;
                let col = (((pos.x - inner_rect.min.x) / cell_width).floor() as isize)
                    .clamp(0, cols.saturating_sub(1) as isize) as usize;
                let row = (((pos.y - inner_rect.min.y) / cell_height).floor() as isize)
                    .clamp(0, rows.saturating_sub(1) as isize) as usize;
                if let Some(bytes) =
                    encode_mouse_event(MouseEvent::Release(btn), col, row, *modifiers, sgr)
                {
                    out_bytes.extend_from_slice(&bytes);
                }
            }
        }
        if !out_bytes.is_empty()
            && let Err(err) = session.send_bytes(out_bytes)
        {
            outcome.error = Some(err);
        }
    }

    fn select_with_type(
        &self,
        session: &SshSessionHandle,
        pos: Pos2,
        inner_rect: Rect,
        cell_width: f32,
        cell_height: f32,
        ty: SelectionType,
    ) {
        let mut term = lock_term(session.term());
        let (tcols, trows) = (term.columns(), term.screen_lines());
        let display_offset = term.grid().display_offset() as i32;
        let (pt, side) = pos_to_point(
            pos,
            inner_rect,
            cell_width,
            cell_height,
            tcols,
            trows,
            display_offset,
        );
        term.selection = Some(Selection::new(ty, pt, side));
    }

    fn copy_selection(&mut self, session: &SshSessionHandle, outcome: &mut TerminalOutcome) {
        let selected_text = {
            let term = lock_term(session.term());
            term.selection_to_string()
        };
        if let Some(text) = selected_text
            && !text.is_empty()
        {
            match self.set_clipboard_text(&text) {
                Ok(()) => outcome.copied = true,
                Err(err) => outcome.error = Some(err),
            }
        }
    }

    fn handle_keyboard(
        &mut self,
        ui: &egui::Ui,
        session: &SshSessionHandle,
        outcome: &mut TerminalOutcome,
    ) {
        let app_cursor = {
            let term = lock_term(session.term());
            term.mode().contains(TermMode::APP_CURSOR)
        };
        let events = ui.input(|i| i.events.clone());
        let has_paste_event = events.iter().any(|e| matches!(e, egui::Event::Paste(_)));

        let mut sent_sigint_this_frame = false;
        let mut to_send: Vec<u8> = Vec::new();
        let copy_selection_requested =
            ui.input(|i| i.modifiers.ctrl && i.modifiers.shift && !i.modifiers.alt);
        let ctrl_held = ui.input(|i| i.modifiers.ctrl);

        for event in events {
            match event {
                egui::Event::Copy => {
                    if copy_selection_requested {
                        self.copy_selection(session, outcome);
                    } else if !sent_sigint_this_frame {
                        to_send.push(0x03);
                        sent_sigint_this_frame = true;
                    }
                }
                egui::Event::Cut => {
                    if ctrl_held {
                        to_send.push(0x18);
                    }
                }
                egui::Event::Paste(text) => {
                    if !text.is_empty()
                        && let Err(err) = send_paste(session, &text)
                    {
                        outcome.error = Some(err);
                    }
                }
                egui::Event::Ime(ImeEvent::Commit(text)) => {
                    to_send.extend_from_slice(text.as_bytes());
                }
                egui::Event::Text(text) => {
                    to_send.extend_from_slice(text.as_bytes());
                }
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    if self.search.open && key == Key::Escape {
                        continue;
                    }
                    if is_global_shortcut_key(key, modifiers) {
                        continue;
                    }
                    if modifiers.ctrl && modifiers.shift && !modifiers.alt && key == Key::C {
                        self.copy_selection(session, outcome);
                        continue;
                    }
                    if modifiers.shift && !modifiers.ctrl && !modifiers.alt {
                        if key == Key::PageUp {
                            lock_term(session.term()).scroll_display(Scroll::PageUp);
                            continue;
                        }
                        if key == Key::PageDown {
                            lock_term(session.term()).scroll_display(Scroll::PageDown);
                            continue;
                        }
                    }
                    if has_paste_event && modifiers.ctrl && !modifiers.alt && key == Key::V {
                        continue;
                    }
                    if modifiers.ctrl && !modifiers.alt && !modifiers.shift && key == Key::C {
                        if !sent_sigint_this_frame {
                            to_send.push(0x03);
                            sent_sigint_this_frame = true;
                        }
                        continue;
                    }
                    if let Some(bytes) = encode_key(key, modifiers, app_cursor) {
                        to_send.extend_from_slice(&bytes);
                    }
                }
                _ => {}
            }
        }

        if !to_send.is_empty() {
            {
                let mut term = lock_term(session.term());
                term.scroll_display(Scroll::Bottom);
            }
            if let Err(err) = session.send_bytes(to_send) {
                outcome.error = Some(err);
            }
        }
    }

    fn set_clipboard_text(&mut self, text: &str) -> Result<(), String> {
        if self.clipboard.is_none() {
            self.clipboard = Some(
                arboard::Clipboard::new().map_err(|err| format!("clipboard init failed: {err}"))?,
            );
        }
        self.clipboard
            .as_mut()
            .expect("clipboard initialized")
            .set_text(text.to_string())
            .map_err(|err| format!("clipboard copy failed: {err}"))
    }

    fn get_clipboard_text(&mut self) -> Result<String, String> {
        if self.clipboard.is_none() {
            self.clipboard = Some(
                arboard::Clipboard::new().map_err(|err| format!("clipboard init failed: {err}"))?,
            );
        }
        self.clipboard
            .as_mut()
            .expect("clipboard initialized")
            .get_text()
            .or_else(|err| match err {
                arboard::Error::ContentNotAvailable => Ok(String::new()),
                other => Err(format!("clipboard paste failed: {other}")),
            })
    }
}

fn is_global_shortcut_key(key: Key, modifiers: egui::Modifiers) -> bool {
    use egui::Modifiers;

    match key {
        Key::F11 => modifiers.matches_logically(Modifiers::NONE),
        Key::G => {
            modifiers.matches_logically(Modifiers::ALT)
                || modifiers.matches_logically(Modifiers::CTRL | Modifiers::SHIFT)
        }
        Key::F | Key::L => modifiers.matches_logically(Modifiers::CTRL | Modifiers::SHIFT),
        Key::Comma
        | Key::K
        | Key::Tab
        | Key::W
        | Key::T
        | Key::Num1
        | Key::Num2
        | Key::Num3
        | Key::Num4
        | Key::Num5
        | Key::Num6
        | Key::Num7
        | Key::Num8
        | Key::Num9 => modifiers.matches_logically(Modifiers::CTRL),
        _ => false,
    }
}

fn send_paste(session: &SshSessionHandle, raw: &str) -> Result<(), String> {
    let bracketed = {
        let mut term = lock_term(session.term());
        term.scroll_display(Scroll::Bottom);
        term.mode().contains(TermMode::BRACKETED_PASTE)
    };
    let payload = format_paste_bytes(raw, bracketed);
    session.send_bytes(payload)
}

#[allow(clippy::too_many_arguments)]
fn pos_to_point(
    pos: Pos2,
    inner_rect: Rect,
    cell_width: f32,
    cell_height: f32,
    cols: usize,
    rows: usize,
    display_offset: i32,
) -> (Point, Side) {
    let rel_x = (pos.x - inner_rect.min.x).max(0.0);
    let rel_y = (pos.y - inner_rect.min.y).max(0.0);
    let col_f = rel_x / cell_width;
    let col = (col_f.floor() as usize).min(cols.saturating_sub(1));
    let row = (rel_y / cell_height)
        .floor()
        .clamp(0.0, rows.saturating_sub(1) as f32) as i32;
    let side = if col_f.fract() < 0.5 {
        Side::Left
    } else {
        Side::Right
    };
    (Point::new(Line(row - display_offset), Column(col)), side)
}

#[cfg(test)]
mod tests {
    use alacritty_terminal::vte::ansi::Processor;
    use eframe::egui::{self, Key, Modifiers, Pos2, Rect, Vec2};

    use super::{TerminalView, is_global_shortcut_key, lock_term};
    use crate::config::{TerminalConfig, TransferConfig};
    use crate::ssh::session::SshSessionHandle;

    #[test]
    fn global_shortcut_filter_matches_app_modifier_rules() {
        assert!(is_global_shortcut_key(
            Key::G,
            Modifiers::ALT | Modifiers::SHIFT
        ));
        assert!(is_global_shortcut_key(
            Key::T,
            Modifiers::CTRL | Modifiers::ALT
        ));
        assert!(!is_global_shortcut_key(Key::F11, Modifiers::CTRL));
        assert!(is_global_shortcut_key(Key::F11, Modifiers::SHIFT));
    }

    fn render_frame(
        ctx: &egui::Context,
        view: &mut TerminalView,
        session: &SshSessionHandle,
        cfg: &TerminalConfig,
    ) {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
            ..Default::default()
        };
        let _ = ctx.run_ui(input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = view.show(ui, session, false, cfg);
            });
        });
    }

    #[test]
    fn search_matches_refresh_after_output_scrolls_and_after_reopen() {
        let ctx = egui::Context::default();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        let cfg = TerminalConfig::default();
        let session = SshSessionHandle::spawn(
            runtime.handle(),
            ctx.clone(),
            40,
            10,
            TransferConfig::default(),
        );
        let mut view = TerminalView::new(40, 10);
        let mut parser: Processor = Processor::new();
        {
            let mut term = lock_term(session.term());
            parser.advance(&mut *term, b"needle alpha\r\nbeta\r\n");
        }
        session.bump_term_generation();

        view.search.query = "needle".to_string();
        view.search.open_and_focus();
        render_frame(&ctx, &mut view, &session, &cfg);
        assert_eq!(view.search.matches.len(), 1);
        let first_line = view.search.matches[0].line;

        {
            let mut term = lock_term(session.term());
            for _ in 0..20 {
                parser.advance(&mut *term, b"\r\n");
            }
        }
        session.bump_term_generation();
        render_frame(&ctx, &mut view, &session, &cfg);
        assert_eq!(view.search.matches.len(), 1);
        assert_ne!(view.search.matches[0].line, first_line);

        view.search.close();
        assert!(view.search.matches.is_empty());
        view.search.open_and_focus();
        render_frame(&ctx, &mut view, &session, &cfg);
        assert_eq!(view.search.matches.len(), 1);
    }
}
