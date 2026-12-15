use std::path::PathBuf;
use std::sync::mpsc;

use eframe::egui::{
    self, Align, Area, Color32, Frame, Id, Key, Layout, Margin, Order, Pos2, RichText, TextEdit,
    Vec2,
};

use crate::config::{AppConfig, ConnectionConfig, FirmwareLockInfo, TransferConfig};
use crate::ui::icons::{icon_btn, paint_cross, paint_eye, paint_folder};
use crate::ui::terminal::BG_CANVAS;
use crate::ui::top_bar::{COLOR_CYAN, COLOR_ERROR, COLOR_ONLINE, TEXT_MUTED, TEXT_PRIMARY};
use crate::ui::widgets::{
    ghost_btn, hairline_h, input_frame, popover_frame, primary_btn, toggle_switch,
};
use crate::zmodem_util::compute_short_sha256;

const SECTION_TEXT: Color32 = Color32::from_rgb(0x6E, 0x76, 0x81);
const POPOVER_WIDTH: f32 = 344.0;

#[derive(Default)]
pub struct FirmwareLockWatcher {
    info: Option<FirmwareLockInfo>,
    rx: Option<mpsc::Receiver<Result<FirmwareLockInfo, String>>>,
}

impl FirmwareLockWatcher {
    pub fn info(&self) -> Option<&FirmwareLockInfo> {
        self.info.as_ref()
    }

    pub fn refresh(
        &mut self,
        runtime: &tokio::runtime::Handle,
        ctx: &egui::Context,
        cfg: &TransferConfig,
    ) {
        self.info = None;
        self.rx = None;
        if !cfg.batch_lock_enabled {
            return;
        }
        let raw_path = cfg.batch_firmware.trim();
        if raw_path.is_empty() {
            return;
        }
        let path = PathBuf::from(raw_path);
        let filename = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(raw_path)
            .to_string();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let ctx_clone = ctx.clone();
        runtime.spawn_blocking(move || {
            let res = compute_short_sha256(&path).map(|short_sha256| FirmwareLockInfo {
                filename,
                short_sha256,
            });
            if tx.send(res).is_ok() {
                ctx_clone.request_repaint();
            }
        });
    }

    pub fn poll(&mut self) -> Option<String> {
        let rx = self.rx.as_ref()?;
        match rx.try_recv() {
            Ok(Ok(info)) => {
                self.info = Some(info);
                self.rx = None;
                None
            }
            Ok(Err(err)) => {
                self.rx = None;
                Some(err)
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.rx = None;
                None
            }
            Err(mpsc::TryRecvError::Empty) => None,
        }
    }
}

enum PickerTarget {
    DownloadDir,
    BatchFirmware,
    LoginScript,
    IdentityFile,
}

pub struct ConfigDraft {
    pub ip_prefix: String,
    pub port_text: String,
    pub username: String,
    pub password: String,
    pub identity_file: String,
    pub show_password: bool,
    pub auto_reconnect: bool,
    pub interval_text: String,
    pub login_script: String,
    pub sz_download_dir: String,
    pub batch_firmware: String,
    pub batch_lock_enabled: bool,
    pub error: Option<String>,
    picker_rx: Option<(PickerTarget, mpsc::Receiver<Option<PathBuf>>)>,
}

impl ConfigDraft {
    pub fn from_config(cfg: &AppConfig) -> Self {
        Self {
            ip_prefix: cfg.connection.ip_prefix.clone(),
            port_text: cfg.connection.default_port.to_string(),
            username: cfg.connection.username.clone(),
            password: cfg.connection.password.clone(),
            identity_file: cfg.connection.identity_file.clone(),
            show_password: false,
            auto_reconnect: cfg.connection.auto_reconnect,
            interval_text: cfg.connection.reconnect_interval_secs.to_string(),
            login_script: cfg.connection.login_script.clone(),
            sz_download_dir: cfg.transfer.sz_download_dir.clone(),
            batch_firmware: cfg.transfer.batch_firmware.clone(),
            batch_lock_enabled: cfg.transfer.batch_lock_enabled,
            error: None,
            picker_rx: None,
        }
    }

