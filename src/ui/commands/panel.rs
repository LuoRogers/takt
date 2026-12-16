use std::path::Path;

use eframe::egui::{
    self, Align, Button, Color32, CornerRadius, CursorIcon, Frame, Id, Key, Layout, Margin, Pos2,
    Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Vec2,
};

use super::editor::{CmdEditorDraft, EditorOutcome, show_inline_editor};
use crate::commands::{Action, CommandItem, collect_groups, duplicate_command, filter_commands};
use crate::ui::icons::{
    icon_btn, paint_broadcast, paint_chevron_down, paint_chevron_up, paint_cross, paint_dots_h,
    paint_plus, paint_search, paint_star,
};
use crate::ui::terminal::BG_CANVAS;
use crate::ui::widgets::{
    BORDER_INPUT, BORDER_SUBTLE, hairline_h, input_frame, menu_item, pulse_alpha,
};
use crate::ui::window::top_bar::{
    BG_BAR, BG_HOVER, COLOR_CONNECTING, COLOR_CYAN, COLOR_ERROR, COLOR_IDLE, COLOR_ONLINE,
    TEXT_MUTED, TEXT_PRIMARY,
};

const DRAWER_DEFAULT_WIDTH: f32 = 288.0;
const ROW_HEIGHT: f32 = 31.0;
const ROW_TOOLS_WIDTH: f32 = 58.0;

pub struct CmdPanelState {
    pub open: bool,
    pub search: String,
    pub selected_group: Option<String>,
    pub selected_idx: usize,
    pub broadcast: bool,
    pub focus_search_next: bool,
    pub editor: Option<CmdEditorDraft>,
    pub renaming_group: Option<(String, String)>,
}

impl Default for CmdPanelState {
    fn default() -> Self {
        Self {
            open: true,
            search: String::new(),
            selected_group: None,
            selected_idx: 0,
            broadcast: false,
            focus_search_next: false,
            editor: None,
            renaming_group: None,
        }
    }
}

pub enum CmdPanelAction {
    None,
    Execute(usize),
    TogglePin(usize),
    Upsert(Option<usize>, CommandItem),
    Delete(usize),
    MoveStep {
        idx: usize,
        group: Option<String>,
        delta: i32,
    },
    MoveEdge {
        idx: usize,
        group: Option<String>,
        to_top: bool,
    },
    RenameGroup {
        old_name: String,
        new_name: String,
    },
    NoConnection,
    ReturnFocusToTerminal,
}

pub struct CmdPanelOutput {
    pub action: CmdPanelAction,
    pub hover_preview: Option<String>,
    pub return_focus_terminal: bool,
}

