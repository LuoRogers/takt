use eframe::egui::{
    self, Align, Area, Button, Color32, CornerRadius, CursorIcon, Frame, Id, Layout, Margin, Order,
    Pos2, Rect, RichText, ScrollArea, Sense, Shape, Stroke, StrokeKind, TextEdit, Vec2,
};

use crate::config::{AppConfig, is_short_code_input, short_code_hint};
use crate::ssh_session::SessionState;
pub use crate::ui::settings_popover::ConfigDraft;
use crate::ui::settings_popover::show_settings_popover;
use crate::ui::terminal::BG_CANVAS;

pub const BG_BAR: Color32 = Color32::from_rgb(0x18, 0x1B, 0x20);
pub const BG_HOVER: Color32 = Color32::from_rgb(0x23, 0x28, 0x30);
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(0xE6, 0xED, 0xF3);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x7D, 0x85, 0x90);
pub const COLOR_ONLINE: Color32 = Color32::from_rgb(0x4E, 0xC9, 0x94);
pub const COLOR_CONNECTING: Color32 = Color32::from_rgb(0xE5, 0xB5, 0x67);
pub const COLOR_ERROR: Color32 = Color32::from_rgb(0xE0, 0x6C, 0x75);
pub const COLOR_CYAN: Color32 = Color32::from_rgb(0x61, 0xAF, 0xEF);
pub const COLOR_IDLE: Color32 = Color32::from_rgb(0x5C, 0x63, 0x70);

const TOP_BAR_HEIGHT: f32 = 34.0;

pub struct TabVisual {
    pub label: String,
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
    ToggleCmdPanel,
    SaveConfig(AppConfig),
}

#[allow(clippy::too_many_arguments)]
pub fn show_top_bar(
    ui: &mut egui::Ui,
    config: &AppConfig,
    target_input: &mut String,
    focus_target_input: &mut bool,
    history: &[String],
    tabs: &[TabVisual],
    cmd_panel_open: bool,
    history_open: &mut bool,
    config_open: &mut bool,
    config_draft: &mut ConfigDraft,
) -> TopBarAction {
    let mut action = TopBarAction::None;
    let mut input_anchor = Pos2::ZERO;
    let mut gear_anchor = Pos2::ZERO;

    let frame = Frame::NONE
        .fill(BG_BAR)
        .inner_margin(Margin::symmetric(10, 4));

    egui::Panel::top("takt_top_bar")
        .exact_size(TOP_BAR_HEIGHT)
        .frame(frame)
        .show_separator_line(false)
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;

                ui.label(
                    RichText::new("Takt")
                        .color(TEXT_PRIMARY)
                        .size(14.0)
                        .strong(),
                );
                ui.add_space(2.0);

                let show_prefix = is_short_code_input(target_input, &config.connection.ip_prefix);

                let input_frame = Frame::NONE
                    .fill(BG_CANVAS)
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::symmetric(8, 3));

                let edit_id = Id::new("takt_target_input");
                let mut prefix_clicked = false;
                let pill_resp = input_frame.show(ui, |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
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
                            .desired_width(if show_prefix { 76.0 } else { 156.0 })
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
                        if !history.is_empty()
                            && chevron_button(ui, *history_open)
                                .on_hover_text("历史连接")
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .clicked()
                        {
                            *history_open = !*history_open;
                            *config_open = false;
                        }
                    });
                });
                input_anchor = pill_resp.response.rect.left_bottom() + Vec2::new(0.0, 4.0);

                ui.add_space(4.0);

                let tabs_max_w = (ui.available_width() - 96.0).max(80.0);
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

                let add_btn = Button::new(RichText::new("+").color(TEXT_MUTED).size(14.0))
                    .fill(Color32::TRANSPARENT)
                    .stroke(Stroke::NONE)
                    .corner_radius(CornerRadius::same(4))
                    .min_size(Vec2::new(24.0, 22.0));
                if ui
                    .add(add_btn)
                    .on_hover_text("新建标签 (Ctrl+T)")
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked()
                {
                    action = TopBarAction::NewTab;
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let gear_fill = if *config_open {
                        BG_HOVER
                    } else {
                        Color32::TRANSPARENT
                    };
                    let gear_btn = Button::new(RichText::new("⚙").color(TEXT_MUTED).size(14.0))
                        .fill(gear_fill)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(4))
                        .min_size(Vec2::new(24.0, 22.0));
                    let gear_resp = ui
                        .add(gear_btn)
                        .on_hover_text("设置")
                        .on_hover_cursor(CursorIcon::PointingHand);
                    gear_anchor = gear_resp.rect.right_bottom() + Vec2::new(-350.0, 6.0);
                    if gear_resp.clicked() {
                        *config_open = !*config_open;
                        *history_open = false;
                        if *config_open {
                            *config_draft = ConfigDraft::from_config(config);
                        }
                    }

                    if drawer_toggle_button(ui, cmd_panel_open)
                        .on_hover_text("切换命令面板")
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        action = TopBarAction::ToggleCmdPanel;
                    }
                });
            });
        });

    if *history_open && !history.is_empty() {
        if let Some(selected) = show_history_popup(ui.ctx(), input_anchor, history, history_open) {
            action = TopBarAction::ConnectHistory(selected);
        }
    } else if history.is_empty() {
        *history_open = false;
    }

    if *config_open
        && let Some(new_cfg) =
            show_settings_popover(ui.ctx(), gear_anchor, config_draft, config_open)
    {
        action = TopBarAction::SaveConfig(new_cfg);
    }

    action
}

