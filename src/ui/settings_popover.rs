use std::path::PathBuf;
use std::sync::mpsc;

use eframe::egui::{
    self, Align, Area, Button, Color32, CornerRadius, CursorIcon, Frame, Id, Layout, Margin, Order,
    Pos2, RichText, Sense, Shadow, Stroke, StrokeKind, TextEdit, Vec2,
};

use crate::config::{AppConfig, ConnectionConfig, FirmwareLockInfo, TransferConfig};
use crate::ui::terminal::BG_CANVAS;
use crate::ui::top_bar::{
    BG_HOVER, COLOR_CYAN, COLOR_ERROR, COLOR_ONLINE, TEXT_MUTED, TEXT_PRIMARY,
};
use crate::zmodem_util::compute_short_sha256;

const POPOVER_BG: Color32 = Color32::from_rgb(0x1C, 0x20, 0x27);
const POPOVER_BORDER: Color32 = Color32::from_rgb(0x2D, 0x33, 0x3F);
const SECTION_TEXT: Color32 = Color32::from_rgb(0x6E, 0x76, 0x81);
const POPOVER_WIDTH: f32 = 340.0;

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

    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        *open = false;
        return None;
    }

    let mut saved = None;
    let max_x = (ctx.content_rect().max.x - POPOVER_WIDTH - 24.0).max(10.0);
    let pos = Pos2::new(anchor.x.clamp(10.0, max_x), anchor.y);

    let area_resp = Area::new(Id::new("takt_config_popup"))
        .order(Order::Foreground)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            Frame::NONE
                .fill(POPOVER_BG)
                .stroke(Stroke::new(1.0, POPOVER_BORDER))
                .corner_radius(CornerRadius::same(6))
                .shadow(Shadow {
                    offset: [0, 6],
                    blur: 18,
                    spread: 0,
                    color: Color32::from_black_alpha(140),
                })
                .inner_margin(Margin::same(14))
                .show(ui, |ui| {
                    ui.set_width(POPOVER_WIDTH);
                    ui.spacing_mut().item_spacing.y = 8.0;

                    section_header(ui, "连接配置");
                    text_row(ui, "网段前缀", &mut draft.ip_prefix, "192.168.10.");
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        compact_field(ui, "默认端口", &mut draft.port_text, 64.0);
                        compact_field(ui, "重连(秒)", &mut draft.interval_text, 54.0);
                    });
                    text_row(ui, "用户名", &mut draft.username, "root");
                    password_row(ui, &mut draft.password, &mut draft.show_password);
                    if path_row(
                        ui,
                        "SSH 私钥",
                        &mut draft.identity_file,
                        "可选私钥路径 (id_ed25519)",
                    ) {
                        draft.spawn_file_picker(PickerTarget::IdentityFile, ctx.clone());
                    }
                    if path_row(
                        ui,
                        "登录脚本",
                        &mut draft.login_script,
                        "scripts/login_sudo.lua",
                    ) {
                        draft.spawn_file_picker(PickerTarget::LoginScript, ctx.clone());
                    }
                    toggle_checkbox(
                        ui,
                        &mut draft.auto_reconnect,
                        "断线后自动重连",
                        COLOR_ONLINE,
                    );

                    ui.add_space(4.0);
                    section_header(ui, "ZMODEM 传输");
                    if path_row(
                        ui,
                        "下载目录",
                        &mut draft.sz_download_dir,
                        "workspace/downloads",
                    ) {
                        draft.spawn_dir_picker(ctx.clone());
                    }
                    if path_row(ui, "批次固件", &mut draft.batch_firmware, "选择固件文件...")
                    {
                        draft.spawn_file_picker(PickerTarget::BatchFirmware, ctx.clone());
                    }
                    toggle_checkbox(
                        ui,
                        &mut draft.batch_lock_enabled,
                        "批次锁包（rz 静默直传）",
                        COLOR_CYAN,
                    );

                    if let Some(err) = &draft.error {
                        ui.label(RichText::new(err).color(COLOR_ERROR).size(11.5));
                    }

                    ui.add_space(4.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let save_btn = Button::new(
                            RichText::new("保存")
                                .color(TEXT_PRIMARY)
                                .size(12.0)
                                .strong(),
                        )
                        .fill(BG_HOVER)
                        .stroke(Stroke::new(1.0, POPOVER_BORDER))
                        .corner_radius(CornerRadius::same(4))
                        .min_size(Vec2::new(64.0, 26.0));
                        if ui
                            .add(save_btn)
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .clicked()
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

                        let cancel_btn =
                            Button::new(RichText::new("取消").color(TEXT_MUTED).size(12.0))
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE)
                                .min_size(Vec2::new(56.0, 26.0));
                        if ui
                            .add(cancel_btn)
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .clicked()
                        {
                            *open = false;
                        }
                    });
                });
        });

    if saved.is_none()
        && draft.picker_rx.is_none()
        && ctx.input(|i| i.pointer.any_pressed())
        && let Some(p) = ctx.input(|i| i.pointer.interact_pos())
        && !area_resp.response.rect.contains(p)
        && p.y > 34.0
    {
        *open = false;
    }

    saved
}

