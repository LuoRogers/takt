use eframe::egui::{
    self, Align, Area, Color32, CornerRadius, CursorIcon, Frame, Id, Layout, Margin, Order, Pos2,
    Rect, RichText, ScrollArea, Sense, Shape, Stroke, TextEdit, Vec2,
};

use super::frame::{handle_titlebar_drag, is_window_maximized, show_window_controls_rtl};
use crate::config::{AppConfig, ConnectionConfig, is_short_code_input, short_code_hint};
use crate::connections::{SavedConnection, filter_saved_connections};
use crate::ssh::session::SessionState;
use crate::ui::icons::{
    icon_btn, paint_arrow_right, paint_chevron_down, paint_chevron_left, paint_chevron_right,
    paint_chevron_up, paint_clock, paint_cross, paint_dots_h, paint_grid, paint_plus,
    paint_sidebar, paint_sliders, paint_terminal_badge,
};
use crate::ui::terminal::BG_CANVAS;
use crate::ui::widgets::{
    BORDER_SUBTLE, DANGER_BG, hairline_h, hairline_v, input_frame, menu_item, popover_frame,
    pulse_alpha,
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
    pub lua_waiting: bool,
    pub lua_failed: bool,
}

pub enum TopBarAction {
    None,
    ConnectInput,
    ConnectHistory(String),
    ConnectSaved(usize),
    NewSavedConnection,
    EditSavedConnection(usize),
    DeleteSavedConnection(usize),
    SaveAddressAsConnection,
    SelectTab(usize),
    CloseTab(usize),
    CloseOtherTabs(usize),
    DuplicateTab(usize),
    ReconnectTab(usize),
    ClearTab(usize),
    SaveTabConnection(usize),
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
    saved_connections: &[SavedConnection],
    tabs: &[TabVisual],
    grid_mode: bool,
    grid_page: Option<(usize, usize)>,
    cmd_panel_open: bool,
    config_open: bool,
    history_open: &mut bool,
    history_selected: &mut Option<usize>,
    scroll_active_tab: bool,
) -> TopBarAction {
    let mut action = TopBarAction::None;
    let mut input_rect = Rect::NOTHING;
    let mut scroll_history_selection = false;
    let mut history_navigation = 0;
    let is_maximized = is_window_maximized(ui.ctx());
    let edit_id = Id::new("takt_target_input");
    let input_focused = ui.ctx().memory(|m| m.has_focus(edit_id));
    if !*history_open {
        *history_selected = None;
    }
    if input_focused || *focus_target_input || *history_open {
        let (up, down, escape) = ui.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
            )
        });
        if escape {
            *history_open = false;
            *history_selected = None;
            *focus_target_input = true;
        } else if up || down {
            let total = filter_saved_connections(saved_connections, target_input).len()
                + filtered_history(history, target_input).len();
            if total > 0 {
                history_navigation = if down { 1 } else { -1 };
            }
        }
    }
    let frame = Frame::NONE
        .fill(BG_BAR)
        .inner_margin(Margin::symmetric(8, 5));

    let bar_resp = egui::Panel::top("takt_top_bar")
        .exact_size(TOP_BAR_HEIGHT)
        .frame(frame)
        .show_separator_line(false)
        .show(ui, |ui| {
            let (_, controls_action) = egui::Sides::new()
                .height(28.0)
                .spacing(6.0)
                .shrink_left()
                .show(
                    ui,
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let show_brand_label = ui.available_width() >= 550.0;
                        let brand = ui.horizontal_centered(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let (logo_rect, _) =
                                ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                            paint_terminal_badge(
                                ui.painter(),
                                logo_rect.center(),
                                20.0,
                                COLOR_CYAN,
                            );
                            if show_brand_label {
                                ui.label(
                                    RichText::new("Takt")
                                        .color(TEXT_PRIMARY)
                                        .size(13.5)
                                        .strong(),
                                );
                            }
                        });
                        handle_titlebar_drag(ui, brand.response.rect, "brand", is_maximized);
                        let address_width = (ui.available_width() * 0.40).clamp(148.0, 242.0);
                        let show_prefix = address_width >= 190.0
                            && is_short_code_input(target_input, &config.connection.ip_prefix);
                        let prefix_width = if show_prefix {
                            ui.fonts_mut(|f| {
                                f.layout_no_wrap(
                                    config.connection.ip_prefix.clone(),
                                    egui::FontId::monospace(12.5),
                                    TEXT_MUTED,
                                )
                                .size()
                                .x
                            })
                            .min(address_width - 104.0)
                        } else {
                            0.0
                        };
                        let mut prefix_clicked = false;

                        let pill_resp = input_frame(
                            BG_CANVAS,
                            input_focused,
                            5,
                            Margin::symmetric(8, 3),
                        )
                        .show(ui, |ui| {
                            ui.horizontal_centered(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                if show_prefix {
                                    let prefix_resp = ui
                                        .add_sized(
                                            Vec2::new(prefix_width, 18.0),
                                            egui::Label::new(
                                                RichText::new(&config.connection.ip_prefix)
                                                    .color(TEXT_MUTED)
                                                    .monospace()
                                                    .size(12.5),
                                            )
                                            .truncate()
                                            .halign(Align::Min)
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
                                    .desired_width(
                                        (address_width
                                            - 16.0
                                            - if show_prefix { prefix_width + 2.0 } else { 0.0 }
                                            - 40.0)
                                            .max(36.0),
                                    )
                                    .min_size(Vec2::ZERO)
                                    .hint_text(
                                        RichText::new(if show_prefix {
                                            short_code_hint(&config.connection.ip_prefix)
                                        } else {
                                            "地址 / 短码"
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
                                if resp.changed() {
                                    let saved_matches =
                                        filter_saved_connections(saved_connections, target_input);
                                    *history_selected = (!target_input.trim().is_empty()
                                        && !saved_matches.is_empty())
                                    .then_some(0);
                                    *history_open =
                                        !saved_connections.is_empty() || !history.is_empty();
                                }
                                if history_navigation != 0 {
                                    let saved_matches =
                                        filter_saved_connections(saved_connections, target_input);
                                    let recent_matches = filtered_history(history, target_input);
                                    let total = saved_matches.len() + recent_matches.len();
                                    if total > 0 {
                                        *history_selected = Some(match *history_selected {
                                            Some(index) if history_navigation > 0 => {
                                                (index + 1).min(total - 1)
                                            }
                                            Some(index) => index.min(total - 1).saturating_sub(1),
                                            None if history_navigation > 0 => 0,
                                            None => total - 1,
                                        });
                                        *history_open = true;
                                        resp.request_focus();
                                        scroll_history_selection = true;
                                    }
                                }
                                if resp.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                {
                                    ui.input_mut(|i| {
                                        i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
                                    });
                                    let saved_matches =
                                        filter_saved_connections(saved_connections, target_input);
                                    let recent_matches = filtered_history(history, target_input);
                                    if let Some(chosen) = selected_suggestion_action(
                                        &saved_matches,
                                        &recent_matches,
                                        *history_selected,
                                    ) {
                                        action = chosen;
                                    } else if !target_input.trim().is_empty() {
                                        action = TopBarAction::ConnectInput;
                                    }
                                    *history_open = false;
                                    *history_selected = None;
                                }
                                if ui
                                    .add_enabled_ui(!target_input.trim().is_empty(), |ui| {
                                        icon_btn(
                                            ui,
                                            Vec2::new(18.0, 18.0),
                                            false,
                                            COLOR_CYAN,
                                            COLOR_CYAN,
                                            paint_arrow_right,
                                        )
                                    })
                                    .inner
                                    .on_hover_text("连接 (Enter)")
                                    .clicked()
                                {
                                    let saved_matches =
                                        filter_saved_connections(saved_connections, target_input);
                                    let recent_matches = filtered_history(history, target_input);
                                    let chosen = selected_suggestion_action(
                                        &saved_matches,
                                        &recent_matches,
                                        *history_selected,
                                    );
                                    *history_open = false;
                                    *history_selected = None;
                                    action = chosen.unwrap_or(TopBarAction::ConnectInput);
                                }
                                if icon_btn(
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
                                .on_hover_text("连接列表")
                                .clicked()
                                {
                                    *history_open = !*history_open;
                                    *history_selected = None;
                                    resp.request_focus();
                                }
                            });
                        });
                        input_rect = pill_resp.response.rect;

                        ui.add_space(2.0);
                        hairline_v(ui, 16.0);

                        let tabs_max_w = (ui.available_width() - 32.0).max(0.0);
                        let tab_count = tabs.len();
                        let tab_scroll = ScrollArea::horizontal()
                            .id_salt("takt_tab_scroll")
                            .max_width(tabs_max_w)
                            .min_scrolled_width(0.0)
                            .auto_shrink([false, true])
                            .scroll_bar_visibility(
                                egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                            )
                            .show(ui, |ui| {
                                ui.horizontal_centered(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    for (idx, tab) in tabs.iter().enumerate() {
                                        let tab_action = show_tab_pill(
                                            ui,
                                            idx,
                                            tab,
                                            tab_count,
                                            scroll_active_tab,
                                        );
                                        if !matches!(tab_action, TopBarAction::None) {
                                            action = tab_action;
                                        }
                                    }
                                });
                            });
                        let drag_rect = Rect::from_min_max(
                            Pos2::new(
                                (tab_scroll.inner_rect.min.x + tab_scroll.content_size.x)
                                    .min(tab_scroll.inner_rect.max.x),
                                tab_scroll.inner_rect.min.y,
                            ),
                            tab_scroll.inner_rect.max,
                        );
                        handle_titlebar_drag(ui, drag_rect, "spacer", is_maximized);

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
                    },
                    |ui| {
                        show_bar_controls(
                            ui,
                            is_maximized,
                            grid_mode,
                            grid_page,
                            cmd_panel_open,
                            config_open,
                        )
                    },
                );
            if !matches!(controls_action, TopBarAction::None) {
                *history_open = false;
                *history_selected = None;
                action = controls_action;
            }
        });

    let bottom_y = bar_resp.response.rect.max.y;
    ui.painter().line_segment(
        [
            Pos2::new(bar_resp.response.rect.min.x, bottom_y),
            Pos2::new(bar_resp.response.rect.max.x, bottom_y),
        ],
        Stroke::new(1.0, BORDER_SUBTLE),
    );

    if *history_open {
        if let Some(chosen) = show_suggestions_popup(
            ui.ctx(),
            input_rect,
            saved_connections,
            history,
            target_input,
            &config.connection,
            history_open,
            *history_selected,
            scroll_history_selection,
        ) {
            action = chosen;
            *history_selected = None;
        }
    } else if saved_connections.is_empty() {
        *history_open = false;
        *history_selected = None;
    }

    action
}

fn show_bar_controls(
    ui: &mut egui::Ui,
    is_maximized: bool,
    grid_mode: bool,
    grid_page: Option<(usize, usize)>,
    cmd_panel_open: bool,
    config_open: bool,
) -> TopBarAction {
    let mut action = TopBarAction::None;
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
    .on_hover_text("命令面板 (Ctrl+K)")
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
    action
}

fn show_tab_pill(
    ui: &mut egui::Ui,
    idx: usize,
    tab: &TabVisual,
    tab_count: usize,
    scroll_active_tab: bool,
) -> TopBarAction {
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
                let label_width = ui
                    .fonts_mut(|f| {
                        f.layout_no_wrap(
                            tab.label.clone(),
                            egui::FontId::monospace(12.5),
                            text_color,
                        )
                        .size()
                        .x
                    })
                    .min(136.0);
                ui.add_sized(
                    Vec2::new(label_width, 18.0),
                    egui::Label::new(
                        RichText::new(&tab.label)
                            .color(text_color)
                            .monospace()
                            .size(12.5),
                    )
                    .truncate()
                    .halign(Align::Min),
                );
            });
            let mut body_resp = ui
                .interact(
                    body.response.rect,
                    Id::new(("takt_tab_body", idx)),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            body_resp = body_resp.on_hover_text(tab.tooltip.as_ref().unwrap_or(&tab.label));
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
                    if menu_item(ui, "保存连接", TEXT_PRIMARY, 132.0).clicked() {
                        action = TopBarAction::SaveTabConnection(idx);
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

            if !tab.active && (tab.lua_waiting || tab.lua_failed) {
                let (marker_rect, marker_resp) =
                    ui.allocate_exact_size(Vec2::new(8.0, 16.0), Sense::hover());
                let (color, text) = if tab.lua_waiting {
                    (COLOR_CONNECTING, "脚本等待确认")
                } else {
                    (COLOR_ERROR, "脚本执行失败")
                };
                ui.painter().circle_filled(marker_rect.center(), 2.5, color);
                marker_resp.on_hover_text(text);
            }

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
    if tab.active && scroll_active_tab {
        inner.response.scroll_to_me(Some(Align::Center));
    }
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

fn filtered_history<'a>(history: &'a [String], input: &str) -> Vec<&'a String> {
    let query = input.trim().to_lowercase();
    history
        .iter()
        .filter(|entry| query.is_empty() || entry.to_lowercase().contains(&query))
        .collect()
}

