use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::TermMode;
use alacritty_terminal::term::cell::Flags;
use eframe::egui::{
    self, Align2, Color32, EventFilter, FontId, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2,
};

use crate::ssh_session::{SshSessionHandle, lock_term};
pub use crate::ui::term_codec::BG_CANVAS;
use crate::ui::term_codec::{
    CURSOR_BG, SELECTION_BG, dim_color, encode_key, format_paste_bytes, resolve_color,
};

const PADDING_X: f32 = 12.0;
const PADDING_Y: f32 = 10.0;
const FONT_SIZE: f32 = 14.0;
const LINE_HEIGHT_RATIO: f32 = 1.25;

#[derive(Default)]
pub struct TerminalOutcome {
    pub copied: bool,
    pub error: Option<String>,
}

pub struct TerminalView {
    cols: u16,
    rows: u16,
    clipboard: Option<arboard::Clipboard>,
}

impl TerminalView {
    pub fn new(cols: u16, rows: u16) -> Self {
        Self {
            cols,
            rows,
            clipboard: arboard::Clipboard::new().ok(),
        }
    }

    pub fn size(&self) -> (u16, u16) {
        (self.cols, self.rows)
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
        }

        let font_id = FontId::monospace(FONT_SIZE);
        let cell_width = ui.fonts_mut(|f| f.glyph_width(&font_id, 'M')).max(6.0);
        let cell_height = (FONT_SIZE * LINE_HEIGHT_RATIO).round().max(12.0);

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

        self.paint_grid(
            ui,
            rect,
            inner_rect,
            &font_id,
            cell_width,
            cell_height,
            has_focus,
            session,
        );