pub fn show_cmd_panel(
    ui: &mut egui::Ui,
    commands: &[CommandItem],
    state: &mut CmdPanelState,
    running_lua: Option<&Path>,
    current_target: Option<&str>,
    connected_targets: &[String],
) -> CmdPanelOutput {
    let mut output = CmdPanelOutput {
        action: CmdPanelAction::None,
        hover_preview: None,
        return_focus_terminal: false,
    };

    if let Some(g) = state.selected_group.as_deref()
        && !commands.iter().any(|c| c.group == g)
    {
        state.selected_group = None;
    }

    let groups = collect_groups(commands);
    let frame = Frame::NONE
        .fill(BG_BAR)
        .inner_margin(Margin::symmetric(12, 10));

    let panel_resp = egui::Panel::right("takt_cmd_panel")
        .default_size(DRAWER_DEFAULT_WIDTH)
        .size_range(228.0..=440.0)
        .resizable(true)
        .frame(frame)
        .show_separator_line(false)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 9.0;

            if state.editor.is_some() {
                state.focus_search_next = false;
                let mut editor_outcome = EditorOutcome::None;
                ScrollArea::vertical()
                    .id_salt("takt_cmd_editor_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if let Some(draft) = state.editor.as_mut() {
                            editor_outcome = show_inline_editor(ui, draft, &groups);
                        }
                    });
                match editor_outcome {
                    EditorOutcome::None => {}
                    EditorOutcome::Save(idx, item) => {
                        output.action = CmdPanelAction::Upsert(idx, item);
                    }
                    EditorOutcome::Delete(idx) => {
                        output.action = CmdPanelAction::Delete(idx);
                    }
                    EditorOutcome::Close => {
                        state.editor = None;
                        output.return_focus_terminal = true;
                    }
                }
                return;
            }

            let can_execute = if state.broadcast {
                !connected_targets.is_empty()
            } else {
                current_target.is_some()
            };
            let (search_action, search_focused, scroll_selected) =
                show_search_bar(ui, commands, state, can_execute);
            if !matches!(search_action, CmdPanelAction::None) {
                output.action = search_action;
            }

            let filtered_len =
                filter_commands(commands, state.selected_group.as_deref(), &state.search).len();
            let grp_action = show_group_and_tools_row(
                ui,
                commands,
                &groups,
                filtered_len,
                state,
                current_target,
                connected_targets,
            );
            if !matches!(grp_action, CmdPanelAction::None) {
                output.action = grp_action;
            }

            hairline_h(ui);

            let filtered =
                filter_commands(commands, state.selected_group.as_deref(), &state.search);
            state.selected_idx = state.selected_idx.min(filtered.len().saturating_sub(1));
            let can_execute = if state.broadcast {
                !connected_targets.is_empty()
            } else {
                current_target.is_some()
            };
            if search_focused {
                output.hover_preview = filtered
                    .get(state.selected_idx)
                    .map(|(_, item)| item.preview_text());
            }
            let allow_reorder = state.search.trim().is_empty();
            ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    if filtered.is_empty() {
                        ui.add_space(22.0);
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new("无匹配命令").color(COLOR_IDLE).size(12.0));
                            if !state.search.is_empty()
                                && flat_btn(
                                    ui,
                                    "清空搜索",
                                    COLOR_CYAN,
                                    Color32::TRANSPARENT,
                                    11.5,
                                    [60.0, 22.0],
                                )
                                .clicked()
                            {
                                state.search.clear();
                                state.selected_idx = 0;
                            }
                        });
                    }
                    for (vis_idx, (orig_idx, item)) in filtered.iter().enumerate() {
                        let selected = vis_idx == state.selected_idx
                            && (search_focused || !state.search.is_empty());
                        let is_running = matches!(
                            &item.action,
                            Action::Lua { script } if running_lua == Some(script.as_path())
                        );
                        let (row_action, hovered) = show_command_row(
                            ui,
                            commands,
                            *orig_idx,
                            item,
                            selected,
                            selected && scroll_selected,
                            is_running,
                            allow_reorder,
                            can_execute,
                            state,
                        );
                        if hovered && !search_focused {
                            output.hover_preview = Some(item.preview_text());
                        }
                        if !matches!(row_action, CmdPanelAction::None) {
                            output.action = row_action;
                        }
                    }
                });
        });

    let left_x = panel_resp.response.rect.min.x;
    ui.painter().line_segment(
        [
            Pos2::new(left_x, panel_resp.response.rect.min.y),
            Pos2::new(left_x, panel_resp.response.rect.max.y),
        ],
        Stroke::new(1.0, BORDER_SUBTLE),
    );

    output
}

