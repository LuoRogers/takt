use eframe::egui::{
    self, Align, Button, Color32, CornerRadius, CursorIcon, Frame, Layout, Margin, Pos2, Rect,
    RichText, Stroke, StrokeKind, Vec2,
};

use crate::config::FirmwareLockInfo;
use crate::ssh::session::{SessionSnapshot, SessionState};
use crate::ui::icons::{
    icon_btn, paint_cross, paint_power, paint_record, paint_refresh, paint_stop_square,
};
use crate::ui::theme::{
    BG_BAR, BG_HOVER, BORDER_SUBTLE, COLOR_CONNECTING, COLOR_CYAN, COLOR_ERROR, COLOR_IDLE,
    COLOR_ONLINE, DANGER_BG, TEXT_MUTED, TEXT_PRIMARY,
};
use crate::ui::widgets::{badge_pill, hairline_v, pulse_alpha};
use crate::zmodem::bridge::{TransferDirection, TransferProgress};

const STATUS_BAR_HEIGHT: f32 = 24.0;
const ZEN_HINT_COLOR: Color32 = Color32::from_rgb(0x4B, 0x52, 0x63);

pub enum StatusBarAction {
    None,
    Reconnect,
    Disconnect,
    StopActive,
    ToggleLuaLog,
    ToggleLogging,
    ResetZoom,
    ExitZen,
    CopyStatus(String),
    DismissError,
}

pub struct StatusBarState<'a> {
    pub snapshot: &'a SessionSnapshot,
    pub has_target: bool,
    pub term_size: (u16, u16),
    pub zoom_pct: u32,
    pub is_logging: bool,
    pub zen_mode: bool,
    pub broadcast: bool,
    pub firmware_lock: Option<&'a FirmwareLockInfo>,
    pub lua_running: bool,
    pub lua_waiting: bool,
    pub lua_has_logs: bool,
    pub lua_failed: bool,
    pub lua_stopped: bool,
    pub lua_log_open: bool,
    pub hover_preview: Option<&'a str>,
    pub local_error: Option<&'a str>,
    pub toast: Option<&'a str>,
}

