use std::path::PathBuf;
use std::sync::mpsc;

use eframe::egui::{
    self, Align, Color32, CursorIcon, Frame, Id, Key, Layout, Margin, RichText, ScrollArea, Stroke,
    TextEdit, Vec2,
};

use crate::config::{ConnectionConfig, resolve_target};
use crate::connections::SavedConnection;
use crate::ui::icons::{icon_btn, paint_cross, paint_eye, paint_folder};
use crate::ui::terminal::BG_CANVAS;
use crate::ui::widgets::{
    BORDER_POPOVER, DANGER_BG, SURFACE_ELEVATED, ghost_btn, hairline_h, input_frame, primary_btn,
};
use crate::ui::window::top_bar::{COLOR_CYAN, COLOR_ERROR, TEXT_MUTED, TEXT_PRIMARY};

const HINT_COLOR: Color32 = Color32::from_rgb(0x5C, 0x63, 0x70);
const FIELD_TRAILING_WIDTH: f32 = 36.0;

enum PickerKind {
    IdentityFile,
    LoginScript,
}

type PickerSlot = (PickerKind, mpsc::Receiver<Option<PathBuf>>);

#[derive(PartialEq)]
struct DraftSnapshot {
    name: String,
    host: String,
    port_text: String,
    username: String,
    password: String,
    identity_file: String,
    login_script: String,
}

pub struct ConnectionDraft {
    pub edit_idx: Option<usize>,
    pub name: String,
    pub host: String,
    pub port_text: String,
    pub username: String,
    pub password: String,
    pub show_password: bool,
    pub identity_file: String,
    pub login_script: String,
    pub error: Option<String>,
    confirm_delete: bool,
    confirm_discard: bool,
    focus_name_next: bool,
    baseline: DraftSnapshot,
    picker: Option<PickerSlot>,
}

impl ConnectionDraft {
    pub fn new(defaults: &ConnectionConfig) -> Self {
        let mut draft = Self {
            edit_idx: None,
            name: String::new(),
            host: String::new(),
            port_text: defaults.default_port.to_string(),
            username: defaults.username.trim().to_string(),
            password: defaults.password.clone(),
            show_password: false,
            identity_file: defaults.identity_file.trim().to_string(),
            login_script: defaults.login_script.trim().to_string(),
            error: None,
            confirm_delete: false,
            confirm_discard: false,
            focus_name_next: true,
            baseline: DraftSnapshot {
                name: String::new(),
                host: String::new(),
                port_text: defaults.default_port.to_string(),
                username: defaults.username.trim().to_string(),
                password: defaults.password.clone(),
                identity_file: defaults.identity_file.trim().to_string(),
                login_script: defaults.login_script.trim().to_string(),
            },
            picker: None,
        };
        draft.baseline = draft.snapshot();
        draft
    }

    pub fn from_saved(
        idx: usize,
        connection: &SavedConnection,
        defaults: &ConnectionConfig,
    ) -> Self {
        let mut draft = Self::new(defaults);
        draft.edit_idx = Some(idx);
        draft.name = connection.name.clone();
        draft.host = connection.host.clone();
        draft.port_text = connection
            .port
            .map(|port| port.to_string())
            .unwrap_or_else(|| defaults.default_port.to_string());
        draft.username = connection
            .username
            .as_deref()
            .map(str::trim)
            .map(str::to_string)
            .unwrap_or_else(|| defaults.username.trim().to_string());
        draft.password = connection
            .password
            .clone()
            .unwrap_or_else(|| defaults.password.clone());
        draft.identity_file = connection
            .identity_file
            .as_deref()
            .map(str::trim)
            .map(str::to_string)
            .unwrap_or_else(|| defaults.identity_file.trim().to_string());
        draft.login_script = connection
            .login_script
            .as_deref()
            .map(str::trim)
            .map(str::to_string)
            .unwrap_or_else(|| defaults.login_script.trim().to_string());
        draft.focus_name_next = false;
        draft.baseline = draft.snapshot();
        draft
    }

