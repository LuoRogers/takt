use std::path::Path;

use eframe::egui::{
    self, Align, Button, Color32, CornerRadius, CursorIcon, Frame, Key, Layout, Margin, Pos2,
    RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Vec2,
};

use crate::commands::{Action, CommandItem, collect_groups, filter_commands};
use crate::ui::cmd_editor::{CmdEditorDraft, EditorOutcome, show_inline_editor};
use crate::ui::terminal::BG_CANVAS;
use crate::ui::top_bar::{
    BG_BAR, BG_HOVER, COLOR_CONNECTING, COLOR_CYAN, COLOR_IDLE, COLOR_ONLINE, TEXT_MUTED,
    TEXT_PRIMARY,
};

const DRAWER_DEFAULT_WIDTH: f32 = 284.0;
const ROW_HEIGHT: f32 = 30.0;
const INPUT_BORDER: Color32 = Color32::from_rgb(0x28, 0x2E, 0x38);
const DIVIDER_COLOR: Color32 = Color32::from_rgb(0x22, 0x26, 0x2E);

pub struct CmdPanelState {
    pub open: bool,
    pub search: String,
    pub selected_group: Option<String>,
    pub selected_idx: usize,
    pub broadcast: bool,
    pub focus_search_next: bool,
    pub editor: Option<CmdEditorDraft>,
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
        }
    }
}

pub enum CmdPanelAction {
    None,
    Execute(usize),
    TogglePin(usize),
    Upsert(Option<usize>, CommandItem),
    Delete(usize),
    ReturnFocusToTerminal,
}

pub struct CmdPanelOutput {
    pub action: CmdPanelAction,
    pub hover_preview: Option<String>,
}

