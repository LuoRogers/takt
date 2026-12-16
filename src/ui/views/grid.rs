use eframe::egui::{
    self, Align, Color32, CornerRadius, CursorIcon, Id, Layout, Pos2, Rect, RichText, Sense,
    Stroke, StrokeKind, Vec2,
};

use crate::config::{GridConfig, TerminalConfig};
use crate::ssh::session::SessionState;
use crate::ui::icons::{paint_cross, paint_expand, paint_plus};
use crate::ui::session_actions::TabSession;
use crate::ui::terminal::TerminalRenderOpts;
use crate::ui::theme::{
    BG_BAR, BG_CANVAS, BG_HOVER, BORDER_FOCUS, BORDER_SUBTLE, COLOR_CONNECTING, COLOR_CYAN,
    COLOR_ERROR, COLOR_IDLE, DANGER_BG, TEXT_MUTED, TEXT_PRIMARY,
};
use crate::ui::widgets::pulse_alpha;
use crate::ui::window::top_bar::tab_dot_color;
use crate::zmodem::bridge::{TransferDirection, TransferProgress};

pub const GRID_PAGE_SIZE: usize = 9;
const PANE_HEADER_HEIGHT: f32 = 22.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ViewMode {
    #[default]
    Tabs,
    Grid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridPage {
    pub page: usize,
    pub total_pages: usize,
    pub start: usize,
    pub end: usize,
}

impl GridPage {
    pub fn visible_count(self) -> usize {
        self.end.saturating_sub(self.start)
    }
}

pub fn compute_grid_layout(visible_count: usize) -> (usize, usize) {
    match visible_count {
        0 | 1 => (1, 1),
        2 => (1, 2),
        3 | 4 => (2, 2),
        5 | 6 => (2, 3),
        _ => (3, 3),
    }
}

pub fn paginate_grid(total: usize, page: usize) -> GridPage {
    let total_pages = total.max(1).div_ceil(GRID_PAGE_SIZE);
    let clamped_page = page.min(total_pages - 1);
    let start = (clamped_page * GRID_PAGE_SIZE).min(total);
    let end = (start + GRID_PAGE_SIZE).min(total);
    GridPage {
        page: clamped_page,
        total_pages,
        start,
        end,
    }
}

#[derive(Default)]
pub enum GridAction {
    #[default]
    None,
    FocusTab(usize),
    DrillDownTab(usize),
    CloseTab(usize),
    NewTab,
}

#[derive(Default)]
pub struct GridOutput {
    pub action: GridAction,
    pub copied: bool,
    pub cleared: bool,
    pub error: Option<String>,
}

#[allow(clippy::too_many_arguments)]
pub fn show_grid_view(
    ui: &mut egui::Ui,
    tabs: &mut [TabSession],
    active_tab: usize,
    page_info: GridPage,
    ip_prefix: &str,
    default_port: u16,
    term_cfg: &TerminalConfig,
    grid_cfg: &GridConfig,
    broadcast: bool,
    focus_active_next: bool,
) -> GridOutput {
    let mut output = GridOutput::default();
    let visible_count = page_info.visible_count();
    if visible_count == 0 {
        return output;
    }

    let (rows, cols) = compute_grid_layout(visible_count);
    let gap = grid_cfg.gap_px.clamp(1.0, 6.0);
    let avail = ui.available_size();
    let (grid_rect, _) = ui.allocate_exact_size(avail, Sense::hover());

    // Subtle charcoal backdrop so gaps look crisp and architectural
    ui.painter().rect_filled(
        grid_rect,
        CornerRadius::ZERO,
        Color32::from_rgb(0x13, 0x16, 0x1B),
    );

    let outer_pad = gap;
    let inner_grid = grid_rect.shrink(outer_pad);
    let total_gap_x = gap * (cols.saturating_sub(1) as f32);
    let total_gap_y = gap * (rows.saturating_sub(1) as f32);
    let cell_w = ((inner_grid.width() - total_gap_x) / cols as f32).max(0.0);
    let cell_h = ((inner_grid.height() - total_gap_y) / rows as f32).max(0.0);

    let compact_font = visible_count >= 4;
    let cell_rect_for = |slot: usize| -> Rect {
        let r = slot / cols;
        let c = slot % cols;
        let x0 = inner_grid.min.x + (c as f32) * (cell_w + gap);
        let y0 = inner_grid.min.y + (r as f32) * (cell_h + gap);
        let x1 = if c + 1 == cols {
            inner_grid.max.x
        } else {
            x0 + cell_w
        };
        let y1 = if r + 1 == rows {
            inner_grid.max.y
        } else {
            y0 + cell_h
        };
        Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1))
    };

    for (slot, tab_idx) in (page_info.start..page_info.end).enumerate() {
        let cell_rect = cell_rect_for(slot);
        let is_active = tab_idx == active_tab;
        let tab = &mut tabs[tab_idx];
        let snap = tab.session.snapshot();
        let is_connected = matches!(snap.state, SessionState::Connected);
        let broadcast_target = broadcast && is_connected;
        let label = tab.label(ip_prefix, default_port);
        let tooltip = tab.tooltip();
        let has_target = tab.host.is_some();
        let lua_waiting = tab
            .lua_run
            .as_ref()
            .is_some_and(|run| run.pending_confirm_message().is_some());
        let micro_status = if lua_waiting {
            Some("待确认".to_string())
        } else if tab.lua_last_failed {
            Some("失败".to_string())
        } else {
            format_pane_micro_status(snap.transfer.as_ref(), tab.lua_run.is_some())
        };

        let header_rect = Rect::from_min_max(
            Pos2::new(cell_rect.min.x + 1.0, cell_rect.min.y + 1.0),
            Pos2::new(
                (cell_rect.max.x - 1.0).max(cell_rect.min.x + 2.0),
                (cell_rect.min.y + PANE_HEADER_HEIGHT).min(cell_rect.max.y),
            ),
        );
        let body_rect = Rect::from_min_max(
            Pos2::new(cell_rect.min.x + 1.0, header_rect.max.y + 1.0),
            Pos2::new(
                (cell_rect.max.x - 1.0).max(cell_rect.min.x + 2.0),
                (cell_rect.max.y - 1.0).max(header_rect.max.y + 2.0),
            ),
        );

        ui.painter()
            .rect_filled(cell_rect, CornerRadius::same(4), BG_CANVAS);

        let pane_hovered = ui
            .ctx()
            .input(|i| i.pointer.hover_pos())
            .is_some_and(|p| cell_rect.contains(p));

        let header_action = show_pane_header(
            ui,
            tab_idx,
            header_rect,
            &label,
            tooltip.as_deref(),
            &snap.state,
            has_target,
            is_active,
            broadcast_target,
            micro_status.as_deref(),
            pane_hovered,
        );
        if !matches!(header_action, GridAction::None) {
            output.action = header_action;
        }

        // Crisp 1px divider below micro-header
        ui.painter().line_segment(
            [
                Pos2::new(cell_rect.min.x + 1.0, header_rect.max.y),
                Pos2::new(cell_rect.max.x - 1.0, header_rect.max.y),
            ],
            Stroke::new(1.0, BORDER_SUBTLE),
        );

        let mut body_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(body_rect)
                .id_salt(("takt_grid_body", tab_idx))
                .layout(Layout::top_down(Align::LEFT)),
        );
        body_ui.set_clip_rect(body_rect);

        if tab.is_idle() {
            let (idle_rect, idle_resp) =
                body_ui.allocate_exact_size(body_rect.size(), Sense::click());
            let idle_resp = idle_resp.on_hover_cursor(CursorIcon::PointingHand);
            body_ui.painter().text(
                Pos2::new(idle_rect.center().x, idle_rect.center().y - 7.0),
                egui::Align2::CENTER_CENTER,
                "空闲会话",
                egui::FontId::proportional(12.5),
                TEXT_MUTED,
            );
            if idle_resp.double_clicked() {
                output.action = GridAction::DrillDownTab(tab_idx);
            } else if idle_resp.clicked() && !is_active {
                output.action = GridAction::FocusTab(tab_idx);
            }
        } else {
            let mut opts = TerminalRenderOpts::from_config(term_cfg);
            opts.font_delta = if compact_font {
                -grid_cfg.compact_font_delta.clamp(0.0, 3.0)
            } else {
                0.0
            };
            opts.compact_padding = true;
            opts.allow_keyboard = is_active;
            opts.show_overlays = is_active;
            let outcome = tab.terminal.show_with_opts(
                &mut body_ui,
                &tab.session,
                is_active && focus_active_next,
                opts,
            );
            if outcome.activated && !is_active && matches!(output.action, GridAction::None) {
                output.action = GridAction::FocusTab(tab_idx);
            }
            if outcome.copied {
                output.copied = true;
            }
            if outcome.cleared {
                output.cleared = true;
            }
            if let Some(err) = outcome.error
                && output.error.is_none()
            {
                output.error = Some(err);
            }
        }

        let border_color = if broadcast_target {
            COLOR_CONNECTING
        } else if is_active {
            COLOR_CYAN
        } else {
            BG_HOVER
        };
        ui.painter().rect_stroke(
            cell_rect,
            CornerRadius::same(4),
            Stroke::new(1.0, border_color),
            StrokeKind::Inside,
        );
    }

    // Trailing "+ New Tab" card in empty grid slot when enabled and on last page
    let total_slots = rows * cols;
    let is_last_page = page_info.page + 1 == page_info.total_pages;
    if grid_cfg.show_add_slot && is_last_page && visible_count < total_slots {
        let slot_rect = cell_rect_for(visible_count);
        if show_add_tab_slot(ui, slot_rect).clicked() {
            output.action = GridAction::NewTab;
        }
    }

    output
}

