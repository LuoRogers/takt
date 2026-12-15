use eframe::egui::{
    self, Align, Area, Color32, CornerRadius, CursorIcon, Frame, Id, Layout, Margin, Order, Pos2,
    Rect, RichText, ScrollArea, Sense, Shape, Stroke, TextEdit, Vec2,
};

use crate::config::{AppConfig, is_short_code_input, short_code_hint};
use crate::ssh_session::SessionState;
use crate::ui::icons::{
    icon_btn, paint_arrow_right, paint_chevron_down, paint_chevron_left, paint_chevron_right,
    paint_chevron_up, paint_clock, paint_cross, paint_grid, paint_plus, paint_sidebar,
    paint_sliders, paint_terminal_badge,
};
pub use crate::ui::settings_view::ConfigDraft;
use crate::ui::terminal::BG_CANVAS;
use crate::ui::widgets::{
    BORDER_SUBTLE, DANGER_BG, hairline_v, input_frame, menu_item, popover_frame, pulse_alpha,
};
use crate::ui::window_frame::{
    handle_titlebar_drag, is_window_maximized, show_window_controls_rtl,
};

pub const BG_BAR: Color32 = Color32::from_rgb(0x18, 0x1B, 0x20);
pub const BG_HOVER: Color32 = Color32::from_rgb(0x23, 0x28, 0x30);
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(0xE6, 0xED, 0xF3);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x7D, 0x85, 0x90);
pub const COLOR_ONLINE: Color32 = Color32::from_rgb(0x4E, 0xC9, 0x94);
pub const COLOR_CONNECTING: Color32 = Color32::from_rgb(0xE5, 0xB5, 0x67);
pub const COLOR_ERROR: Color32 = Color32::from_rgb(0xE0, 0x6C, 0x75);
pub const COLOR_CYAN: Color32 = Color32::from_rgb(0x61, 0xAF, 0xEF);
pub const COLOR_IDLE: Color32 = Color32::from_rgb(0x5C, 0x63, 0x70);

const TOP_BAR_HEIGHT: f32 = 38.0;

pub struct TabVisual {
    pub label: String,
    pub tooltip: Option<String>,
    pub state: SessionState,
    pub has_target: bool,
    pub active: bool,
}

pub enum TopBarAction {
    None,
    ConnectInput,
    ConnectHistory(String),
    SelectTab(usize),
    CloseTab(usize),
    CloseOtherTabs(usize),
    DuplicateTab(usize),
    ReconnectTab(usize),
    ClearTab(usize),
    MoveTab(usize, i32),
    NewTab,
    ToggleViewMode,
    StepGridPage(i32),
    ToggleCmdPanel,
    ToggleSettings,
}