    pub fn from_target_input(raw_input: &str, defaults: &ConnectionConfig) -> Self {
        let mut draft = Self::new(defaults);
        if let Ok(resolved) = resolve_target(raw_input, &defaults.ip_prefix, defaults.default_port)
        {
            draft.host = resolved.host;
            draft.port_text = resolved.port.to_string();
            if let Some(username) = resolved.username {
                draft.username = username;
            }
        } else {
            draft.host = raw_input.trim().to_string();
        }
        draft.baseline = draft.snapshot();
        draft
    }

    fn snapshot(&self) -> DraftSnapshot {
        DraftSnapshot {
            name: self.name.clone(),
            host: self.host.clone(),
            port_text: self.port_text.clone(),
            username: self.username.clone(),
            password: self.password.clone(),
            identity_file: self.identity_file.clone(),
            login_script: self.login_script.clone(),
        }
    }

    fn is_dirty(&self) -> bool {
        self.snapshot() != self.baseline
    }

    fn can_close(&self) -> bool {
        !self.is_dirty() || self.confirm_discard
    }

    fn request_close(&mut self) {
        if self.is_dirty() && !self.confirm_discard {
            self.confirm_discard = true;
        }
    }

    fn poll_picker(&mut self) {
        let Some((kind, rx)) = &self.picker else {
            return;
        };
        match rx.try_recv() {
            Ok(Some(path)) => {
                let text = path.to_string_lossy().to_string();
                match kind {
                    PickerKind::IdentityFile => self.identity_file = text,
                    PickerKind::LoginScript => self.login_script = text,
                }
                self.picker = None;
            }
            Ok(None) | Err(mpsc::TryRecvError::Disconnected) => self.picker = None,
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    fn spawn_picker(&mut self, kind: PickerKind, ctx: egui::Context) {
        if self.picker.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let lua_only = matches!(kind, PickerKind::LoginScript);
        self.picker = Some((kind, rx));
        std::thread::spawn(move || {
            let dialog = rfd::FileDialog::new();
            let dialog = if lua_only {
                dialog.add_filter("Lua 脚本", &["lua"])
            } else {
                dialog
            };
            let picked = dialog.pick_file();
            if tx.send(picked).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    fn build(
        &self,
        defaults: &ConnectionConfig,
        connections: &[SavedConnection],
    ) -> Result<SavedConnection, String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("请填写连接名称".to_string());
        }
        if connections.iter().enumerate().any(|(idx, item)| {
            Some(idx) != self.edit_idx && item.name.trim().eq_ignore_ascii_case(name)
        }) {
            return Err("连接名称已存在".to_string());
        }

        let raw_host = self.host.trim();
        if raw_host.is_empty() {
            return Err("请填写地址".to_string());
        }
        if raw_host.contains('@') {
            return Err("地址只填 IP 或主机名，用户名请填在用户名栏".to_string());
        }
        if raw_host.contains(':') {
            return Err("地址只填 IP 或主机名，端口请填在端口栏".to_string());
        }
        let host = resolve_target(raw_host, &defaults.ip_prefix, defaults.default_port)
            .map_err(|err| format!("地址无效: {err}"))?
            .host;

        let port_text = self.port_text.trim();
        let port = if port_text.is_empty() {
            defaults.default_port
        } else {
            port_text
                .parse::<u16>()
                .ok()
                .filter(|value| *value > 0)
                .ok_or_else(|| "端口范围为 1–65535".to_string())?
        };
        let username = self.username.trim();
        if username.is_empty() {
            return Err("请填写用户名".to_string());
        }

        Ok(SavedConnection {
            name: name.to_string(),
            host,
            port: Some(port),
            username: Some(username.to_string()),
            password: Some(self.password.clone()),
            identity_file: Some(self.identity_file.trim().to_string()),
            login_script: Some(self.login_script.trim().to_string()),
        })
    }
}

pub enum ConnectionViewOutcome {
    None,
    Save(Option<usize>, SavedConnection),
    Delete(usize),
    Cancel,
}

pub fn show_connection_view(
    ui: &mut egui::Ui,
    draft: &mut ConnectionDraft,
    defaults: &ConnectionConfig,
    connections: &[SavedConnection],
) -> ConnectionViewOutcome {
    draft.poll_picker();
    if draft.error.is_some() {
        draft.error = draft.build(defaults, connections).err();
    }
    let shortcuts_available = draft.picker.is_none();
    if shortcuts_available
        && ui
            .ctx()
            .input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
    {
        if draft.can_close() {
            return ConnectionViewOutcome::Cancel;
        }
        draft.request_close();
    }
    let mut outcome = ConnectionViewOutcome::None;
    let save_shortcut = shortcuts_available
        && ui
            .ctx()
            .input_mut(|i| i.consume_key(egui::Modifiers::CTRL, Key::Enter));

    let port_hint = "1–65535".to_string();
    let username_hint = "SSH 用户名".to_string();
    let identity_hint = "可选：C:/keys/id_ed25519".to_string();
    let login_hint = "可选：scripts/login_sudo.lua".to_string();

    ScrollArea::vertical()
        .id_salt("takt_connection_editor_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let card_width = 600.0_f32.min((ui.available_width() - 24.0).max(0.0));
            ui.vertical_centered(|ui| {
                ui.add_space(12.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(card_width, 0.0),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        Frame::NONE
                            .fill(SURFACE_ELEVATED)
                            .stroke(Stroke::new(1.0, BORDER_POPOVER))
                            .corner_radius(egui::CornerRadius::same(6))
                            .inner_margin(Margin::same(16))
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 9.0;
                                let mut save_requested = save_shortcut;
                                let mut pick_identity = false;
                                let mut pick_login = false;

                                let title = if draft.edit_idx.is_some() {
                                    "编辑连接"
                                } else {
                                    "新建连接"
                                };
                                egui::Sides::new().height(26.0).shrink_left().show(
                                    ui,
                                    |ui| {
                                        ui.label(
                                            RichText::new(title)
                                                .color(TEXT_PRIMARY)
                                                .size(15.0)
                                                .strong(),
                                        );
                                    },
                                    |ui| {
                                        if icon_btn(
                                            ui,
                                            Vec2::splat(22.0),
                                            false,
                                            TEXT_MUTED,
                                            TEXT_PRIMARY,
                                            paint_cross,
                                        )
                                        .on_hover_text("关闭 (Esc)")
                                        .clicked()
                                        {
                                            if draft.can_close() {
                                                outcome = ConnectionViewOutcome::Cancel;
                                            } else {
                                                draft.request_close();
                                            }
                                        }
                                    },
                                );
                                hairline_h(ui);

                                let name_resp = form_row(ui, "名称", |ui| {
                                    let width = field_width(ui);
                                    input_field(
                                        ui,
                                        "name",
                                        width,
                                        &mut draft.name,
                                        "CBOX / EBOX-1F",
                                        false,
                                    )
                                });
                                if draft.focus_name_next {
                                    draft.focus_name_next = false;
                                    name_resp.request_focus();
                                }
                                form_row(ui, "地址", |ui| {
                                    let width = field_width(ui);
                                    input_field(
                                        ui,
                                        "host",
                                        width,
                                        &mut draft.host,
                                        "192.168.10.25 / 短码",
                                        false,
                                    );
                                });
                                form_row(ui, "端口", |ui| {
                                    let width = field_width(ui);
                                    input_field(
                                        ui,
                                        "port",
                                        width,
                                        &mut draft.port_text,
                                        &port_hint,
                                        false,
                                    );
                                });

                                ui.add_space(2.0);
                                hairline_h(ui);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    ui.allocate_ui_with_layout(
                                        Vec2::new(72.0, 22.0),
                                        Layout::right_to_left(Align::Center),
                                        |ui| {
                                            ui.label(
                                                RichText::new("登录配置")
                                                    .color(TEXT_MUTED)
                                                    .size(11.5)
                                                    .strong(),
                                            );
                                        },
                                    );
                                });

                                form_row(ui, "用户名", |ui| {
                                    let width = field_width(ui);
                                    input_field(
                                        ui,
                                        "username",
                                        width,
                                        &mut draft.username,
                                        &username_hint,
                                        false,
                                    );
                                });
                                let masked = !draft.show_password;
                                let mut toggle_password = false;
                                form_row(ui, "密码", |ui| {
                                    let width = field_width(ui);
                                    input_field(
                                        ui,
                                        "password",
                                        width,
                                        &mut draft.password,
                                        "SSH 密码（可为空）",
                                        masked,
                                    );
                                    let tip = if draft.show_password {
                                        "隐藏密码"
                                    } else {
                                        "显示密码"
                                    };
                                    if icon_btn(
                                        ui,
                                        Vec2::new(28.0, 26.0),
                                        draft.show_password,
                                        TEXT_MUTED,
                                        COLOR_CYAN,
                                        |p, c, col| paint_eye(p, c, col, draft.show_password),
                                    )
                                    .on_hover_text(tip)
                                    .clicked()
                                    {
                                        toggle_password = true;
                                    }
                                });
                                if toggle_password {
                                    draft.show_password = !draft.show_password;
                                }
                                form_row(ui, "私钥文件", |ui| {
                                    let width = field_width(ui);
                                    input_field(
                                        ui,
                                        "identity_file",
                                        width,
                                        &mut draft.identity_file,
                                        &identity_hint,
                                        false,
                                    );
                                    if icon_btn(
                                        ui,
                                        Vec2::new(28.0, 26.0),
                                        false,
                                        TEXT_MUTED,
                                        COLOR_CYAN,
                                        paint_folder,
                                    )
                                    .on_hover_text("浏览私钥文件...")
                                    .clicked()
                                    {
                                        pick_identity = true;
                                    }
                                });
                                form_row(ui, "登录脚本", |ui| {
                                    let width = field_width(ui);
                                    input_field(
                                        ui,
                                        "login_script",
                                        width,
                                        &mut draft.login_script,
                                        &login_hint,
                                        false,
                                    );
                                    if icon_btn(
                                        ui,
                                        Vec2::new(28.0, 26.0),
                                        false,
                                        TEXT_MUTED,
                                        COLOR_CYAN,
                                        paint_folder,
                                    )
                                    .on_hover_text("浏览登录脚本...")
                                    .clicked()
                                    {
                                        pick_login = true;
                                    }
                                });

                                if let Some(err) = &draft.error {
                                    ui.label(RichText::new(err).color(COLOR_ERROR).size(11.5));
                                }
                                if draft.confirm_discard {
                                    ui.label(
                                        RichText::new(
                                            "有未保存更改，再按一次 Esc 或点击关闭将放弃",
                                        )
                                        .color(COLOR_ERROR)
                                        .size(11.5),
                                    );
                                }

                                hairline_h(ui);
                                ui.horizontal(|ui| {
                                    if let Some(idx) = draft.edit_idx {
                                        let (label, bg) = if draft.confirm_delete {
                                            ("确认删除", DANGER_BG)
                                        } else {
                                            ("删除", Color32::TRANSPARENT)
                                        };
                                        let button = egui::Button::new(
                                            RichText::new(label)
                                                .color(COLOR_ERROR)
                                                .size(12.0)
                                                .strong(),
                                        )
                                        .fill(bg)
                                        .stroke(Stroke::NONE)
                                        .corner_radius(egui::CornerRadius::same(4))
                                        .min_size(Vec2::new(0.0, 26.0));
                                        if ui
                                            .add(button)
                                            .on_hover_text(if draft.confirm_delete {
                                                "再次点击确认删除保存的连接"
                                            } else {
                                                "删除保存的连接"
                                            })
                                            .on_hover_cursor(CursorIcon::PointingHand)
                                            .clicked()
                                        {
                                            if draft.confirm_delete {
                                                outcome = ConnectionViewOutcome::Delete(idx);
                                            } else {
                                                draft.confirm_delete = true;
                                            }
                                        }
                                    }
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        if primary_btn(ui, "保存", [64.0, 26.0])
                                            .on_hover_text("保存 (Ctrl+Enter)")
                                            .clicked()
                                        {
                                            save_requested = true;
                                        }
                                        if ghost_btn(ui, "取消", TEXT_MUTED, [48.0, 26.0]).clicked()
                                        {
                                            if draft.can_close() {
                                                outcome = ConnectionViewOutcome::Cancel;
                                            } else {
                                                draft.request_close();
                                            }
                                        }
                                    });
                                });

                                if pick_identity {
                                    draft.spawn_picker(PickerKind::IdentityFile, ui.ctx().clone());
                                }
                                if pick_login {
                                    draft.spawn_picker(PickerKind::LoginScript, ui.ctx().clone());
                                }
                                if save_requested && matches!(outcome, ConnectionViewOutcome::None)
                                {
                                    match draft.build(defaults, connections) {
                                        Ok(connection) => {
                                            draft.error = None;
                                            outcome = ConnectionViewOutcome::Save(
                                                draft.edit_idx,
                                                connection,
                                            );
                                        }
                                        Err(err) => draft.error = Some(err),
                                    }
                                }
                            });
                    },
                );
                ui.add_space(16.0);
            });
        });

    outcome
}

