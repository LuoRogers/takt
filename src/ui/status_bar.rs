use eframe::egui::{
    self, Align, Button, Color32, CornerRadius, Frame, Layout, Margin, Pos2, Rect, RichText,
    Stroke, Vec2,
};

use crate::config::FirmwareLockInfo;
use crate::lua_runner::LuaUiState;
use crate::ssh_session::{SessionSnapshot, SessionState};
use crate::ui::top_bar::{
    BG_BAR, BG_HOVER, COLOR_CONNECTING, COLOR_CYAN, COLOR_ERROR, COLOR_IDLE, COLOR_ONLINE,
    TEXT_MUTED, TEXT_PRIMARY,
};
use crate::zmodem_bridge::{TransferDirection, TransferProgress};

const STATUS_BAR_HEIGHT: f32 = 24.0;
const ZEN_BAR_HEIGHT: f32 = 20.0;
const ZEN_HINT_COLOR: Color32 = Color32::from_rgb(0x4B, 0x52, 0x63);

pub enum StatusBarAction {
    None,
    Reconnect,
    Disconnect,
    StopActive,
    ConfirmYes,
    ConfirmNo,
}

#[allow(clippy::too_many_arguments)]
pub fn show_status_bar(
    ui: &mut egui::Ui,
    snapshot: &SessionSnapshot,
    has_target: bool,
    zen_mode: bool,
    broadcast: bool,
    firmware_lock: Option<&FirmwareLockInfo>,
    lua_state: Option<&LuaUiState>,
    pending_confirm: Option<&str>,
    hover_preview: Option<&str>,
    local_error: Option<&str>,
    toast: Option<&str>,
) -> StatusBarAction {
    let mut action = StatusBarAction::None;
    let height = if zen_mode {
        ZEN_BAR_HEIGHT
    } else {
        STATUS_BAR_HEIGHT
    };
    let frame = Frame::NONE
        .fill(BG_BAR)
        .inner_margin(Margin::symmetric(10, 2));

    egui::Panel::bottom("takt_status_bar")
        .exact_size(height)
        .frame(frame)
        .show_separator_line(false)
        .show(ui, |ui| {
            if let Some(msg) = pending_confirm {
                action = show_confirm_bar(ui, msg);
                return;
            }
            if let Some(lua) = lua_state {
                action = show_lua_bar(ui, lua, snapshot.transfer.as_ref());
                return;
            }
            if let Some(xfer) = &snapshot.transfer {
                action = show_transfer_bar(ui, xfer);
                return;
            }

            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;

                let (dot_color, status_text, text_color) =
                    format_status_left(snapshot, has_target, zen_mode, local_error);

                let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(7.0), egui::Sense::hover());
                ui.painter()
                    .circle_filled(dot_rect.center(), 3.2, dot_color);

                let font_size = if zen_mode { 11.5 } else { 12.0 };
                ui.label(RichText::new(status_text).color(text_color).size(font_size));

                if !zen_mode && broadcast {
                    Frame::NONE
                        .fill(BG_HOVER)
                        .corner_radius(CornerRadius::same(3))
                        .inner_margin(Margin::symmetric(6, 1))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("Broadcast")
                                    .color(COLOR_CONNECTING)
                                    .size(11.0)
                                    .strong(),
                            );
                        });
                }

                if !zen_mode {
                    if let Some(preview) = hover_preview {
                        ui.label(
                            RichText::new(preview)
                                .color(TEXT_MUTED)
                                .monospace()
                                .size(11.5),
                        );
                    } else if let Some(lock) = firmware_lock {
                        show_locked_badge(ui, lock);
                    }
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;

                    if zen_mode {
                        ui.label(
                            RichText::new("F11")
                                .color(ZEN_HINT_COLOR)
                                .monospace()
                                .size(11.0),
                        );
                    } else {
                        let show_reconnect = has_target
                            && matches!(
                                snapshot.state,
                                SessionState::Disconnected
                                    | SessionState::Reconnecting { .. }
                                    | SessionState::Error(_)
                            );
                        let show_disconnect = matches!(
                            snapshot.state,
                            SessionState::Connected
                                | SessionState::Connecting
                                | SessionState::Reconnecting { .. }
                        );

                        if show_disconnect {
                            let btn = Button::new(
                                RichText::new("Disconnect").color(TEXT_MUTED).size(11.5),
                            )
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE);
                            if ui.add(btn).clicked() {
                                action = StatusBarAction::Disconnect;
                            }
                        }
                        if show_reconnect {
                            let btn = Button::new(
                                RichText::new("Reconnect").color(TEXT_PRIMARY).size(11.5),
                            )
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE);
                            if ui.add(btn).clicked() {
                                action = StatusBarAction::Reconnect;
                            }
                        }
                    }

                    if let Some(msg) = toast {
                        ui.label(RichText::new(msg).color(TEXT_MUTED).size(font_size));
                    }
                });
            });
        });

    action
}

fn show_confirm_bar(ui: &mut egui::Ui, message: &str) -> StatusBarAction {
    let mut action = StatusBarAction::None;
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(2.0, 12.0), egui::Sense::hover());
        ui.painter()
            .rect_filled(bar_rect, CornerRadius::same(1), COLOR_CONNECTING);
        ui.label(RichText::new(message).color(TEXT_PRIMARY).size(12.0));

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let cancel_btn = Button::new(RichText::new("Cancel").color(COLOR_ERROR).size(11.5))
                .fill(BG_HOVER)
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(3));
            if ui.add(cancel_btn).clicked() {
                action = StatusBarAction::ConfirmNo;
            }
            let ok_btn = Button::new(
                RichText::new("Confirm")
                    .color(COLOR_ONLINE)
                    .size(11.5)
                    .strong(),
            )
            .fill(BG_HOVER)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(3));
            if ui.add(ok_btn).clicked() {
                action = StatusBarAction::ConfirmYes;
            }
        });
    });
    action
}

