use std::path::PathBuf;
use std::sync::mpsc;

use eframe::egui::{
    self, Area, Button, Checkbox, Color32, CornerRadius, Frame, Id, Margin, Order, Pos2, RichText,
    Stroke, TextEdit, Vec2,
};

use crate::config::{AppConfig, ConnectionConfig, FirmwareLockInfo, TransferConfig};
use crate::ui::terminal::BG_CANVAS;
use crate::ui::top_bar::{BG_BAR, BG_HOVER, COLOR_ERROR, TEXT_MUTED, TEXT_PRIMARY};
use crate::zmodem_util::compute_short_sha256;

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
}

pub struct ConfigDraft {
    pub ip_prefix: String,
    pub port_text: String,
    pub username: String,
    pub password: String,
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
                }
                self.picker_rx = None;
            }
            Ok(None) | Err(mpsc::TryRecvError::Disconnected) => {
                self.picker_rx = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    fn spawn_dir_picker(&mut self, ctx: egui::Context) {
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
            .map_err(|_| "invalid port".to_string())?;
        let reconnect_interval_secs = self
            .interval_text
            .trim()
            .parse::<u64>()
            .map_err(|_| "invalid interval".to_string())?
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

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        *open = false;
        return None;
    }

    let mut saved = None;
    let clamped_x = anchor.x.max(10.0);
    Area::new(Id::new("takt_config_popup"))
        .order(Order::Foreground)
        .fixed_pos(Pos2::new(clamped_x, anchor.y))
        .show(ctx, |ui| {
            Frame::NONE
                .fill(BG_BAR)
                .corner_radius(CornerRadius::same(4))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(260.0);
                    ui.spacing_mut().item_spacing.y = 6.0;

                    config_field(ui, "Prefix", &mut draft.ip_prefix, false);
                    config_field(ui, "Port", &mut draft.port_text, false);
                    config_field(ui, "User", &mut draft.username, false);
                    config_field(ui, "Pass", &mut draft.password, true);
                    config_field(ui, "Retry(s)", &mut draft.interval_text, false);
                    ui.add(Checkbox::new(&mut draft.auto_reconnect, "Auto reconnect"));
                    if path_field(ui, "Login Lua", &mut draft.login_script) {
                        draft.spawn_file_picker(PickerTarget::LoginScript, ctx.clone());
                    }

                    ui.add_space(2.0);
                    if path_field(ui, "sz Dir", &mut draft.sz_download_dir) {
                        draft.spawn_dir_picker(ctx.clone());
                    }
                    if path_field(ui, "Firmware", &mut draft.batch_firmware) {
                        draft.spawn_file_picker(PickerTarget::BatchFirmware, ctx.clone());
                    }
                    ui.add(Checkbox::new(
                        &mut draft.batch_lock_enabled,
                        "Batch lock (direct rz)",
                    ));

                    if let Some(err) = &draft.error {
                        ui.label(RichText::new(err).color(COLOR_ERROR).size(11.5));
                    }

                    ui.horizontal(|ui| {
                        let save_btn =
                            Button::new(RichText::new("Save").color(TEXT_PRIMARY).size(12.0))
                                .fill(BG_HOVER)
                                .stroke(Stroke::NONE)
                                .corner_radius(CornerRadius::same(4));
                        if ui.add(save_btn).clicked() {
                            match draft.build() {
                                Ok(cfg) => {
                                    draft.error = None;
                                    saved = Some(cfg);
                                    *open = false;
                                }
                                Err(err) => draft.error = Some(err),
                            }
                        }

                        let cancel_btn =
                            Button::new(RichText::new("Close").color(TEXT_MUTED).size(12.0))
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE);
                        if ui.add(cancel_btn).clicked() {
                            *open = false;
                        }
                    });
                });
        });

    saved
}

fn config_field(ui: &mut egui::Ui, label: &str, value: &mut String, password: bool) {
    ui.horizontal(|ui| {
        ui.add_sized(
            Vec2::new(60.0, 20.0),
            egui::Label::new(RichText::new(label).color(TEXT_MUTED).size(12.0)),
        );
        Frame::NONE
            .fill(BG_CANVAS)
            .corner_radius(CornerRadius::same(3))
            .inner_margin(Margin::symmetric(6, 2))
            .show(ui, |ui| {
                let edit = TextEdit::singleline(value)
                    .password(password)
                    .frame(Frame::NONE)
                    .desired_width(178.0)
                    .font(egui::FontId::monospace(12.0))
                    .text_color(TEXT_PRIMARY);
                ui.add(edit);
            });
    });
}

fn path_field(ui: &mut egui::Ui, label: &str, value: &mut String) -> bool {
    let mut browse_clicked = false;
    ui.horizontal(|ui| {
        ui.add_sized(
            Vec2::new(60.0, 20.0),
            egui::Label::new(RichText::new(label).color(TEXT_MUTED).size(12.0)),
        );
        Frame::NONE
            .fill(BG_CANVAS)
            .corner_radius(CornerRadius::same(3))
            .inner_margin(Margin::symmetric(6, 2))
            .show(ui, |ui| {
                let edit = TextEdit::singleline(value)
                    .frame(Frame::NONE)
                    .desired_width(148.0)
                    .font(egui::FontId::monospace(11.5))
                    .text_color(TEXT_PRIMARY);
                ui.add(edit);
            });
        let btn = Button::new(RichText::new("…").color(TEXT_MUTED).size(12.0))
            .fill(BG_HOVER)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(3))
            .min_size(Vec2::new(22.0, 20.0));
        if ui.add(btn).clicked() {
            browse_clicked = true;
        }
    });
    browse_clicked
}