pub fn show_status_bar(ui: &mut egui::Ui, state: StatusBarState<'_>) -> StatusBarAction {
    let StatusBarState {
        snapshot,
        has_target,
        term_size,
        zoom_pct,
        is_logging,
        zen_mode,
        broadcast,
        firmware_lock,
        lua_running,
        lua_waiting,
        lua_has_logs,
        lua_failed,
        lua_stopped,
        lua_log_open,
        hover_preview,
        local_error,
        toast,
    } = state;
    let mut action = StatusBarAction::None;
    let mut copied_status = None;
    let mut dismiss_error = false;
    let frame = Frame::NONE
        .fill(BG_BAR)
        .inner_margin(Margin::symmetric(10, 2));

    let bar_resp = egui::Panel::bottom("takt_status_bar")
        .exact_size(STATUS_BAR_HEIGHT)
        .frame(frame)
        .show_separator_line(false)
        .show(ui, |ui| {
            let width = ui.available_width();
            let wide = width >= 900.0;
            let compact = width < 680.0;
            let has_error =
                local_error.is_some() || matches!(snapshot.state, SessionState::Error(_));
            if let Some(xfer) = &snapshot.transfer {
                action = show_transfer_bar(ui, xfer, local_error);
                return;
            }

            egui::Sides::new()
                .shrink_left()
                .truncate()
                .spacing(10.0)
                .show(
                    ui,
                    |ui| {
                        ui.horizontal_centered(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;

                            let (base_dot, status_text, text_color) =
                                format_status_left(snapshot, has_target, zen_mode, local_error);
                            let pulsing = local_error.is_none()
                                && matches!(
                                    snapshot.state,
                                    SessionState::Connecting | SessionState::Reconnecting { .. }
                                );
                            let dot_color = if pulsing {
                                let a = (pulse_alpha(ui.ctx(), 1.2) * 255.0) as u8;
                                Color32::from_rgba_unmultiplied(
                                    base_dot.r(),
                                    base_dot.g(),
                                    base_dot.b(),
                                    a,
                                )
                            } else {
                                base_dot
                            };

                            let (dot_rect, _) =
                                ui.allocate_exact_size(Vec2::splat(7.0), egui::Sense::hover());
                            ui.painter()
                                .circle_filled(dot_rect.center(), 3.2, dot_color);

                            let font_size = if zen_mode { 11.5 } else { 12.0 };
                            if show_status_text(ui, &status_text, text_color, font_size) {
                                copied_status = Some(status_text);
                            }
                            if local_error.is_some()
                                && icon_btn(
                                    ui,
                                    Vec2::new(18.0, 18.0),
                                    false,
                                    COLOR_ERROR,
                                    TEXT_PRIMARY,
                                    paint_cross,
                                )
                                .on_hover_text("关闭错误提示")
                                .clicked()
                            {
                                dismiss_error = true;
                            }

                            if !zen_mode && broadcast && !has_error {
                                badge_pill(ui, "群发中", COLOR_CONNECTING);
                            }

                            if !zen_mode && wide && !has_error {
                                if let Some(preview) = hover_preview {
                                    hairline_v(ui, 12.0);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(preview)
                                                .color(TEXT_MUTED)
                                                .monospace()
                                                .size(11.5),
                                        )
                                        .truncate(),
                                    );
                                } else if let Some(lock) = firmware_lock {
                                    show_locked_badge(ui, lock);
                                }
                            }
                        });
                    },
                    |ui| {
                        ui.horizontal_centered(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;

                            if let Some(msg) = toast
                                && !has_error
                            {
                                let text_width = ui
                                    .painter()
                                    .layout_no_wrap(
                                        msg.to_owned(),
                                        egui::FontId::proportional(11.0),
                                        COLOR_CYAN,
                                    )
                                    .size()
                                    .x
                                    .min(if compact { 100.0 } else { 160.0 });
                                ui.add_sized(
                                    Vec2::new(text_width, 19.0),
                                    egui::Label::new(
                                        RichText::new(msg).color(COLOR_CYAN).size(11.0),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(msg);
                            }

                            if lua_running && stop_button(ui).clicked() {
                                action = StatusBarAction::StopActive;
                            }

                            if lua_running || lua_has_logs {
                                let (label, accent) = if lua_waiting {
                                    ("Lua 待确认", COLOR_CONNECTING)
                                } else if lua_running {
                                    ("Lua 运行中", COLOR_CYAN)
                                } else if lua_stopped {
                                    ("Lua 已停止", TEXT_MUTED)
                                } else if lua_failed {
                                    ("Lua 错误", COLOR_ERROR)
                                } else {
                                    ("Lua 日志", TEXT_MUTED)
                                };
                                let lua_btn = Button::new(
                                    RichText::new(if compact { "Lua" } else { label })
                                        .color(accent)
                                        .size(11.0),
                                )
                                .fill(if lua_log_open {
                                    BG_HOVER
                                } else {
                                    Color32::TRANSPARENT
                                })
                                .stroke(Stroke::NONE)
                                .corner_radius(CornerRadius::same(4));
                                if ui
                                    .add(lua_btn)
                                    .on_hover_text(format!(
                                        "{label} · {}日志面板",
                                        if lua_log_open { "收起" } else { "展开" }
                                    ))
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    action = StatusBarAction::ToggleLuaLog;
                                }
                            }

                            if zen_mode {
                                let exit_btn = Button::new(
                                    RichText::new("退出极简 (F11)")
                                        .color(ZEN_HINT_COLOR)
                                        .monospace()
                                        .size(11.0),
                                )
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE);
                                if ui
                                    .add(exit_btn)
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    action = StatusBarAction::ExitZen;
                                }
                                return;
                            }

                            if wide {
                                ui.label(
                                    RichText::new(format!("{}×{}", term_size.0, term_size.1))
                                        .color(COLOR_IDLE)
                                        .monospace()
                                        .size(11.0),
                                );
                            }

                            if zoom_pct != 100 && !compact {
                                let zoom_btn = Button::new(
                                    RichText::new(format!("{zoom_pct}%"))
                                        .color(COLOR_CYAN)
                                        .monospace()
                                        .size(11.0),
                                )
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE);
                                if ui
                                    .add(zoom_btn)
                                    .on_hover_text("重置字体缩放 (Ctrl+0)")
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    action = StatusBarAction::ResetZoom;
                                }
                            }

                            if wide {
                                hairline_v(ui, 12.0);
                            }

                            if is_logging && wide {
                                badge_pill(ui, "REC", COLOR_ERROR);
                            }
                            let log_tip = if is_logging {
                                "录制中（点击停止日志录制）"
                            } else {
                                "开始录制会话日志到 workspace/logs/"
                            };
                            if icon_btn(
                                ui,
                                Vec2::new(20.0, 19.0),
                                is_logging,
                                TEXT_MUTED,
                                COLOR_ERROR,
                                |p, c, col| paint_record(p, c, col, is_logging),
                            )
                            .on_hover_text(log_tip)
                            .clicked()
                            {
                                action = StatusBarAction::ToggleLogging;
                            }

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

                            if show_reconnect
                                && icon_btn(
                                    ui,
                                    Vec2::new(20.0, 19.0),
                                    false,
                                    TEXT_PRIMARY,
                                    COLOR_CYAN,
                                    paint_refresh,
                                )
                                .on_hover_text("立即重连")
                                .clicked()
                            {
                                action = StatusBarAction::Reconnect;
                            }
                            if show_disconnect
                                && icon_btn(
                                    ui,
                                    Vec2::new(20.0, 19.0),
                                    false,
                                    TEXT_MUTED,
                                    COLOR_ERROR,
                                    paint_power,
                                )
                                .on_hover_text("断开连接")
                                .clicked()
                            {
                                action = StatusBarAction::Disconnect;
                            }
                        });
                    },
                );
        });

    let top_y = bar_resp.response.rect.min.y;
    ui.painter().line_segment(
        [
            Pos2::new(bar_resp.response.rect.min.x, top_y),
            Pos2::new(bar_resp.response.rect.max.x, top_y),
        ],
        Stroke::new(1.0, BORDER_SUBTLE),
    );

    if let Some(text) = copied_status {
        action = StatusBarAction::CopyStatus(text);
    } else if dismiss_error {
        action = StatusBarAction::DismissError;
    }
    action
}