pub fn show_cmd_panel(
    ui: &mut egui::Ui,
    commands: &[CommandItem],
    state: &mut CmdPanelState,
    running_lua: Option<&Path>,
) -> CmdPanelOutput {
    let mut output = CmdPanelOutput {
        action: CmdPanelAction::None,
        hover_preview: None,
    };

    if let Some(g) = state.selected_group.as_deref()
        && !commands.iter().any(|c| c.group == g)
    {
        state.selected_group = None;
    }

    let groups = collect_groups(commands);
    let filtered = filter_commands(commands, state.selected_group.as_deref(), &state.search);
    if filtered.is_empty() {
        state.selected_idx = 0;
    } else if state.selected_idx >= filtered.len() {
        state.selected_idx = filtered.len() - 1;
    }

    let frame = Frame::NONE
        .fill(BG_BAR)
        .inner_margin(Margin::symmetric(12, 10));

    let panel_resp = egui::Panel::right("takt_cmd_panel")
        .default_size(DRAWER_DEFAULT_WIDTH)
        .size_range(220.0..=420.0)
        .resizable(true)
        .frame(frame)
        .show_separator_line(false)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;

            let (search_action, search_focused) = show_search_bar(ui, state, &filtered);
            if !matches!(search_action, CmdPanelAction::None) {
                output.action = search_action;
            }

            show_group_and_tools_row(ui, commands, &groups, state);

            if let Some(draft) = state.editor.as_mut() {
                match show_inline_editor(ui, draft) {
                    EditorOutcome::None => {}
                    EditorOutcome::Save(idx, item) => {
                        output.action = CmdPanelAction::Upsert(idx, item);
                        state.editor = None;
                    }
                    EditorOutcome::Delete(idx) => {
                        output.action = CmdPanelAction::Delete(idx);
                        state.editor = None;
                    }
                    EditorOutcome::Close => state.editor = None,
                }
            }

            ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    for (vis_idx, (orig_idx, item)) in filtered.iter().enumerate() {
                        let selected = vis_idx == state.selected_idx
                            && (search_focused || !state.search.is_empty());
                        let is_running = matches!(
                            &item.action,
                            Action::Lua { script } if running_lua == Some(script.as_path())
                        );
                        let (row_action, hovered) =
                            show_command_row(ui, *orig_idx, item, selected, is_running, state);
                        if hovered {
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
        Stroke::new(1.0, DIVIDER_COLOR),
    );

    output
}

fn show_search_bar(
    ui: &mut egui::Ui,
    state: &mut CmdPanelState,
    filtered: &[(usize, &CommandItem)],
) -> (CmdPanelAction, bool) {
    let mut action = CmdPanelAction::None;
    let mut is_focused = false;

    Frame::NONE
        .fill(BG_CANVAS)
        .stroke(Stroke::new(1.0, INPUT_BORDER))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(9, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let avail_w = (ui.available_width() - 42.0).max(90.0);
                let edit = TextEdit::singleline(&mut state.search)
                    .frame(Frame::NONE)
                    .desired_width(avail_w)
                    .hint_text(RichText::new("搜索命令...").color(COLOR_IDLE).size(12.5))
                    .font(egui::FontId::proportional(12.5))
                    .text_color(TEXT_PRIMARY);
                let resp = ui.add(edit);

                if state.focus_search_next {
                    resp.request_focus();
                    state.focus_search_next = false;
                }

                is_focused = resp.has_focus();
                if is_focused {
                    if ui.input(|i| i.key_pressed(Key::ArrowDown)) && !filtered.is_empty() {
                        state.selected_idx = (state.selected_idx + 1) % filtered.len();
                    } else if ui.input(|i| i.key_pressed(Key::ArrowUp)) && !filtered.is_empty() {
                        state.selected_idx = state
                            .selected_idx
                            .checked_sub(1)
                            .unwrap_or(filtered.len() - 1);
                    } else if ui.input(|i| i.key_pressed(Key::Escape)) {
                        state.search.clear();
                        state.selected_idx = 0;
                        resp.surrender_focus();
                        action = CmdPanelAction::ReturnFocusToTerminal;
                    }
                }
                if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    if let Some((orig_idx, _)) = filtered.get(state.selected_idx) {
                        action = CmdPanelAction::Execute(*orig_idx);
                    } else {
                        action = CmdPanelAction::ReturnFocusToTerminal;
                    }
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !state.search.is_empty() {
                        if flat_btn(
                            ui,
                            "×",
                            TEXT_MUTED,
                            Color32::TRANSPARENT,
                            13.0,
                            [18.0, 18.0],
                        )
                        .on_hover_text("清空")
                        .clicked()
                        {
                            state.search.clear();
                            state.selected_idx = 0;
                        }
                    } else {
                        ui.label(
                            RichText::new("Ctrl+K")
                                .color(COLOR_IDLE)
                                .monospace()
                                .size(11.0),
                        );
                    }
                });
            });
        });

    (action, is_focused)
}

fn show_group_and_tools_row(
    ui: &mut egui::Ui,
    commands: &[CommandItem],
    groups: &[String],
    state: &mut CmdPanelState,
) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;

        ui.horizontal(|ui| {
            ui.label(RichText::new("分组").color(COLOR_IDLE).size(11.0).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;

                let (bc_color, bc_fill) = if state.broadcast {
                    (COLOR_CONNECTING, BG_HOVER)
                } else {
                    (TEXT_MUTED, Color32::TRANSPARENT)
                };
                let bc_tip = if state.broadcast {
                    "群发已开启（点击关闭）"
                } else {
                    "群发至所有已连接标签"
                };
                if flat_btn(ui, "((•))", bc_color, bc_fill, 11.5, [28.0, 22.0])
                    .on_hover_text(bc_tip)
                    .clicked()
                {
                    state.broadcast = !state.broadcast;
                }
                if flat_btn(
                    ui,
                    "+ 新建",
                    TEXT_MUTED,
                    Color32::TRANSPARENT,
                    11.5,
                    [44.0, 22.0],
                )
                .on_hover_text("新建命令")
                .clicked()
                {
                    state.editor = Some(CmdEditorDraft::new_empty(
                        commands,
                        state.selected_group.as_deref(),
                    ));
                }
            });
        });

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
            if group_capsule(ui, "全部", state.selected_group.is_none()).clicked() {
                state.selected_group = None;
                state.selected_idx = 0;
            }
            for group in groups {
                let active = state.selected_group.as_deref() == Some(group.as_str());
                if group_capsule(ui, group, active).clicked() {
                    state.selected_group = Some(group.clone());
                    state.selected_idx = 0;
                }
            }
        });
    });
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