#[allow(clippy::too_many_arguments)]
pub fn show_top_bar(
    ui: &mut egui::Ui,
    config: &AppConfig,
    target_input: &mut String,
    focus_target_input: &mut bool,
    history: &[String],
    tabs: &[TabVisual],
    grid_mode: bool,
    grid_page: Option<(usize, usize)>,
    cmd_panel_open: bool,
    config_open: bool,
    history_open: &mut bool,
) -> TopBarAction {
    let mut action = TopBarAction::None;
    let mut input_anchor = Pos2::ZERO;

    let is_maximized = is_window_maximized(ui.ctx());

    let frame = Frame::NONE
        .fill(BG_BAR)
        .inner_margin(Margin::symmetric(8, 5));

    let bar_resp = egui::Panel::top("takt_top_bar")
        .exact_size(TOP_BAR_HEIGHT)
        .frame(frame)
        .show_separator_line(false)
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;

                let brand = ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (logo_rect, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                    paint_terminal_badge(ui.painter(), logo_rect.center(), 20.0, COLOR_CYAN);
                    ui.label(
                        RichText::new("Takt")
                            .color(TEXT_PRIMARY)
                            .size(13.5)
                            .strong(),
                    );
                });
                handle_titlebar_drag(ui, brand.response.rect, "brand", is_maximized);
                ui.add_space(4.0);

                let show_prefix = is_short_code_input(target_input, &config.connection.ip_prefix);
                let edit_id = Id::new("takt_target_input");
                let input_focused = ui.ctx().memory(|m| m.has_focus(edit_id));
                let mut prefix_clicked = false;

                let pill_resp = input_frame(BG_CANVAS, input_focused, 5, Margin::symmetric(8, 3))
                    .show(ui, |ui| {
                        ui.horizontal_centered(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            if show_prefix {
                                let prefix_resp = ui
                                    .add(
                                        egui::Label::new(
                                            RichText::new(&config.connection.ip_prefix)
                                                .color(TEXT_MUTED)
                                                .monospace()
                                                .size(12.5),
                                        )
                                        .sense(Sense::click()),
                                    )
                                    .on_hover_cursor(CursorIcon::Text);
                                if prefix_resp.clicked() {
                                    prefix_clicked = true;
                                }
                            }
                            let edit = TextEdit::singleline(target_input)
                                .id(edit_id)
                                .frame(Frame::NONE)
                                .desired_width(if show_prefix { 72.0 } else { 156.0 })
                                .hint_text(
                                    RichText::new(if show_prefix {
                                        short_code_hint(&config.connection.ip_prefix)
                                    } else {
                                        "主机:端口"
                                    })
                                    .color(COLOR_IDLE)
                                    .monospace()
                                    .size(12.0),
                                )
                                .font(egui::FontId::monospace(12.5))
                                .text_color(TEXT_PRIMARY);
                            let resp = ui.add(edit);
                            if prefix_clicked || *focus_target_input {
                                *focus_target_input = false;
                                resp.request_focus();
                            }
                            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                *history_open = false;
                                if !target_input.trim().is_empty() {
                                    action = TopBarAction::ConnectInput;
                                }
                            }
                            if !target_input.trim().is_empty()
                                && icon_btn(
                                    ui,
                                    Vec2::new(18.0, 18.0),
                                    false,
                                    COLOR_CYAN,
                                    COLOR_CYAN,
                                    paint_arrow_right,
                                )
                                .on_hover_text("连接 (Enter)")
                                .clicked()
                            {
                                *history_open = false;
                                action = TopBarAction::ConnectInput;
                            }
                            if !history.is_empty()
                                && icon_btn(
                                    ui,
                                    Vec2::new(18.0, 18.0),
                                    *history_open,
                                    TEXT_MUTED,
                                    COLOR_CYAN,
                                    if *history_open {
                                        paint_chevron_up
                                    } else {
                                        paint_chevron_down
                                    },
                                )
                                .on_hover_text("历史连接")
                                .clicked()
                            {
                                *history_open = !*history_open;
                            }
                        });
                    });
                input_anchor = pill_resp.response.rect.left_bottom() + Vec2::new(0.0, 5.0);

                ui.add_space(2.0);
                hairline_v(ui, 16.0);
                ui.add_space(2.0);

                let right_reserve = if grid_page.is_some() { 354.0 } else { 282.0 };
                let tabs_max_w = (ui.available_width() - right_reserve).max(80.0);
                let tab_count = tabs.len();
                ScrollArea::horizontal()
                    .id_salt("takt_tab_scroll")
                    .max_width(tabs_max_w)
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        ui.horizontal_centered(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            for (idx, tab) in tabs.iter().enumerate() {
                                let tab_action = show_tab_pill(ui, idx, tab, tab_count);
                                if !matches!(tab_action, TopBarAction::None) {
                                    action = tab_action;
                                }
                            }
                        });
                    });

                if icon_btn(
                    ui,
                    Vec2::new(26.0, 24.0),
                    false,
                    TEXT_MUTED,
                    TEXT_PRIMARY,
                    paint_plus,
                )
                .on_hover_text("新建标签 (Ctrl+T)")
                .clicked()
                {
                    action = TopBarAction::NewTab;
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;

                    show_window_controls_rtl(ui, is_maximized);

                    ui.add_space(4.0);
                    hairline_v(ui, 16.0);
                    ui.add_space(4.0);

                    if icon_btn(
                        ui,
                        Vec2::new(26.0, 24.0),
                        config_open,
                        TEXT_MUTED,
                        COLOR_CYAN,
                        paint_sliders,
                    )
                    .on_hover_text("设置 (Ctrl+,)")
                    .clicked()
                    {
                        *history_open = false;
                        action = TopBarAction::ToggleSettings;
                    }

                    if icon_btn(
                        ui,
                        Vec2::new(26.0, 24.0),
                        cmd_panel_open,
                        TEXT_MUTED,
                        COLOR_CYAN,
                        paint_sidebar,
                    )
                    .on_hover_text("切换右侧命令面板")
                    .clicked()
                    {
                        action = TopBarAction::ToggleCmdPanel;
                    }

                    let grid_tip = if grid_mode {
                        "切回单标签视图 (Alt+G / Ctrl+Shift+G)"
                    } else {
                        "切换网格平铺视图 (Alt+G / Ctrl+Shift+G)"
                    };
                    if icon_btn(
                        ui,
                        Vec2::new(26.0, 24.0),
                        grid_mode,
                        TEXT_MUTED,
                        COLOR_CYAN,
                        paint_grid,
                    )
                    .on_hover_text(grid_tip)
                    .clicked()
                    {
                        action = TopBarAction::ToggleViewMode;
                    }

                    if let Some((cur_page, total_pages)) = grid_page {
                        ui.add_space(2.0);
                        if icon_btn(
                            ui,
                            Vec2::new(18.0, 22.0),
                            false,
                            if cur_page + 1 < total_pages {
                                TEXT_MUTED
                            } else {
                                COLOR_IDLE
                            },
                            TEXT_PRIMARY,
                            paint_chevron_right,
                        )
                        .on_hover_text("下一页")
                        .clicked()
                            && cur_page + 1 < total_pages
                        {
                            action = TopBarAction::StepGridPage(1);
                        }
                        ui.label(
                            RichText::new(format!("{}/{}", cur_page + 1, total_pages))
                                .color(TEXT_MUTED)
                                .monospace()
                                .size(11.0),
                        );
                        if icon_btn(
                            ui,
                            Vec2::new(18.0, 22.0),
                            false,
                            if cur_page > 0 { TEXT_MUTED } else { COLOR_IDLE },
                            TEXT_PRIMARY,
                            paint_chevron_left,
                        )
                        .on_hover_text("上一页")
                        .clicked()
                            && cur_page > 0
                        {
                            action = TopBarAction::StepGridPage(-1);
                        }
                    }

                    ui.add_space(4.0);
                    hairline_v(ui, 16.0);

                    let drag_rect = ui.available_rect_before_wrap();
                    handle_titlebar_drag(ui, drag_rect, "spacer", is_maximized);
                });
            });
        });

    let bottom_y = bar_resp.response.rect.max.y;
    ui.painter().line_segment(
        [
            Pos2::new(bar_resp.response.rect.min.x, bottom_y),
            Pos2::new(bar_resp.response.rect.max.x, bottom_y),
        ],
        Stroke::new(1.0, BORDER_SUBTLE),
    );

    if *history_open && !history.is_empty() {
        if let Some(selected) = show_history_popup(ui.ctx(), input_anchor, history, history_open) {
            action = TopBarAction::ConnectHistory(selected);
        }
    } else if history.is_empty() {
        *history_open = false;
    }

    action
}