    fn poll_picker(&mut self) {
        let Some((target, rx)) = &self.picker_rx else {
            return;
        };
        match rx.try_recv() {
            Ok(Some(path)) => {
                let text = path.to_string_lossy().to_string();
                match target {
                    PickerTarget::DownloadDir => self.sz_download_dir = text,
                    PickerTarget::BatchFirmware => self.batch_firmware = text,
                    PickerTarget::LoginScript => self.login_script = text,
                    PickerTarget::IdentityFile => self.identity_file = text,
                }
                self.picker_rx = None;
            }
            Ok(None) | Err(mpsc::TryRecvError::Disconnected) => self.picker_rx = None,
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    fn spawn_dir_picker(&mut self, ctx: egui::Context) {
        if self.picker_rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.picker_rx = Some((PickerTarget::DownloadDir, rx));
        std::thread::spawn(move || {
            let picked = rfd::FileDialog::new().pick_folder();
            if tx.send(picked).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    fn spawn_file_picker(&mut self, target: PickerTarget, ctx: egui::Context) {
        if self.picker_rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.picker_rx = Some((target, rx));
        std::thread::spawn(move || {
            let picked = rfd::FileDialog::new().pick_file();
            if tx.send(picked).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    fn build(&self) -> Result<AppConfig, String> {
        let default_port = self
            .port_text
            .trim()
            .parse::<u16>()
            .map_err(|_| "端口无效 (1–65535)".to_string())?;
        if default_port == 0 {
            return Err("端口无效 (1–65535)".to_string());
        }
        let reconnect_interval_secs = self
            .interval_text
            .trim()
            .parse::<u64>()
            .map_err(|_| "重连间隔无效".to_string())?
            .max(1);
        let sz_dir = self.sz_download_dir.trim();
        let sz_download_dir = if sz_dir.is_empty() {
            "workspace/downloads".to_string()
        } else {
            sz_dir.to_string()
        };

        Ok(AppConfig {
            connection: ConnectionConfig {
                ip_prefix: self.ip_prefix.trim().to_string(),
                default_port,
                username: self.username.trim().to_string(),
                password: self.password.clone(),
                identity_file: self.identity_file.trim().to_string(),
                auto_reconnect: self.auto_reconnect,
                reconnect_interval_secs,
                login_script: self.login_script.trim().to_string(),
            },
            transfer: TransferConfig {
                sz_download_dir,
                batch_firmware: self.batch_firmware.trim().to_string(),
                batch_lock_enabled: self.batch_lock_enabled,
            },
        })
    }
}

pub fn show_settings_popover(
    ctx: &egui::Context,
    anchor: Pos2,
    draft: &mut ConfigDraft,
    open: &mut bool,
) -> Option<AppConfig> {
    draft.poll_picker();

    if draft.picker_rx.is_none()
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
    {
        *open = false;
        return None;
    }
    let save_shortcut = draft.picker_rx.is_none()
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, Key::Enter));

    let mut saved = None;
    let max_x = (ctx.content_rect().max.x - POPOVER_WIDTH - 28.0).max(10.0);
    let pos = Pos2::new(anchor.x.clamp(10.0, max_x), anchor.y);

    let area_resp = Area::new(Id::new("takt_config_popup"))
        .order(Order::Foreground)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            popover_frame(14).show(ui, |ui| {
                ui.set_width(POPOVER_WIDTH);
                ui.spacing_mut().item_spacing.y = 8.0;

                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("设置")
                            .color(TEXT_PRIMARY)
                            .size(13.0)
                            .strong(),
                    );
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
                            *open = false;
                        }
                    });
                });

                hairline_h(ui);

                section_header(ui, "连接配置");
                text_row(
                    ui,
                    "网段前缀",
                    "ip_prefix",
                    &mut draft.ip_prefix,
                    "192.168.10.",
                );
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    compact_field(ui, "默认端口", "port", &mut draft.port_text, 64.0);
                    compact_field(ui, "重连(秒)", "interval", &mut draft.interval_text, 56.0);
                });
                text_row(ui, "用户名", "username", &mut draft.username, "root");
                password_row(ui, &mut draft.password, &mut draft.show_password);
                if path_row(
                    ui,
                    "SSH 私钥",
                    "identity_file",
                    &mut draft.identity_file,
                    "可选私钥路径 (id_ed25519)",
                ) {
                    draft.spawn_file_picker(PickerTarget::IdentityFile, ctx.clone());
                }
                if path_row(
                    ui,
                    "登录脚本",
                    "login_script",
                    &mut draft.login_script,
                    "scripts/login_sudo.lua",
                ) {
                    draft.spawn_file_picker(PickerTarget::LoginScript, ctx.clone());
                }
                toggle_switch(
                    ui,
                    &mut draft.auto_reconnect,
                    "断线后自动重连",
                    COLOR_ONLINE,
                );