fn show_tab_pill(ui: &mut egui::Ui, idx: usize, tab: &TabVisual, tab_count: usize) -> TopBarAction {
    let dot_color = tab_dot_color(&tab.state, tab.has_target);
    let bg_idx = ui.painter().add(Shape::Noop);
    let mut action = TopBarAction::None;
    let mut body_hovered = false;
    let mut close_hovered = false;

    let frame = Frame::NONE
        .fill(Color32::TRANSPARENT)
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(7, 3));

    let inner = frame.show(ui, |ui| {
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;

            let body = ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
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
            let body_resp = ui
                .interact(
                    body.response.rect,
                    Id::new(("takt_tab_body", idx)),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            body_hovered = body_resp.hovered();
            if body_resp.middle_clicked() {
                action = TopBarAction::CloseTab(idx);
            } else if body_resp.clicked() {
                action = TopBarAction::SelectTab(idx);
            }
            body_resp.context_menu(|ui| {
                if tab.has_target {
                    if ctx_menu_item(ui, "复制标签").clicked() {
                        action = TopBarAction::DuplicateTab(idx);
                        ui.close();
                    }
                    if ctx_menu_item(ui, "重新连接").clicked() {
                        action = TopBarAction::ReconnectTab(idx);
                        ui.close();
                    }
                }
                if ctx_menu_item(ui, "清空缓冲").clicked() {
                    action = TopBarAction::ClearTab(idx);
                    ui.close();
                }
                if tab_count > 1 {
                    ui.separator();
                    if idx > 0 && ctx_menu_item(ui, "左移标签").clicked() {
                        action = TopBarAction::MoveTab(idx, -1);
                        ui.close();
                    }
                    if idx + 1 < tab_count && ctx_menu_item(ui, "右移标签").clicked() {
                        action = TopBarAction::MoveTab(idx, 1);
                        ui.close();
                    }
                }
                ui.separator();
                if tab_count > 1 && ctx_menu_item(ui, "关闭其他标签").clicked() {
                    action = TopBarAction::CloseOtherTabs(idx);
                    ui.close();
                }
                if ctx_menu_item(ui, "关闭标签").clicked() {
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
                ui.painter().rect_filled(
                    close_rect,
                    CornerRadius::same(3),
                    Color32::from_rgb(0x32, 0x38, 0x44),
                );
            }
            let x_color = if close_hovered {
                COLOR_ERROR
            } else if tab.active {
                TEXT_MUTED
            } else {
                COLOR_IDLE
            };
            let c = close_rect.center();
            let d = 3.0;
            let stroke = Stroke::new(1.25, x_color);
            ui.painter().line_segment(
                [Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)],
                stroke,
            );
            ui.painter().line_segment(
                [Pos2::new(c.x + d, c.y - d), Pos2::new(c.x - d, c.y + d)],
                stroke,
            );
            if close_resp.clicked() || close_resp.middle_clicked() {
                action = TopBarAction::CloseTab(idx);
            }
        });
    });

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
            Shape::rect_filled(inner.response.rect, CornerRadius::same(4), pill_bg),
        );
    }

    action
}

fn ctx_menu_item(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ui.add(
        Button::new(RichText::new(label).color(TEXT_PRIMARY).size(12.0))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::NONE)
            .min_size(Vec2::new(130.0, 22.0)),
    )
    .on_hover_cursor(CursorIcon::PointingHand)
}

fn tab_dot_color(state: &SessionState, has_target: bool) -> Color32 {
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
            Frame::NONE
                .fill(BG_BAR)
                .corner_radius(CornerRadius::same(4))
                .inner_margin(Margin::same(4))
                .show(ui, |ui| {
                    ui.set_min_width(180.0);
                    for entry in history.iter().take(12) {
                        let btn = Button::new(
                            RichText::new(entry)
                                .color(TEXT_PRIMARY)
                                .monospace()
                                .size(12.5),
                        )
                        .fill(Color32::TRANSPARENT)
                        .stroke(Stroke::NONE)
                        .min_size(Vec2::new(180.0, 22.0));
                        if ui
                            .add(btn)
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .clicked()
                        {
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

fn chevron_button(ui: &mut egui::Ui, active: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(16.0, 18.0), Sense::click());
    if resp.hovered() || active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(3), BG_HOVER);
    }
    let c = rect.center();
    let color = if resp.hovered() || active {
        TEXT_PRIMARY
    } else {
        TEXT_MUTED
    };
    let stroke = Stroke::new(1.3, color);
    ui.painter().line_segment(
        [Pos2::new(c.x - 3.5, c.y - 1.5), Pos2::new(c.x, c.y + 2.0)],
        stroke,
    );
    ui.painter().line_segment(
        [Pos2::new(c.x, c.y + 2.0), Pos2::new(c.x + 3.5, c.y - 1.5)],
        stroke,
    );
    resp
}

fn drawer_toggle_button(ui: &mut egui::Ui, open: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(24.0, 22.0), Sense::click());
    if resp.hovered() || open {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), BG_HOVER);
    }
    let icon = Rect::from_center_size(rect.center(), Vec2::new(13.0, 11.0));
    let color = if resp.hovered() || open {
        TEXT_PRIMARY
    } else {
        TEXT_MUTED
    };
    let stroke = Stroke::new(1.2, color);
    ui.painter()
        .rect_stroke(icon, CornerRadius::same(2), stroke, StrokeKind::Inside);
    let split_x = icon.max.x - 4.0;
    ui.painter().line_segment(
        [
            Pos2::new(split_x, icon.min.y + 1.0),
            Pos2::new(split_x, icon.max.y - 1.0),
        ],
        stroke,
    );
    resp
}