fn section_header(ui: &mut egui::Ui, title: &str) {
    ui.label(RichText::new(title).color(SECTION_TEXT).size(10.5).strong());
}

fn input_box(ui: &mut egui::Ui, width: f32, value: &mut String, hint: &str, password: bool) {
    Frame::NONE
        .fill(BG_CANVAS)
        .stroke(Stroke::new(1.0, POPOVER_BORDER))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(8, 4))
        .show(ui, |ui| {
            let edit = TextEdit::singleline(value)
                .password(password)
                .frame(Frame::NONE)
                .desired_width(width)
                .hint_text(RichText::new(hint).color(SECTION_TEXT).size(12.0))
                .font(egui::FontId::monospace(12.0))
                .text_color(TEXT_PRIMARY);
            ui.add(edit);
        });
}

fn text_row(ui: &mut egui::Ui, label: &str, value: &mut String, hint: &str) {
    ui.horizontal(|ui| {
        ui.add_sized(
            Vec2::new(72.0, 24.0),
            egui::Label::new(RichText::new(label).color(TEXT_MUTED).size(12.0)),
        );
        input_box(ui, 238.0, value, hint, false);
    });
}

fn compact_field(ui: &mut egui::Ui, label: &str, value: &mut String, width: f32) {
    ui.add_sized(
        Vec2::new(72.0, 24.0),
        egui::Label::new(RichText::new(label).color(TEXT_MUTED).size(12.0)),
    );
    input_box(ui, width, value, "", false);
}

fn password_row(ui: &mut egui::Ui, value: &mut String, show: &mut bool) {
    ui.horizontal(|ui| {
        ui.add_sized(
            Vec2::new(72.0, 24.0),
            egui::Label::new(RichText::new("密码").color(TEXT_MUTED).size(12.0)),
        );
        input_box(ui, 186.0, value, "SSH 密码", !*show);
        let toggle_lbl = if *show { "隐藏" } else { "显示" };
        let btn = Button::new(RichText::new(toggle_lbl).color(TEXT_MUTED).size(11.5))
            .fill(BG_HOVER)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(4))
            .min_size(Vec2::new(42.0, 24.0));
        if ui
            .add(btn)
            .on_hover_cursor(CursorIcon::PointingHand)
            .clicked()
        {
            *show = !*show;
        }
    });
}

fn path_row(ui: &mut egui::Ui, label: &str, value: &mut String, hint: &str) -> bool {
    let mut browse = false;
    ui.horizontal(|ui| {
        ui.add_sized(
            Vec2::new(72.0, 24.0),
            egui::Label::new(RichText::new(label).color(TEXT_MUTED).size(12.0)),
        );
        input_box(ui, 198.0, value, hint, false);
        let btn = Button::new(RichText::new("…").color(TEXT_PRIMARY).size(12.0))
            .fill(BG_HOVER)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(4))
            .min_size(Vec2::new(30.0, 24.0));
        if ui
            .add(btn)
            .on_hover_text("浏览...")
            .on_hover_cursor(CursorIcon::PointingHand)
            .clicked()
        {
            browse = true;
        }
    });
    browse
}

pub fn toggle_checkbox(ui: &mut egui::Ui, value: &mut bool, label: &str, accent: Color32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (box_rect, resp) = ui.allocate_exact_size(Vec2::splat(15.0), Sense::click());
        let label_resp = ui.add(
            egui::Label::new(
                RichText::new(label)
                    .color(if *value { TEXT_PRIMARY } else { TEXT_MUTED })
                    .size(12.0),
            )
            .sense(Sense::click()),
        );
        if resp.hovered() || label_resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if resp.clicked() || label_resp.clicked() {
            *value = !*value;
        }

        if *value {
            ui.painter()
                .rect_filled(box_rect, CornerRadius::same(3), accent);
            let p1 = Pos2::new(box_rect.min.x + 3.2, box_rect.center().y + 0.3);
            let p2 = Pos2::new(box_rect.min.x + 6.2, box_rect.max.y - 3.6);
            let p3 = Pos2::new(box_rect.max.x - 3.0, box_rect.min.y + 3.8);
            let check = Stroke::new(1.8, BG_CANVAS);
            ui.painter().line_segment([p1, p2], check);
            ui.painter().line_segment([p2, p3], check);
        } else {
            ui.painter()
                .rect_filled(box_rect, CornerRadius::same(3), BG_CANVAS);
            ui.painter().rect_stroke(
                box_rect,
                CornerRadius::same(3),
                Stroke::new(1.0, POPOVER_BORDER),
                StrokeKind::Inside,
            );
        }
    });
}
