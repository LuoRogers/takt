use gpui_kit::assets::IconName as LucideIcon;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::status_bar::StatusBar;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::top_bar::tab_dot_color;
use crate::config::FirmwareLockInfo;
use crate::lua::runner::LuaUiState;
use crate::ssh::session::{SessionSnapshot, SessionState};
use crate::ui::theme::{color_connecting, color_cyan, color_error, color_online};
use crate::zmodem::bridge::TransferDirection;

#[derive(Debug, Clone)]
pub enum StatusBarAction {
    StopActive,
    ToggleLuaLog,
    ToggleLogging,
    ReconnectNow,
    DisconnectNow,
    DismissError,
    CopyStatus(String),
}

pub struct StatusBarRenderState<'a> {
    pub snapshot: &'a SessionSnapshot,
    pub term_size: (u16, u16),
    pub lua_state: Option<&'a LuaUiState>,
    pub lua_waiting: bool,
    pub lua_failed: bool,
    pub lua_log_open: bool,
    pub has_lua_log: bool,
    pub is_logging: bool,
    pub firmware_lock: Option<&'a FirmwareLockInfo>,
    pub error: Option<&'a str>,
    pub toast: Option<&'a str>,
    pub cmd_preview: Option<&'a str>,
}

pub fn render_status_bar<F>(
    state: StatusBarRenderState<'_>,
    on_action: F,
    cx: &App,
) -> impl IntoElement
where
    F: Fn(StatusBarAction, &mut Window, &mut App) + Clone + 'static,
{
    let theme = cx.theme();
    let is_busy = state.snapshot.transfer.is_some() || state.lua_state.is_some();

    let bar = if is_busy {
        render_busy_bar(&state, on_action, cx)
    } else {
        render_normal_bar(&state, on_action, cx)
    };

    div()
        .h(px(28.0))
        .w_full()
        .bg(theme.status_bar)
        .border_t_1()
        .border_color(theme.border)
        .child(bar)
}

