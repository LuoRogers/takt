use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::term::TermMode;
use alacritty_terminal::term::cell::Flags;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Stroke, StrokeKind, Vec2};

use super::codec::{CURSOR_BG, SELECTION_BG, dim_color, resolve_color};
use super::search::{SEARCH_ACTIVE_BG, SEARCH_MATCH_BG, TermSearchState};
use crate::config::CursorStyle;
use crate::ssh::session::{SshSessionHandle, lock_term};
use crate::ui::theme::BG_CANVAS;

pub(crate) struct RenderCell {
    col: usize,
    row: usize,
    c: char,
    wide: bool,
    fg: Color32,
    bg: Color32,
    underline: bool,
    strikeout: bool,
    is_cursor: bool,
}

pub(crate) struct RenderSnapshot {
    cells: Vec<RenderCell>,
    cursor_pos: Option<(usize, usize)>,
    pub(crate) display_offset: i32,
    history_size: usize,
}

pub(crate) fn capture_snapshot(
    session: &SshSessionHandle,
    cols: u16,
    rows: u16,
    has_focus: bool,
    cursor_style: CursorStyle,
    search: &TermSearchState,
) -> RenderSnapshot {
    let term = lock_term(session.term());
    let history_size = term.grid().history_size();
    let content = term.renderable_content();
    let display_offset = content.display_offset as i32;
    let selection = content.selection;
    let cursor = content.cursor;
    let show_cursor = content.mode.contains(TermMode::SHOW_CURSOR);
    let active_match = if search.open {
        search.active_match()
    } else {
        None
    };

    let mut cells = Vec::with_capacity(usize::from(cols) * usize::from(rows));
    let mut cursor_painted = false;

    for cell in content.display_iter {
        let flags = cell.flags;
        if flags.contains(Flags::WIDE_CHAR_SPACER)
            || flags.contains(Flags::LEADING_WIDE_CHAR_SPACER)
        {
            continue;
        }
        let screen_row = cell.point.line.0 + display_offset;
        if screen_row < 0 || screen_row >= i32::from(rows) {
            continue;
        }

        let bold = flags.contains(Flags::BOLD);
        let mut fg = resolve_color(cell.fg, bold);
        let mut bg = resolve_color(cell.bg, false);
        if flags.contains(Flags::INVERSE) {
            std::mem::swap(&mut fg, &mut bg);
        }
        if flags.contains(Flags::DIM) {
            fg = dim_color(fg);
        }

        let is_cursor = show_cursor && cell.point == cursor.point;
        let is_selected = selection.is_some_and(|sel| sel.contains(cell.point));
        let is_active_match = active_match.is_some_and(|m| {
            m.line == cell.point.line.0
                && cell.point.column.0 >= m.start_col
                && cell.point.column.0 < m.end_col
        });
        let is_any_match = !is_active_match
            && search.open
            && search.matches.iter().any(|m| {
                m.line == cell.point.line.0
                    && cell.point.column.0 >= m.start_col
                    && cell.point.column.0 < m.end_col
            });
        let final_bg = if is_cursor && has_focus && cursor_style == CursorStyle::Block {
            cursor_painted = true;
            fg = BG_CANVAS;
            CURSOR_BG
        } else if is_active_match {
            fg = BG_CANVAS;
            SEARCH_ACTIVE_BG
        } else if is_selected {
            SELECTION_BG
        } else if is_any_match {
            SEARCH_MATCH_BG
        } else {
            bg
        };
        if is_cursor && (!has_focus || cursor_style != CursorStyle::Block) {
            cursor_painted = true;
        }

        let c = if flags.contains(Flags::HIDDEN) || cell.c == '\0' || cell.c == '\t' {
            ' '
        } else {
            cell.c
        };
        cells.push(RenderCell {
            col: cell.point.column.0,
            row: screen_row as usize,
            c,
            wide: flags.contains(Flags::WIDE_CHAR),
            fg,
            bg: final_bg,
            underline: flags.contains(Flags::UNDERLINE),
            strikeout: flags.contains(Flags::STRIKEOUT),
            is_cursor,
        });
    }

    let cursor_pos = if show_cursor && !cursor_painted {
        let crow = cursor.point.line.0 + display_offset;
        if crow >= 0 && crow < i32::from(rows) {
            Some((cursor.point.column.0, crow as usize))
        } else {
            None
        }
    } else {
        None
    };

    RenderSnapshot {
        cells,
        cursor_pos,
        display_offset,
        history_size,
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_snapshot(
    ui: &egui::Ui,
    outer_rect: Rect,
    inner_rect: Rect,
    font_id: &FontId,
    cell_width: f32,
    cell_height: f32,
    rows: u16,
    has_focus: bool,
    cursor_style: CursorStyle,
    snap: &RenderSnapshot,
) {
    let painter = ui.painter_at(outer_rect);
    painter.rect_filled(outer_rect, 0.0, BG_CANVAS);

    // Pass 1: batched contiguous background rectangles
    let mut bg_run: Option<(usize, usize, usize, Color32)> = None;
    for cell in &snap.cells {
        let span = if cell.wide { 2 } else { 1 };
        if cell.bg == BG_CANVAS {
            if let Some((r, c0, c1, color)) = bg_run.take() {
                paint_bg_run(
                    &painter,
                    inner_rect,
                    cell_width,
                    cell_height,
                    r,
                    c0,
                    c1,
                    color,
                );
            }
            continue;
        }
        match bg_run {
            Some((r, c0, c1, color)) if r == cell.row && c1 == cell.col && color == cell.bg => {
                bg_run = Some((r, c0, c1 + span, color));
            }
            Some((r, c0, c1, color)) => {
                paint_bg_run(
                    &painter,
                    inner_rect,
                    cell_width,
                    cell_height,
                    r,
                    c0,
                    c1,
                    color,
                );
                bg_run = Some((cell.row, cell.col, cell.col + span, cell.bg));
            }
            None => bg_run = Some((cell.row, cell.col, cell.col + span, cell.bg)),
        }
    }
    if let Some((r, c0, c1, color)) = bg_run {
        paint_bg_run(
            &painter,
            inner_rect,
            cell_width,
            cell_height,
            r,
            c0,
            c1,
            color,
        );
    }

    // Pass 2: batched contiguous ASCII runs + individual wide/non-ASCII glyphs
    let mut run_text = String::new();
    let mut run_meta: Option<(usize, usize, usize, Color32)> = None;
    let flush_text = |meta: &mut Option<(usize, usize, usize, Color32)>, buf: &mut String| {
        if let Some((r, c0, _, fg)) = meta.take()
            && !buf.is_empty()
        {
            let x = inner_rect.min.x + (c0 as f32) * cell_width;
            let y = inner_rect.min.y + (r as f32) * cell_height + cell_height * 0.5;
            painter.text(
                Pos2::new(x, y),
                Align2::LEFT_CENTER,
                buf.as_str(),
                font_id.clone(),
                fg,
            );
        }
        buf.clear();
    };

    for cell in &snap.cells {
        let x = inner_rect.min.x + (cell.col as f32) * cell_width;
        let y = inner_rect.min.y + (cell.row as f32) * cell_height;
        let width_px = cell_width * if cell.wide { 2.0 } else { 1.0 };

        if cell.c != ' ' {
            if cell.c.is_ascii() && !cell.wide {
                let can_extend = matches!(
                    run_meta,
                    Some((r, _, next_col, fg)) if r == cell.row && next_col == cell.col && fg == cell.fg
                );
                if can_extend {
                    if let Some((_, _, next_col, _)) = run_meta.as_mut() {
                        *next_col += 1;
                    }
                    run_text.push(cell.c);
                } else {
                    flush_text(&mut run_meta, &mut run_text);
                    run_meta = Some((cell.row, cell.col, cell.col + 1, cell.fg));
                    run_text.push(cell.c);
                }
            } else {
                flush_text(&mut run_meta, &mut run_text);
                let mut utf = [0u8; 4];
                let s = cell.c.encode_utf8(&mut utf);
                painter.text(
                    Pos2::new(x, y + cell_height * 0.5),
                    Align2::LEFT_CENTER,
                    s,
                    font_id.clone(),
                    cell.fg,
                );
            }
        } else {
            flush_text(&mut run_meta, &mut run_text);
        }

        if cell.underline {
            let uy = y + cell_height - 2.0;
            painter.line_segment(
                [Pos2::new(x, uy), Pos2::new(x + width_px, uy)],
                Stroke::new(1.0, cell.fg),
            );
        }
        if cell.strikeout {
            let sy = y + cell_height * 0.5;
            painter.line_segment(
                [Pos2::new(x, sy), Pos2::new(x + width_px, sy)],
                Stroke::new(1.0, cell.fg),
            );
        }
        if cell.is_cursor && (!has_focus || cursor_style != CursorStyle::Block) {
            paint_cursor_shape(
                &painter,
                x,
                y,
                cell_width,
                cell_height,
                has_focus,
                cursor_style,
            );
        }
    }
    flush_text(&mut run_meta, &mut run_text);

    if let Some((col, row)) = snap.cursor_pos {
        let cx = inner_rect.min.x + (col as f32) * cell_width;
        let cy = inner_rect.min.y + (row as f32) * cell_height;
        paint_cursor_shape(
            &painter,
            cx,
            cy,
            cell_width,
            cell_height,
            has_focus,
            cursor_style,
        );
    }

    if snap.display_offset > 0 && snap.history_size > 0 {
        let total_lines = (snap.history_size + usize::from(rows)) as f32;
        let track_h = outer_rect.height() - 8.0;
        let thumb_h = ((f32::from(rows) / total_lines) * track_h).clamp(20.0, track_h);
        let frac = 1.0 - (snap.display_offset as f32 / snap.history_size as f32).clamp(0.0, 1.0);
        let thumb_y = outer_rect.min.y + 4.0 + frac * (track_h - thumb_h);
        let thumb = Rect::from_min_size(
            Pos2::new(outer_rect.max.x - 5.0, thumb_y),
            Vec2::new(3.0, thumb_h),
        );
        painter.rect_filled(thumb, 1.5, Color32::from_rgb(0x3B, 0x42, 0x52));
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_bg_run(
    painter: &egui::Painter,
    inner_rect: Rect,
    cell_width: f32,
    cell_height: f32,
    row: usize,
    c0: usize,
    c1: usize,
    color: Color32,
) {
    let x = inner_rect.min.x + (c0 as f32) * cell_width;
    let y = inner_rect.min.y + (row as f32) * cell_height;
    let rect = Rect::from_min_size(
        Pos2::new(x, y),
        Vec2::new(((c1 - c0) as f32) * cell_width, cell_height),
    );
    painter.rect_filled(rect, 0.0, color);
}

fn paint_cursor_shape(
    painter: &egui::Painter,
    x: f32,
    y: f32,
    cell_width: f32,
    cell_height: f32,
    has_focus: bool,
    style: CursorStyle,
) {
    let rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(cell_width, cell_height));
    if !has_focus {
        painter.rect_stroke(rect, 0.0, Stroke::new(1.0, CURSOR_BG), StrokeKind::Inside);
        return;
    }
    match style {
        CursorStyle::Block => {
            painter.rect_filled(rect, 0.0, CURSOR_BG);
        }
        CursorStyle::Bar => {
            let bar = Rect::from_min_size(Pos2::new(x, y + 1.0), Vec2::new(2.0, cell_height - 2.0));
            painter.rect_filled(bar, 0.0, CURSOR_BG);
        }
        CursorStyle::Underline => {
            let ul = Rect::from_min_size(
                Pos2::new(x, y + cell_height - 2.0),
                Vec2::new(cell_width, 2.0),
            );
            painter.rect_filled(ul, 0.0, CURSOR_BG);
        }
    }
}
