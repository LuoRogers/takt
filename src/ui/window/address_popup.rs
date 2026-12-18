use gpui_kit::assets::IconName as LucideIcon;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::top_bar::TopBarAction;
use crate::config::ConnectionConfig;
use crate::connections::{SavedConnection, filter_saved_connections};
use crate::ui::theme::color_cyan;

pub fn filtered_history<'a>(history: &'a [String], input: &str) -> Vec<&'a String> {
    let query = input.trim().to_lowercase();
    history
        .iter()
        .filter(|entry| query.is_empty() || entry.to_lowercase().contains(&query))
        .collect()
}

pub fn selected_suggestion_action(
    saved: &[(usize, &SavedConnection)],
    recent: &[&String],
    selected: Option<usize>,
) -> Option<TopBarAction> {
    let index = selected?;
    if let Some((orig_idx, _)) = saved.get(index) {
        return Some(TopBarAction::ConnectSaved(*orig_idx));
    }
    recent
        .get(index.saturating_sub(saved.len()))
        .map(|entry| TopBarAction::ConnectHistory((**entry).clone()))
}

#[allow(clippy::too_many_arguments)]
pub fn render_suggestions_popup<F>(
    saved_connections: &[SavedConnection],
    history: &[String],
    query: &str,
    defaults: &ConnectionConfig,
    selected: Option<usize>,
    on_action: F,
    cx: &App,
) -> impl IntoElement
where
    F: Fn(TopBarAction, &mut Window, &mut App) + Clone + 'static,
{
    let theme = cx.theme();
    let hover_bg = theme.accent;
    let fg = theme.foreground;
    let muted = theme.muted_foreground;
    let border = theme.border;

    let saved_matches = filter_saved_connections(saved_connections, query);
    let recent_matches = filtered_history(history, query);
    let trimmed_query = query.trim().to_string();

    let mut list_items: Vec<AnyElement> = Vec::new();
    let mut combined_index = 0usize;

    if saved_matches.is_empty() && recent_matches.is_empty() && !trimmed_query.is_empty() {
        list_items.push(
            div()
                .px(px(10.0))
                .py(px(8.0))
                .text_sm()
                .text_color(muted)
                .child("无匹配连接")
                .into_any_element(),
        );
    }

    for (orig_idx, conn) in &saved_matches {
        let idx = combined_index;
        combined_index += 1;
        let is_selected = selected == Some(idx);
        let orig = *orig_idx;
        let subtitle = format_saved_endpoint(conn, defaults);
        let name = conn.name.clone();
        let on_connect = on_action.clone();
        let on_edit = on_action.clone();
        let on_menu = on_action.clone();

        list_items.push(
            h_flex()
                .id(("addr-saved-row", orig))
                .w_full()
                .px(px(10.0))
                .py(px(7.0))
                .rounded(px(6.0))
                .gap(px(8.0))
                .items_center()
                .justify_between()
                .cursor_pointer()
                .when(is_selected, |el| el.bg(hover_bg))
                .hover(move |s| s.bg(hover_bg))
                .on_click(move |_, window, cx| {
                    on_connect(TopBarAction::ConnectSaved(orig), window, cx);
                })
                .context_menu(move |menu, _, _| {
                    let cb_e = on_menu.clone();
                    let cb_d = on_menu.clone();
                    menu.item(
                        PopupMenuItem::new("编辑连接")
                            .icon(LucideIcon::Pencil)
                            .on_click(move |_, window, cx| {
                                cb_e(TopBarAction::EditSavedConnection(orig), window, cx);
                            }),
                    )
                    .item(
                        PopupMenuItem::new("删除连接")
                            .icon(LucideIcon::Trash)
                            .on_click(move |_, window, cx| {
                                cb_d(TopBarAction::DeleteSavedConnection(orig), window, cx);
                            }),
                    )
                })
                .child(
                    Icon::new(LucideIcon::SquareTerminal)
                        .small()
                        .text_color(muted),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.0))
                        .child(div().text_sm().text_color(fg).truncate().child(name))
                        .child(div().text_xs().text_color(muted).truncate().child(subtitle)),
                )
                .child(
                    div()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            Button::new(("addr-saved-edit", orig))
                                .ghost()
                                .xsmall()
                                .icon(LucideIcon::Pencil)
                                .on_click(move |_, window, cx| {
                                    on_edit(TopBarAction::EditSavedConnection(orig), window, cx);
                                }),
                        ),
                )
                .into_any_element(),
        );
    }

    if !recent_matches.is_empty() {
        if !saved_matches.is_empty() {
            list_items.push(
                div()
                    .w_full()
                    .h(px(1.0))
                    .my(px(4.0))
                    .bg(border)
                    .into_any_element(),
            );
        }
        list_items.push(
            div()
                .px(px(10.0))
                .py(px(4.0))
                .text_xs()
                .text_color(muted)
                .child("最近连接")
                .into_any_element(),
        );
        for (i, entry) in recent_matches.iter().enumerate() {
            let idx = combined_index;
            combined_index += 1;
            let is_selected = selected == Some(idx);
            let value = (*entry).clone();
            let on_recent = on_action.clone();

            list_items.push(
                h_flex()
                    .id(("addr-recent-row", i))
                    .w_full()
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(6.0))
                    .gap(px(8.0))
                    .items_center()
                    .cursor_pointer()
                    .when(is_selected, |el| el.bg(hover_bg))
                    .hover(move |s| s.bg(hover_bg))
                    .on_click(move |_, window, cx| {
                        on_recent(TopBarAction::ConnectHistory(value.clone()), window, cx);
                    })
                    .child(Icon::new(LucideIcon::Clock).small().text_color(muted))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .text_color(fg)
                            .truncate()
                            .child((*entry).clone()),
                    )
                    .into_any_element(),
            );
        }
    }

    let on_new = on_action.clone();
    let on_save_addr = on_action;

    v_flex()
        .id("takt-address-suggestions")
        .w(px(360.0))
        .max_h(px(380.0))
        .p(px(8.0))
        .gap(px(4.0))
        .rounded(px(8.0))
        .bg(theme.popover)
        .border_1()
        .border_color(border)
        .shadow_lg()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            h_flex()
                .w_full()
                .px(px(6.0))
                .pb(px(4.0))
                .items_center()
                .justify_between()
                .child(div().text_xs().text_color(muted).child("已保存连接"))
                .child(
                    Button::new("addr-new-saved")
                        .ghost()
                        .xsmall()
                        .icon(LucideIcon::Plus)
                        .label("新建连接")
                        .on_click(move |_, window, cx| {
                            on_new(TopBarAction::NewSavedConnection, window, cx);
                        }),
                ),
        )
        .child(
            v_flex()
                .id("takt-address-suggestions-scroll")
                .overflow_y_scroll()
                .flex_1()
                .min_h_0()
                .gap(px(2.0))
                .children(list_items),
        )
        .when(!trimmed_query.is_empty(), |this| {
            this.child(div().w_full().h(px(1.0)).my(px(4.0)).bg(border))
                .child(
                    h_flex()
                        .id("addr-save-current")
                        .w_full()
                        .px(px(10.0))
                        .py(px(7.0))
                        .rounded(px(6.0))
                        .gap(px(8.0))
                        .items_center()
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover_bg))
                        .on_click(move |_, window, cx| {
                            on_save_addr(TopBarAction::SaveAddressAsConnection, window, cx);
                        })
                        .child(
                            Icon::new(LucideIcon::BookmarkPlus)
                                .small()
                                .text_color(color_cyan()),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(color_cyan())
                                .truncate()
                                .child(format!("保存 \"{trimmed_query}\" 为连接")),
                        ),
                )
        })
}

fn format_saved_endpoint(conn: &SavedConnection, defaults: &ConnectionConfig) -> String {
    let user = conn
        .username
        .as_deref()
        .filter(|u| !u.trim().is_empty())
        .unwrap_or(defaults.username.as_str());
    let port = conn.port.unwrap_or(defaults.default_port);
    if user.is_empty() {
        format!("{}:{port}", conn.host)
    } else {
        format!("{user}@{}:{port}", conn.host)
    }
}
