use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::TermMode;
use eframe::egui::{self, CursorIcon, EventFilter, FontId, ImeEvent, Key, Pos2, Rect, Sense};

use crate::ssh_session::{SshSessionHandle, lock_term};
pub use crate::ui::term_codec::BG_CANVAS;
use crate::ui::term_codec::{encode_key, format_paste_bytes};
use crate::ui::term_render::{capture_snapshot, paint_snapshot};
use crate::ui::term_search::{TermSearchState, show_search_overlay};

const PADDING_X: f32 = 12.0;
const PADDING_Y: f32 = 10.0;
const DEFAULT_FONT_SIZE: f32 = 14.0;
const MIN_FONT_SIZE: f32 = 10.0;
const MAX_FONT_SIZE: f32 = 26.0;
const LINE_HEIGHT_RATIO: f32 = 1.25;

#[derive(Default)]
pub struct TerminalOutcome {
    pub copied: bool,
    pub error: Option<String>,
}

pub struct TerminalView {
    cols: u16,
    rows: u16,
    font_size: f32,
    scroll_accum: f32,
    search: TermSearchState,
    clipboard: Option<arboard::Clipboard>,
}

impl TerminalView {
    pub fn new(cols: u16, rows: u16) -> Self {
        Self {
            cols,
            rows,
            font_size: DEFAULT_FONT_SIZE,
            scroll_accum: 0.0,
            search: TermSearchState::default(),
            clipboard: arboard::Clipboard::new().ok(),
        }
    }

    pub fn size(&self) -> (u16, u16) {
        (self.cols, self.rows)
    }

    pub fn zoom_pct(&self) -> u32 {
        ((self.font_size / DEFAULT_FONT_SIZE) * 100.0).round() as u32
    }

    pub fn reset_zoom(&mut self) {
        self.font_size = DEFAULT_FONT_SIZE;
    }

    pub fn open_search(&mut self) {
        self.search.open_and_focus();
    }

    pub fn is_search_open(&self) -> bool {
        self.search.open
    }

    pub fn clear_buffer(&self, session: &SshSessionHandle) {
        let mut term = lock_term(session.term());
        term.grid_mut().clear_history();
        term.scroll_display(Scroll::Bottom);
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        session: &SshSessionHandle,
        request_focus: bool,
    ) -> TerminalOutcome {
        let mut outcome = TerminalOutcome::default();
        let avail = ui.available_size();
        let (rect, response) = ui.allocate_exact_size(avail, Sense::click_and_drag());
        let response = response.on_hover_cursor(CursorIcon::Text);

        if request_focus
            || response.clicked()
            || response.secondary_clicked()
            || response.drag_started()
        {
            response.request_focus();
        }

        let has_focus = response.has_focus();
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

        let font_id = FontId::monospace(self.font_size);
        let cell_width = ui.fonts_mut(|f| f.glyph_width(&font_id, 'M')).max(6.0);
        let cell_height = (self.font_size * LINE_HEIGHT_RATIO).round().max(12.0);

        let inner_rect = Rect::from_min_max(
            Pos2::new(rect.min.x + PADDING_X, rect.min.y + PADDING_Y),
            Pos2::new(
                (rect.max.x - PADDING_X).max(rect.min.x + PADDING_X + cell_width),
                (rect.max.y - PADDING_Y).max(rect.min.y + PADDING_Y + cell_height),
            ),
        );

        let new_cols = (inner_rect.width() / cell_width).floor().max(2.0) as u16;
        let new_rows = (inner_rect.height() / cell_height).floor().max(2.0) as u16;
        if new_cols != self.cols || new_rows != self.rows {
            self.cols = new_cols;
            self.rows = new_rows;
            if let Err(err) = session.resize(new_cols, new_rows) {
                outcome.error = Some(err);
            }
        }

        self.handle_mouse(
            ui,
            &response,
            inner_rect,
            cell_width,
            cell_height,
            session,
            &mut outcome,
        );

        if has_focus {
            self.handle_keyboard(ui, session, &mut outcome);
        }

        let snap = capture_snapshot(session, self.cols, self.rows, has_focus, &self.search);
        paint_snapshot(
            ui,
            rect,
            inner_rect,
            &font_id,
            cell_width,
            cell_height,
            self.rows,
            has_focus,
            &snap,
        );

        if show_search_overlay(ui, rect, &mut self.search, session) {
            response.request_focus();
        }

        outcome
    }

    fn handle_zoom_shortcuts(&mut self, ui: &mut egui::Ui) {
        ui.ctx().input_mut(|i| {
            if i.consume_key(egui::Modifiers::CTRL, Key::Equals)
                || i.consume_key(egui::Modifiers::CTRL, Key::Plus)
            {
                self.font_size = (self.font_size + 1.0).min(MAX_FONT_SIZE);
            } else if i.consume_key(egui::Modifiers::CTRL, Key::Minus) {
                self.font_size = (self.font_size - 1.0).max(MIN_FONT_SIZE);
            } else if i.consume_key(egui::Modifiers::CTRL, Key::Num0) {
                self.font_size = DEFAULT_FONT_SIZE;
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
        session: &SshSessionHandle,
        outcome: &mut TerminalOutcome,
    ) {
        if response.hovered() {
            let scroll_y = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll_y.abs() > 0.01 {
                self.scroll_accum += scroll_y;
                let lines = (self.scroll_accum / cell_height).trunc() as i32;
                if lines != 0 {
                    self.scroll_accum -= (lines as f32) * cell_height;
                    let mut term = lock_term(session.term());
                    term.scroll_display(Scroll::Delta(lines));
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
            self.copy_selection(session, outcome);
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
            self.copy_selection(session, outcome);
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
            self.copy_selection(session, outcome);
        } else if response.clicked_by(egui::PointerButton::Primary) {
            let mut term = lock_term(session.term());
            term.selection = None;
        }

        if response.clicked_by(egui::PointerButton::Secondary) {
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

        for event in events {
            match event {
                egui::Event::Copy => {
                    if !sent_sigint_this_frame {
                        to_send.push(0x03);
                        sent_sigint_this_frame = true;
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
                    if key == Key::F11
                        || (modifiers.ctrl
                            && modifiers.shift
                            && !modifiers.alt
                            && matches!(key, Key::F | Key::L))
                        || (modifiers.ctrl
                            && !modifiers.alt
                            && matches!(
                                key,
                                Key::Tab
                                    | Key::W
                                    | Key::K
                                    | Key::T
                                    | Key::Num1
                                    | Key::Num2
                                    | Key::Num3
                                    | Key::Num4
                                    | Key::Num5
                                    | Key::Num6
                                    | Key::Num7
                                    | Key::Num8
                                    | Key::Num9
                            ))
                    {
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
            .map_err(|err| format!("clipboard paste failed: {err}"))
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
