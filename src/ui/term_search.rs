use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::Line;
use alacritty_terminal::term::cell::Flags;
use eframe::egui::{
    self, Area, Button, Color32, CornerRadius, CursorIcon, Frame, Id, Key, Margin, Order, Pos2,
    Rect, RichText, Shadow, Stroke, TextEdit, Vec2,
};

use crate::ssh_session::{SshSessionHandle, lock_term};
use crate::ui::icons::{icon_btn, paint_chevron_down, paint_chevron_up, paint_cross};
use crate::ui::terminal::BG_CANVAS;
use crate::ui::top_bar::{
    BG_HOVER, COLOR_CONNECTING, COLOR_ERROR, COLOR_IDLE, TEXT_MUTED, TEXT_PRIMARY,
};

const BAR_BG: Color32 = Color32::from_rgb(0x1C, 0x20, 0x27);
const BAR_BORDER: Color32 = Color32::from_rgb(0x2D, 0x33, 0x3F);
const BAR_WIDTH: f32 = 310.0;

pub const SEARCH_MATCH_BG: Color32 = Color32::from_rgb(0x4A, 0x3D, 0x22);
pub const SEARCH_ACTIVE_BG: Color32 = COLOR_CONNECTING;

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
    pub focus_next: bool,
    pub matches: Vec<SearchMatch>,
    pub current_idx: usize,
}

impl TermSearchState {
    pub fn open_and_focus(&mut self) {
        self.open = true;
        self.focus_next = true;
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
    term: &mut alacritty_terminal::term::Term<crate::ssh_session::TermEventProxy>,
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

fn step_match(session: &SshSessionHandle, state: &mut TermSearchState, forward: bool) {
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

pub fn show_search_overlay(
    ui: &mut egui::Ui,
    term_rect: Rect,
    state: &mut TermSearchState,
    session: &SshSessionHandle,
) -> bool {
    if !state.open {
        return false;
    }

    let mut return_focus = false;
    let anchor = Pos2::new(
        (term_rect.max.x - BAR_WIDTH - 14.0).max(term_rect.min.x + 8.0),
        term_rect.min.y + 8.0,
    );

    Area::new(Id::new("takt_term_search_bar"))
        .order(Order::Foreground)
        .fixed_pos(anchor)
        .show(ui.ctx(), |ui| {
            Frame::NONE
                .fill(BAR_BG)
                .stroke(Stroke::new(1.0, BAR_BORDER))
                .corner_radius(CornerRadius::same(6))
                .shadow(Shadow {
                    offset: [0, 4],
                    blur: 14,
                    spread: 0,
                    color: Color32::from_black_alpha(130),
                })
                .inner_margin(Margin::symmetric(8, 5))
                .show(ui, |ui| {
                    ui.set_width(BAR_WIDTH);
                    ui.horizontal_centered(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;

                        let edit_resp = Frame::NONE
                            .fill(BG_CANVAS)
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(Margin::symmetric(6, 3))
                            .show(ui, |ui| {
                                ui.add(
                                    TextEdit::singleline(&mut state.query)
                                        .frame(Frame::NONE)
                                        .desired_width(142.0)
                                        .hint_text(
                                            RichText::new("搜索终端内容...")
                                                .color(COLOR_IDLE)
                                                .size(12.0),
                                        )
                                        .font(egui::FontId::monospace(12.0))
                                        .text_color(TEXT_PRIMARY),
                                )
                            })
                            .inner;

                        if state.focus_next {
                            state.focus_next = false;
                            edit_resp.request_focus();
                        }
                        if edit_resp.changed() {
                            recompute_matches(session, state, true);
                        }

                        if edit_resp.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                            state.close();
                            return_focus = true;
                            return;
                        }
                        if edit_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            let shift = ui.input(|i| i.modifiers.shift);
                            step_match(session, state, !shift);
                            edit_resp.request_focus();
                        }

                        let count_text = if state.query.is_empty() {
                            String::new()
                        } else if state.matches.is_empty() {
                            "0/0".to_string()
                        } else {
                            format!("{}/{}", state.current_idx + 1, state.matches.len())
                        };
                        let count_color = if !state.query.is_empty() && state.matches.is_empty() {
                            COLOR_ERROR
                        } else {
                            TEXT_MUTED
                        };
                        ui.add_sized(
                            Vec2::new(42.0, 20.0),
                            egui::Label::new(
                                RichText::new(count_text)
                                    .color(count_color)
                                    .monospace()
                                    .size(11.0),
                            ),
                        );

                        let (aa_fg, aa_bg) = if state.case_sensitive {
                            (TEXT_PRIMARY, BG_HOVER)
                        } else {
                            (TEXT_MUTED, Color32::TRANSPARENT)
                        };
                        if bar_btn(ui, "Aa", aa_fg, aa_bg, [24.0, 20.0])
                            .on_hover_text("区分大小写")
                            .clicked()
                        {
                            state.case_sensitive = !state.case_sensitive;
                            recompute_matches(session, state, true);
                        }
                        if icon_btn(
                            ui,
                            Vec2::splat(20.0),
                            false,
                            TEXT_MUTED,
                            TEXT_PRIMARY,
                            paint_chevron_up,
                        )
                        .on_hover_text("上一个匹配 (Shift+Enter)")
                        .clicked()
                        {
                            step_match(session, state, false);
                        }
                        if icon_btn(
                            ui,
                            Vec2::splat(20.0),
                            false,
                            TEXT_MUTED,
                            TEXT_PRIMARY,
                            paint_chevron_down,
                        )
                        .on_hover_text("下一个匹配 (Enter)")
                        .clicked()
                        {
                            step_match(session, state, true);
                        }
                        if icon_btn(
                            ui,
                            Vec2::splat(20.0),
                            false,
                            TEXT_MUTED,
                            COLOR_ERROR,
                            paint_cross,
                        )
                        .on_hover_text("关闭 (Esc)")
                        .clicked()
                        {
                            state.close();
                            return_focus = true;
                        }
                    });
                });
        });

    return_focus
}

fn bar_btn(
    ui: &mut egui::Ui,
    text: &str,
    fg: Color32,
    bg: Color32,
    min_size: [f32; 2],
) -> egui::Response {
    ui.add(
        Button::new(RichText::new(text).color(fg).size(11.5))
            .fill(bg)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(3))
            .min_size(Vec2::from(min_size)),
    )
    .on_hover_cursor(CursorIcon::PointingHand)
}
