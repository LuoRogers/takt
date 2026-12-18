use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::Line;
use alacritty_terminal::term::cell::Flags;

use crate::ssh::session::{SshSessionHandle, lock_term};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchMatch {
    pub line: i32,
    pub start_col: usize,
    pub end_col: usize,
}

#[derive(Default)]
pub struct TermSearchState {
    pub open: bool,
    pub query: String,
    pub case_sensitive: bool,
    pub matches: Vec<SearchMatch>,
    pub current_idx: usize,
    pub seen_generation: u64,
    pub seen_cols: usize,
    pub seen_rows: usize,
}

impl TermSearchState {
    pub fn open_fresh(&mut self) {
        self.open = true;
        self.seen_generation = u64::MAX;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.matches.clear();
        self.current_idx = 0;
    }

    pub fn active_match(&self) -> Option<SearchMatch> {
        self.matches.get(self.current_idx).copied()
    }
}

pub fn recompute_matches(session: &SshSessionHandle, state: &mut TermSearchState, jump_last: bool) {
    state.seen_generation = session.term_generation();
    state.matches.clear();
    if state.query.is_empty() {
        state.current_idx = 0;
        return;
    }

    let needle = if state.case_sensitive {
        state.query.clone()
    } else {
        state.query.to_lowercase()
    };

    let mut term = lock_term(session.term());
    let grid = term.grid();
    let history = grid.history_size() as i32;
    let screen = grid.screen_lines() as i32;
    let cols = grid.columns();
    state.seen_cols = cols;
    state.seen_rows = grid.screen_lines();

    let mut line_chars: Vec<(char, usize)> = Vec::with_capacity(cols);
    for line_idx in -history..screen {
        line_chars.clear();
        let row = &grid[Line(line_idx)];
        for col in 0..cols {
            let cell = &row[alacritty_terminal::index::Column(col)];
            if cell
                .flags
                .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
            {
                continue;
            }
            let c = if cell.c == '\0' { ' ' } else { cell.c };
            line_chars.push((c, col));
        }

        find_in_line(
            &line_chars,
            &needle,
            state.case_sensitive,
            line_idx,
            &mut state.matches,
        );
    }

    if state.matches.is_empty() {
        state.current_idx = 0;
    } else if jump_last {
        state.current_idx = state.matches.len() - 1;
        scroll_to_match(&mut term, state.matches[state.current_idx]);
    } else if state.current_idx >= state.matches.len() {
        state.current_idx = state.matches.len() - 1;
    }
}

pub fn step_match(session: &SshSessionHandle, state: &mut TermSearchState, forward: bool) {
    if state.matches.is_empty() {
        recompute_matches(session, state, true);
        return;
    }
    let len = state.matches.len();
    state.current_idx = if forward {
        (state.current_idx + 1) % len
    } else {
        state.current_idx.checked_sub(1).unwrap_or(len - 1)
    };
    let m = state.matches[state.current_idx];
    let mut term = lock_term(session.term());
    scroll_to_match(&mut term, m);
}

fn find_in_line(
    line_chars: &[(char, usize)],
    needle: &str,
    case_sensitive: bool,
    line_idx: i32,
    out: &mut Vec<SearchMatch>,
) {
    let mut text = String::with_capacity(line_chars.len());
    let mut byte_to_col: Vec<(usize, usize)> = Vec::with_capacity(line_chars.len());
    for &(c, col) in line_chars {
        let start_byte = text.len();
        if case_sensitive {
            text.push(c);
        } else {
            for lc in c.to_lowercase() {
                text.push(lc);
            }
        }
        byte_to_col.push((start_byte, col));
    }

    let mut search_from = 0usize;
    while search_from < text.len() {
        let Some(rel) = text[search_from..].find(needle) else {
            break;
        };
        let match_start_byte = search_from + rel;
        let match_end_byte = match_start_byte + needle.len();

        let start_pos = byte_to_col
            .partition_point(|&(b, _)| b < match_start_byte)
            .min(byte_to_col.len().saturating_sub(1));
        let end_pos = byte_to_col
            .partition_point(|&(b, _)| b < match_end_byte)
            .saturating_sub(1)
            .max(start_pos);

        let start_col = byte_to_col[start_pos].1;
        let end_col = byte_to_col[end_pos].1 + 1;
        out.push(SearchMatch {
            line: line_idx,
            start_col,
            end_col,
        });
        search_from = match_end_byte.max(search_from + 1);
    }
}

fn scroll_to_match(
    term: &mut alacritty_terminal::term::Term<crate::ssh::session::TermEventProxy>,
    m: SearchMatch,
) {
    let history = term.grid().history_size() as i32;
    let screen = term.grid().screen_lines() as i32;
    let current_offset = term.grid().display_offset() as i32;
    let desired = (screen / 2 - m.line).clamp(0, history);
    let delta = desired - current_offset;
    if delta != 0 {
        term.scroll_display(Scroll::Delta(delta));
    }
}
