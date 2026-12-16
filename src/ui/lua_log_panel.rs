use eframe::egui::{
    self, Align, Button, Color32, CornerRadius, CursorIcon, Frame, Layout, Margin, Pos2, RichText,
    ScrollArea, Stroke, Vec2,
};

use crate::lua_runner::{LuaLogEntry, LuaLogLevel, LuaUiState};
use crate::ui::icons::{icon_btn, paint_cross, paint_stop_square};
use crate::ui::term_codec::BG_CANVAS;
use crate::ui::top_bar::{
    BG_BAR, BG_HOVER, COLOR_CONNECTING, COLOR_CYAN, COLOR_ERROR, COLOR_IDLE, COLOR_ONLINE,
    TEXT_MUTED, TEXT_PRIMARY,
};
use crate::ui::widgets::{BORDER_SUBTLE, DANGER_BG, ghost_btn, hairline_h, pulse_alpha};

pub enum LuaLogAction {
    None,
    Stop,
    ConfirmYes,
    ConfirmNo,
    CopyAll,
    Clear,
    Close,
}

pub fn show_lua_log_panel(
    ui: &mut egui::Ui,
    script_name: Option<&str>,
    lua_state: Option<&LuaUiState>,
    last_failed: bool,
    pending_confirm: Option<&str>,
    entries: &[LuaLogEntry],
) -> LuaLogAction {
    let mut action = LuaLogAction::None;
    let running = lua_state.is_some();
    let title = lua_state
        .map(|s| s.script_name.as_str())
        .or(script_name)
        .unwrap_or("脚本日志");

    let frame = Frame::NONE.fill(BG_CANVAS).inner_margin(Margin::ZERO);
    let panel_resp = egui::Panel::bottom("takt_lua_log_panel")
        .resizable(true)
        .default_size(144.0)
        .min_size(84.0)
        .max_size(360.0)
        .frame(frame)
        .show_separator_line(false)
        .show(ui, |ui| {
            // Header bar (26px)
            let (hdr_rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), egui::Sense::hover());
            ui.painter().rect_filled(hdr_rect, 0.0, BG_BAR);
            ui.painter().line_segment(
                [
                    Pos2::new(hdr_rect.min.x, hdr_rect.max.y),
                    Pos2::new(hdr_rect.max.x, hdr_rect.max.y),
                ],
                Stroke::new(1.0, BORDER_SUBTLE),
            );

            let mut hdr_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(hdr_rect.shrink2(Vec2::new(10.0, 0.0)))
                    .layout(Layout::left_to_right(Align::Center)),
            );
            egui::Sides::new().shrink_left().spacing(10.0).show(
                &mut hdr_ui,
                |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 7.0;
                        let dot_color = if running {
                            let a = (pulse_alpha(ui.ctx(), 1.5) * 255.0) as u8;
                            Color32::from_rgba_unmultiplied(
                                COLOR_CYAN.r(),
                                COLOR_CYAN.g(),
                                COLOR_CYAN.b(),
                                a,
                            )
                        } else if last_failed {
                            COLOR_ERROR
                        } else {
                            COLOR_ONLINE
                        };
                        let (dot_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(7.0), egui::Sense::hover());
                        ui.painter()
                            .circle_filled(dot_rect.center(), 3.2, dot_color);

                        ui.label(
                            RichText::new(format!("Lua · {title}"))
                                .color(if running { COLOR_CYAN } else { TEXT_PRIMARY })
                                .size(11.5)
                                .strong(),
                        );
                        ui.label(
                            RichText::new(format!("{} 条", entries.len()))
                                .color(COLOR_IDLE)
                                .monospace()
                                .size(11.0),
                        );
                    });
                },
                |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if running {
                            let stop_btn = Button::new(
                                RichText::new("停止").color(COLOR_ERROR).size(11.0).strong(),
                            )
                            .fill(DANGER_BG)
                            .stroke(Stroke::new(
                                1.0,
                                Color32::from_rgba_unmultiplied(0xE0, 0x6C, 0x75, 95),
                            ))
                            .corner_radius(CornerRadius::same(4));
                            let resp = ui
                                .add_sized(Vec2::new(50.0, 20.0), stop_btn)
                                .on_hover_text("立即停止脚本")
                                .on_hover_cursor(CursorIcon::PointingHand);
                            paint_stop_square(
                                ui.painter(),
                                Pos2::new(resp.rect.min.x + 8.0, resp.rect.center().y),
                                COLOR_ERROR,
                            );
                            if resp.clicked() {
                                action = LuaLogAction::Stop;
                            }
                        }

                        if !entries.is_empty()
                            && ghost_btn(ui, "复制", TEXT_MUTED, [38.0, 20.0])
                                .on_hover_text("复制全部 Lua 日志")
                                .clicked()
                        {
                            action = LuaLogAction::CopyAll;
                        }
                        if !entries.is_empty()
                            && ghost_btn(ui, "清空", TEXT_MUTED, [38.0, 20.0])
                                .on_hover_text("清空日志")
                                .clicked()
                        {
                            action = LuaLogAction::Clear;
                        }
                        if icon_btn(
                            ui,
                            Vec2::new(20.0, 20.0),
                            false,
                            TEXT_MUTED,
                            TEXT_PRIMARY,
                            paint_cross,
                        )
                        .on_hover_text("收起日志面板")
                        .clicked()
                        {
                            action = LuaLogAction::Close;
                        }
                    });
                },
            );

            // Optional inline confirmation banner for ui.confirm(msg)
            if let Some(msg) = pending_confirm {
                Frame::NONE
                    .fill(Color32::from_rgb(0x1E, 0x22, 0x2A))
                    .inner_margin(Margin::symmetric(10, 5))
                    .show(ui, |ui| {
                        egui::Sides::new().shrink_left().spacing(10.0).show(
                            ui,
                            |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    let (bar_rect, _) = ui.allocate_exact_size(
                                        Vec2::new(2.5, 14.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().rect_filled(
                                        bar_rect,
                                        CornerRadius::same(1),
                                        COLOR_CONNECTING,
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(msg).color(TEXT_PRIMARY).size(12.0),
                                        )
                                        .wrap(),
                                    );
                                });
                            },
                            |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let ok_btn = Button::new(
                                        RichText::new("确认")
                                            .color(COLOR_ONLINE)
                                            .size(11.5)
                                            .strong(),
                                    )
                                    .fill(Color32::from_rgba_unmultiplied(0x4E, 0xC9, 0x94, 28))
                                    .stroke(Stroke::new(
                                        1.0,
                                        Color32::from_rgba_unmultiplied(0x4E, 0xC9, 0x94, 90),
                                    ))
                                    .corner_radius(CornerRadius::same(4));
                                    if ui
                                        .add(ok_btn)
                                        .on_hover_cursor(CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        action = LuaLogAction::ConfirmYes;
                                    }
                                    let cancel_btn = Button::new(
                                        RichText::new("取消").color(COLOR_ERROR).size(11.5),
                                    )
                                    .fill(BG_HOVER)
                                    .stroke(Stroke::NONE)
                                    .corner_radius(CornerRadius::same(4));
                                    if ui
                                        .add(cancel_btn)
                                        .on_hover_cursor(CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        action = LuaLogAction::ConfirmNo;
                                    }
                                });
                            },
                        );
                    });
                hairline_h(ui);
            }

            // Scrollable log body
            Frame::NONE
                .fill(BG_CANVAS)
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ScrollArea::vertical()
                        .id_salt("takt_lua_log_scroll")
                        .stick_to_bottom(true)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 3.0;
                            for entry in entries {
                                let text_color = match entry.level {
                                    LuaLogLevel::Info => TEXT_PRIMARY,
                                    LuaLogLevel::Success => COLOR_ONLINE,
                                    LuaLogLevel::Error => COLOR_ERROR,
                                };
                                ui.horizontal_top(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    ui.label(
                                        RichText::new(&entry.time)
                                            .color(COLOR_IDLE)
                                            .monospace()
                                            .size(11.5),
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&entry.text)
                                                .color(text_color)
                                                .monospace()
                                                .size(12.0),
                                        )
                                        .wrap(),
                                    );
                                });
                            }
                        });
                });
        });

    let top_y = panel_resp.response.rect.min.y;
    ui.painter().line_segment(
        [
            Pos2::new(panel_resp.response.rect.min.x, top_y),
            Pos2::new(panel_resp.response.rect.max.x, top_y),
        ],
        Stroke::new(1.0, BORDER_SUBTLE),
    );

    action
}