fn form_row<R>(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.allocate_ui_with_layout(
            Vec2::new(72.0, 26.0),
            Layout::right_to_left(Align::Center),
            |ui| {
                ui.label(RichText::new(label).color(TEXT_MUTED).size(12.0));
            },
        );
        add(ui)
    })
    .inner
}

fn field_width(ui: &egui::Ui) -> f32 {
    (ui.available_width() - FIELD_TRAILING_WIDTH).max(80.0)
}

fn input_field(
    ui: &mut egui::Ui,
    id_salt: &str,
    width: f32,
    value: &mut String,
    hint: &str,
    password: bool,
) -> egui::Response {
    let id = Id::new(("takt_saved_connection_field", id_salt));
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    let frame = input_frame(BG_CANVAS, focused, 4, Margin::symmetric(8, 5));
    let inner_width = (width - frame.total_margin().sum().x).max(0.0);
    frame
        .show(ui, |ui| {
            ui.add(
                TextEdit::singleline(value)
                    .id(id)
                    .password(password)
                    .frame(Frame::NONE)
                    .margin(Margin::ZERO)
                    .desired_width(inner_width)
                    .min_size(Vec2::ZERO)
                    .hint_text(RichText::new(hint).color(HINT_COLOR).size(11.5))
                    .font(egui::FontId::proportional(12.5))
                    .text_color(TEXT_PRIMARY),
            )
        })
        .inner
}