fn selected_suggestion_action(
    saved: &[(usize, &SavedConnection)],
    recent: &[&String],
    selected: Option<usize>,
) -> Option<TopBarAction> {
    let index = selected?;
    if let Some((orig_idx, _)) = saved.get(index) {
        return Some(TopBarAction::ConnectSaved(*orig_idx));
    }
    recent
        .get(index.saturating_sub(saved.len()))
        .map(|entry| TopBarAction::ConnectHistory((**entry).clone()))
}

#[allow(clippy::too_many_arguments)]
fn show_suggestions_popup(
    ctx: &egui::Context,
    input_rect: Rect,
    saved_connections: &[SavedConnection],
    history: &[String],
    query: &str,
    defaults: &ConnectionConfig,
    open: &mut bool,
    keyboard_selected: Option<usize>,
    scroll_selection: bool,
) -> Option<TopBarAction> {
    let anchor = input_rect.left_bottom() + Vec2::new(0.0, 5.0);
    let max_width = (ctx.content_rect().max.x - anchor.x - 8.0).max(180.0);
    let width = input_rect.width().max(300.0).min(max_width);
    let max_height = (ctx.content_rect().max.y - anchor.y - 56.0).clamp(64.0, 330.0);
    let saved_matches = filter_saved_connections(saved_connections, query);
    let recent_matches = filtered_history(history, query);
    let mut action: Option<TopBarAction> = None;
    let resp = Area::new(Id::new("takt_suggestions_popup"))
        .order(Order::Foreground)
        .fixed_pos(anchor)
        .show(ctx, |ui| {
            popover_frame(6).show(ui, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 2.0;

                ui.horizontal(|ui| {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("已保存连接")
                            .color(COLOR_IDLE)
                            .size(10.5)
                            .strong(),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_btn(
                            ui,
                            Vec2::splat(18.0),
                            false,
                            TEXT_MUTED,
                            COLOR_CYAN,
                            paint_plus,
                        )
                        .on_hover_text("新建连接")
                        .clicked()
                        {
                            action = Some(TopBarAction::NewSavedConnection);
                        }
                    });
                });
                ui.add_space(2.0);

                ScrollArea::vertical()
                    .id_salt("takt_address_suggestions_scroll")
                    .max_height(max_height)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        let mut combined_index = 0usize;
                        if saved_matches.is_empty()
                            && recent_matches.is_empty()
                            && !query.trim().is_empty()
                        {
                            ui.add_space(4.0);
                            ui.label(RichText::new("无匹配连接").color(TEXT_MUTED).size(12.0));
                        }
                        for (orig_idx, connection) in &saved_matches {
                            let index = combined_index;
                            combined_index += 1;
                            let (row_rect, row_resp) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 40.0),
                                Sense::click(),
                            );
                            let row_resp = row_resp.on_hover_cursor(CursorIcon::PointingHand);
                            let edit_rect = Rect::from_min_max(
                                Pos2::new(row_rect.max.x - 26.0, row_rect.min.y + 8.0),
                                Pos2::new(row_rect.max.x - 6.0, row_rect.max.y - 8.0),
                            );
                            let edit_resp = ui
                                .interact(
                                    edit_rect,
                                    Id::new(("takt_saved_connection_edit", *orig_idx)),
                                    Sense::click(),
                                )
                                .on_hover_text("编辑连接")
                                .on_hover_cursor(CursorIcon::PointingHand);
                            let keyboard_highlight = keyboard_selected == Some(index);
                            let highlighted =
                                row_resp.hovered() || edit_resp.hovered() || keyboard_highlight;
                            if highlighted {
                                ui.painter()
                                    .rect_filled(row_rect, CornerRadius::same(4), BG_HOVER);
                            }
                            let text_rect = Rect::from_min_max(
                                Pos2::new(row_rect.min.x + 10.0, row_rect.min.y + 4.0),
                                Pos2::new(row_rect.max.x - 30.0, row_rect.max.y - 4.0),
                            );
                            let port = connection.port.unwrap_or(defaults.default_port);
                            let user = connection
                                .username
                                .as_deref()
                                .map(str::trim)
                                .filter(|user| !user.is_empty())
                                .unwrap_or(defaults.username.trim());
                            let detail = format!("{}:{} · {}", connection.host, port, user);
                            let mut text_ui = ui.new_child(
                                egui::UiBuilder::new()
                                    .max_rect(text_rect)
                                    .layout(Layout::top_down(Align::LEFT)),
                            );
                            text_ui.spacing_mut().item_spacing.y = 0.0;
                            text_ui.add(
                                egui::Label::new(
                                    RichText::new(connection.name.trim())
                                        .color(if highlighted {
                                            TEXT_PRIMARY
                                        } else {
                                            Color32::from_rgb(0xD6, 0xDD, 0xE6)
                                        })
                                        .monospace()
                                        .size(12.5)
                                        .strong(),
                                )
                                .truncate(),
                            );
                            text_ui.add(
                                egui::Label::new(
                                    RichText::new(detail)
                                        .color(TEXT_MUTED)
                                        .monospace()
                                        .size(10.5),
                                )
                                .truncate(),
                            );
                            paint_dots_h(
                                ui.painter(),
                                edit_rect.center(),
                                if edit_resp.hovered() {
                                    COLOR_CYAN
                                } else if highlighted {
                                    TEXT_PRIMARY
                                } else {
                                    TEXT_MUTED
                                },
                            );
                            let row_resp = row_resp.on_hover_text(format!(
                                "{} · {}:{}",
                                connection.name.trim(),
                                connection.host,
                                port
                            ));
                            row_resp.context_menu(|ui| {
                                if menu_item(ui, "编辑连接", TEXT_PRIMARY, 132.0).clicked() {
                                    action = Some(TopBarAction::EditSavedConnection(*orig_idx));
                                    ui.close();
                                }
                                if menu_item(ui, "删除连接", COLOR_ERROR, 132.0).clicked() {
                                    action = Some(TopBarAction::DeleteSavedConnection(*orig_idx));
                                    ui.close();
                                }
                            });
                            if scroll_selection && keyboard_highlight {
                                row_resp.scroll_to_me(None);
                            }
                            if edit_resp.clicked() {
                                action = Some(TopBarAction::EditSavedConnection(*orig_idx));
                            } else if row_resp.clicked() {
                                action = Some(TopBarAction::ConnectSaved(*orig_idx));
                            }
                        }

                        if !recent_matches.is_empty() {
                            if !saved_matches.is_empty() {
                                ui.add_space(2.0);
                            }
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
                        }
                        for entry in &recent_matches {
                            let index = combined_index;
                            combined_index += 1;
                            let (row_rect, row_resp) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 26.0),
                                Sense::click(),
                            );
                            let row_resp = row_resp.on_hover_cursor(CursorIcon::PointingHand);
                            let hovered = row_resp.hovered();
                            let highlighted = hovered || keyboard_selected == Some(index);
                            if highlighted {
                                ui.painter()
                                    .rect_filled(row_rect, CornerRadius::same(4), BG_HOVER);
                            }
                            paint_clock(
                                ui.painter(),
                                Pos2::new(row_rect.min.x + 12.0, row_rect.center().y),
                                if highlighted { COLOR_CYAN } else { COLOR_IDLE },
                            );
                            ui.put(
                                Rect::from_min_max(
                                    Pos2::new(row_rect.min.x + 24.0, row_rect.min.y),
                                    Pos2::new(row_rect.max.x - 24.0, row_rect.max.y),
                                ),
                                egui::Label::new(
                                    RichText::new(entry.as_str()).monospace().size(12.0).color(
                                        if highlighted {
                                            TEXT_PRIMARY
                                        } else {
                                            Color32::from_rgb(0xC9, 0xD1, 0xD9)
                                        },
                                    ),
                                )
                                .truncate()
                                .halign(Align::Min),
                            )
                            .on_hover_text(entry.as_str());
                            if highlighted {
                                paint_arrow_right(
                                    ui.painter(),
                                    Pos2::new(row_rect.max.x - 12.0, row_rect.center().y),
                                    COLOR_CYAN,
                                );
                            }
                            if scroll_selection && keyboard_selected == Some(index) {
                                row_resp.scroll_to_me(None);
                            }
                            if row_resp.clicked() {
                                action = Some(TopBarAction::ConnectHistory((**entry).clone()));
                            }
                        }
                    });

                if !query.trim().is_empty() {
                    hairline_h(ui);
                    ui.add_space(2.0);
                    if menu_item(ui, "保存当前地址为连接", COLOR_CYAN, width - 12.0).clicked()
                    {
                        action = Some(TopBarAction::SaveAddressAsConnection);
                    }
                }
            });
        });

    if action.is_some() {
        *open = false;
    } else if ctx.input(|i| i.pointer.any_pressed())
        && let Some(pos) = ctx.input(|i| i.pointer.interact_pos())
        && !resp.response.rect.contains(pos)
        && !input_rect.contains(pos)
    {
        *open = false;
    }

    action
}
