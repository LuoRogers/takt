use eframe::egui::{
    self, Align, Color32, Frame, Id, Layout, Margin, Pos2, RichText, ScrollArea, Stroke, Vec2,
};

use crate::lua::runner::{LuaLogEntry, LuaLogLevel, LuaUiState};
use crate::ui::icons::{icon_btn, paint_cross};
use crate::ui::terminal::BG_CANVAS;
use crate::ui::widgets::{BORDER_SUBTLE, ghost_btn, hairline_h, pulse_alpha};
use crate::ui::window::top_bar::{
    BG_BAR, COLOR_CONNECTING, COLOR_CYAN, COLOR_ERROR, COLOR_IDLE, COLOR_ONLINE, TEXT_MUTED,
    TEXT_PRIMARY,
};

pub enum LuaLogAction {
    None,
    Stop,
    ConfirmYes,
    ConfirmNo,
    CopyAll,
    Clear,
    Close,
}

#[allow(clippy::too_many_arguments)]
pub fn show_lua_log_panel(
    ui: &mut egui::Ui,
    log_id: Id,
    script_name: Option<&str>,
    lua_state: Option<&LuaUiState>,
    last_failed: bool,
    last_stopped: bool,
    pending_confirm: Option<&str>,
    entries: &[LuaLogEntry],
) -> LuaLogAction {
    let mut action = LuaLogAction::None;
    let running = lua_state.is_some();
    let title = lua_state
        .map(|s| s.script_name.as_str())
        .or(script_name)
        .unwrap_or("脚本日志");
    let (state_text, state_color) = if pending_confirm.is_some() {
        ("等待确认", COLOR_CONNECTING)
    } else if running {
        ("运行中", COLOR_CYAN)
    } else if last_stopped {
        ("已停止", TEXT_MUTED)
    } else if last_failed {
        ("已失败", COLOR_ERROR)
    } else if entries.is_empty() {
        ("日志", COLOR_IDLE)
    } else {
        ("已完成", COLOR_ONLINE)
    };
    let follow_id = log_id.with("following");
    let following = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(follow_id))
        .unwrap_or(true);
    let mut resume_follow = false;
    let max_height = (ui.available_height() - 96.0).clamp(84.0, 360.0);

    let frame = Frame::NONE.fill(BG_CANVAS).inner_margin(Margin::ZERO);
    let panel_resp = egui::Panel::bottom("takt_lua_log_panel")
        .resizable(true)
        .default_size(144.0)
        .min_size(84.0)
        .max_size(max_height)
        .frame(frame)
        .show_separator_line(false)
        .show(ui, |ui| {
            let (hdr_rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), egui::Sense::hover());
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
            egui::Sides::new()
                .height(28.0)
                .shrink_left()
                .truncate()
                .spacing(8.0)
                .show(
                    &mut hdr_ui,
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 7.0;
                        let dot_color = if running && pending_confirm.is_none() {
                            let a = (pulse_alpha(ui.ctx(), 1.5) * 255.0) as u8;
                            Color32::from_rgba_unmultiplied(
                                state_color.r(),
                                state_color.g(),
                                state_color.b(),
                                a,
                            )
                        } else {
                            state_color
                        };
                        let (dot_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(7.0), egui::Sense::hover());
                        ui.painter()
                            .circle_filled(dot_rect.center(), 3.0, dot_color);
                        ui.label(RichText::new(state_text).color(state_color).size(11.0));
                        ui.add(
                            egui::Label::new(RichText::new(title).color(TEXT_PRIMARY).size(11.5))
                                .truncate(),
                        )
                        .on_hover_text(format!("{title} · {} 条日志", entries.len()));
                    },
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 3.0;
                        if icon_btn(
                            ui,
                            Vec2::new(21.0, 21.0),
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
                        if !entries.is_empty() {
                            if ghost_btn(ui, "清空", TEXT_MUTED, [36.0, 21.0])
                                .on_hover_text("清空当前会话的 Lua 日志")
                                .clicked()
                            {
                                action = LuaLogAction::Clear;
                            }
                            if ghost_btn(ui, "复制", TEXT_MUTED, [36.0, 21.0])
                                .on_hover_text("复制全部 Lua 日志")
                                .clicked()
                            {
                                action = LuaLogAction::CopyAll;
                            }
                            if !following
                                && ghost_btn(ui, "跟随", COLOR_CYAN, [36.0, 21.0])
                                    .on_hover_text("回到最新日志并继续跟随")
                                    .clicked()
                            {
                                resume_follow = true;
                            }
                        }
                        if running
                            && ghost_btn(ui, "停止", COLOR_ERROR, [36.0, 21.0])
                                .on_hover_text("停止当前脚本")
                                .clicked()
                        {
                            action = LuaLogAction::Stop;
                        }
                    },
                );

            if let Some(msg) = pending_confirm {
                Frame::NONE
                    .fill(BG_BAR)
                    .inner_margin(Margin::symmetric(10, 5))
                    .show(ui, |ui| {
                        egui::Sides::new().shrink_left().wrap().spacing(10.0).show(
                            ui,
                            |ui| {
                                ScrollArea::vertical()
                                    .id_salt(log_id.with("confirm"))
                                    .max_height(64.0)
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(msg).color(TEXT_PRIMARY).size(12.0),
                                            )
                                            .wrap()
                                            .selectable(true),
                                        );
                                    });
                            },
                            |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    if ghost_btn(ui, "确认", COLOR_ONLINE, [38.0, 22.0]).clicked()
                                    {
                                        action = LuaLogAction::ConfirmYes;
                                    }
                                    if ghost_btn(ui, "取消", TEXT_MUTED, [38.0, 22.0]).clicked() {
                                        action = LuaLogAction::ConfirmNo;
                                    }
                                });
                            },
                        );
                    });
                hairline_h(ui);
            }

            Frame::NONE
                .fill(BG_CANVAS)
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    let scroll = ScrollArea::vertical()
                        .id_salt(log_id.with("scroll"))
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
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&entry.time)
                                                .color(COLOR_IDLE)
                                                .monospace()
                                                .size(11.0),
                                        )
                                        .selectable(true),
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&entry.text)
                                                .color(text_color)
                                                .monospace()
                                                .size(12.0),
                                        )
                                        .wrap()
                                        .selectable(true),
                                    );
                                });
                            }
                            if resume_follow {
                                ui.scroll_to_cursor(Some(Align::BOTTOM));
                            }
                        });
                    let max_offset = (scroll.content_size.y - scroll.inner_rect.height()).max(0.0);
                    let at_bottom = scroll.state.offset.y >= max_offset - 1.0;
                    ui.ctx().data_mut(|d| d.insert_temp(follow_id, at_bottom));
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