#[cfg(test)]
mod tests {
    use super::ConnectionDraft;
    use crate::config::{AppConfig, ConnectionConfig};
    use crate::connections::SavedConnection;

    fn draft(defaults: &ConnectionConfig, name: &str, host: &str) -> ConnectionDraft {
        let mut draft = ConnectionDraft::new(defaults);
        draft.name = name.to_string();
        draft.host = host.to_string();
        draft
    }

    #[test]
    fn build_copies_defaults_and_normalizes_explicit_fields() {
        let defaults = ConnectionConfig {
            ip_prefix: "192.168.10.".to_string(),
            default_port: 22,
            username: "firefly".to_string(),
            password: "global-secret".to_string(),
            identity_file: "keys/global".to_string(),
            login_script: "scripts/global.lua".to_string(),
            ..Default::default()
        };
        let untouched = ConnectionDraft::new(&defaults);
        assert_eq!(untouched.port_text, "22");
        assert_eq!(untouched.username, "firefly");
        assert_eq!(untouched.password, "global-secret");
        assert_eq!(untouched.identity_file, "keys/global");
        assert_eq!(untouched.login_script, "scripts/global.lua");

        let mut d = draft(&defaults, "CBOX", "25");
        d.username = " admin ".to_string();
        d.password = " secret ".to_string();
        d.identity_file = "  ".to_string();
        d.login_script = " scripts/cbox.lua ".to_string();
        let built = d.build(&defaults, &[]).expect("valid draft");
        assert_eq!(built.host, "192.168.10.25");
        assert_eq!(built.port, Some(22));
        assert_eq!(built.username.as_deref(), Some("admin"));
        assert_eq!(built.password.as_deref(), Some(" secret "));
        assert_eq!(built.identity_file.as_deref(), Some(""));
        assert_eq!(built.login_script.as_deref(), Some("scripts/cbox.lua"));
    }