fn show_lua_bar(
    ui: &mut egui::Ui,
    lua: &LuaUiState,
    xfer: Option<&TransferProgress>,
) -> StatusBarAction {
    if let Some(progress) = xfer {
        paint_top_progress_line(ui, progress);
    }
    let mut action = StatusBarAction::None;
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.label(
            RichText::new(format!("Lua · {}", lua.script_name))
                .color(COLOR_CYAN)
                .monospace()
                .size(12.0),
        );
        if let Some(progress) = xfer {
            ui.label(
                RichText::new(format_xfer_summary(progress))
                    .color(TEXT_MUTED)
                    .monospace()
                    .size(11.5),
            );
        } else {
            ui.label(RichText::new(&lua.status).color(TEXT_MUTED).size(11.5));
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if stop_button(ui).clicked() {
                action = StatusBarAction::StopActive;
            }
        });
    });
    action
}

fn show_locked_badge(ui: &mut egui::Ui, lock: &FirmwareLockInfo) {
    ui.add_space(6.0);
    let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(2.0, 12.0), egui::Sense::hover());
    ui.painter()
        .rect_filled(bar_rect, CornerRadius::same(1), COLOR_CYAN);
    ui.label(
        RichText::new(format!("Locked: {} | {}", lock.filename, lock.short_sha256))
            .color(TEXT_MUTED)
            .monospace()
            .size(11.5),
    );
}

fn show_transfer_bar(ui: &mut egui::Ui, xfer: &TransferProgress) -> StatusBarAction {
    paint_top_progress_line(ui, xfer);
    let mut action = StatusBarAction::None;
    let arrow = match xfer.direction {
        TransferDirection::Send => "↑",
        TransferDirection::Receive => "↓",
    };

    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.label(
            RichText::new(format!("{arrow} {}", xfer.filename))
                .color(COLOR_CYAN)
                .monospace()
                .size(12.0),
        );
        ui.label(
            RichText::new(format_xfer_summary(xfer))
                .color(TEXT_MUTED)
                .monospace()
                .size(11.5),
        );

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if stop_button(ui).clicked() {
                action = StatusBarAction::StopActive;
            }
        });
    });

    action
}

fn paint_top_progress_line(ui: &egui::Ui, xfer: &TransferProgress) {
    let bar_rect = ui.max_rect();
    let ratio = if xfer.total_bytes > 0 {
        (xfer.transferred_bytes as f64 / xfer.total_bytes as f64).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let track_y = bar_rect.min.y - 2.0;
    let progress_rect = Rect::from_min_max(
        Pos2::new(bar_rect.min.x - 10.0, track_y),
        Pos2::new(
            (bar_rect.min.x - 10.0) + (bar_rect.width() + 20.0) * ratio,
            track_y + 2.0,
        ),
    );
    ui.painter().rect_filled(progress_rect, 0.0, COLOR_CYAN);
}

fn format_xfer_summary(xfer: &TransferProgress) -> String {
    let done_mb = xfer.transferred_bytes as f64 / (1024.0 * 1024.0);
    let speed_mb = xfer.speed_bps / (1024.0 * 1024.0);
    if xfer.total_bytes > 0 {
        let total_mb = xfer.total_bytes as f64 / (1024.0 * 1024.0);
        let pct = ((xfer.transferred_bytes as f64 / xfer.total_bytes as f64).clamp(0.0, 1.0)
            * 100.0)
            .round() as u32;
        format!("{done_mb:.2} / {total_mb:.2} MB · {pct}% · {speed_mb:.2} MB/s")
    } else {
        format!("{done_mb:.2} MB · {speed_mb:.2} MB/s")
    }
}

fn stop_button(ui: &mut egui::Ui) -> egui::Response {
    ui.add(
        Button::new(RichText::new("STOP").color(COLOR_ERROR).size(11.5).strong())
            .fill(BG_HOVER)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(3))
            .min_size(Vec2::new(42.0, 18.0)),
    )
}

fn format_status_left(
    snapshot: &SessionSnapshot,
    has_target: bool,
    zen_mode: bool,
    local_error: Option<&str>,
) -> (Color32, String, Color32) {
    if let Some(err) = local_error {
        return (COLOR_ERROR, err.to_string(), COLOR_ERROR);
    }

    let target = snapshot.target.as_deref().unwrap_or("");
    if zen_mode {
        let dot = match &snapshot.state {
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
        };
        let text = if target.is_empty() {
            "Disconnected".to_string()
        } else {
            target.to_string()
        };
        return (dot, text, TEXT_MUTED);
    }

    match &snapshot.state {
        SessionState::Connected => {
            let user = snapshot.username.as_deref().unwrap_or("");
            (COLOR_ONLINE, format!("{target} · {user}"), TEXT_MUTED)
        }
        SessionState::Connecting => (
            COLOR_CONNECTING,
            format!("Connecting {target}"),
            COLOR_CONNECTING,
        ),
        SessionState::Reconnecting { attempt, reason } => (
            COLOR_CONNECTING,
            format!("Reconnecting #{attempt} {target} ({reason})"),
            COLOR_CONNECTING,
        ),
        SessionState::Error(err) => (COLOR_ERROR, err.clone(), COLOR_ERROR),
        SessionState::Disconnected => {
            if has_target {
                (COLOR_ERROR, format!("Disconnected {target}"), TEXT_MUTED)
            } else {
                (COLOR_IDLE, "Disconnected".to_string(), TEXT_MUTED)
            }
        }
    }
}