fn show_status_text(ui: &mut egui::Ui, text: &str, color: Color32, font_size: f32) -> bool {
    let mut copy = false;
    ui.add(
        egui::Label::new(RichText::new(text).color(color).size(font_size))
            .truncate()
            .show_tooltip_when_elided(false),
    )
    .on_hover_ui(|ui| {
        ui.set_max_width(480.0);
        ui.add(egui::Label::new(text).wrap().selectable(true));
    })
    .context_menu(|ui| {
        if ui.button("复制完整状态").clicked() {
            copy = true;
            ui.close();
        }
    });
    copy
}

fn show_locked_badge(ui: &mut egui::Ui, lock: &FirmwareLockInfo) {
    hairline_v(ui, 12.0);
    let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(2.0, 12.0), egui::Sense::hover());
    ui.painter()
        .rect_filled(bar_rect, CornerRadius::same(1), COLOR_CYAN);
    ui.add(
        egui::Label::new(
            RichText::new(format!("已锁包: {} | {}", lock.filename, lock.short_sha256))
                .color(TEXT_MUTED)
                .monospace()
                .size(11.5),
        )
        .truncate(),
    );
}

fn show_transfer_bar(
    ui: &mut egui::Ui,
    xfer: &TransferProgress,
    local_error: Option<&str>,
) -> StatusBarAction {
    paint_top_progress_line(ui, xfer);
    let mut action = StatusBarAction::None;
    let mut copied_status = None;
    let mut dismiss_error = false;
    let arrow = match xfer.direction {
        TransferDirection::Send => "↑",
        TransferDirection::Receive => "↓",
    };

    egui::Sides::new()
        .shrink_left()
        .truncate()
        .spacing(12.0)
        .show(
            ui,
            |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if let Some(err) = local_error {
                        if show_status_text(ui, err, COLOR_ERROR, 12.0) {
                            copied_status = Some(err.to_owned());
                        }
                        if icon_btn(
                            ui,
                            Vec2::new(18.0, 18.0),
                            false,
                            COLOR_ERROR,
                            TEXT_PRIMARY,
                            paint_cross,
                        )
                        .on_hover_text("关闭错误提示")
                        .clicked()
                        {
                            dismiss_error = true;
                        }
                        return;
                    }
                    let filename_width = (ui.available_width() * 0.42).min(240.0);
                    ui.add_sized(
                        Vec2::new(filename_width, 19.0),
                        egui::Label::new(
                            RichText::new(format!("{arrow} {}", xfer.filename))
                                .color(COLOR_CYAN)
                                .monospace()
                                .size(12.0),
                        )
                        .truncate(),
                    )
                    .on_hover_text(&xfer.filename);
                    ui.add(
                        egui::Label::new(
                            RichText::new(format_xfer_summary(xfer))
                                .color(TEXT_MUTED)
                                .monospace()
                                .size(11.5),
                        )
                        .truncate(),
                    );
                });
            },
            |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if stop_button(ui).clicked() {
                        action = StatusBarAction::StopActive;
                    }
                });
            },
        );

    if let Some(text) = copied_status {
        action = StatusBarAction::CopyStatus(text);
    } else if dismiss_error {
        action = StatusBarAction::DismissError;
    }
    action
}

