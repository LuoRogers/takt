use gpui_kit::assets::IconName as LucideIcon;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::lua::runner::{LuaLogEntry, LuaLogLevel, LuaUiState};
use crate::ui::theme::{bg_canvas, color_connecting, color_error, color_online};

#[derive(Debug, Clone)]
pub enum LuaLogAction {
    Confirm(bool),
    CopyAll,
    Clear,
    Close,
}

#[allow(clippy::too_many_arguments)]
pub fn render_lua_log_panel<F>(
    script_name: Option<&str>,
    lua_state: Option<&LuaUiState>,
    last_failed: bool,
    last_stopped: bool,
    pending_confirm: Option<&str>,
    entries: &[LuaLogEntry],
    on_action: F,
    cx: &App,
) -> impl IntoElement
where
    F: Fn(LuaLogAction, &mut Window, &mut App) + Clone + 'static,
{
    let theme = cx.theme();
    let fg = theme.foreground;
    let muted = theme.muted_foreground;
    let border = theme.border;

    let title = script_name
        .or_else(|| lua_state.map(|s| s.script_name.as_str()))
        .unwrap_or("Lua 日志");

    let status_tag: AnyElement = if pending_confirm.is_some() {
        Tag::warning()
            .outline()
            .xsmall()
            .child("等待确认")
            .into_any_element()
    } else if lua_state.is_some() {
        Tag::info()
            .outline()
            .xsmall()
            .child("运行中")
            .into_any_element()
    } else if last_failed {
        Tag::danger()
            .outline()
            .xsmall()
            .child("失败")
            .into_any_element()
    } else if last_stopped {
        Tag::warning()
            .outline()
            .xsmall()
            .child("已停止")
            .into_any_element()
    } else {
        Tag::success()
            .outline()
            .xsmall()
            .child("完成")
            .into_any_element()
    };

    let on_copy = on_action.clone();
    let on_clear = on_action.clone();
    let on_close = on_action.clone();
    let on_ok = on_action.clone();
    let on_cancel = on_action;

    let log_rows: Vec<AnyElement> = entries
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let msg_color = match e.level {
                LuaLogLevel::Info => fg,
                LuaLogLevel::Success => color_online(),
                LuaLogLevel::Error => color_error(),
            };
            h_flex()
                .id(("lua-log-row", i))
                .w_full()
                .gap(px(10.0))
                .items_start()
                .child(
                    div()
                        .text_xs()
                        .text_color(muted)
                        .flex_shrink_0()
                        .child(e.time.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_sm()
                        .text_color(msg_color)
                        .child(e.text.clone()),
                )
                .into_any_element()
        })
        .collect();

    v_flex()
        .size_full()
        .bg(theme.sidebar)
        .border_t_1()
        .border_color(border)
        .child(
            h_flex()
                .w_full()
                .h(px(32.0))
                .px(px(12.0))
                .items_center()
                .justify_between()
                .border_b_1()
                .border_color(border)
                .child(
                    h_flex()
                        .gap(px(8.0))
                        .items_center()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(fg)
                                .child(title.to_string()),
                        )
                        .child(status_tag),
                )
                .child(
                    h_flex()
                        .gap(px(4.0))
                        .items_center()
                        .child(
                            Button::new("lua-log-copy")
                                .ghost()
                                .xsmall()
                                .icon(LucideIcon::Copy)
                                .label("复制")
                                .on_click(move |_, window, cx| {
                                    on_copy(LuaLogAction::CopyAll, window, cx);
                                }),
                        )
                        .child(
                            Button::new("lua-log-clear")
                                .ghost()
                                .xsmall()
                                .label("清空")
                                .on_click(move |_, window, cx| {
                                    on_clear(LuaLogAction::Clear, window, cx);
                                }),
                        )
                        .child(
                            Button::new("lua-log-close")
                                .ghost()
                                .xsmall()
                                .icon(LucideIcon::X)
                                .on_click(move |_, window, cx| {
                                    on_close(LuaLogAction::Close, window, cx);
                                }),
                        ),
                ),
        )
        .when_some(pending_confirm, |col, msg| {
            col.child(
                h_flex()
                    .w_full()
                    .px(px(12.0))
                    .py(px(8.0))
                    .gap(px(10.0))
                    .items_center()
                    .justify_between()
                    .bg(theme.secondary)
                    .border_b_1()
                    .border_color(color_connecting())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .text_color(color_connecting())
                            .child(msg.to_string()),
                    )
                    .child(
                        h_flex()
                            .gap(px(8.0))
                            .flex_shrink_0()
                            .child(
                                Button::new("lua-confirm-ok")
                                    .primary()
                                    .small()
                                    .label("继续")
                                    .on_click(move |_, window, cx| {
                                        on_ok(LuaLogAction::Confirm(true), window, cx);
                                    }),
                            )
                            .child(
                                Button::new("lua-confirm-cancel")
                                    .danger()
                                    .small()
                                    .label("取消")
                                    .on_click(move |_, window, cx| {
                                        on_cancel(LuaLogAction::Confirm(false), window, cx);
                                    }),
                            ),
                    ),
            )
        })
        .child(
            v_flex()
                .id("lua-log-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(12.0))
                .gap(px(4.0))
                .bg(bg_canvas())
                .children(log_rows),
        )
}
