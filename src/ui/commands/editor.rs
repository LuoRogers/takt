use std::path::PathBuf;
use std::sync::mpsc;

use eframe::egui::{
    self, Align, Button, Color32, CornerRadius, CursorIcon, Frame, Id, Key, Layout, Margin,
    RichText, ScrollArea, Stroke, TextEdit, Vec2,
};

use crate::commands::{Action, CommandItem, next_command_id};
use crate::ui::icons::{icon_btn, paint_cross, paint_folder};
use crate::ui::terminal::BG_CANVAS;
use crate::ui::widgets::{
    BORDER_INPUT, BORDER_POPOVER, DANGER_BG, SURFACE_ELEVATED, ghost_btn, hairline_h, input_frame,
    primary_btn, segmented_two, toggle_switch,
};
use crate::ui::window::top_bar::{
    BG_BAR, BG_HOVER, COLOR_CYAN, COLOR_ERROR, COLOR_ONLINE, TEXT_MUTED, TEXT_PRIMARY,
};

const HINT_COLOR: Color32 = Color32::from_rgb(0x5C, 0x63, 0x70);

enum PickerKind {
    RzFiles(mpsc::Receiver<Option<Vec<PathBuf>>>),
    LuaScript(mpsc::Receiver<Option<PathBuf>>),
}

#[derive(PartialEq)]
struct DraftSnapshot {
    group: String,
    name: String,
    pinned: bool,
    is_lua: bool,
    body: String,
    enter: bool,
    rz_files: Vec<PathBuf>,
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
    confirm_discard: bool,
    focus_name_next: bool,
    baseline: DraftSnapshot,
    picker: Option<PickerKind>,
}

impl CmdEditorDraft {
    fn snapshot(&self) -> DraftSnapshot {
        DraftSnapshot {
            group: self.group.clone(),
            name: self.name.clone(),
            pinned: self.pinned,
            is_lua: self.is_lua,
            body: self.body.clone(),
            enter: self.enter,
            rz_files: self.rz_files.clone(),
        }
    }

    fn is_dirty(&self) -> bool {
        self.snapshot() != self.baseline
    }

    pub fn new_empty(commands: &[CommandItem], default_group: Option<&str>) -> Self {
        let mut draft = Self {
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
            confirm_discard: false,
            focus_name_next: true,
            baseline: DraftSnapshot {
                group: String::new(),
                name: String::new(),
                pinned: false,
                is_lua: false,
                body: String::new(),
                enter: true,
                rz_files: Vec::new(),
            },
            picker: None,
        };
        draft.baseline = draft.snapshot();
        draft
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
        let mut draft = Self {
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
            confirm_discard: false,
            focus_name_next: false,
            baseline: DraftSnapshot {
                group: String::new(),
                name: String::new(),
                pinned: false,
                is_lua: false,
                body: String::new(),
                enter: true,
                rz_files: Vec::new(),
            },
            picker: None,
        };
        draft.baseline = draft.snapshot();
        draft
    }

    pub fn from_new_item(item: &CommandItem) -> Self {
        let mut draft = Self::from_item(0, item);
        draft.edit_idx = None;
        draft.focus_name_next = true;
        draft
    }

    pub fn from_item_for_delete(idx: usize, item: &CommandItem) -> Self {
        let mut draft = Self::from_item(idx, item);
        draft.confirm_delete = true;
        draft
    }

    fn request_close(&mut self) {
        if self.is_dirty() && !self.confirm_discard {
            self.confirm_discard = true;
        }
    }