fn show_search_bar(
    ui: &mut egui::Ui,
    commands: &[CommandItem],
    state: &mut CmdPanelState,
    can_execute: bool,
) -> (CmdPanelAction, bool, bool) {
    let mut action = CmdPanelAction::None;
    let edit_id = Id::new("takt_cmd_search_input");
    let focused_before = ui.ctx().memory(|m| m.has_focus(edit_id));
    let mut is_focused = focused_before;
    let mut scroll_selected = false;

    input_frame(BG_CANVAS, focused_before, 5, Margin::symmetric(8, 5)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
            paint_search(
                ui.painter(),
                icon_rect.center(),
                if focused_before {
                    COLOR_CYAN
                } else {
                    COLOR_IDLE
                },
            );

            let avail_w = (ui.available_width() - 48.0).max(24.0);
            let edit = TextEdit::singleline(&mut state.search)
                .id(edit_id)
                .frame(Frame::NONE)
                .desired_width(avail_w)
                .hint_text(RichText::new("搜索命令...").color(COLOR_IDLE).size(12.5))
                .font(egui::FontId::proportional(12.5))
                .text_color(TEXT_PRIMARY);
            let resp = ui.add(edit);

            if state.focus_search_next {
                resp.request_focus();
                state.focus_search_next = false;
                scroll_selected = true;
            }
            if resp.changed() {
                state.selected_idx = 0;
                scroll_selected = true;
            }

            let filtered =
                filter_commands(commands, state.selected_group.as_deref(), &state.search);
            state.selected_idx = state.selected_idx.min(filtered.len().saturating_sub(1));
            is_focused = resp.has_focus();
            if is_focused {
                if !filtered.is_empty()
                    && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowDown))
                {
                    state.selected_idx = (state.selected_idx + 1) % filtered.len();
                    scroll_selected = true;
                } else if !filtered.is_empty()
                    && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowUp))
                {
                    state.selected_idx = state
                        .selected_idx
                        .checked_sub(1)
                        .unwrap_or(filtered.len() - 1);
                    scroll_selected = true;
                }
            }
            if (focused_before || resp.lost_focus())
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
            {
                state.search.clear();
                state.selected_idx = 0;
                resp.surrender_focus();
                action = CmdPanelAction::ReturnFocusToTerminal;
            }
            if resp.lost_focus()
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter))
            {
                if can_execute && let Some((orig_idx, _)) = filtered.get(state.selected_idx) {
                    action = CmdPanelAction::Execute(*orig_idx);
                } else if filtered.is_empty() {
                    action = CmdPanelAction::ReturnFocusToTerminal;
                } else {
                    action = CmdPanelAction::NoConnection;
                    resp.request_focus();
                }
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !state.search.is_empty() {
                    if icon_btn(
                        ui,
                        Vec2::splat(18.0),
                        false,
                        TEXT_MUTED,
                        TEXT_PRIMARY,
                        paint_cross,
                    )
                    .on_hover_text("清空搜索")
                    .clicked()
                    {
                        state.search.clear();
                        state.selected_idx = 0;
                    }
                } else {
                    Frame::NONE
                        .fill(BG_BAR)
                        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(3))
                        .inner_margin(Margin::symmetric(4, 1))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("Ctrl+K")
                                    .color(COLOR_IDLE)
                                    .monospace()
                                    .size(10.0),
                            );
                        });
                }
            });
        });
    });

    (action, is_focused, scroll_selected)
}

