use std::path::PathBuf;
use std::sync::mpsc;

use eframe::egui::{
    self, Align, Button, Color32, CornerRadius, CursorIcon, Frame, Key, Layout, Margin, RichText,
    ScrollArea, Stroke, TextEdit, Vec2,
};

use crate::commands::{Action, CommandItem, next_command_id};
use crate::ui::settings_popover::toggle_checkbox;
use crate::ui::terminal::BG_CANVAS;
use crate::ui::top_bar::{
    BG_BAR, BG_HOVER, COLOR_CYAN, COLOR_ERROR, COLOR_ONLINE, TEXT_MUTED, TEXT_PRIMARY,
};

const EDITOR_BORDER: Color32 = Color32::from_rgb(0x2D, 0x33, 0x3F);
const HINT_COLOR: Color32 = Color32::from_rgb(0x5C, 0x63, 0x70);

enum PickerKind {
    RzFiles(mpsc::Receiver<Option<Vec<PathBuf>>>),
    LuaScript(mpsc::Receiver<Option<PathBuf>>),
}

pub struct CmdEditorDraft {
    pub edit_idx: Option<usize>,
    pub id: String,
    pub group: String,
    pub name: String,
    pub pinned: bool,
    pub is_lua: bool,
    pub body: String,
    pub enter: bool,
    pub rz_files: Vec<PathBuf>,
    pub error: Option<String>,
    confirm_delete: bool,
    picker: Option<PickerKind>,
}

impl CmdEditorDraft {
    pub fn new_empty(commands: &[CommandItem], default_group: Option<&str>) -> Self {
        Self {
            edit_idx: None,
            id: next_command_id(commands),
            group: default_group.unwrap_or("常用").to_string(),
            name: String::new(),
            pinned: false,
            is_lua: false,
            body: String::new(),
            enter: true,
            rz_files: Vec::new(),
            error: None,
            confirm_delete: false,
            picker: None,
        }
    }

    pub fn from_item(idx: usize, item: &CommandItem) -> Self {
        let (is_lua, body, enter, rz_files) = match &item.action {
            Action::Send {
                text,
                enter,
                rz_files,
            } => (false, text.clone(), *enter, rz_files.clone()),
            Action::Lua { script } => {
                (true, script.to_string_lossy().to_string(), true, Vec::new())
            }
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
            rz_files,
            error: None,
            confirm_delete: false,
            picker: None,
        }
    }

    pub fn from_new_item(item: &CommandItem) -> Self {
        let mut draft = Self::from_item(0, item);
        draft.edit_idx = None;
        draft
    }

    fn poll_picker(&mut self) {
        let Some(picker) = &self.picker else {
            return;
        };
        match picker {
            PickerKind::RzFiles(rx) => match rx.try_recv() {
                Ok(Some(paths)) => {
                    for p in paths {
                        if !self.rz_files.contains(&p) {
                            self.rz_files.push(p);
                        }
                    }
                    if !self.rz_files.is_empty() && self.body.trim().is_empty() {
                        self.body = "rz -y".to_string();
                    }
                    self.picker = None;
                }
                Ok(None) | Err(mpsc::TryRecvError::Disconnected) => self.picker = None,
                Err(mpsc::TryRecvError::Empty) => {}
            },
            PickerKind::LuaScript(rx) => match rx.try_recv() {
                Ok(Some(path)) => {
                    self.body = path.to_string_lossy().to_string();
                    self.picker = None;
                }
                Ok(None) | Err(mpsc::TryRecvError::Disconnected) => self.picker = None,
                Err(mpsc::TryRecvError::Empty) => {}
            },
        }
    }