fn paint_top_progress_line(ui: &egui::Ui, xfer: &TransferProgress) {
    let bar_rect = ui.max_rect();
    let ratio = if xfer.total_bytes > 0 {
        (xfer.transferred_bytes as f64 / xfer.total_bytes as f64).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let track_y = bar_rect.min.y - 3.0;
    let full_w = bar_rect.width() + 20.0;
    let track_rect = Rect::from_min_max(
        Pos2::new(bar_rect.min.x - 10.0, track_y),
        Pos2::new(bar_rect.min.x - 10.0 + full_w, track_y + 2.0),
    );
    ui.painter().rect_filled(track_rect, 0.0, BORDER_SUBTLE);
    let progress_rect = Rect::from_min_max(
        track_rect.min,
        Pos2::new(track_rect.min.x + full_w * ratio, track_y + 2.0),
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
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(50.0, 19.0), egui::Sense::click());
    let resp = resp
        .on_hover_text("立即中止当前脚本或传输")
        .on_hover_cursor(CursorIcon::PointingHand);
    let bg = if resp.hovered() {
        Color32::from_rgb(0x4D, 0x24, 0x2A)
    } else {
        DANGER_BG
    };
    ui.painter().rect_filled(rect, CornerRadius::same(4), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(0xE0, 0x6C, 0x75, 90)),
        StrokeKind::Inside,
    );
    paint_stop_square(
        ui.painter(),
        Pos2::new(rect.min.x + 11.0, rect.center().y),
        COLOR_ERROR,
    );
    ui.painter().text(
        Pos2::new(rect.min.x + 19.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        "急停",
        egui::FontId::proportional(11.0),
        COLOR_ERROR,
    );
    resp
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
        let (text, color) = match &snapshot.state {
            SessionState::Error(err) => (err.clone(), COLOR_ERROR),
            _ if target.is_empty() => ("未连接".to_string(), TEXT_MUTED),
            _ => (target.to_string(), TEXT_MUTED),
        };
        return (dot, text, color);
    }

    match &snapshot.state {
        SessionState::Connected => {
            let user = snapshot.username.as_deref().unwrap_or("");
            (COLOR_ONLINE, format!("{target} · {user}"), TEXT_MUTED)
        }
        SessionState::Connecting => (
            COLOR_CONNECTING,
            format!("连接中 {target}"),
            COLOR_CONNECTING,
        ),
        SessionState::Reconnecting { attempt, reason } => (
            COLOR_CONNECTING,
            format!("重连中 #{attempt} {target} ({reason})"),
            COLOR_CONNECTING,
        ),
        SessionState::Error(err) => (COLOR_ERROR, err.clone(), COLOR_ERROR),
        SessionState::Disconnected => {
            if has_target {
                (COLOR_ERROR, format!("已断开 {target}"), TEXT_MUTED)
            } else {
                (COLOR_IDLE, "未连接".to_string(), TEXT_MUTED)
            }
        }
    }
}