#[allow(clippy::too_many_arguments)]
fn show_group_and_tools_row(
    ui: &mut egui::Ui,
    commands: &[CommandItem],
    groups: &[String],
    filtered_len: usize,
    state: &mut CmdPanelState,
    current_target: Option<&str>,
    connected_targets: &[String],
) -> CmdPanelAction {
    let mut action = CmdPanelAction::None;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;

        ui.horizontal(|ui| {
            let header_text = if filtered_len == commands.len() {
                format!("分组 · {}", commands.len())
            } else {
                format!("筛选 {filtered_len} / {}", commands.len())
            };
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;

                let scope_text = if state.broadcast {
                    format!("群发 {}", connected_targets.len())
                } else {
                    "当前".to_string()
                };
                let scope_tip = if state.broadcast {
                    if connected_targets.is_empty() {
                        "群发 · 无已连接目标".to_string()
                    } else {
                        format!(
                            "群发 · {} 台\n{}",
                            connected_targets.len(),
                            connected_targets.join("\n")
                        )
                    }
                } else {
                    current_target.map_or_else(
                        || "当前标签未连接\n点击切换群发".to_string(),
                        |target| format!("当前 · {target}\n点击切换群发"),
                    )
                };
                let scope_color = if state.broadcast {
                    COLOR_CONNECTING
                } else {
                    TEXT_MUTED
                };
                let scope_icon_id = Id::new("takt_cmd_scope_icon");
                let scope = Button::new((
                    egui::Atom::custom(scope_icon_id, Vec2::splat(14.0)),
                    RichText::new(scope_text).color(scope_color).size(11.0),
                ))
                .fill(if state.broadcast {
                    BG_HOVER
                } else {
                    Color32::TRANSPARENT
                })
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(4))
                .min_size(Vec2::new(72.0, 22.0))
                .atom_ui(ui);
                if let Some(rect) = scope.rect(scope_icon_id) {
                    paint_broadcast(ui.painter(), rect.center(), scope_color);
                }
                if scope
                    .response
                    .on_hover_text(scope_tip)
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked()
                {
                    state.broadcast = !state.broadcast;
                }
                if icon_btn(
                    ui,
                    Vec2::new(24.0, 22.0),
                    state.editor.is_some(),
                    TEXT_MUTED,
                    COLOR_CYAN,
                    paint_plus,
                )
                .on_hover_text("新建命令")
                .clicked()
                {
                    state.editor = Some(CmdEditorDraft::new_empty(
                        commands,
                        state.selected_group.as_deref(),
                    ));
                }
                ui.add(
                    egui::Label::new(
                        RichText::new(header_text)
                            .color(COLOR_IDLE)
                            .size(11.0)
                            .strong(),
                    )
                    .truncate(),
                );
            });
        });

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
            let max_group_width = ui.available_width();
            if group_capsule(ui, "全部", state.selected_group.is_none(), max_group_width)
                .on_hover_text(format!("全部 · {} 条命令", commands.len()))
                .clicked()
            {
                state.selected_group = None;
                state.selected_idx = 0;
            }
            for group in groups {
                let active = state.selected_group.as_deref() == Some(group.as_str());
                let count = commands.iter().filter(|c| c.group == *group).count();
                let resp = group_capsule(ui, group, active, max_group_width)
                    .on_hover_text(format!("{group} · {count} 条（右键可重命名/新建）"));
                if resp.clicked() {
                    state.selected_group = Some(group.clone());
                    state.selected_idx = 0;
                }
                resp.context_menu(|ui| {
                    if menu_item(ui, "在此分组新建命令", TEXT_PRIMARY, 132.0).clicked() {
                        state.selected_group = Some(group.clone());
                        state.editor = Some(CmdEditorDraft::new_empty(commands, Some(group)));
                        ui.close();
                    }
                    if menu_item(ui, "重命名分组", TEXT_PRIMARY, 132.0).clicked() {
                        state.renaming_group = Some((group.clone(), group.clone()));
                        ui.memory_mut(|m| m.request_focus(Id::new("takt_group_rename")));
                        ui.close();
                    }
                });
            }
        });

        if let Some((old_name, mut draft_name)) = state.renaming_group.take() {
            let mut keep = true;
            input_frame(BG_CANVAS, true, 4, Margin::symmetric(6, 4)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    // Panel remembers content width, so every pixel reserved here must match.
                    let w = (ui.available_width() - 36.0 - 34.0 - 12.0).max(24.0);
                    let resp = ui.add(
                        TextEdit::singleline(&mut draft_name)
                            .id(Id::new("takt_group_rename"))
                            .frame(Frame::NONE)
                            .desired_width(w)
                            .font(egui::FontId::proportional(11.5))
                            .text_color(TEXT_PRIMARY),
                    );
                    let enter = resp.lost_focus()
                        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
                    let esc = (resp.has_focus() || resp.lost_focus())
                        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
                    if esc {
                        keep = false;
                    } else if enter
                        || flat_btn(ui, "确定", COLOR_CYAN, BG_HOVER, 11.0, [36.0, 20.0]).clicked()
                    {
                        let trimmed = draft_name.trim().to_string();
                        if !trimmed.is_empty() && trimmed != old_name {
                            if state.selected_group.as_deref() == Some(old_name.as_str()) {
                                state.selected_group = Some(trimmed.clone());
                            }
                            action = CmdPanelAction::RenameGroup {
                                old_name: old_name.clone(),
                                new_name: trimmed,
                            };
                        }
                        keep = false;
                    }
                    if flat_btn(
                        ui,
                        "取消",
                        TEXT_MUTED,
                        Color32::TRANSPARENT,
                        11.0,
                        [34.0, 20.0],
                    )
                    .clicked()
                    {
                        keep = false;
                    }
                });
            });
            if keep {
                state.renaming_group = Some((old_name, draft_name));
            }
        }
    });
    action
}