    fn can_close(&self) -> bool {
        !self.is_dirty() || self.confirm_discard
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
    if draft.error.is_some() && draft.build().is_ok() {
        draft.error = None;
    }
    if draft.picker.is_none()
        && ui
            .ctx()
            .input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
    {
        if draft.can_close() {
            return EditorOutcome::Close;
        }
        draft.request_close();
    }
    let save_shortcut = draft.picker.is_none()
        && ui
            .ctx()
            .input_mut(|i| i.consume_key(egui::Modifiers::CTRL, Key::Enter));

    let mut outcome = EditorOutcome::None;

    Frame::NONE
        .fill(SURFACE_ELEVATED)
        .stroke(Stroke::new(1.0, BORDER_POPOVER))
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
                ui.label(RichText::new(title).color(TEXT_PRIMARY).size(12.0).strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if icon_btn(
                        ui,
                        Vec2::splat(20.0),
                        false,
                        TEXT_MUTED,
                        TEXT_PRIMARY,
                        paint_cross,
                    )
                    .on_hover_text("关闭 (Esc)")
                    .clicked()
                    {
                        if draft.can_close() {
                            outcome = EditorOutcome::Close;
                        } else {
                            draft.request_close();
                        }
                    }
                    ui.label(
                        RichText::new("Ctrl+Enter 保存")
                            .color(HINT_COLOR)
                            .size(10.0),
                    );
                });
            });

            hairline_h(ui);

            let name_response = editor_row(
                ui,
                &draft.id,
                "名称",
                "cmd_name",
                &mut draft.name,
                "查看系统日志",
            );
            if draft.focus_name_next {
                draft.focus_name_next = false;
                name_response.request_focus();
            }
            editor_row(ui, &draft.id, "分组", "cmd_group", &mut draft.group, "常用");
            if !existing_groups.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                    let max_chip_width = ui.available_width();
                    for g in existing_groups {
                        let active = draft.group.trim() == g;
                        let (bg, fg) = if active {
                            (BG_HOVER, COLOR_CYAN)
                        } else {
                            (BG_BAR, TEXT_MUTED)
                        };
                        let chip = Button::new(RichText::new(g).color(fg).size(10.5))
                            .fill(bg)
                            .stroke(Stroke::new(1.0, BORDER_INPUT))
                            .corner_radius(CornerRadius::same(3))
                            .truncate();
                        let text_width = ui
                            .painter()
                            .layout_no_wrap(g.clone(), egui::FontId::proportional(10.5), fg)
                            .size()
                            .x;
                        if ui
                            .add_sized(
                                Vec2::new((text_width + 16.0).min(max_chip_width), 18.0),
                                chip,
                            )
                            .on_hover_text(g)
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
                    Vec2::new(40.0, 24.0),
                    egui::Label::new(RichText::new("类型").color(TEXT_MUTED).size(12.0)),
                );
                segmented_two(ui, "发送", "Lua", &mut draft.is_lua);
            });

            if draft.is_lua {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.add_sized(
                        Vec2::new(40.0, 24.0),
                        egui::Label::new(RichText::new("脚本").color(TEXT_MUTED).size(12.0)),
                    );
                    let id = Id::new(("takt_cmd_lua_path", draft.id.as_str()));
                    let focused = ui.ctx().memory(|m| m.has_focus(id));
                    let w = (ui.available_width() - 26.0 - 6.0).max(24.0);
                    ui.add(
                        TextEdit::singleline(&mut draft.body)
                            .id(id)
                            .frame(input_frame(BG_CANVAS, focused, 4, Margin::symmetric(7, 4)))
                            .desired_width(w)
                            .hint_text(
                                RichText::new("scripts/batch_flash.lua")
                                    .color(HINT_COLOR)
                                    .size(11.5),
                            )
                            .font(egui::FontId::monospace(11.5))
                            .text_color(TEXT_PRIMARY),
                    );
                    if icon_btn(
                        ui,
                        Vec2::new(26.0, 24.0),
                        false,
                        TEXT_MUTED,
                        COLOR_CYAN,
                        paint_folder,
                    )
                    .on_hover_text("浏览 Lua 脚本...")
                    .clicked()
                    {
                        draft.spawn_lua_picker(ui.ctx().clone());
                    }
                });
            } else {
                multiline_editor_row(
                    ui,
                    &draft.id,
                    "命令",
                    &mut draft.body,
                    "支持多行命令，如：\ncd /var/log\ntail -n 50 syslog",
                );
                toggle_switch(ui, &mut draft.enter, "末尾自动回车 (\\r)", COLOR_ONLINE);
                show_rz_files_section(ui, draft);
            }

            if let Some(err) = &draft.error {
                ui.label(RichText::new(err).color(COLOR_ERROR).size(11.5));
            }
            if draft.confirm_discard {
                ui.label(
                    RichText::new("有未保存更改，再按一次 Esc 或点击关闭将放弃")
                        .color(COLOR_ERROR)
                        .size(11.5),
                );
            }

            hairline_h(ui);

            ui.horizontal(|ui| {
                if let Some(idx) = draft.edit_idx {
                    let (del_text, del_bg) = if draft.confirm_delete {
                        ("确认", DANGER_BG)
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
                        .on_hover_text(if draft.confirm_delete {
                            "再次点击删除命令"
                        } else {
                            "删除命令"
                        })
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
                    let save_clicked = primary_btn(ui, "保存", [58.0, 24.0]).clicked();
                    if save_shortcut || save_clicked {
                        match draft.build() {
                            Ok(item) => outcome = EditorOutcome::Save(draft.edit_idx, item),
                            Err(err) => draft.error = Some(err),
                        }
                    }
                    if ghost_btn(ui, "取消", TEXT_MUTED, [46.0, 24.0]).clicked() {
                        if draft.can_close() {
                            outcome = EditorOutcome::Close;
                        } else {
                            draft.request_close();
                        }
                    }
                });
            });
        });

    outcome
}

fn editor_row(
    ui: &mut egui::Ui,
    draft_id: &str,
    label: &str,
    id_salt: &str,
    value: &mut String,
    hint: &str,
) -> egui::Response {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.add_sized(
            Vec2::new(40.0, 24.0),
            egui::Label::new(RichText::new(label).color(TEXT_MUTED).size(12.0)),
        );
        let id = Id::new(("takt_cmd_ed", id_salt, draft_id));
        let focused = ui.ctx().memory(|m| m.has_focus(id));
        let edit = TextEdit::singleline(value)
            .id(id)
            .frame(input_frame(BG_CANVAS, focused, 4, Margin::symmetric(7, 4)))
            .desired_width(ui.available_width())
            .hint_text(RichText::new(hint).color(HINT_COLOR).size(11.5))
            .font(egui::FontId::monospace(11.5))
            .text_color(TEXT_PRIMARY);
        ui.add(edit)
    })
    .inner
}