fn show_add_tab_slot(ui: &mut egui::Ui, rect: Rect) -> egui::Response {
    let resp = ui
        .interact(rect, Id::new("takt_grid_add_slot"), Sense::click())
        .on_hover_text("新建标签页 (Ctrl+T)")
        .on_hover_cursor(CursorIcon::PointingHand);
    let hovered = resp.hovered();
    let bg = if hovered {
        Color32::from_rgb(0x18, 0x1D, 0x24)
    } else {
        Color32::from_rgb(0x13, 0x16, 0x1B)
    };
    let border = if hovered { BORDER_FOCUS } else { BORDER_SUBTLE };
    ui.painter().rect_filled(rect, CornerRadius::same(4), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    let fg = if hovered { TEXT_PRIMARY } else { COLOR_IDLE };
    let c = rect.center();
    paint_plus(
        ui.painter(),
        Pos2::new(c.x, c.y - 10.0),
        if hovered { COLOR_CYAN } else { fg },
    );
    ui.painter().text(
        Pos2::new(c.x, c.y + 8.0),
        egui::Align2::CENTER_CENTER,
        "新建会话",
        egui::FontId::proportional(11.5),
        fg,
    );
    resp
}

#[allow(clippy::too_many_arguments)]
fn show_pane_header(
    ui: &mut egui::Ui,
    tab_idx: usize,
    rect: Rect,
    label: &str,
    target: Option<&str>,
    state: &SessionState,
    has_target: bool,
    is_active: bool,
    broadcast_target: bool,
    micro_status: Option<&str>,
    pane_hovered: bool,
) -> GridAction {
    let mut action = GridAction::None;
    let header_bg = if broadcast_target {
        Color32::from_rgb(0x25, 0x1F, 0x16)
    } else if is_active {
        Color32::from_rgb(0x1B, 0x20, 0x28)
    } else {
        BG_BAR
    };
    ui.painter().rect_filled(
        rect,
        CornerRadius {
            nw: 3,
            ne: 3,
            sw: 0,
            se: 0,
        },
        header_bg,
    );

    if is_active {
        let accent_bar = Rect::from_min_max(
            Pos2::new(rect.min.x, rect.min.y + 2.0),
            Pos2::new(rect.min.x + 2.5, rect.max.y - 2.0),
        );
        ui.painter()
            .rect_filled(accent_bar, CornerRadius::same(1), COLOR_CYAN);
    }

    let right_tools_w = 40.0;
    let click_rect = Rect::from_min_max(
        rect.min,
        Pos2::new(
            (rect.max.x - right_tools_w).max(rect.min.x + 12.0),
            rect.max.y,
        ),
    );
    let header_resp = ui
        .interact(
            click_rect,
            Id::new(("takt_grid_hdr", tab_idx)),
            Sense::click(),
        )
        .on_hover_text(target.unwrap_or("新标签"))
        .on_hover_cursor(CursorIcon::PointingHand);
    if header_resp.double_clicked() {
        action = GridAction::DrillDownTab(tab_idx);
    } else if header_resp.middle_clicked() {
        action = GridAction::CloseTab(tab_idx);
    } else if header_resp.clicked() && !is_active {
        action = GridAction::FocusTab(tab_idx);
    }

    let base_dot = tab_dot_color(state, has_target);
    let pulsing = matches!(
        state,
        SessionState::Connecting | SessionState::Reconnecting { .. }
    );
    let dot_color = if pulsing {
        let a = (pulse_alpha(ui.ctx(), 1.2) * 255.0) as u8;
        Color32::from_rgba_unmultiplied(base_dot.r(), base_dot.g(), base_dot.b(), a)
    } else {
        base_dot
    };

    let left_rect = Rect::from_min_max(
        Pos2::new(rect.min.x + 7.0, rect.min.y),
        Pos2::new(
            (rect.max.x - right_tools_w - 4.0).max(rect.min.x + 24.0),
            rect.max.y,
        ),
    );
    let mut hdr_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(left_rect)
            .id_salt(("takt_grid_hdr_ui", tab_idx))
            .layout(Layout::left_to_right(Align::Center)),
    );
    hdr_ui.set_clip_rect(left_rect);
    hdr_ui.spacing_mut().item_spacing.x = 5.0;

    if tab_idx < 9 {
        hdr_ui.label(
            RichText::new(format!("{}", tab_idx + 1))
                .color(if is_active { COLOR_CYAN } else { COLOR_IDLE })
                .monospace()
                .size(10.0),
        );
    }

    let (dot_rect, _) = hdr_ui.allocate_exact_size(Vec2::splat(6.0), Sense::hover());
    hdr_ui
        .painter()
        .circle_filled(dot_rect.center(), 2.8, dot_color);

    let title_color = if broadcast_target {
        COLOR_CONNECTING
    } else if is_active {
        TEXT_PRIMARY
    } else {
        TEXT_MUTED
    };
    let status_width = if micro_status.is_some() { 44.0 } else { 0.0 };
    hdr_ui.add_sized(
        Vec2::new((hdr_ui.available_width() - status_width).max(0.0), 20.0),
        egui::Label::new(
            RichText::new(label)
                .color(title_color)
                .monospace()
                .size(11.5),
        )
        .truncate(),
    );

    if let Some(status) = micro_status {
        hdr_ui.label(
            RichText::new(status)
                .color(COLOR_CYAN)
                .monospace()
                .size(10.5),
        );
    }

    if pane_hovered {
        let close_rect = Rect::from_min_max(
            Pos2::new(rect.max.x - 19.0, rect.min.y + 2.0),
            Pos2::new(rect.max.x - 2.0, rect.max.y - 2.0),
        );
        let close_resp = ui
            .interact(
                close_rect,
                Id::new(("takt_grid_close", tab_idx)),
                Sense::click(),
            )
            .on_hover_text("关闭标签")
            .on_hover_cursor(CursorIcon::PointingHand);
        if close_resp.hovered() {
            ui.painter()
                .rect_filled(close_rect, CornerRadius::same(3), DANGER_BG);
        }
        paint_cross(
            ui.painter(),
            close_rect.center(),
            if close_resp.hovered() {
                COLOR_ERROR
            } else {
                TEXT_MUTED
            },
        );
        if close_resp.clicked() {
            action = GridAction::CloseTab(tab_idx);
        }

        let expand_rect = Rect::from_min_max(
            Pos2::new(rect.max.x - 38.0, rect.min.y + 2.0),
            Pos2::new(rect.max.x - 21.0, rect.max.y - 2.0),
        );
        let expand_resp = ui
            .interact(
                expand_rect,
                Id::new(("takt_grid_expand", tab_idx)),
                Sense::click(),
            )
            .on_hover_text("放大单显 (切回单标签)")
            .on_hover_cursor(CursorIcon::PointingHand);
        if expand_resp.hovered() {
            ui.painter()
                .rect_filled(expand_rect, CornerRadius::same(3), BG_HOVER);
        }
        paint_expand(
            ui.painter(),
            expand_rect.center(),
            if expand_resp.hovered() {
                COLOR_CYAN
            } else {
                TEXT_MUTED
            },
        );
        if expand_resp.clicked() {
            action = GridAction::DrillDownTab(tab_idx);
        }
    } else if broadcast_target {
        let tag_rect = Rect::from_min_max(
            Pos2::new(rect.max.x - 34.0, rect.min.y + 4.0),
            Pos2::new(rect.max.x - 5.0, rect.max.y - 4.0),
        );
        ui.painter().rect_filled(
            tag_rect,
            CornerRadius::same(3),
            Color32::from_rgba_unmultiplied(0xE5, 0xB5, 0x67, 28),
        );
        ui.painter().text(
            tag_rect.center(),
            egui::Align2::CENTER_CENTER,
            "群发",
            egui::FontId::proportional(9.5),
            COLOR_CONNECTING,
        );
    }

    action
}

