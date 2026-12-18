use gpui_kit::assets::IconName as LucideIcon;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::config::AppConfig;
use crate::connections::SavedConnection;
use crate::ui::theme::{bg_canvas, color_cyan};

#[derive(Debug, Clone)]
pub enum WelcomeAction {
    ConnectSaved(usize),
    ConnectHistory(String),
    NewConnection,
    EditConnection(usize),
    DeleteConnection(usize),
    OpenSettings,
}

pub fn render_welcome_view<F>(
    config: &AppConfig,
    history: &[String],
    saved_connections: &[SavedConnection],
    on_action: F,
    cx: &App,
) -> impl IntoElement
where
    F: Fn(WelcomeAction, &mut Window, &mut App) + Clone + 'static,
{
    let theme = cx.theme();
    let fg = theme.foreground;
    let muted = theme.muted_foreground;
    let card_bg = theme.secondary;
    let hover_bg = theme.accent;
    let border = theme.border;

    let on_new = on_action.clone();
    let on_settings = on_action.clone();
    let on_settings_pill = on_action.clone();

    let saved_cards: Vec<AnyElement> = saved_connections
        .iter()
        .enumerate()
        .map(|(idx, conn)| {
            let on_conn = on_action.clone();
            let on_menu = on_action.clone();
            let port = conn.port.unwrap_or(config.connection.default_port);
            let user = conn
                .username
                .as_deref()
                .filter(|u| !u.trim().is_empty())
                .unwrap_or(config.connection.username.as_str());
            let endpoint = if user.is_empty() {
                format!("{}:{port}", conn.host)
            } else {
                format!("{user}@{}:{port}", conn.host)
            };

            h_flex()
                .id(("welcome-saved", idx))
                .w_full()
                .px(px(14.0))
                .py(px(12.0))
                .gap(px(12.0))
                .rounded(px(8.0))
                .bg(card_bg)
                .border_1()
                .border_color(border)
                .items_center()
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .on_click(move |_, window, cx| {
                    on_conn(WelcomeAction::ConnectSaved(idx), window, cx);
                })
                .context_menu(move |menu, _, _| {
                    let cb_e = on_menu.clone();
                    let cb_d = on_menu.clone();
                    menu.item(
                        PopupMenuItem::new("编辑连接")
                            .icon(LucideIcon::Pencil)
                            .on_click(move |_, window, cx| {
                                cb_e(WelcomeAction::EditConnection(idx), window, cx);
                            }),
                    )
                    .item(
                        PopupMenuItem::new("删除连接")
                            .icon(LucideIcon::Trash)
                            .on_click(move |_, window, cx| {
                                cb_d(WelcomeAction::DeleteConnection(idx), window, cx);
                            }),
                    )
                })
                .child(
                    div()
                        .size(px(34.0))
                        .rounded(px(7.0))
                        .bg(theme.background)
                        .border_1()
                        .border_color(border)
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_shrink_0()
                        .child(
                            Icon::new(LucideIcon::SquareTerminal)
                                .small()
                                .text_color(color_cyan()),
                        ),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(fg)
                                .truncate()
                                .child(conn.name.clone()),
                        )
                        .child(div().text_xs().text_color(muted).truncate().child(endpoint)),
                )
                .child(
                    Icon::new(LucideIcon::ChevronRight)
                        .small()
                        .text_color(muted),
                )
                .into_any_element()
        })
        .collect();

    let recent_rows: Vec<AnyElement> = history
        .iter()
        .take(8)
        .enumerate()
        .map(|(idx, entry)| {
            let on_hist = on_action.clone();
            let value = entry.clone();
            h_flex()
                .id(("welcome-recent", idx))
                .px(px(12.0))
                .py(px(7.0))
                .gap(px(6.0))
                .rounded(px(6.0))
                .bg(card_bg)
                .border_1()
                .border_color(border)
                .items_center()
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .on_click(move |_, window, cx| {
                    on_hist(WelcomeAction::ConnectHistory(value.clone()), window, cx);
                })
                .child(Icon::new(LucideIcon::Clock).xsmall().text_color(muted))
                .child(div().text_xs().text_color(fg).child(entry.clone()))
                .into_any_element()
        })
        .collect();

    let shortcuts = [
        ("ctrl-k", "命令"),
        ("alt-g", "网格"),
        ("ctrl-,", "设置"),
        ("f11", "极简"),
    ];

    let default_summary = format!(
        "{} @ {}*  ·  :{}",
        if config.connection.username.is_empty() {
            "-"
        } else {
            config.connection.username.as_str()
        },
        config.connection.ip_prefix,
        config.connection.default_port
    );

    v_flex()
        .id("takt-welcome-scroll")
        .size_full()
        .overflow_y_scroll()
        .bg(bg_canvas())
        .items_center()
        .justify_center()
        .p(px(36.0))
        .child(
            v_flex()
                .w_full()
                .max_w(px(540.0))
                .gap(px(24.0))
                .items_center()
                // Hero header
                .child(
                    v_flex()
                        .items_center()
                        .gap(px(12.0))
                        .child(
                            div()
                                .size(px(48.0))
                                .rounded(px(12.0))
                                .bg(card_bg)
                                .border_1()
                                .border_color(border)
                                .shadow_md()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    Icon::new(LucideIcon::SquareTerminal)
                                        .with_size(px(24.0))
                                        .text_color(color_cyan()),
                                ),
                        )
                        .child(
                            div()
                                .text_2xl()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(fg)
                                .child("Takt"),
                        )
                        .child(
                            div()
                                .id("welcome-default-pill")
                                .px(px(14.0))
                                .py(px(5.0))
                                .rounded(px(6.0))
                                .bg(card_bg)
                                .border_1()
                                .border_color(border)
                                .text_xs()
                                .text_color(muted)
                                .cursor_pointer()
                                .hover(move |s| s.bg(hover_bg).text_color(fg))
                                .on_click(move |_, window, cx| {
                                    on_settings_pill(WelcomeAction::OpenSettings, window, cx);
                                })
                                .child(default_summary),
                        )
                        .child(
                            h_flex()
                                .pt(px(4.0))
                                .gap(px(10.0))
                                .child(
                                    Button::new("welcome-new-conn")
                                        .primary()
                                        .small()
                                        .icon(LucideIcon::Plus)
                                        .label("新建连接")
                                        .on_click(move |_, window, cx| {
                                            on_new(WelcomeAction::NewConnection, window, cx);
                                        }),
                                )
                                .child(
                                    Button::new("welcome-open-settings")
                                        .outline()
                                        .small()
                                        .icon(LucideIcon::SlidersHorizontal)
                                        .label("默认配置")
                                        .on_click(move |_, window, cx| {
                                            on_settings(WelcomeAction::OpenSettings, window, cx);
                                        }),
                                ),
                        ),
                )
                // Saved connections
                .when(!saved_cards.is_empty(), |col| {
                    col.child(div().w_full().h(px(1.0)).bg(border)).child(
                        v_flex()
                            .w_full()
                            .gap(px(10.0))
                            .child(div().text_xs().text_color(muted).child("已保存连接"))
                            .child(v_flex().w_full().gap(px(8.0)).children(saved_cards)),
                    )
                })
                // Recent connections
                .when(!recent_rows.is_empty(), |col| {
                    col.child(
                        v_flex()
                            .w_full()
                            .gap(px(8.0))
                            .child(div().text_xs().text_color(muted).child("最近连接"))
                            .child(h_flex().flex_wrap().gap(px(8.0)).children(recent_rows)),
                    )
                })
                // Shortcuts row with GPUI Kbd
                .child(
                    h_flex()
                        .pt(px(8.0))
                        .gap(px(18.0))
                        .items_center()
                        .justify_center()
                        .flex_wrap()
                        .children(shortcuts.into_iter().filter_map(|(ks_str, desc)| {
                            let ks = Keystroke::parse(ks_str).ok()?;
                            Some(
                                h_flex()
                                    .gap(px(6.0))
                                    .items_center()
                                    .child(Kbd::new(ks))
                                    .child(div().text_xs().text_color(muted).child(desc)),
                            )
                        })),
                ),
        )
}