        outcome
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
            if scroll_y.abs() >= 1.0 {
                let delta_lines = (scroll_y / cell_height).round() as i32;
                let lines = if delta_lines == 0 {
                    if scroll_y > 0.0 { 1 } else { -1 }
                } else {
                    delta_lines
                };
                let mut term = lock_term(session.term());
                term.scroll_display(Scroll::Delta(lines));
            }
        }

        let pointer_pos = ui.input(|i| i.pointer.interact_pos());
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(pos) = pointer_pos
        {
            let mut term = lock_term(session.term());
            let display_offset = term.grid().display_offset() as i32;
            let (point, side) = pos_to_point(
                pos,
                inner_rect,
                cell_width,
                cell_height,
                self.cols,
                self.rows,
                display_offset,
            );
            term.selection = Some(Selection::new(SelectionType::Simple, point, side));
        } else if response.dragged_by(egui::PointerButton::Primary)
            && let Some(pos) = pointer_pos
        {
            let mut term = lock_term(session.term());
            let display_offset = term.grid().display_offset() as i32;
            let (point, side) = pos_to_point(
                pos,
                inner_rect,
                cell_width,
                cell_height,
                self.cols,
                self.rows,
                display_offset,
            );
            if let Some(sel) = term.selection.as_mut() {
                sel.update(point, side);
            }
        } else if response.drag_stopped_by(egui::PointerButton::Primary) {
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

        let mut sent_sigint_this_frame = false;
        let mut handled_paste_this_frame = false;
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
                    handled_paste_this_frame = true;
                    if !text.is_empty()
                        && let Err(err) = send_paste(session, &text)
                    {
                        outcome.error = Some(err);
                    }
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
                            && !modifiers.alt
                            && matches!(key, Key::Tab | Key::W | Key::K))
                    {
                        continue;
                    }
                    if handled_paste_this_frame && modifiers.ctrl && !modifiers.alt && key == Key::V
                    {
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

    #[allow(clippy::too_many_arguments)]
    fn paint_grid(
        &self,
        ui: &egui::Ui,
        outer_rect: Rect,
        inner_rect: Rect,
        font_id: &FontId,
        cell_width: f32,
        cell_height: f32,
        has_focus: bool,
        session: &SshSessionHandle,
    ) {
        let painter = ui.painter_at(outer_rect);
        painter.rect_filled(outer_rect, 0.0, BG_CANVAS);

        let term = lock_term(session.term());
        let history_size = term.grid().history_size();
        let content = term.renderable_content();
        let display_offset = content.display_offset as i32;
        let selection = content.selection;
        let cursor = content.cursor;
        let show_cursor = content.mode.contains(TermMode::SHOW_CURSOR);

        let mut cursor_painted = false;
        for cell in content.display_iter {
            let flags = cell.flags;
            if flags.contains(Flags::WIDE_CHAR_SPACER)
                || flags.contains(Flags::LEADING_WIDE_CHAR_SPACER)
            {
                continue;
            }

            let screen_row = cell.point.line.0 + display_offset;
            if screen_row < 0 || screen_row >= i32::from(self.rows) {
                continue;
            }

            let col = cell.point.column.0 as f32;
            let row = screen_row as f32;
            let width_cells = if flags.contains(Flags::WIDE_CHAR) {
                2.0
            } else {
                1.0
            };

            let x = inner_rect.min.x + col * cell_width;
            let y = inner_rect.min.y + row * cell_height;
            let cell_rect = Rect::from_min_size(
                Pos2::new(x, y),
                Vec2::new(cell_width * width_cells, cell_height),
            );

            let mut fg = resolve_color(cell.fg);
            let mut bg = resolve_color(cell.bg);
            if flags.contains(Flags::INVERSE) {
                std::mem::swap(&mut fg, &mut bg);
            }
            if flags.contains(Flags::DIM) {
                fg = dim_color(fg);
            }

            let is_cursor_cell = show_cursor && cell.point == cursor.point;
            let is_selected = selection.is_some_and(|sel| sel.contains(cell.point));
            let final_bg = if is_cursor_cell && has_focus {
                cursor_painted = true;
                fg = BG_CANVAS;
                CURSOR_BG
            } else if is_selected {
                SELECTION_BG
            } else {
                bg
            };
            if final_bg != BG_CANVAS {
                painter.rect_filled(cell_rect, 0.0, final_bg);
            }

            if !flags.contains(Flags::HIDDEN) && cell.c != ' ' && cell.c != '\0' {
                let mut buf = [0u8; 4];
                let s = cell.c.encode_utf8(&mut buf);
                painter.text(
                    Pos2::new(x, y + cell_height * 0.5),
                    Align2::LEFT_CENTER,
                    s,
                    font_id.clone(),
                    fg,
                );
            }

            if is_cursor_cell && !has_focus {
                cursor_painted = true;
                painter.rect_stroke(
                    cell_rect,
                    0.0,
                    Stroke::new(1.0, CURSOR_BG),
                    StrokeKind::Inside,
                );
            }

            if flags.contains(Flags::UNDERLINE) {
                let uy = y + cell_height - 2.0;
                painter.line_segment(
                    [
                        Pos2::new(x, uy),
                        Pos2::new(x + cell_width * width_cells, uy),
                    ],
                    Stroke::new(1.0, fg),
                );
            }
        }

        if show_cursor && !cursor_painted {
            let cursor_row = cursor.point.line.0 + display_offset;
            if cursor_row >= 0 && cursor_row < i32::from(self.rows) {
                let cx = inner_rect.min.x + (cursor.point.column.0 as f32) * cell_width;
                let cy = inner_rect.min.y + (cursor_row as f32) * cell_height;
                let cursor_rect =
                    Rect::from_min_size(Pos2::new(cx, cy), Vec2::new(cell_width, cell_height));
                if has_focus {
                    painter.rect_filled(cursor_rect, 0.0, CURSOR_BG);
                } else {
                    painter.rect_stroke(
                        cursor_rect,
                        0.0,
                        Stroke::new(1.0, CURSOR_BG),
                        StrokeKind::Inside,
                    );
                }
            }
        }

        if display_offset > 0 && history_size > 0 {
            let total_lines = (history_size + usize::from(self.rows)) as f32;
            let track_h = outer_rect.height() - 8.0;
            let thumb_h = ((f32::from(self.rows) / total_lines) * track_h).clamp(20.0, track_h);
            let frac = 1.0 - (display_offset as f32 / history_size as f32).clamp(0.0, 1.0);
            let thumb_y = outer_rect.min.y + 4.0 + frac * (track_h - thumb_h);
            let thumb_rect = Rect::from_min_size(
                Pos2::new(outer_rect.max.x - 5.0, thumb_y),
                Vec2::new(3.0, thumb_h),
            );
            painter.rect_filled(thumb_rect, 1.5, Color32::from_rgb(0x3B, 0x42, 0x52));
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
    cols: u16,
    rows: u16,
    display_offset: i32,
) -> (Point, Side) {
    let rel_x = (pos.x - inner_rect.min.x).max(0.0);
    let rel_y = (pos.y - inner_rect.min.y).max(0.0);
    let col_f = rel_x / cell_width;
    let col = (col_f.floor() as usize).min(usize::from(cols.saturating_sub(1)));
    let row = (rel_y / cell_height)
        .floor()
        .clamp(0.0, f32::from(rows.saturating_sub(1))) as i32;
    let side = if col_f.fract() < 0.5 {
        Side::Left
    } else {
        Side::Right
    };
    (Point::new(Line(row - display_offset), Column(col)), side)
}