fn render_normal_bar<F>(state: &StatusBarRenderState<'_>, on_action: F, cx: &App) -> StatusBar
where
    F: Fn(StatusBarAction, &mut Window, &mut App) + Clone + 'static,
{
    let theme = cx.theme();
    let fg = theme.foreground;
    let muted = theme.muted_foreground;

    let dot_color = tab_dot_color(&state.snapshot.state);
    let can_reconnect = matches!(
        state.snapshot.state,
        SessionState::Disconnected | SessionState::Error(_)
    ) && state.snapshot.target.is_some();
    let can_disconnect = matches!(state.snapshot.state, SessionState::Connected);

    let status_text = if let Some(err) = state.error {
        err.to_string()
    } else {
        match &state.snapshot.state {
            SessionState::Connected => {
                let target = state.snapshot.target.as_deref().unwrap_or("-");
                match state.snapshot.username.as_deref() {
                    Some(u) if !u.is_empty() => format!("在线 {target} · {u}"),
                    _ => format!("在线 {target}"),
                }
            }
            SessionState::Connecting => {
                let target = state.snapshot.target.as_deref().unwrap_or("");
                format!("连接中 {target}")
            }
            SessionState::Reconnecting { attempt, .. } => format!("重连中 (#{attempt})"),
            SessionState::Error(msg) => msg.clone(),
            SessionState::Disconnected => "未连接".to_string(),
        }
    };

    let has_err = state.error.is_some() || matches!(state.snapshot.state, SessionState::Error(_));
    let copy_text = status_text.clone();
    let tip_text = status_text.clone();
    let on_copy = on_action.clone();
    let on_dismiss = on_action.clone();
    let on_reconnect = on_action.clone();
    let on_disconnect = on_action.clone();
    let on_log = on_action.clone();
    let on_lua = on_action;

    let left = h_flex()
        .gap(px(6.0))
        .items_center()
        .child(div().size(px(7.0)).rounded_full().bg(dot_color))
        .child(
            div()
                .id("status-left-text")
                .text_xs()
                .text_color(if has_err { color_error() } else { fg })
                .max_w(px(400.0))
                .truncate()
                .on_mouse_down(MouseButton::Right, move |_, window, cx| {
                    on_copy(StatusBarAction::CopyStatus(copy_text.clone()), window, cx);
                })
                .tooltip(move |window, cx| {
                    Tooltip::new(format!("{tip_text}（右键复制）")).build(window, cx)
                })
                .child(status_text),
        )
        .when(state.error.is_some(), |row| {
            row.child(
                Button::new("status-dismiss-err")
                    .ghost()
                    .xsmall()
                    .icon(LucideIcon::X)
                    .on_click(move |_, window, cx| {
                        on_dismiss(StatusBarAction::DismissError, window, cx);
                    }),
            )
        })
        .when(can_reconnect, |row| {
            row.child(
                Button::new("status-reconnect")
                    .ghost()
                    .xsmall()
                    .icon(LucideIcon::RefreshCw)
                    .label("重连")
                    .text_color(color_cyan())
                    .on_click(move |_, window, cx| {
                        on_reconnect(StatusBarAction::ReconnectNow, window, cx);
                    }),
            )
        })
        .when(can_disconnect, |row| {
            row.child(
                Button::new("status-disconnect")
                    .ghost()
                    .xsmall()
                    .label("断开")
                    .text_color(muted)
                    .on_click(move |_, window, cx| {
                        on_disconnect(StatusBarAction::DisconnectNow, window, cx);
                    }),
            )
        });

    let center = if let Some(preview) = state.cmd_preview {
        div()
            .text_xs()
            .text_color(muted)
            .max_w(px(460.0))
            .truncate()
            .child(preview.to_string())
            .into_any_element()
    } else if let Some(lock) = state.firmware_lock {
        Tag::info()
            .outline()
            .small()
            .child(format!("Locked: {} | {}", lock.filename, lock.short_sha256))
            .into_any_element()
    } else {
        div().into_any_element()
    };

    let (cols, rows) = state.term_size;
    let right = h_flex()
        .gap(px(8.0))
        .items_center()
        .when_some(state.toast, |row, toast| {
            row.child(
                div()
                    .text_xs()
                    .text_color(color_online())
                    .child(toast.to_string()),
            )
        })
        .when(state.has_lua_log || state.lua_log_open, |row| {
            let label = if state.lua_waiting {
                "Lua 待确认"
            } else if state.lua_failed {
                "Lua 失败"
            } else {
                "Lua 日志"
            };
            row.child(
                Button::new("status-toggle-lua")
                    .ghost()
                    .xsmall()
                    .icon(LucideIcon::ScrollText)
                    .label(label)
                    .when(state.lua_waiting, |b| b.text_color(color_connecting()))
                    .when(state.lua_failed, |b| b.text_color(color_error()))
                    .on_click(move |_, window, cx| {
                        on_lua(StatusBarAction::ToggleLuaLog, window, cx);
                    }),
            )
        })
        .child(
            Button::new("status-toggle-log")
                .ghost()
                .xsmall()
                .icon(LucideIcon::CircleDot)
                .tooltip(if state.is_logging {
                    "停止会话日志录制"
                } else {
                    "开始会话日志录制"
                })
                .when(state.is_logging, |b| b.text_color(color_error()))
                .on_click(move |_, window, cx| {
                    on_log(StatusBarAction::ToggleLogging, window, cx);
                }),
        )
        .child(
            div()
                .text_xs()
                .text_color(muted)
                .child(format!("{cols}×{rows}")),
        );

    StatusBar::new().left(left).child(center).right(right)
}

fn render_busy_bar<F>(state: &StatusBarRenderState<'_>, on_action: F, cx: &App) -> StatusBar
where
    F: Fn(StatusBarAction, &mut Window, &mut App) + Clone + 'static,
{
    let muted = cx.theme().muted_foreground;
    let on_lua = on_action.clone();
    let on_stop = on_action;

    let (left_label, center_el) = if let Some(xfer) = &state.snapshot.transfer {
        let dir = match xfer.direction {
            TransferDirection::Send => "↑",
            TransferDirection::Receive => "↓",
        };
        let pct = if xfer.total_bytes > 0 {
            ((xfer.transferred_bytes as f32 / xfer.total_bytes as f32) * 100.0).clamp(0.0, 100.0)
        } else {
            0.0
        };
        let speed_kb = xfer.speed_bps / 1024.0;
        let speed_str = if speed_kb >= 1024.0 {
            format!("{:.1} MB/s", speed_kb / 1024.0)
        } else {
            format!("{:.0} KB/s", speed_kb)
        };
        (
            format!("{dir} {}", xfer.filename),
            h_flex()
                .gap(px(10.0))
                .items_center()
                .child(
                    div()
                        .w(px(160.0))
                        .child(Progress::new("status-xfer-progress").value(pct)),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(muted)
                        .child(format!("{pct:.0}% · {speed_str}")),
                )
                .into_any_element(),
        )
    } else if let Some(lua) = state.lua_state {
        (
            format!("Lua: {}", lua.script_name),
            div()
                .text_xs()
                .text_color(if state.lua_waiting {
                    color_connecting()
                } else {
                    color_cyan()
                })
                .max_w(px(400.0))
                .truncate()
                .child(lua.status.clone())
                .into_any_element(),
        )
    } else {
        (String::new(), div().into_any_element())
    };

    let right = h_flex()
        .gap(px(6.0))
        .items_center()
        .when(state.lua_state.is_some(), |row| {
            row.child(
                Button::new("status-busy-lua")
                    .ghost()
                    .xsmall()
                    .label(if state.lua_waiting {
                        "确认"
                    } else {
                        "日志"
                    })
                    .when(state.lua_waiting, |b| b.text_color(color_connecting()))
                    .on_click(move |_, window, cx| {
                        on_lua(StatusBarAction::ToggleLuaLog, window, cx);
                    }),
            )
        })
        .child(
            Button::new("status-stop")
                .danger()
                .xsmall()
                .label("STOP")
                .on_click(move |_, window, cx| {
                    on_stop(StatusBarAction::StopActive, window, cx);
                }),
        );

    StatusBar::new()
        .left(div().text_xs().text_color(color_cyan()).child(left_label))
        .child(center_el)
        .right(right)
}