    #[test]
    fn saved_snapshot_does_not_follow_later_global_changes() {
        let mut defaults = ConnectionConfig {
            ip_prefix: "192.168.10.".to_string(),
            default_port: 2222,
            username: "firefly".to_string(),
            password: "global-secret".to_string(),
            identity_file: "keys/global".to_string(),
            login_script: "scripts/global.lua".to_string(),
            ..Default::default()
        };
        let d = draft(&defaults, "CBOX", "25");
        let saved = d.build(&defaults, &[]).expect("valid draft");
        assert_eq!(saved.port, Some(2222));
        assert_eq!(saved.username.as_deref(), Some("firefly"));
        assert_eq!(saved.password.as_deref(), Some("global-secret"));
        assert_eq!(saved.identity_file.as_deref(), Some("keys/global"));
        assert_eq!(saved.login_script.as_deref(), Some("scripts/global.lua"));

        defaults.password = "changed-global".to_string();
        defaults.login_script = "scripts/changed.lua".to_string();
        let later = AppConfig {
            connection: defaults,
            ..Default::default()
        };
        let effective = saved.effective_config(&later);
        assert_eq!(effective.connection.password, "global-secret");
        assert_eq!(effective.connection.login_script, "scripts/global.lua");
    }

    #[test]
    fn build_rejects_bad_port_duplicate_name_and_host_with_port() {
        let defaults = ConnectionConfig::default();
        let existing = vec![SavedConnection {
            name: "EBOX".to_string(),
            host: "192.168.10.26".to_string(),
            ..Default::default()
        }];
        let mut d = draft(&defaults, "ebox", "192.168.10.25");
        assert_eq!(d.build(&defaults, &existing).unwrap_err(), "连接名称已存在");
        d.name = "CBOX".to_string();
        d.port_text = "70000".to_string();
        assert_eq!(
            d.build(&defaults, &existing).unwrap_err(),
            "端口范围为 1–65535"
        );
        d.port_text.clear();
        assert_eq!(d.build(&defaults, &existing).unwrap().port, Some(22));
        d.username.clear();
        assert_eq!(d.build(&defaults, &existing).unwrap_err(), "请填写用户名");
        d.username = "root".to_string();
        d.host = "user@192.168.10.25".to_string();
        assert!(d.build(&defaults, &existing).is_err());
        d.host = "192.168.10.25:2222".to_string();
        assert!(d.build(&defaults, &existing).is_err());
    }

