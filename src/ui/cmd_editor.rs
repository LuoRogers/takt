use std::path::PathBuf;

use eframe::egui::{
    self, Align, Button, Color32, CornerRadius, CursorIcon, Frame, Layout, Margin, RichText,
    Stroke, TextEdit, Vec2,
};

use crate::commands::{Action, CommandItem, next_command_id};
use crate::ui::settings_popover::toggle_checkbox;
use crate::ui::terminal::BG_CANVAS;
use crate::ui::top_bar::{BG_BAR, BG_HOVER, COLOR_ERROR, COLOR_ONLINE, TEXT_MUTED, TEXT_PRIMARY};

const EDITOR_BORDER: Color32 = Color32::from_rgb(0x2D, 0x33, 0x3F);
const HINT_COLOR: Color32 = Color32::from_rgb(0x5C, 0x63, 0x70);

pub struct CmdEditorDraft {
    pub edit_idx: Option<usize>,
    pub id: String,
    pub group: String,
    pub name: String,
    pub pinned: bool,
    pub is_lua: bool,
    pub body: String,
    pub enter: bool,
    pub error: Option<String>,
}

impl CmdEditorDraft {
    pub fn new_empty(commands: &[CommandItem], default_group: Option<&str>) -> Self {
        Self {
            edit_idx: None,
            id: next_command_id(commands),
            group: default_group.unwrap_or("Diag").to_string(),
            name: String::new(),
            pinned: false,
            is_lua: false,
            body: String::new(),
            enter: true,
            error: None,
        }
    }

    pub fn from_item(idx: usize, item: &CommandItem) -> Self {
        let (is_lua, body, enter) = match &item.action {
            Action::Send { text, enter } => (false, text.clone(), *enter),
            Action::Lua { script } => (true, script.to_string_lossy().to_string(), true),
        };
        Self {
            edit_idx: Some(idx),
            id: item.id.clone(),
            group: item.group.clone(),
            name: item.name.clone(),
            pinned: item.pinned,
            is_lua,
            body,
            enter,
            error: None,
        }
    }

    fn build(&self) -> Result<CommandItem, String> {
        let name = self.name.trim();
        let group = self.group.trim();
        let body = self.body.trim();
        if name.is_empty() {
            return Err("Name is required".to_string());
        }
        if group.is_empty() {
            return Err("Group is required".to_string());
        }
        if body.is_empty() {
            return Err("Command / script path is required".to_string());
        }
        let action = if self.is_lua {
            Action::Lua {
                script: PathBuf::from(body),
            }
        } else {
            Action::Send {
                text: self.body.clone(),
                enter: self.enter,
            }
        };
        Ok(CommandItem {
            id: self.id.clone(),
            group: group.to_string(),
            name: name.to_string(),
            pinned: self.pinned,
            action,
        })
    }
}

pub enum EditorOutcome {
    None,
    Save(Option<usize>, CommandItem),
    Delete(usize),
    Close,
}

pub fn show_inline_editor(ui: &mut egui::Ui, draft: &mut CmdEditorDraft) -> EditorOutcome {
    let mut outcome = EditorOutcome::None;

    Frame::NONE
        .fill(BG_CANVAS)
        .stroke(Stroke::new(1.0, EDITOR_BORDER))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 7.0;

            let title = if draft.edit_idx.is_some() {
                "EDIT COMMAND"
            } else {
                "NEW COMMAND"
            };
            ui.label(RichText::new(title).color(HINT_COLOR).size(10.5).strong());

            editor_row(ui, "Name", &mut draft.name, "Tail Vehicle Log");
            editor_row(ui, "Group", &mut draft.group, "Diag");

            ui.horizontal(|ui| {
                ui.add_sized(
                    Vec2::new(50.0, 22.0),
                    egui::Label::new(RichText::new("Type").color(TEXT_MUTED).size(12.0)),
                );
                if type_pill(ui, "Send", !draft.is_lua).clicked() {
                    draft.is_lua = false;
                }
                if type_pill(ui, "Lua", draft.is_lua).clicked() {
                    draft.is_lua = true;
                }
            });

            let (body_label, body_hint) = if draft.is_lua {
                ("Script", "scripts/batch_flash.lua")
            } else {
                ("Cmd", "cat /etc/version")
            };
            editor_row(ui, body_label, &mut draft.body, body_hint);

            if !draft.is_lua {
                toggle_checkbox(ui, &mut draft.enter, "Auto Enter (\\r)", COLOR_ONLINE);
            }

            if let Some(err) = &draft.error {
                ui.label(RichText::new(err).color(COLOR_ERROR).size(11.5));
            }

            ui.add_space(2.0);
            ui.horizontal(|ui| {
                if let Some(idx) = draft.edit_idx {
                    let del_btn =
                        Button::new(RichText::new("Delete").color(COLOR_ERROR).size(12.0))
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE)
                            .min_size(Vec2::new(0.0, 24.0));
                    if ui
                        .add(del_btn)
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        outcome = EditorOutcome::Delete(idx);
                    }
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let save_btn = Button::new(
                        RichText::new("Save")
                            .color(TEXT_PRIMARY)
                            .size(12.0)
                            .strong(),
                    )
                    .fill(BG_HOVER)
                    .stroke(Stroke::new(1.0, EDITOR_BORDER))
                    .corner_radius(CornerRadius::same(4))
                    .min_size(Vec2::new(56.0, 24.0));
                    if ui
                        .add(save_btn)
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        match draft.build() {
                            Ok(item) => outcome = EditorOutcome::Save(draft.edit_idx, item),
                            Err(err) => draft.error = Some(err),
                        }
                    }

                    let cancel_btn =
                        Button::new(RichText::new("Cancel").color(TEXT_MUTED).size(12.0))
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE)
                            .min_size(Vec2::new(48.0, 24.0));
                    if ui
                        .add(cancel_btn)
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        outcome = EditorOutcome::Close;
                    }
                });
            });
        });

    outcome
}

fn type_pill(ui: &mut egui::Ui, label: &str, active: bool) -> egui::Response {
    let (bg, fg) = if active {
        (BG_HOVER, TEXT_PRIMARY)
    } else {
        (Color32::TRANSPARENT, TEXT_MUTED)
    };
    ui.add(
        Button::new(RichText::new(label).color(fg).size(11.5))
            .fill(bg)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(4))
            .min_size(Vec2::new(44.0, 22.0)),
    )
    .on_hover_cursor(CursorIcon::PointingHand)
}

fn editor_row(ui: &mut egui::Ui, label: &str, value: &mut String, hint: &str) {
    ui.horizontal(|ui| {
        ui.add_sized(
            Vec2::new(50.0, 22.0),
            egui::Label::new(RichText::new(label).color(TEXT_MUTED).size(12.0)),
        );
        let w = (ui.available_width() - 12.0).max(100.0);
        Frame::NONE
            .fill(BG_BAR)
            .stroke(Stroke::new(1.0, EDITOR_BORDER))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::symmetric(7, 4))
            .show(ui, |ui| {
                let edit = TextEdit::singleline(value)
                    .frame(Frame::NONE)
                    .desired_width(w)
                    .hint_text(RichText::new(hint).color(HINT_COLOR).size(11.5))
                    .font(egui::FontId::monospace(11.5))
                    .text_color(TEXT_PRIMARY);
                ui.add(edit);
            });
    });
}
