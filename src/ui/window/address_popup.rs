//! Address-bar saved/recent connection popup and suggestion helpers.

use eframe::egui::{
    self, Align, Area, Color32, CornerRadius, CursorIcon, Id, Layout, Order, Pos2, Rect, RichText,
    ScrollArea, Sense, Vec2,
};

use super::top_bar::TopBarAction;
use crate::config::ConnectionConfig;
use crate::connections::{SavedConnection, filter_saved_connections};
use crate::ui::icons::{icon_btn, paint_arrow_right, paint_clock, paint_dots_h, paint_plus};
use crate::ui::theme::{BG_HOVER, COLOR_CYAN, COLOR_ERROR, COLOR_IDLE, TEXT_MUTED, TEXT_PRIMARY};
use crate::ui::widgets::{hairline_h, menu_item, popover_frame};

pub(super) fn filtered_history<'a>(history: &'a [String], input: &str) -> Vec<&'a String> {
    let query = input.trim().to_lowercase();
    history
        .iter()
        .filter(|entry| query.is_empty() || entry.to_lowercase().contains(&query))
        .collect()
}

pub(super) fn selected_suggestion_action(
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
pub(super) fn show_suggestions_popup(
    ctx: &egui::Context,
    input_rect: Rect,
    saved_connections: &[SavedConnection],
    history: &[String],
    query: &str,
    defaults: &ConnectionConfig,
    open: &mut bool,
    keyboard_selected: Option<usize>,
    scroll_selection: bool,
) -> Option<TopBarAction> {
    let anchor = input_rect.left_bottom() + Vec2::new(0.0, 5.0);
    let max_width = (ctx.content_rect().max.x - anchor.x - 8.0).max(180.0);
    let width = input_rect.width().max(300.0).min(max_width);
    let max_height = (ctx.content_rect().max.y - anchor.y - 56.0).clamp(64.0, 330.0);
    let saved_matches = filter_saved_connections(saved_connections, query);
    let recent_matches = filtered_history(history, query);
    let mut action: Option<TopBarAction> = None;
    let resp = Area::new(Id::new("takt_suggestions_popup"))
        .order(Order::Foreground)
        .fixed_pos(anchor)
        .show(ctx, |ui| {
            popover_frame(6).show(ui, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 2.0;

                ui.horizontal(|ui| {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("已保存连接")
                            .color(COLOR_IDLE)
                            .size(10.5)
                            .strong(),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_btn(
                            ui,
                            Vec2::splat(18.0),
                            false,
                            TEXT_MUTED,
                            COLOR_CYAN,
                            paint_plus,
                        )
                        .on_hover_text("新建连接")
                        .clicked()
                        {
                            action = Some(TopBarAction::NewSavedConnection);
                        }
                    });
                });
                ui.add_space(2.0);

                ScrollArea::vertical()
                    .id_salt("takt_address_suggestions_scroll")
                    .max_height(max_height)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        let mut combined_index = 0usize;
                        if saved_matches.is_empty()
                            && recent_matches.is_empty()
                            && !query.trim().is_empty()
                        {
                            ui.add_space(4.0);
                            ui.label(RichText::new("无匹配连接").color(TEXT_MUTED).size(12.0));
                        }
                        for (orig_idx, connection) in &saved_matches {
                            let index = combined_index;
                            combined_index += 1;
                            let (row_rect, row_resp) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 40.0),
                                Sense::click(),
                            );
                            let row_resp = row_resp.on_hover_cursor(CursorIcon::PointingHand);
                            let edit_rect = Rect::from_min_max(
                                Pos2::new(row_rect.max.x - 26.0, row_rect.min.y + 8.0),
                                Pos2::new(row_rect.max.x - 6.0, row_rect.max.y - 8.0),
                            );
                            let edit_resp = ui
                                .interact(
                                    edit_rect,
                                    Id::new(("takt_saved_connection_edit", *orig_idx)),
                                    Sense::click(),
                                )
                                .on_hover_text("编辑连接")
                                .on_hover_cursor(CursorIcon::PointingHand);
                            let keyboard_highlight = keyboard_selected == Some(index);
                            let highlighted =
                                row_resp.hovered() || edit_resp.hovered() || keyboard_highlight;
                            if highlighted {
                                ui.painter()
                                    .rect_filled(row_rect, CornerRadius::same(4), BG_HOVER);
                            }
                            let text_rect = Rect::from_min_max(
                                Pos2::new(row_rect.min.x + 10.0, row_rect.min.y + 4.0),
                                Pos2::new(row_rect.max.x - 30.0, row_rect.max.y - 4.0),
                            );
                            let port = connection.port.unwrap_or(defaults.default_port);
                            let user = connection
                                .username
                                .as_deref()
                                .map(str::trim)
                                .filter(|user| !user.is_empty())
                                .unwrap_or(defaults.username.trim());
                            let detail = format!("{}:{} · {}", connection.host, port, user);
                            let mut text_ui = ui.new_child(
                                egui::UiBuilder::new()
                                    .max_rect(text_rect)
                                    .layout(Layout::top_down(Align::LEFT)),
                            );
                            text_ui.spacing_mut().item_spacing.y = 0.0;
                            text_ui.add(
                                egui::Label::new(
                                    RichText::new(connection.name.trim())
                                        .color(if highlighted {
                                            TEXT_PRIMARY
                                        } else {
                                            Color32::from_rgb(0xD6, 0xDD, 0xE6)
                                        })
                                        .monospace()
                                        .size(12.5)
                                        .strong(),
                                )
                                .truncate(),
                            );
                            text_ui.add(
                                egui::Label::new(
                                    RichText::new(detail)
                                        .color(TEXT_MUTED)
                                        .monospace()
                                        .size(10.5),
                                )
                                .truncate(),
                            );
                            paint_dots_h(
                                ui.painter(),
                                edit_rect.center(),
                                if edit_resp.hovered() {
                                    COLOR_CYAN
                                } else if highlighted {
                                    TEXT_PRIMARY
                                } else {
                                    TEXT_MUTED
                                },
                            );
                            let row_resp = row_resp.on_hover_text(format!(
                                "{} · {}:{}",
                                connection.name.trim(),
                                connection.host,
                                port
                            ));
                            row_resp.context_menu(|ui| {
                                if menu_item(ui, "编辑连接", TEXT_PRIMARY, 132.0).clicked() {
                                    action = Some(TopBarAction::EditSavedConnection(*orig_idx));
                                    ui.close();
                                }
                                if menu_item(ui, "删除连接", COLOR_ERROR, 132.0).clicked() {
                                    action = Some(TopBarAction::DeleteSavedConnection(*orig_idx));
                                    ui.close();
                                }
                            });
                            if scroll_selection && keyboard_highlight {
                                row_resp.scroll_to_me(None);
                            }
                            if edit_resp.clicked() {
                                action = Some(TopBarAction::EditSavedConnection(*orig_idx));
                            } else if row_resp.clicked() {
                                action = Some(TopBarAction::ConnectSaved(*orig_idx));
                            }
                        }

                        if !recent_matches.is_empty() {
                            if !saved_matches.is_empty() {
                                ui.add_space(2.0);
                            }
                            ui.horizontal(|ui| {
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new("最近连接")
                                        .color(COLOR_IDLE)
                                        .size(10.5)
                                        .strong(),
                                );
                            });
                            ui.add_space(2.0);
                        }
                        for entry in &recent_matches {
                            let index = combined_index;
                            combined_index += 1;
                            let (row_rect, row_resp) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 26.0),
                                Sense::click(),
                            );
                            let row_resp = row_resp.on_hover_cursor(CursorIcon::PointingHand);
                            let hovered = row_resp.hovered();
                            let highlighted = hovered || keyboard_selected == Some(index);
                            if highlighted {
                                ui.painter()
                                    .rect_filled(row_rect, CornerRadius::same(4), BG_HOVER);
                            }
                            paint_clock(
                                ui.painter(),
                                Pos2::new(row_rect.min.x + 12.0, row_rect.center().y),
                                if highlighted { COLOR_CYAN } else { COLOR_IDLE },
                            );
                            ui.put(
                                Rect::from_min_max(
                                    Pos2::new(row_rect.min.x + 24.0, row_rect.min.y),
                                    Pos2::new(row_rect.max.x - 24.0, row_rect.max.y),
                                ),
                                egui::Label::new(
                                    RichText::new(entry.as_str()).monospace().size(12.0).color(
                                        if highlighted {
                                            TEXT_PRIMARY
                                        } else {
                                            Color32::from_rgb(0xC9, 0xD1, 0xD9)
                                        },
                                    ),
                                )
                                .truncate()
                                .halign(Align::Min),
                            )
                            .on_hover_text(entry.as_str());
                            if highlighted {
                                paint_arrow_right(
                                    ui.painter(),
                                    Pos2::new(row_rect.max.x - 12.0, row_rect.center().y),
                                    COLOR_CYAN,
                                );
                            }
                            if scroll_selection && keyboard_selected == Some(index) {
                                row_resp.scroll_to_me(None);
                            }
                            if row_resp.clicked() {
                                action = Some(TopBarAction::ConnectHistory((**entry).clone()));
                            }
                        }
                    });

                if !query.trim().is_empty() {
                    hairline_h(ui);
                    ui.add_space(2.0);
                    if menu_item(ui, "保存当前地址为连接", COLOR_CYAN, width - 12.0).clicked()
                    {
                        action = Some(TopBarAction::SaveAddressAsConnection);
                    }
                }
            });
        });

    if action.is_some() {
        *open = false;
    } else if ctx.input(|i| i.pointer.any_pressed())
        && let Some(pos) = ctx.input(|i| i.pointer.interact_pos())
        && !resp.response.rect.contains(pos)
        && !input_rect.contains(pos)
    {
        *open = false;
    }

    action
}