fn format_pane_micro_status(xfer: Option<&TransferProgress>, lua_running: bool) -> Option<String> {
    if let Some(p) = xfer {
        if p.total_bytes > 0 {
            let pct = ((p.transferred_bytes as f64 / p.total_bytes as f64).clamp(0.0, 1.0) * 100.0)
                .round() as u32;
            return Some(format!("{pct}%"));
        }
        let arrow = match p.direction {
            TransferDirection::Send => "↑",
            TransferDirection::Receive => "↓",
        };
        return Some(arrow.to_string());
    }
    if lua_running {
        return Some("Lua".to_string());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{GridPage, compute_grid_layout, paginate_grid};

    #[test]
    fn computes_auto_grid_dimensions_for_all_counts() {
        assert_eq!(compute_grid_layout(0), (1, 1));
        assert_eq!(compute_grid_layout(1), (1, 1));
        assert_eq!(compute_grid_layout(2), (1, 2));
        assert_eq!(compute_grid_layout(3), (2, 2));
        assert_eq!(compute_grid_layout(4), (2, 2));
        assert_eq!(compute_grid_layout(5), (2, 3));
        assert_eq!(compute_grid_layout(6), (2, 3));
        assert_eq!(compute_grid_layout(7), (3, 3));
        assert_eq!(compute_grid_layout(8), (3, 3));
        assert_eq!(compute_grid_layout(9), (3, 3));
        assert_eq!(compute_grid_layout(12), (3, 3));
    }

    #[test]
    fn paginates_grid_with_safe_clamping() {
        assert_eq!(
            paginate_grid(0, 0),
            GridPage {
                page: 0,
                total_pages: 1,
                start: 0,
                end: 0,
            }
        );
        assert_eq!(
            paginate_grid(9, 0),
            GridPage {
                page: 0,
                total_pages: 1,
                start: 0,
                end: 9,
            }
        );
        assert_eq!(
            paginate_grid(10, 0),
            GridPage {
                page: 0,
                total_pages: 2,
                start: 0,
                end: 9,
            }
        );
        assert_eq!(
            paginate_grid(10, 1),
            GridPage {
                page: 1,
                total_pages: 2,
                start: 9,
                end: 10,
            }
        );
        assert_eq!(
            paginate_grid(10, 99),
            GridPage {
                page: 1,
                total_pages: 2,
                start: 9,
                end: 10,
            }
        );
        assert_eq!(
            paginate_grid(19, 2),
            GridPage {
                page: 2,
                total_pages: 3,
                start: 18,
                end: 19,
            }
        );
    }
}
