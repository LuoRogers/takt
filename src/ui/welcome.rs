use eframe::egui::{
    self, Align, Color32, CornerRadius, CursorIcon, Layout, Pos2, Rect, RichText, Sense, Stroke,
    StrokeKind, Vec2,
};

use crate::config::AppConfig;
use crate::ui::icons::{paint_arrow_right, paint_clock, paint_terminal_badge};
use crate::ui::top_bar::{BG_BAR, BG_HOVER, COLOR_CYAN, COLOR_IDLE, TEXT_MUTED, TEXT_PRIMARY};
use crate::ui::widgets::{BORDER_FOCUS, BORDER_INPUT, BORDER_SUBTLE, hairline_h, kbd_chip};

pub enum WelcomeAction {
    None,
    Connect(String),
    OpenSettings,
}

pub fn show_welcome_view(
    ui: &mut egui::Ui,
    config: &AppConfig,
    history: &[String],
) -> WelcomeAction {
    let mut action = WelcomeAction::None;
    let avail = ui.available_size();
    let card_w = 460.0_f32.min((avail.x - 40.0).max(280.0));
    let recent_count = history.len().min(6);
    let recent_rows = recent_count.div_ceil(2) as f32;
    let est_h = if recent_count == 0 {
        168.0
    } else {
        180.0 + recent_rows * 40.0 + 36.0
    };
    let top_pad = ((avail.y - est_h) * 0.42).max(32.0);

    ui.vertical_centered(|ui| {
        ui.add_space(top_pad);
        ui.allocate_ui(Vec2::new(card_w, est_h + 40.0), |ui| {
            ui.vertical_centered(|ui| {
                ui.spacing_mut().item_spacing.y = 14.0;

                // Centered minimalist brand mark
                let (logo_rect, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
                paint_terminal_badge(ui.painter(), logo_rect.center(), 44.0, COLOR_CYAN);

                ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    ui.label(
                        RichText::new("Takt")
                            .color(TEXT_PRIMARY)
                            .size(22.0)
                            .strong(),
                    );

                    // Clickable active profile pill (symmetric dynamic width, opens settings)
                    let profile = format!(
                        "{} @ {}* :{}",
                        config.connection.username,
                        config.connection.ip_prefix,
                        config.connection.default_port
                    );
                    if profile_pill(ui, &profile)
                        .on_hover_text("点击修改默认连接与传输配置")
                        .clicked()
                    {
                        action = WelcomeAction::OpenSettings;
                    }
                });

                // Recent connections section
                if recent_count > 0 {
                    ui.add_space(4.0);
                    hairline_h(ui);
                    ui.add_space(2.0);

                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 8.0;
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("最近连接")
                                    .color(COLOR_IDLE)
                                    .size(11.0)
                                    .strong(),
                            );
                        });

                        let gap = 8.0;
                        let cols = if recent_count == 1 { 1 } else { 2 };
                        let col_w = if cols == 1 {
                            ui.available_width()
                        } else {
                            ((ui.available_width() - gap) * 0.5).max(120.0)
                        };
                        let items: Vec<&String> = history.iter().take(6).collect();
                        for pair in items.chunks(cols) {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = gap;
                                for entry in pair {
                                    if recent_host_card(ui, entry, col_w).clicked() {
                                        action = WelcomeAction::Connect((*entry).clone());
                                    }
                                }
                            });
                        }
                    });
                }

                // Minimalist keyboard shortcuts footer
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(14.0, 6.0);
                    kbd_chip(ui, "Ctrl+Shift+L", "地址栏");
                    kbd_chip(ui, "Ctrl+K", "命令");
                    kbd_chip(ui, "Ctrl+Shift+F", "搜索");
                    kbd_chip(ui, "Ctrl+T", "新标签");
                    kbd_chip(ui, "F11", "极简");
                });
            });
        });
    });

    action
}

fn profile_pill(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let font_id = egui::FontId::monospace(11.5);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), font_id.clone(), TEXT_MUTED);
    let size = Vec2::new(galley.size().x + 22.0, 24.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hovered = resp.hovered();

    let (bg, border, fg) = if hovered {
        (BG_HOVER, BORDER_FOCUS, TEXT_PRIMARY)
    } else {
        (BG_BAR, BORDER_INPUT, TEXT_MUTED)
    };
    ui.painter().rect_filled(rect, CornerRadius::same(12), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(12),
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        font_id,
        fg,
    );
    resp
}

fn recent_host_card(ui: &mut egui::Ui, host: &str, width: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 34.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hovered = resp.hovered();

    let (bg, border) = if hovered {
        (BG_HOVER, BORDER_FOCUS)
    } else {
        (BG_BAR, BORDER_SUBTLE)
    };
    ui.painter().rect_filled(rect, CornerRadius::same(6), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );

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
                .color(if hovered {
                    TEXT_PRIMARY
                } else {
                    Color32::from_rgb(0xC9, 0xD1, 0xD9)
                })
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

    resp
}