                hairline_h(ui);
                section_header(ui, "ZMODEM 传输");
                if path_row(
                    ui,
                    "下载目录",
                    "sz_dir",
                    &mut draft.sz_download_dir,
                    "workspace/downloads",
                ) {
                    draft.spawn_dir_picker(ctx.clone());
                }
                if path_row(
                    ui,
                    "批次固件",
                    "batch_fw",
                    &mut draft.batch_firmware,
                    "选择固件文件...",
                ) {
                    draft.spawn_file_picker(PickerTarget::BatchFirmware, ctx.clone());
                }
                toggle_switch(
                    ui,
                    &mut draft.batch_lock_enabled,
                    "批次锁包（rz 静默直传）",
                    COLOR_CYAN,
                );

                if let Some(err) = &draft.error {
                    ui.label(RichText::new(err).color(COLOR_ERROR).size(11.5));
                }

                hairline_h(ui);

                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Ctrl+Enter 保存")
                            .color(SECTION_TEXT)
                            .size(10.5),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if save_shortcut || primary_btn(ui, "保存配置", [74.0, 26.0]).clicked()
                        {
                            match draft.build() {
                                Ok(cfg) => {
                                    draft.error = None;
                                    saved = Some(cfg);
                                    *open = false;
                                }
                                Err(err) => draft.error = Some(err),
                            }
                        }
                        if ghost_btn(ui, "取消", TEXT_MUTED, [52.0, 26.0]).clicked() {
                            *open = false;
                        }
                    });
                });
            });
        });

    if saved.is_none()
        && draft.picker_rx.is_none()
        && ctx.input(|i| i.pointer.any_pressed())
        && let Some(p) = ctx.input(|i| i.pointer.interact_pos())
        && !area_resp.response.rect.contains(p)
        && p.y > 38.0
    {
        *open = false;
    }

    saved
}

fn section_header(ui: &mut egui::Ui, title: &str) {
    ui.label(RichText::new(title).color(SECTION_TEXT).size(10.5).strong());
}

fn input_box(
    ui: &mut egui::Ui,
    id_salt: &str,
    width: f32,
    value: &mut String,
    hint: &str,
    password: bool,
) {
    let id = Id::new(("takt_cfg_input", id_salt));
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    input_frame(BG_CANVAS, focused, 4, Margin::symmetric(8, 4)).show(ui, |ui| {
        let edit = TextEdit::singleline(value)
            .id(id)
            .password(password)
            .frame(Frame::NONE)
            .desired_width(width)
            .hint_text(RichText::new(hint).color(SECTION_TEXT).size(12.0))
            .font(egui::FontId::monospace(12.0))
            .text_color(TEXT_PRIMARY);
        ui.add(edit);
    });
}

fn text_row(ui: &mut egui::Ui, label: &str, id_salt: &str, value: &mut String, hint: &str) {
    ui.horizontal(|ui| {
        ui.add_sized(
            Vec2::new(72.0, 24.0),
            egui::Label::new(RichText::new(label).color(TEXT_MUTED).size(12.0)),
        );
        input_box(ui, id_salt, 242.0, value, hint, false);
    });
}

fn compact_field(ui: &mut egui::Ui, label: &str, id_salt: &str, value: &mut String, width: f32) {
    ui.add_sized(
        Vec2::new(72.0, 24.0),
        egui::Label::new(RichText::new(label).color(TEXT_MUTED).size(12.0)),
    );
    input_box(ui, id_salt, width, value, "", false);
}

fn password_row(ui: &mut egui::Ui, value: &mut String, show: &mut bool) {
    ui.horizontal(|ui| {
        ui.add_sized(
            Vec2::new(72.0, 24.0),
            egui::Label::new(RichText::new("密码").color(TEXT_MUTED).size(12.0)),
        );
        input_box(ui, "password", 206.0, value, "SSH 密码", !*show);
        let tip = if *show {
            "隐藏密码"
        } else {
            "显示密码"
        };
        if icon_btn(
            ui,
            Vec2::new(28.0, 24.0),
            *show,
            TEXT_MUTED,
            COLOR_CYAN,
            |p, c, col| paint_eye(p, c, col, *show),
        )
        .on_hover_text(tip)
        .clicked()
        {
            *show = !*show;
        }
    });
}

fn path_row(ui: &mut egui::Ui, label: &str, id_salt: &str, value: &mut String, hint: &str) -> bool {
    let mut browse = false;
    ui.horizontal(|ui| {
        ui.add_sized(
            Vec2::new(72.0, 24.0),
            egui::Label::new(RichText::new(label).color(TEXT_MUTED).size(12.0)),
        );
        input_box(ui, id_salt, 206.0, value, hint, false);
        if icon_btn(
            ui,
            Vec2::new(28.0, 24.0),
            false,
            TEXT_MUTED,
            COLOR_CYAN,
            paint_folder,
        )
        .on_hover_text("浏览...")
        .clicked()
        {
            browse = true;
        }
    });
    browse
}
