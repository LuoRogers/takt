use eframe::egui::{
    self, Align, CornerRadius, CursorIcon, Layout, Pos2, Rect, RichText, ScrollArea, Sense, Vec2,
};

use crate::config::{AppConfig, ConnectionConfig};
use crate::connections::SavedConnection;
use crate::ui::icons::{paint_arrow_right, paint_clock, paint_terminal_badge};
use crate::ui::widgets::{ghost_btn, hairline_h, kbd_chip, menu_item};
use crate::ui::window::top_bar::{
    BG_BAR, BG_HOVER, COLOR_CYAN, COLOR_ERROR, COLOR_IDLE, TEXT_MUTED, TEXT_PRIMARY,
};

pub enum WelcomeAction {
    None,
    Connect(String),
    ConnectSaved(usize),
    NewConnection,
    EditConnection(usize),
    DeleteConnection(usize),
    OpenSettings,
}

pub fn show_welcome_view(
    ui: &mut egui::Ui,
    config: &AppConfig,
    history: &[String],
    saved_connections: &[SavedConnection],
) -> WelcomeAction {
    let mut action = WelcomeAction::None;
    let avail = ui.available_size();
    let card_w = 440.0_f32.min((avail.x - 32.0).max(0.0));
    let saved_count = saved_connections.len().min(6);
    let recent_count = history.len().min(if saved_count > 0 { 4 } else { 6 });
    let cols = if saved_count.max(recent_count) > 1 && card_w >= 340.0 {
        2
    } else {
        1
    };
    let saved_rows = saved_count.div_ceil(cols) as f32;
    let recent_rows = recent_count.div_ceil(cols) as f32;
    let est_h = if saved_count == 0 && recent_count == 0 {
        152.0
    } else if saved_count > 0 {
        180.0
            + saved_rows * 44.0
            + if recent_count > 0 {
                24.0 + recent_rows * 40.0
            } else {
                0.0
            }
    } else {
        180.0 + recent_rows * 40.0
    };
    let top_pad = ((avail.y - est_h) * 0.35).max(8.0);

    ScrollArea::vertical()
        .id_salt("takt_welcome_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(top_pad);
                ui.allocate_ui_with_layout(
                    Vec2::new(card_w, 0.0),
                    Layout::top_down(Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 12.0;

                        let (logo_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
                        paint_terminal_badge(ui.painter(), logo_rect.center(), 32.0, TEXT_MUTED);

                        ui.label(
                            RichText::new("Takt")
                                .color(TEXT_PRIMARY)
                                .size(20.0)
                                .strong(),
                        );
                        let profile = format!(
                            "{} @ {}* · {}",
                            config.connection.username,
                            config.connection.ip_prefix,
                            config.connection.default_port
                        );
                        if profile_pill(ui, &profile)
                            .on_hover_text("默认连接设置")
                            .clicked()
                        {
                            action = WelcomeAction::OpenSettings;
                        }
                        if ghost_btn(ui, "+ 新建连接", COLOR_CYAN, [106.0, 28.0])
                            .on_hover_text("新建已保存连接")
                            .clicked()
                        {
                            action = WelcomeAction::NewConnection;
                        }

                        if saved_count > 0 || recent_count > 0 {
                            hairline_h(ui);

                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 8.0;
                                let gap = 8.0;
                                let col_w =
                                    (ui.available_width() - gap * (cols - 1) as f32) / cols as f32;
                                if saved_count > 0 {
                                    ui.label(
                                        RichText::new("已保存连接").color(COLOR_IDLE).size(11.0),
                                    );
                                    for (row_idx, row) in
                                        saved_connections[..saved_count].chunks(cols).enumerate()
                                    {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = gap;
                                            for (col_idx, connection) in row.iter().enumerate() {
                                                let connection_idx = row_idx * cols + col_idx;
                                                let card = saved_connection_card(
                                                    ui,
                                                    connection,
                                                    col_w,
                                                    &config.connection,
                                                );
                                                if card.clicked() {
                                                    action =
                                                        WelcomeAction::ConnectSaved(connection_idx);
                                                }
                                                card.context_menu(|ui| {
                                                    if menu_item(
                                                        ui,
                                                        "编辑连接",
                                                        TEXT_PRIMARY,
                                                        132.0,
                                                    )
                                                    .clicked()
                                                    {
                                                        action = WelcomeAction::EditConnection(
                                                            connection_idx,
                                                        );
                                                        ui.close();
                                                    }
                                                    if menu_item(ui, "删除连接", COLOR_ERROR, 132.0)
                                                        .clicked()
                                                    {
                                                        action = WelcomeAction::DeleteConnection(
                                                            connection_idx,
                                                        );
                                                        ui.close();
                                                    }
                                                });
                                            }
                                        });
                                    }
                                }
                                if recent_count > 0 {
                                    if saved_count > 0 {
                                        ui.add_space(2.0);
                                    }
                                    ui.label(
                                        RichText::new("最近连接").color(COLOR_IDLE).size(11.0),
                                    );
                                    for row in history[..recent_count].chunks(cols) {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = gap;
                                            for entry in row {
                                                if recent_host_card(ui, entry, col_w).clicked() {
                                                    action = WelcomeAction::Connect(entry.clone());
                                                }
                                            }
                                        });
                                    }
                                }
                            });
                        }

                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(12.0, 6.0);
                            kbd_chip(ui, "Ctrl+Shift+L", "连接");
                            kbd_chip(ui, "Ctrl+K", "命令");
                            kbd_chip(ui, "Alt+G", "网格");
                            kbd_chip(ui, "Ctrl+,", "设置");
                        });
                    },
                );
                ui.add_space(12.0);
            });
        });

    action
}

