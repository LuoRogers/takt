use std::path::Path;

use eframe::egui::{
    self, Align, Button, Color32, CornerRadius, Frame, Key, Layout, Margin, RichText, ScrollArea,
    Sense, Stroke, TextEdit, Vec2,
};

use crate::commands::{Action, CommandItem, collect_groups, filter_commands};
use crate::ui::cmd_editor::{CmdEditorDraft, EditorOutcome, show_inline_editor};
use crate::ui::terminal::BG_CANVAS;
use crate::ui::top_bar::{
    BG_BAR, BG_HOVER, COLOR_CONNECTING, COLOR_CYAN, COLOR_IDLE, COLOR_ONLINE, TEXT_MUTED,
    TEXT_PRIMARY,
};

const DRAWER_DEFAULT_WIDTH: f32 = 256.0;
const ROW_HEIGHT: f32 = 26.0;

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
        .inner_margin(Margin::symmetric(10, 8));

    egui::Panel::right("takt_cmd_panel")
        .default_size(DRAWER_DEFAULT_WIDTH)
        .size_range(200.0..=380.0)
        .resizable(true)
        .frame(frame)
        .show_separator_line(false)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;

            let search_action = show_search_bar(ui, state, &filtered);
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
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for (vis_idx, (orig_idx, item)) in filtered.iter().enumerate() {
                        let selected = vis_idx == state.selected_idx && !state.search.is_empty();
                        let is_running = matches!(&item.action, Action::Lua { script } if running_lua == Some(script.as_path()));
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

    output
}

fn show_search_bar(
    ui: &mut egui::Ui,
    state: &mut CmdPanelState,
    filtered: &[(usize, &CommandItem)],
) -> CmdPanelAction {
    let mut action = CmdPanelAction::None;

    Frame::NONE
        .fill(BG_CANVAS)
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let avail_w = (ui.available_width() - 40.0).max(80.0);
                let edit = TextEdit::singleline(&mut state.search)
                    .frame(Frame::NONE)
                    .desired_width(avail_w)
                    .hint_text(RichText::new("Search...").color(COLOR_IDLE).size(12.5))
                    .font(egui::FontId::proportional(12.5))
                    .text_color(TEXT_PRIMARY);
                let resp = ui.add(edit);

                if state.focus_search_next {
                    resp.request_focus();
                    state.focus_search_next = false;
                }

                if resp.has_focus() {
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
                    ui.label(
                        RichText::new("Ctrl+K")
                            .color(COLOR_IDLE)
                            .monospace()
                            .size(11.0),
                    );
                });
            });
        });

    action
}

fn show_group_and_tools_row(
    ui: &mut egui::Ui,
    commands: &[CommandItem],
    groups: &[String],
    state: &mut CmdPanelState,
) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);

        let all_active = state.selected_group.is_none();
        if group_capsule(ui, "All", all_active).clicked() {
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

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;

            let (bc_color, bc_fill) = if state.broadcast {
                (COLOR_CONNECTING, BG_HOVER)
            } else {
                (TEXT_MUTED, Color32::TRANSPARENT)
            };
            if flat_btn(ui, "((•))", bc_color, bc_fill, 11.5, [26.0, 20.0]).clicked() {
                state.broadcast = !state.broadcast;
            }
            if flat_btn(
                ui,
                "+",
                TEXT_MUTED,
                Color32::TRANSPARENT,
                13.5,
                [20.0, 20.0],
            )
            .clicked()
            {
                state.editor = Some(CmdEditorDraft::new_empty(
                    commands,
                    state.selected_group.as_deref(),
                ));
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
}

fn group_capsule(ui: &mut egui::Ui, label: &str, active: bool) -> egui::Response {
    let (bg, fg) = if active {
        (BG_HOVER, TEXT_PRIMARY)
    } else {
        (Color32::TRANSPARENT, TEXT_MUTED)
    };
    flat_btn(ui, label, fg, bg, 11.5, [0.0, 20.0])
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
    let hovered = resp.hovered();

    if hovered || kb_selected || is_running {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), BG_HOVER);
    }

    let mut action = CmdPanelAction::None;
    let mut star_clicked = false;
    let mut edit_clicked = false;

    let inner_rect = rect.shrink2(Vec2::new(6.0, 0.0));
    let mut child_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child_ui.spacing_mut().item_spacing.x = 6.0;

    let (star_char, star_color) = if item.pinned {
        ("★", COLOR_CYAN)
    } else {
        ("☆", COLOR_IDLE)
    };
    if flat_btn(
        &mut child_ui,
        star_char,
        star_color,
        Color32::TRANSPARENT,
        12.0,
        [14.0, 18.0],
    )
    .clicked()
    {
        star_clicked = true;
    }

    let dot_color = match &item.action {
        Action::Lua { .. } => COLOR_CYAN,
        Action::Send { enter: true, .. } => COLOR_ONLINE,
        Action::Send { enter: false, .. } => TEXT_MUTED,
    };
    let (dot_rect, _) = child_ui.allocate_exact_size(Vec2::splat(6.0), Sense::hover());
    let dot_radius = if is_running { 3.5 } else { 2.8 };
    child_ui
        .painter()
        .circle_filled(dot_rect.center(), dot_radius, dot_color);

    let name_color = if hovered || kb_selected {
        TEXT_PRIMARY
    } else {
        Color32::from_rgb(0xC9, 0xD1, 0xD9)
    };
    child_ui
        .add(egui::Label::new(RichText::new(&item.name).color(name_color).size(12.5)).truncate());

    if hovered {
        child_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if flat_btn(
                ui,
                "✎",
                TEXT_MUTED,
                Color32::TRANSPARENT,
                11.5,
                [16.0, 18.0],
            )
            .clicked()
            {
                edit_clicked = true;
            }
        });
    }

    if star_clicked {
        action = CmdPanelAction::TogglePin(orig_idx);
    } else if edit_clicked {
        state.editor = Some(CmdEditorDraft::from_item(orig_idx, item));
    } else if resp.clicked() {
        action = CmdPanelAction::Execute(orig_idx);
    }

    let row_hovered = hovered || ui.rect_contains_pointer(rect);
    (action, row_hovered)
}