    fn spawn_rz_picker(&mut self, ctx: egui::Context) {
        if self.picker.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.picker = Some(PickerKind::RzFiles(rx));
        std::thread::spawn(move || {
            let picked = rfd::FileDialog::new().pick_files();
            if tx.send(picked).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    fn spawn_lua_picker(&mut self, ctx: egui::Context) {
        if self.picker.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.picker = Some(PickerKind::LuaScript(rx));
        std::thread::spawn(move || {
            let picked = rfd::FileDialog::new()
                .add_filter("Lua 脚本", &["lua"])
                .pick_file();
            if tx.send(picked).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    fn build(&self) -> Result<CommandItem, String> {
        let name = self.name.trim();
        let group = self.group.trim();
        let body = self.body.trim();
        if name.is_empty() {
            return Err("请填写命令名称".to_string());
        }
        if group.is_empty() {
            return Err("请填写分组名称".to_string());
        }
        if body.is_empty() {
            return Err("请填写命令内容或脚本路径".to_string());
        }
        let action = if self.is_lua {
            Action::Lua {
                script: PathBuf::from(body),
            }
        } else {
            Action::Send {
                text: self.body.clone(),
                enter: self.enter,
                rz_files: self.rz_files.clone(),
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

pub fn show_inline_editor(
    ui: &mut egui::Ui,
    draft: &mut CmdEditorDraft,
    existing_groups: &[String],
) -> EditorOutcome {
    draft.poll_picker();
    if draft.picker.is_none()
        && ui
            .ctx()
            .input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
    {
        return EditorOutcome::Close;
    }
    let save_shortcut = draft.picker.is_none()
        && ui
            .ctx()
            .input_mut(|i| i.consume_key(egui::Modifiers::CTRL, Key::Enter));

    let mut outcome = EditorOutcome::None;

    Frame::NONE
        .fill(BG_CANVAS)
        .stroke(Stroke::new(1.0, EDITOR_BORDER))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 7.0;

            ui.horizontal(|ui| {
                let title = if draft.edit_idx.is_some() {
                    "编辑命令"
                } else {
                    "新建命令"
                };
                ui.label(RichText::new(title).color(HINT_COLOR).size(11.0).strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new("Ctrl+Enter 保存 · Esc 取消")
                            .color(HINT_COLOR)
                            .size(10.0),
                    );
                });
            });

            editor_row(ui, "名称", &mut draft.name, "查看系统日志");
            editor_row(ui, "分组", &mut draft.group, "常用");
            if !existing_groups.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                    for g in existing_groups {
                        let active = draft.group.trim() == g;
                        let (bg, fg) = if active {
                            (BG_HOVER, COLOR_CYAN)
                        } else {
                            (BG_BAR, TEXT_MUTED)
                        };
                        let chip = Button::new(RichText::new(g).color(fg).size(10.5))
                            .fill(bg)
                            .stroke(Stroke::new(1.0, EDITOR_BORDER))
                            .corner_radius(CornerRadius::same(3))
                            .min_size(Vec2::new(0.0, 18.0));
                        if ui
                            .add(chip)
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .clicked()
                        {
                            draft.group = g.clone();
                        }
                    }
                });
            }

            ui.horizontal(|ui| {
                ui.add_sized(
                    Vec2::new(42.0, 22.0),
                    egui::Label::new(RichText::new("类型").color(TEXT_MUTED).size(12.0)),
                );
                if type_pill(ui, "发送", !draft.is_lua).clicked() {
                    draft.is_lua = false;
                }
                if type_pill(ui, "Lua", draft.is_lua).clicked() {
                    draft.is_lua = true;
                }
            });

            if draft.is_lua {
                ui.horizontal(|ui| {
                    ui.add_sized(
                        Vec2::new(42.0, 22.0),
                        egui::Label::new(RichText::new("脚本").color(TEXT_MUTED).size(12.0)),
                    );
                    let w = (ui.available_width() - 46.0).max(80.0);
                    Frame::NONE
                        .fill(BG_BAR)
                        .stroke(Stroke::new(1.0, EDITOR_BORDER))
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(Margin::symmetric(7, 4))
                        .show(ui, |ui| {
                            ui.add(
                                TextEdit::singleline(&mut draft.body)
                                    .frame(Frame::NONE)
                                    .desired_width(w)
                                    .hint_text(
                                        RichText::new("scripts/batch_flash.lua")
                                            .color(HINT_COLOR)
                                            .size(11.5),
                                    )
                                    .font(egui::FontId::monospace(11.5))
                                    .text_color(TEXT_PRIMARY),
                            );
                        });
                    let browse = Button::new(RichText::new("…").color(TEXT_PRIMARY).size(12.0))
                        .fill(BG_HOVER)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(4))
                        .min_size(Vec2::new(26.0, 22.0));
                    if ui
                        .add(browse)
                        .on_hover_text("浏览 Lua 脚本...")
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        draft.spawn_lua_picker(ui.ctx().clone());
                    }
                });
            } else {
                multiline_editor_row(
                    ui,
                    "命令",
                    &mut draft.body,
                    "支持多行命令，如：\ncd /var/log\ntail -n 50 syslog",
                );
                toggle_checkbox(ui, &mut draft.enter, "末尾自动回车 (\\r)", COLOR_ONLINE);
                show_rz_files_section(ui, draft);
            }

            if let Some(err) = &draft.error {
                ui.label(RichText::new(err).color(COLOR_ERROR).size(11.5));
            }

            ui.add_space(2.0);
            ui.horizontal(|ui| {
                if let Some(idx) = draft.edit_idx {
                    let (del_text, del_bg) = if draft.confirm_delete {
                        ("确认删除?", Color32::from_rgb(0x3B, 0x1E, 0x22))
                    } else {
                        ("删除", Color32::TRANSPARENT)
                    };
                    let del_btn = Button::new(
                        RichText::new(del_text)
                            .color(COLOR_ERROR)
                            .size(12.0)
                            .strong(),
                    )
                    .fill(del_bg)
                    .stroke(Stroke::NONE)
                    .corner_radius(CornerRadius::same(4))
                    .min_size(Vec2::new(0.0, 24.0));
                    if ui
                        .add(del_btn)
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        if draft.confirm_delete {
                            outcome = EditorOutcome::Delete(idx);
                        } else {
                            draft.confirm_delete = true;
                        }
                    }
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let save_btn = Button::new(
                        RichText::new("保存")
                            .color(TEXT_PRIMARY)
                            .size(12.0)
                            .strong(),
                    )
                    .fill(BG_HOVER)
                    .stroke(Stroke::new(1.0, EDITOR_BORDER))
                    .corner_radius(CornerRadius::same(4))
                    .min_size(Vec2::new(56.0, 24.0));
                    if save_shortcut
                        || ui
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
                        Button::new(RichText::new("取消").color(TEXT_MUTED).size(12.0))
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
            Vec2::new(42.0, 22.0),
            egui::Label::new(RichText::new(label).color(TEXT_MUTED).size(12.0)),
        );
        let w = (ui.available_width() - 14.0).max(100.0);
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

fn show_rz_files_section(ui: &mut egui::Ui, draft: &mut CmdEditorDraft) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("绑定 rz 文件").color(TEXT_MUTED).size(12.0));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let pick_btn = Button::new(RichText::new("+ 选择文件").color(COLOR_CYAN).size(11.5))
                .fill(BG_HOVER)
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(4))
                .min_size(Vec2::new(66.0, 20.0));
            if ui
                .add(pick_btn)
                .on_hover_text("支持多选，触发 rz 时自动按序静默直传")
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
            {
                draft.spawn_rz_picker(ui.ctx().clone());
            }
            if !draft.rz_files.is_empty() {
                let clear_btn = Button::new(RichText::new("清空").color(TEXT_MUTED).size(11.0))
                    .fill(Color32::TRANSPARENT)
                    .stroke(Stroke::NONE)
                    .min_size(Vec2::new(30.0, 20.0));
                if ui
                    .add(clear_btn)
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked()
                {
                    draft.rz_files.clear();
                }
            }
        });
    });

    if !draft.rz_files.is_empty() {
        let mut remove_idx: Option<usize> = None;
        Frame::NONE
            .fill(BG_BAR)
            .stroke(Stroke::new(1.0, EDITOR_BORDER))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::symmetric(6, 4))
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .id_salt("takt_cmd_rz_files_scroll")
                    .max_height(78.0)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        for (idx, path) in draft.rz_files.iter().enumerate() {
                            let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("?");
                            let full = path.display().to_string();
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(fname)
                                            .color(TEXT_PRIMARY)
                                            .monospace()
                                            .size(11.0),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(full);
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let rm = Button::new(
                                        RichText::new("×").color(TEXT_MUTED).size(11.5),
                                    )
                                    .fill(Color32::TRANSPARENT)
                                    .stroke(Stroke::NONE)
                                    .min_size(Vec2::new(16.0, 16.0));
                                    if ui
                                        .add(rm)
                                        .on_hover_text("移除文件")
                                        .on_hover_cursor(CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        remove_idx = Some(idx);
                                    }
                                });
                            });
                        }
                    });
            });
        if let Some(idx) = remove_idx {
            draft.rz_files.remove(idx);
        }
    }
}

fn multiline_editor_row(ui: &mut egui::Ui, label: &str, value: &mut String, hint: &str) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.label(RichText::new(label).color(TEXT_MUTED).size(12.0));
        let w = (ui.available_width() - 14.0).max(140.0);
        Frame::NONE
            .fill(BG_BAR)
            .stroke(Stroke::new(1.0, EDITOR_BORDER))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::symmetric(7, 5))
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .id_salt("takt_cmd_multiline_scroll")
                    .max_height(110.0)
                    .show(ui, |ui| {
                        let edit = TextEdit::multiline(value)
                            .frame(Frame::NONE)
                            .desired_width(w)
                            .desired_rows(3)
                            .hint_text(RichText::new(hint).color(HINT_COLOR).size(11.5))
                            .font(egui::FontId::monospace(11.5))
                            .text_color(TEXT_PRIMARY);
                        ui.add(edit);
                    });
            });
    });
}