fn show_tab_pill(ui: &mut egui::Ui, idx: usize, tab: &TabVisual, tab_count: usize) -> TopBarAction {
    let base_dot = tab_dot_color(&tab.state, tab.has_target);
    let pulsing = matches!(
        tab.state,
        SessionState::Connecting | SessionState::Reconnecting { .. }
    );
    let dot_color = if pulsing {
        let a = (pulse_alpha(ui.ctx(), 1.2) * 255.0) as u8;
        Color32::from_rgba_unmultiplied(base_dot.r(), base_dot.g(), base_dot.b(), a)
    } else {
        base_dot
    };

    let bg_idx = ui.painter().add(Shape::Noop);
    let mut action = TopBarAction::None;
    let mut body_hovered = false;
    let mut close_hovered = false;

    let frame = Frame::NONE
        .fill(Color32::TRANSPARENT)
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(8, 4));

    let inner = frame.show(ui, |ui| {
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;

            let body = ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(7.0), Sense::hover());
                ui.painter()
                    .circle_filled(dot_rect.center(), 3.2, dot_color);
                let text_color = if tab.active { TEXT_PRIMARY } else { TEXT_MUTED };
                ui.label(
                    RichText::new(&tab.label)
                        .color(text_color)
                        .monospace()
                        .size(12.5),
                );
            });
            let mut body_resp = ui
                .interact(
                    body.response.rect,
                    Id::new(("takt_tab_body", idx)),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            if let Some(tip) = &tab.tooltip {
                body_resp = body_resp.on_hover_text(tip);
            }
            body_hovered = body_resp.hovered();
            if body_resp.middle_clicked() {
                action = TopBarAction::CloseTab(idx);
            } else if body_resp.clicked() {
                action = TopBarAction::SelectTab(idx);
            }
            body_resp.context_menu(|ui| {
                if tab.has_target {
                    if menu_item(ui, "复制标签", TEXT_PRIMARY, 132.0).clicked() {
                        action = TopBarAction::DuplicateTab(idx);
                        ui.close();
                    }
                    if menu_item(ui, "重新连接", TEXT_PRIMARY, 132.0).clicked() {
                        action = TopBarAction::ReconnectTab(idx);
                        ui.close();
                    }
                }
                if menu_item(ui, "清空缓冲", TEXT_PRIMARY, 132.0).clicked() {
                    action = TopBarAction::ClearTab(idx);
                    ui.close();
                }
                if tab_count > 1 {
                    ui.separator();
                    if idx > 0 && menu_item(ui, "左移标签", TEXT_PRIMARY, 132.0).clicked() {
                        action = TopBarAction::MoveTab(idx, -1);
                        ui.close();
                    }
                    if idx + 1 < tab_count
                        && menu_item(ui, "右移标签", TEXT_PRIMARY, 132.0).clicked()
                    {
                        action = TopBarAction::MoveTab(idx, 1);
                        ui.close();
                    }
                }
                ui.separator();
                if tab_count > 1 && menu_item(ui, "关闭其他标签", TEXT_PRIMARY, 132.0).clicked()
                {
                    action = TopBarAction::CloseOtherTabs(idx);
                    ui.close();
                }
                if menu_item(ui, "关闭标签", COLOR_ERROR, 132.0).clicked() {
                    action = TopBarAction::CloseTab(idx);
                    ui.close();
                }
            });

            let (close_rect, close_resp) =
                ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
            let close_resp = close_resp
                .on_hover_text("关闭标签 (Ctrl+W)")
                .on_hover_cursor(CursorIcon::PointingHand);
            close_hovered = close_resp.hovered();
            if close_hovered {
                ui.painter()
                    .rect_filled(close_rect, CornerRadius::same(3), DANGER_BG);
            }
            let x_color = if close_hovered {
                COLOR_ERROR
            } else if tab.active || body_hovered {
                TEXT_MUTED
            } else {
                Color32::from_rgb(0x46, 0x4D, 0x59)
            };
            paint_cross(ui.painter(), close_rect.center(), x_color);
            if close_resp.clicked() || close_resp.middle_clicked() {
                action = TopBarAction::CloseTab(idx);
            }
        });
    });

    let pill_rect = inner.response.rect;
    let pill_bg = if tab.active {
        BG_HOVER
    } else if body_hovered || close_hovered {
        Color32::from_rgb(0x1E, 0x22, 0x2A)
    } else {
        Color32::TRANSPARENT
    };
    if pill_bg != Color32::TRANSPARENT {
        ui.painter().set(
            bg_idx,
            Shape::rect_filled(pill_rect, CornerRadius::same(5), pill_bg),
        );
    }
    if tab.active {
        let accent = match tab.state {
            SessionState::Error(_) => COLOR_ERROR,
            SessionState::Connecting | SessionState::Reconnecting { .. } => COLOR_CONNECTING,
            _ => COLOR_CYAN,
        };
        let ind_rect = Rect::from_min_max(
            Pos2::new(pill_rect.min.x + 8.0, pill_rect.max.y - 2.0),
            Pos2::new(pill_rect.max.x - 8.0, pill_rect.max.y),
        );
        ui.painter()
            .rect_filled(ind_rect, CornerRadius::same(1), accent);
    }

    action
}