fn flat_btn(
    ui: &mut egui::Ui,
    text: &str,
    fg: Color32,
    bg: Color32,
    size: f32,
    min_size: [f32; 2],
) -> egui::Response {
    ui.add(
        Button::new(RichText::new(text).color(fg).size(size))
            .fill(bg)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(4))
            .min_size(Vec2::from(min_size)),
    )
    .on_hover_cursor(CursorIcon::PointingHand)
}

fn group_capsule(ui: &mut egui::Ui, label: &str, active: bool, max_width: f32) -> egui::Response {
    let font_id = egui::FontId::proportional(11.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font_id, TEXT_PRIMARY);
    let size = Vec2::new((galley.size().x + 16.0).min(max_width), 22.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hovered = resp.hovered();

    let (bg, border, fg) = if active {
        (
            Color32::from_rgb(0x1E, 0x2C, 0x3C),
            COLOR_CYAN,
            TEXT_PRIMARY,
        )
    } else if hovered {
        (BG_HOVER, Color32::from_rgb(0x3B, 0x44, 0x54), TEXT_PRIMARY)
    } else {
        (
            Color32::from_rgb(0x14, 0x17, 0x1D),
            BORDER_INPUT,
            Color32::from_rgb(0x98, 0xA2, 0xB3),
        )
    };

    ui.painter().rect_filled(rect, CornerRadius::same(4), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    let mut job = egui::text::LayoutJob::simple_singleline(
        label.to_string(),
        egui::FontId::proportional(11.5),
        fg,
    );
    job.wrap.max_width = (rect.width() - 16.0).max(0.0);
    job.wrap.max_rows = 1;
    let galley = ui.painter().layout_job(job);
    ui.painter()
        .galley(rect.center() - galley.size() * 0.5, galley, fg);
    resp
}

#[allow(clippy::too_many_arguments)]
fn show_command_row(
    ui: &mut egui::Ui,
    commands: &[CommandItem],
    orig_idx: usize,
    item: &CommandItem,
    kb_selected: bool,
    scroll_selected: bool,
    is_running: bool,
    allow_reorder: bool,
    can_execute: bool,
    state: &mut CmdPanelState,
) -> (CmdPanelAction, bool) {
    let avail_w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(avail_w, ROW_HEIGHT), Sense::click());
    if scroll_selected {
        resp.scroll_to_me(None);
    }
    let row_hovered = ui
        .ctx()
        .input(|i| i.pointer.hover_pos())
        .is_some_and(|p| rect.contains(p) && ui.ctx().layer_id_at(p) == Some(ui.layer_id()));
    if row_hovered && can_execute {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    if row_hovered || kb_selected || is_running {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(5), BG_HOVER);
    }
    if kb_selected || is_running {
        let ind = Rect::from_min_max(
            Pos2::new(rect.min.x, rect.min.y + 6.0),
            Pos2::new(rect.min.x + 2.5, rect.max.y - 6.0),
        );
        ui.painter()
            .rect_filled(ind, CornerRadius::same(1), COLOR_CYAN);
    }

    let mut action = CmdPanelAction::None;
    let mut star_clicked = false;
    let mut edit_clicked = false;
    let mut move_delta: i32 = 0;
    let cur_group = state.selected_group.clone();

    resp.context_menu(|ui| {
        if ui
            .add_enabled_ui(can_execute, |ui| menu_item(ui, "执行", TEXT_PRIMARY, 124.0))
            .inner
            .clicked()
        {
            action = CmdPanelAction::Execute(orig_idx);
            ui.close();
        }
        if menu_item(ui, "编辑", TEXT_PRIMARY, 124.0).clicked() {
            state.editor = Some(CmdEditorDraft::from_item(orig_idx, item));
            ui.close();
        }
        if menu_item(ui, "复制一份", TEXT_PRIMARY, 124.0).clicked() {
            if let Some(copy) = duplicate_command(commands, orig_idx) {
                state.editor = Some(CmdEditorDraft::from_new_item(&copy));
            }
            ui.close();
        }
        let pin_lbl = if item.pinned {
            "取消置顶"
        } else {
            "置顶"
        };
        if menu_item(ui, pin_lbl, TEXT_PRIMARY, 124.0).clicked() {
            action = CmdPanelAction::TogglePin(orig_idx);
            ui.close();
        }
        if allow_reorder {
            ui.separator();
            if menu_item(ui, "上移", TEXT_PRIMARY, 124.0).clicked() {
                action = CmdPanelAction::MoveStep {
                    idx: orig_idx,
                    group: cur_group.clone(),
                    delta: -1,
                };
                ui.close();
            }
            if menu_item(ui, "下移", TEXT_PRIMARY, 124.0).clicked() {
                action = CmdPanelAction::MoveStep {
                    idx: orig_idx,
                    group: cur_group.clone(),
                    delta: 1,
                };
                ui.close();
            }
            if menu_item(ui, "移到顶部", TEXT_PRIMARY, 124.0).clicked() {
                action = CmdPanelAction::MoveEdge {
                    idx: orig_idx,
                    group: cur_group.clone(),
                    to_top: true,
                };
                ui.close();
            }
            if menu_item(ui, "移到底部", TEXT_PRIMARY, 124.0).clicked() {
                action = CmdPanelAction::MoveEdge {
                    idx: orig_idx,
                    group: cur_group.clone(),
                    to_top: false,
                };
                ui.close();
            }
        }
        ui.separator();
        if menu_item(ui, "删除…", COLOR_ERROR, 124.0).clicked() {
            state.editor = Some(CmdEditorDraft::from_item_for_delete(orig_idx, item));
            ui.close();
        }
    });

    let inner_rect = rect.shrink2(Vec2::new(8.0, 0.0));
    let mut child_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child_ui.spacing_mut().item_spacing.x = 6.0;

    let (star_rect, star_resp) = child_ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
    let star_tip = if item.pinned {
        "取消置顶"
    } else {
        "置顶"
    };
    let star_resp = star_resp
        .on_hover_text(star_tip)
        .on_hover_cursor(CursorIcon::PointingHand);
    let star_color = if item.pinned {
        COLOR_CONNECTING
    } else if star_resp.hovered() {
        TEXT_PRIMARY
    } else if row_hovered {
        TEXT_MUTED
    } else {
        Color32::from_rgb(0x40, 0x47, 0x54)
    };
    paint_star(
        child_ui.painter(),
        star_rect.center(),
        star_color,
        item.pinned,
    );
    if star_resp.clicked() {
        star_clicked = true;
    }

    let is_lua = matches!(&item.action, Action::Lua { .. });
    let rz_count = match &item.action {
        Action::Send { rz_files, .. } => rz_files.len(),
        Action::Lua { .. } => 0,
    };
    let base_dot = match &item.action {
        Action::Lua { .. } => COLOR_CYAN,
        Action::Send { rz_files, .. } if !rz_files.is_empty() => COLOR_CYAN,
        Action::Send { enter: true, .. } => COLOR_ONLINE,
        Action::Send { enter: false, .. } => TEXT_MUTED,
    };
    let dot_color = if is_running {
        let a = (pulse_alpha(child_ui.ctx(), 1.0) * 255.0) as u8;
        Color32::from_rgba_unmultiplied(base_dot.r(), base_dot.g(), base_dot.b(), a)
    } else {
        base_dot
    };
    let (dot_rect, _) = child_ui.allocate_exact_size(Vec2::splat(6.0), Sense::hover());
    child_ui.painter().circle_filled(
        dot_rect.center(),
        if is_running { 3.4 } else { 2.6 },
        dot_color,
    );

    let name_color = if !can_execute {
        TEXT_MUTED
    } else if row_hovered || kb_selected || is_running {
        TEXT_PRIMARY
    } else {
        Color32::from_rgb(0xC9, 0xD1, 0xD9)
    };
    let name_left = child_ui.cursor().min.x;
    let name_right = (inner_rect.max.x - ROW_TOOLS_WIDTH - 4.0).max(name_left + 20.0);
    let name_rect = Rect::from_min_max(
        Pos2::new(name_left, inner_rect.min.y),
        Pos2::new(name_right, inner_rect.max.y),
    );
    let mut name_ui = child_ui.new_child(
        egui::UiBuilder::new()
            .max_rect(name_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    let mut tip = format!("{}\n{}", item.name, item.preview_text());
    if !can_execute {
        tip.push_str("\n当前范围没有已连接会话");
    }
    name_ui
        .add(egui::Label::new(RichText::new(&item.name).color(name_color).size(12.5)).truncate())
        .on_hover_text(tip);

    {
        let tools_rect = Rect::from_min_max(
            Pos2::new(inner_rect.max.x - ROW_TOOLS_WIDTH, inner_rect.min.y),
            inner_rect.max,
        );
        let mut tools_ui = child_ui.new_child(
            egui::UiBuilder::new()
                .max_rect(tools_rect)
                .layout(Layout::right_to_left(Align::Center)),
        );
        tools_ui.spacing_mut().item_spacing.x = 2.0;
        if row_hovered {
            if icon_btn(
                &mut tools_ui,
                Vec2::new(18.0, 20.0),
                false,
                TEXT_MUTED,
                TEXT_PRIMARY,
                paint_dots_h,
            )
            .on_hover_text("编辑命令")
            .clicked()
            {
                edit_clicked = true;
            }
            if allow_reorder {
                if icon_btn(
                    &mut tools_ui,
                    Vec2::new(18.0, 20.0),
                    false,
                    TEXT_MUTED,
                    TEXT_PRIMARY,
                    paint_chevron_down,
                )
                .on_hover_text("下移")
                .clicked()
                {
                    move_delta = 1;
                }
                if icon_btn(
                    &mut tools_ui,
                    Vec2::new(18.0, 20.0),
                    false,
                    TEXT_MUTED,
                    TEXT_PRIMARY,
                    paint_chevron_up,
                )
                .on_hover_text("上移")
                .clicked()
                {
                    move_delta = -1;
                }
            }
        } else if is_running {
            mini_tag(&mut tools_ui, "RUN", COLOR_CYAN);
        } else if rz_count > 0 {
            mini_tag(&mut tools_ui, &format!("↑{rz_count}"), COLOR_CYAN);
        } else if is_lua {
            mini_tag(&mut tools_ui, "LUA", COLOR_CYAN);
        } else if matches!(&item.action, Action::Send { enter: false, .. }) {
            mini_tag(&mut tools_ui, "填入", TEXT_MUTED);
        } else {
            mini_tag(&mut tools_ui, "↵", COLOR_ONLINE);
        }
    }

    if matches!(action, CmdPanelAction::None) {
        if star_clicked {
            action = CmdPanelAction::TogglePin(orig_idx);
        } else if move_delta != 0 {
            action = CmdPanelAction::MoveStep {
                idx: orig_idx,
                group: cur_group,
                delta: move_delta,
            };
        } else if edit_clicked {
            state.editor = Some(CmdEditorDraft::from_item(orig_idx, item));
        } else if resp.clicked() {
            action = if can_execute {
                CmdPanelAction::Execute(orig_idx)
            } else {
                CmdPanelAction::NoConnection
            };
        }
    }

    (action, row_hovered)
}

fn mini_tag(ui: &mut egui::Ui, text: &str, accent: Color32) {
    let bg = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 26);
    Frame::NONE
        .fill(bg)
        .corner_radius(CornerRadius::same(3))
        .inner_margin(Margin::symmetric(4, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(accent).monospace().size(9.5));
        });
}