fn group_capsule(ui: &mut egui::Ui, label: &str, active: bool) -> egui::Response {
    let font_id = egui::FontId::proportional(11.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font_id, TEXT_PRIMARY);
    let size = Vec2::new(galley.size().x + 16.0, 22.0);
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
            INPUT_BORDER,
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
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(11.5),
        fg,
    );
    resp
}

fn show_command_row(
    ui: &mut egui::Ui,
    orig_idx: usize,
    item: &CommandItem,
    kb_selected: bool,
    is_running: bool,
    state: &mut CmdPanelState,
) -> (CmdPanelAction, bool) {
    let avail_w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(avail_w, ROW_HEIGHT), Sense::click());
    if kb_selected {
        resp.scroll_to_me(None);
    }
    let row_hovered = ui
        .ctx()
        .input(|i| i.pointer.hover_pos())
        .is_some_and(|p| rect.contains(p) && ui.ctx().layer_id_at(p) == Some(ui.layer_id()));
    if row_hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    if row_hovered || kb_selected || is_running {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(5), BG_HOVER);
    }

    let mut action = CmdPanelAction::None;
    let mut star_clicked = false;
    let mut edit_clicked = false;

    let inner_rect = rect.shrink2(Vec2::new(8.0, 0.0));
    let mut child_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child_ui.spacing_mut().item_spacing.x = 7.0;

    let (star_char, star_color, star_tip) = if item.pinned {
        ("★", COLOR_CYAN, "取消置顶")
    } else {
        ("☆", COLOR_IDLE, "置顶")
    };
    if flat_btn(
        &mut child_ui,
        star_char,
        star_color,
        Color32::TRANSPARENT,
        12.5,
        [16.0, 20.0],
    )
    .on_hover_text(star_tip)
    .clicked()
    {
        star_clicked = true;
    }

    let rz_count = match &item.action {
        Action::Send { rz_files, .. } => rz_files.len(),
        Action::Lua { .. } => 0,
    };
    let dot_color = match &item.action {
        Action::Lua { .. } => COLOR_CYAN,
        Action::Send { rz_files, .. } if !rz_files.is_empty() => COLOR_CYAN,
        Action::Send { enter: true, .. } => COLOR_ONLINE,
        Action::Send { enter: false, .. } => TEXT_MUTED,
    };
    let (dot_rect, _) = child_ui.allocate_exact_size(Vec2::splat(6.0), Sense::hover());
    let dot_radius = if is_running { 3.5 } else { 2.8 };
    child_ui
        .painter()
        .circle_filled(dot_rect.center(), dot_radius, dot_color);

    let name_color = if row_hovered || kb_selected || is_running {
        TEXT_PRIMARY
    } else {
        Color32::from_rgb(0xC9, 0xD1, 0xD9)
    };
    child_ui
        .add(egui::Label::new(RichText::new(&item.name).color(name_color).size(12.5)).truncate());

    if row_hovered {
        child_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if flat_btn(
                ui,
                "···",
                TEXT_MUTED,
                Color32::TRANSPARENT,
                12.0,
                [22.0, 20.0],
            )
            .on_hover_text("编辑命令")
            .clicked()
            {
                edit_clicked = true;
            }
        });
    } else if rz_count > 0 {
        child_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(format!("↑{rz_count}"))
                    .color(COLOR_CYAN)
                    .monospace()
                    .size(11.0),
            );
        });
    }

    if star_clicked {
        action = CmdPanelAction::TogglePin(orig_idx);
    } else if edit_clicked {
        state.editor = Some(CmdEditorDraft::from_item(orig_idx, item));
    } else if resp.clicked() {
        action = CmdPanelAction::Execute(orig_idx);
    }

    (action, row_hovered)
}