fn show_rz_files_section(ui: &mut egui::Ui, draft: &mut CmdEditorDraft) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label(RichText::new("绑定 rz 文件").color(TEXT_MUTED).size(12.0));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let pick_btn = Button::new(RichText::new("选择文件").color(COLOR_CYAN).size(11.5))
                .fill(BG_HOVER)
                .stroke(Stroke::new(1.0, BORDER_INPUT))
                .corner_radius(CornerRadius::same(4))
                .min_size(Vec2::new(60.0, 21.0));
            if ui
                .add(pick_btn)
                .on_hover_text("支持多选，触发 rz 时自动按序静默直传")
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
            {
                draft.spawn_rz_picker(ui.ctx().clone());
            }
            if !draft.rz_files.is_empty()
                && ghost_btn(ui, "清空", TEXT_MUTED, [32.0, 21.0]).clicked()
            {
                draft.rz_files.clear();
            }
        });
    });

    if !draft.rz_files.is_empty() {
        let mut remove_idx: Option<usize> = None;
        Frame::NONE
            .fill(BG_CANVAS)
            .stroke(Stroke::new(1.0, BORDER_INPUT))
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
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if icon_btn(
                                        ui,
                                        Vec2::splat(16.0),
                                        false,
                                        TEXT_MUTED,
                                        COLOR_ERROR,
                                        paint_cross,
                                    )
                                    .on_hover_text("移除文件")
                                    .clicked()
                                    {
                                        remove_idx = Some(idx);
                                    }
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

fn multiline_editor_row(
    ui: &mut egui::Ui,
    draft_id: &str,
    label: &str,
    value: &mut String,
    hint: &str,
) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.label(RichText::new(label).color(TEXT_MUTED).size(12.0));
        let id = Id::new(("takt_cmd_body_multiline", draft_id));
        let focused = ui.ctx().memory(|m| m.has_focus(id));
        input_frame(BG_CANVAS, focused, 4, Margin::symmetric(7, 5)).show(ui, |ui| {
            ScrollArea::vertical()
                .id_salt("takt_cmd_multiline_scroll")
                .max_height(110.0)
                .show(ui, |ui| {
                    let edit = TextEdit::multiline(value)
                        .id(id)
                        .frame(Frame::NONE)
                        .desired_width(ui.available_width())
                        .desired_rows(3)
                        .hint_text(RichText::new(hint).color(HINT_COLOR).size(11.5))
                        .font(egui::FontId::monospace(11.5))
                        .text_color(TEXT_PRIMARY);
                    ui.add(edit);
                });
        });
    });
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::CmdEditorDraft;
    use crate::commands::{Action, CommandItem, duplicate_command};

    fn sample() -> CommandItem {
        CommandItem {
            id: "cmd_001".to_string(),
            group: "Diag".to_string(),
            name: "Check".to_string(),
            pinned: false,
            action: Action::Send {
                text: "uname -a".to_string(),
                enter: true,
                rz_files: Vec::new(),
            },
        }
    }

    #[test]
    fn dirty_draft_requires_a_second_close_request() {
        let mut draft = CmdEditorDraft::from_item(0, &sample());
        assert!(!draft.is_dirty());
        assert!(draft.can_close());

        draft.name.push_str(" host");
        assert!(draft.is_dirty());
        assert!(!draft.can_close());
        draft.request_close();
        assert!(draft.confirm_discard);
        assert!(draft.can_close());
    }

    #[test]
    fn new_copy_and_delete_drafts_start_in_the_right_state() {
        let commands = vec![sample()];
        let new_draft = CmdEditorDraft::new_empty(&commands, Some("Diag"));
        assert_eq!(new_draft.id, "cmd_002");
        assert_eq!(new_draft.group, "Diag");
        assert!(new_draft.focus_name_next);
        assert!(!new_draft.is_dirty());

        let copy = duplicate_command(&commands, 0).expect("copy");
        let copy_draft = CmdEditorDraft::from_new_item(&copy);
        assert_eq!(copy_draft.edit_idx, None);
        assert!(copy_draft.focus_name_next);
        assert_eq!(copy_draft.id, copy.id);

        let delete_draft = CmdEditorDraft::from_item_for_delete(0, &commands[0]);
        assert!(delete_draft.confirm_delete);
        assert!(!delete_draft.is_dirty());

        let mut lua = sample();
        lua.action = Action::Lua {
            script: PathBuf::from("scripts/check.lua"),
        };
        let lua_draft = CmdEditorDraft::from_item(0, &lua);
        assert!(lua_draft.is_lua);
        assert!(!lua_draft.is_dirty());
        assert!(lua_draft.build().is_ok());
    }
}