fn profile_pill(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let font_id = egui::FontId::monospace(11.5);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), font_id.clone(), TEXT_MUTED);
    let size = Vec2::new((galley.size().x + 22.0).min(ui.available_width()), 26.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hovered = resp.hovered();

    let (bg, fg) = if hovered {
        (BG_HOVER, TEXT_PRIMARY)
    } else {
        (BG_BAR, TEXT_MUTED)
    };
    ui.painter().rect_filled(rect, CornerRadius::same(4), bg);
    let mut text_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(Vec2::new(11.0, 0.0)))
            .layout(Layout::left_to_right(Align::Center)),
    );
    text_ui.add(egui::Label::new(RichText::new(text).font(font_id).color(fg)).truncate());
    resp.on_hover_text(text)
}

fn recent_host_card(ui: &mut egui::Ui, host: &str, width: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 34.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hovered = resp.hovered();

    let bg = if hovered { BG_HOVER } else { BG_BAR };
    ui.painter().rect_filled(rect, CornerRadius::same(6), bg);

    paint_clock(
        ui.painter(),
        Pos2::new(rect.min.x + 16.0, rect.center().y),
        if hovered { COLOR_CYAN } else { COLOR_IDLE },
    );

    let text_rect = Rect::from_min_max(
        Pos2::new(rect.min.x + 30.0, rect.min.y),
        Pos2::new(rect.max.x - 26.0, rect.max.y),
    );
    let mut text_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(text_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    text_ui.add(
        egui::Label::new(
            RichText::new(host)
                .color(TEXT_PRIMARY)
                .monospace()
                .size(12.5),
        )
        .truncate(),
    );

    if hovered {
        paint_arrow_right(
            ui.painter(),
            Pos2::new(rect.max.x - 14.0, rect.center().y),
            COLOR_CYAN,
        );
    }

    resp.on_hover_text(host)
}

fn saved_connection_card(
    ui: &mut egui::Ui,
    connection: &SavedConnection,
    width: f32,
    defaults: &ConnectionConfig,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 38.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hovered = resp.hovered();

    let bg = if hovered { BG_HOVER } else { BG_BAR };
    ui.painter().rect_filled(rect, CornerRadius::same(6), bg);
    paint_terminal_badge(
        ui.painter(),
        Pos2::new(rect.min.x + 16.0, rect.center().y),
        14.0,
        if hovered { COLOR_CYAN } else { COLOR_IDLE },
    );
    let text_rect = Rect::from_min_max(
        Pos2::new(rect.min.x + 32.0, rect.min.y + 3.0),
        Pos2::new(rect.max.x - 24.0, rect.max.y - 3.0),
    );
    let port = connection.port.unwrap_or(defaults.default_port);
    let user = connection
        .username
        .as_deref()
        .map(str::trim)
        .filter(|user| !user.is_empty())
        .unwrap_or(defaults.username.trim());
    let detail = format!("{}:{} · {}", connection.host, port, user);
    let name = connection.name.trim();
    let title = if name.is_empty() {
        connection.host.as_str()
    } else {
        name
    };
    let mut text_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(text_rect)
            .layout(Layout::top_down(Align::LEFT)),
    );
    text_ui.spacing_mut().item_spacing.y = 0.0;
    text_ui.add(
        egui::Label::new(
            RichText::new(title)
                .color(TEXT_PRIMARY)
                .monospace()
                .size(12.5)
                .strong(),
        )
        .truncate(),
    );
    text_ui.add(
        egui::Label::new(
            RichText::new(detail.clone())
                .color(TEXT_MUTED)
                .monospace()
                .size(10.5),
        )
        .truncate(),
    );
    if hovered {
        paint_arrow_right(
            ui.painter(),
            Pos2::new(rect.max.x - 14.0, rect.center().y),
            COLOR_CYAN,
        );
    }
    let tip = if name.is_empty() {
        detail
    } else {
        format!("{name} · {detail}")
    };
    resp.on_hover_text(tip)
}
