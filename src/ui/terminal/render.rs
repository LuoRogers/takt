use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::term::TermMode;
use alacritty_terminal::term::cell::Flags;
use gpui_kit::Hsla;

use super::codec::{dim_color, resolve_color};
use super::search::TermSearchState;
use crate::config::CursorStyle;
use crate::ssh::session::{SshSessionHandle, lock_term};
use crate::ui::theme::{bg_canvas, color_connecting, cursor_bg, search_match_bg, selection_bg};

pub(crate) struct RenderCell {
    pub col: usize,
    pub row: usize,
    pub c: char,
    pub wide: bool,
    pub bold: bool,
    pub fg: Hsla,
    pub bg: Hsla,
    pub underline: bool,
    pub strikeout: bool,
}

pub(crate) struct BgRun {
    pub row: usize,
    pub start_col: usize,
    pub end_col: usize,
    pub color: Hsla,
}

pub(crate) struct TextRunSpan {
    pub row: usize,
    pub col: usize,
    pub text: String,
    pub fg: Hsla,
    pub bold: bool,
}

pub(crate) struct RenderSnapshot {
    pub cells: Vec<RenderCell>,
    pub cursor_pos: Option<(usize, usize)>,
    pub display_offset: i32,
    pub history_size: usize,
}

pub(crate) fn capture_snapshot(
    session: &SshSessionHandle,
    cols: u16,
    rows: u16,
    has_focus: bool,
    cursor_style: CursorStyle,
    search: &TermSearchState,
) -> RenderSnapshot {
    let canvas_bg = bg_canvas();
    let active_match_bg = color_connecting();
    let match_bg = search_match_bg();
    let sel_bg = selection_bg();
    let cur_bg = cursor_bg();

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
            fg = canvas_bg;
            cur_bg
        } else if is_active_match {
            fg = canvas_bg;
            active_match_bg
        } else if is_selected {
            sel_bg
        } else if is_any_match {
            match_bg
        } else {
            bg
        };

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
            bold,
            fg,
            bg: final_bg,
            underline: flags.contains(Flags::UNDERLINE),
            strikeout: flags.contains(Flags::STRIKEOUT),
        });
    }

    let cursor_pos = if show_cursor {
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

pub(crate) fn batch_background_runs(cells: &[RenderCell]) -> Vec<BgRun> {
    let canvas_bg = bg_canvas();
    let mut out = Vec::new();
    let mut current: Option<BgRun> = None;

    for cell in cells {
        let span = if cell.wide { 2 } else { 1 };
        if cell.bg == canvas_bg {
            if let Some(run) = current.take() {
                out.push(run);
            }
            continue;
        }
        match &mut current {
            Some(run) if run.row == cell.row && run.end_col == cell.col && run.color == cell.bg => {
                run.end_col += span;
            }
            Some(_) => {
                if let Some(run) = current.take() {
                    out.push(run);
                }
                current = Some(BgRun {
                    row: cell.row,
                    start_col: cell.col,
                    end_col: cell.col + span,
                    color: cell.bg,
                });
            }
            None => {
                current = Some(BgRun {
                    row: cell.row,
                    start_col: cell.col,
                    end_col: cell.col + span,
                    color: cell.bg,
                });
            }
        }
    }
    if let Some(run) = current {
        out.push(run);
    }
    out
}

pub(crate) fn batch_text_spans(cells: &[RenderCell]) -> Vec<TextRunSpan> {
    let mut out = Vec::new();
    let mut current: Option<(usize, usize, usize, Hsla, bool, String)> = None;

    let flush = |cur: &mut Option<(usize, usize, usize, Hsla, bool, String)>,
                 out: &mut Vec<TextRunSpan>| {
        if let Some((row, col, _, fg, bold, text)) = cur.take()
            && !text.is_empty()
        {
            out.push(TextRunSpan {
                row,
                col,
                text,
                fg,
                bold,
            });
        }
    };

    for cell in cells {
        if cell.c == ' ' {
            flush(&mut current, &mut out);
            continue;
        }
        if cell.c.is_ascii() && !cell.wide {
            let can_extend = matches!(
                &current,
                Some((r, _, next_col, fg, bold, _))
                    if *r == cell.row && *next_col == cell.col && *fg == cell.fg && *bold == cell.bold
            );
            if can_extend {
                if let Some((_, _, next_col, _, _, text)) = current.as_mut() {
                    *next_col += 1;
                    text.push(cell.c);
                }
            } else {
                flush(&mut current, &mut out);
                let mut text = String::with_capacity(32);
                text.push(cell.c);
                current = Some((cell.row, cell.col, cell.col + 1, cell.fg, cell.bold, text));
            }
        } else {
            flush(&mut current, &mut out);
            out.push(TextRunSpan {
                row: cell.row,
                col: cell.col,
                text: cell.c.to_string(),
                fg: cell.fg,
                bold: cell.bold,
            });
        }
    }
    flush(&mut current, &mut out);
    out
}