    #[test]
    fn from_target_input_splits_user_port_and_resolved_host() {
        let defaults = ConnectionConfig {
            ip_prefix: "192.168.10.".to_string(),
            default_port: 22,
            ..Default::default()
        };
        let d = ConnectionDraft::from_target_input("admin@25:2222", &defaults);
        assert_eq!(d.host, "192.168.10.25");
        assert_eq!(d.port_text, "2222");
        assert_eq!(d.username, "admin");
        assert_eq!(d.password, defaults.password);
        assert_eq!(d.login_script, defaults.login_script);
        assert!(d.name.is_empty());
        assert!(d.focus_name_next);
        assert!(!d.is_dirty());
    }

    #[test]
    fn editing_keeps_same_index_and_detects_changes() {
        let app = AppConfig::default();
        let saved = SavedConnection {
            name: "CBOX".to_string(),
            host: "192.168.10.25".to_string(),
            password: Some("secret".to_string()),
            ..Default::default()
        };
        let mut d = ConnectionDraft::from_saved(0, &saved, &app.connection);
        assert_eq!(d.edit_idx, Some(0));
        assert!(!d.is_dirty());
        assert!(d.can_close());
        d.password.push('!');
        assert!(d.is_dirty());
        assert!(!d.can_close());
        d.request_close();
        assert!(d.can_close());
        let built = d.build(&app.connection, &[saved]).expect("valid");
        assert_eq!(built.password.as_deref(), Some("secret!"));
    }
}