pub fn tab_dot_color(state: &SessionState, has_target: bool) -> Color32 {
    match state {
        SessionState::Connected => COLOR_ONLINE,
        SessionState::Connecting | SessionState::Reconnecting { .. } => COLOR_CONNECTING,
        SessionState::Error(_) => COLOR_ERROR,
        SessionState::Disconnected => {
            if has_target {
                COLOR_ERROR
            } else {
                COLOR_IDLE
            }
        }
    }
}

fn show_history_popup(
    ctx: &egui::Context,
    anchor: Pos2,
    history: &[String],
    open: &mut bool,
) -> Option<String> {
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        *open = false;
        return None;
    }

    let mut selected = None;
    let resp = Area::new(Id::new("takt_history_popup"))
        .order(Order::Foreground)
        .fixed_pos(anchor)
        .show(ctx, |ui| {
            popover_frame(6).show(ui, |ui| {
                ui.set_width(216.0);
                ui.spacing_mut().item_spacing.y = 2.0;

                ui.horizontal(|ui| {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("最近连接")
                            .color(COLOR_IDLE)
                            .size(10.5)
                            .strong(),
                    );
                });
                ui.add_space(2.0);

                for entry in history.iter().take(12) {
                    let (row_rect, row_resp) =
                        ui.allocate_exact_size(Vec2::new(216.0, 26.0), Sense::click());
                    let row_resp = row_resp.on_hover_cursor(CursorIcon::PointingHand);
                    let hovered = row_resp.hovered();
                    if hovered {
                        ui.painter()
                            .rect_filled(row_rect, CornerRadius::same(4), BG_HOVER);
                    }
                    paint_clock(
                        ui.painter(),
                        Pos2::new(row_rect.min.x + 12.0, row_rect.center().y),
                        if hovered { COLOR_CYAN } else { COLOR_IDLE },
                    );
                    ui.painter().text(
                        Pos2::new(row_rect.min.x + 24.0, row_rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        entry,
                        egui::FontId::monospace(12.0),
                        if hovered {
                            TEXT_PRIMARY
                        } else {
                            Color32::from_rgb(0xC9, 0xD1, 0xD9)
                        },
                    );
                    if hovered {
                        paint_arrow_right(
                            ui.painter(),
                            Pos2::new(row_rect.max.x - 12.0, row_rect.center().y),
                            COLOR_CYAN,
                        );
                    }
                    if row_resp.clicked() {
                        selected = Some(entry.clone());
                        *open = false;
                    }
                }
            });
        });

    if selected.is_none()
        && ctx.input(|i| i.pointer.any_pressed())
        && let Some(pos) = ctx.input(|i| i.pointer.interact_pos())
        && !resp.response.rect.contains(pos)
    {
        *open = false;
    }

    selected
}
