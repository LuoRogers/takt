use std::path::PathBuf;
use std::sync::mpsc;

use eframe::egui::{
    self, Align, Color32, CornerRadius, CursorIcon, Frame, Id, Key, Layout, Margin, Pos2, Rect,
    RichText, ScrollArea, Sense, Slider, Stroke, TextEdit, Vec2,
};

use crate::config::{
    AppConfig, ConnectionConfig, CursorStyle, FirmwareLockInfo, GridConfig, TerminalConfig,
    TransferConfig,
};
use crate::ui::icons::{
    icon_btn, paint_cross, paint_eye, paint_folder, paint_grid, paint_keyboard, paint_sliders,
    paint_terminal_badge, paint_transfer,
};
use crate::ui::terminal::BG_CANVAS;
use crate::ui::widgets::{
    BORDER_SUBTLE, ghost_btn, hairline_h, input_frame, primary_btn, toggle_switch,
};
use crate::ui::window::top_bar::{
    BG_BAR, BG_HOVER, COLOR_CYAN, COLOR_ERROR, COLOR_IDLE, COLOR_ONLINE, TEXT_MUTED, TEXT_PRIMARY,
};
use crate::zmodem::util::compute_short_sha256;

const SECTION_TEXT: Color32 = Color32::from_rgb(0x6E, 0x76, 0x81);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsSection {
    #[default]
    Connection,
    Terminal,
    Grid,
    Transfer,
    Shortcuts,
}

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
    pub section: SettingsSection,
    pub ip_prefix: String,
    pub port_text: String,
    pub username: String,
    pub password: String,
    pub identity_file: String,
    pub show_password: bool,
    pub auto_reconnect: bool,
    pub interval_text: String,
    pub login_script: String,
    pub font_size: f32,
    pub line_height: f32,
    pub cursor_style: CursorStyle,
    pub copy_on_select: bool,
    pub right_click_paste: bool,
    pub grid_gap_px: f32,
    pub grid_compact_font_delta: f32,
    pub grid_refresh_hz: u64,
    pub grid_show_add_slot: bool,
    pub sz_download_dir: String,
    pub batch_firmware: String,
    pub batch_lock_enabled: bool,
    pub error: Option<String>,
    picker_rx: Option<(PickerTarget, mpsc::Receiver<Option<PathBuf>>)>,
}

impl ConfigDraft {
    pub fn from_config(cfg: &AppConfig) -> Self {
        Self {
            section: SettingsSection::Connection,
            ip_prefix: cfg.connection.ip_prefix.clone(),
            port_text: cfg.connection.default_port.to_string(),
            username: cfg.connection.username.clone(),
            password: cfg.connection.password.clone(),
            identity_file: cfg.connection.identity_file.clone(),
            show_password: false,
            auto_reconnect: cfg.connection.auto_reconnect,
            interval_text: cfg.connection.reconnect_interval_secs.to_string(),
            login_script: cfg.connection.login_script.clone(),
            font_size: cfg.terminal.font_size.clamp(10.0, 24.0),
            line_height: cfg.terminal.line_height.clamp(1.05, 1.60),
            cursor_style: cfg.terminal.cursor_style,
            copy_on_select: cfg.terminal.copy_on_select,
            right_click_paste: cfg.terminal.right_click_paste,
            grid_gap_px: cfg.grid.gap_px.clamp(1.0, 6.0),
            grid_compact_font_delta: cfg.grid.compact_font_delta.clamp(0.0, 3.0),
            grid_refresh_hz: cfg.grid.refresh_hz.clamp(15, 60),
            grid_show_add_slot: cfg.grid.show_add_slot,
            sz_download_dir: cfg.transfer.sz_download_dir.clone(),
            batch_firmware: cfg.transfer.batch_firmware.clone(),
            batch_lock_enabled: cfg.transfer.batch_lock_enabled,
            error: None,
            picker_rx: None,
        }
    }

    fn reset_defaults(&mut self) {
        let keep_section = self.section;
        *self = Self::from_config(&AppConfig::default());
        self.section = keep_section;
    }

    fn is_modified(&self, cfg: &AppConfig) -> bool {
        self.ip_prefix != cfg.connection.ip_prefix
            || self.port_text != cfg.connection.default_port.to_string()
            || self.username != cfg.connection.username
            || self.password != cfg.connection.password
            || self.identity_file != cfg.connection.identity_file
            || self.auto_reconnect != cfg.connection.auto_reconnect
            || self.interval_text != cfg.connection.reconnect_interval_secs.to_string()
            || self.login_script != cfg.connection.login_script
            || self.font_size != cfg.terminal.font_size.clamp(10.0, 24.0)
            || self.line_height != cfg.terminal.line_height.clamp(1.05, 1.60)
            || self.cursor_style != cfg.terminal.cursor_style
            || self.copy_on_select != cfg.terminal.copy_on_select
            || self.right_click_paste != cfg.terminal.right_click_paste
            || self.grid_gap_px != cfg.grid.gap_px.clamp(1.0, 6.0)
            || self.grid_compact_font_delta != cfg.grid.compact_font_delta.clamp(0.0, 3.0)
            || self.grid_refresh_hz != cfg.grid.refresh_hz.clamp(15, 60)
            || self.grid_show_add_slot != cfg.grid.show_add_slot
            || self.sz_download_dir != cfg.transfer.sz_download_dir
            || self.batch_firmware != cfg.transfer.batch_firmware
            || self.batch_lock_enabled != cfg.transfer.batch_lock_enabled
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
            .ok()
            .filter(|seconds| *seconds > 0)
            .ok_or_else(|| "重连间隔必须为正整数".to_string())?;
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
            terminal: TerminalConfig {
                font_size: (self.font_size * 2.0).round() / 2.0,
                line_height: (self.line_height * 20.0).round() / 20.0,
                cursor_style: self.cursor_style,
                copy_on_select: self.copy_on_select,
                right_click_paste: self.right_click_paste,
            },
            grid: GridConfig {
                gap_px: self.grid_gap_px.round().clamp(1.0, 6.0),
                compact_font_delta: (self.grid_compact_font_delta * 10.0).round() / 10.0,
                refresh_hz: self.grid_refresh_hz.clamp(15, 60),
                show_add_slot: self.grid_show_add_slot,
            },
            transfer: TransferConfig {
                sz_download_dir,
                batch_firmware: self.batch_firmware.trim().to_string(),
                batch_lock_enabled: self.batch_lock_enabled,
            },
        })
    }
}

pub enum SettingsOutcome {
    None,
    Save(Box<AppConfig>),
    Close,
}

pub fn show_settings_view(
    ui: &mut egui::Ui,
    draft: &mut ConfigDraft,
    saved_config: &AppConfig,
    firmware_lock: Option<&FirmwareLockInfo>,
) -> SettingsOutcome {
    draft.poll_picker();

    if draft.picker_rx.is_none()
        && ui
            .ctx()
            .input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
    {
        return SettingsOutcome::Close;
    }
    let save_shortcut = draft.picker_rx.is_none()
        && ui
            .ctx()
            .input_mut(|i| i.consume_key(egui::Modifiers::CTRL, Key::Enter));
    if draft.error.is_some() && draft.build().is_ok() {
        draft.error = None;
    }

    let mut outcome = SettingsOutcome::None;
    let avail = ui.available_size();
    let inset = if avail.x < 620.0 { 8.0 } else { 16.0 };
    let container_w = 760.0_f32.min((avail.x - inset * 2.0).max(0.0));
    let container_h = (avail.y - 16.0).max(0.0);

    let (outer_rect, _) = ui.allocate_exact_size(avail, Sense::hover());
    let card_x = outer_rect.center().x - container_w * 0.5;
    let card_y = outer_rect.min.y + 8.0;
    let card_rect = Rect::from_min_size(
        Pos2::new(card_x, card_y),
        Vec2::new(container_w, container_h),
    );

    let header_h = 42.0;
    let footer_h = 46.0;
    let nav_w = if container_w < 620.0 { 128.0 } else { 148.0 };

    let header_rect = Rect::from_min_max(
        card_rect.min,
        Pos2::new(card_rect.max.x, card_rect.min.y + header_h),
    );
    let footer_rect = Rect::from_min_max(
        Pos2::new(card_rect.min.x, card_rect.max.y - footer_h),
        card_rect.max,
    );
    let body_top = header_rect.max.y + 1.0;
    let body_bottom = footer_rect.min.y - 1.0;
    let nav_rect = Rect::from_min_max(
        Pos2::new(card_rect.min.x, body_top),
        Pos2::new(card_rect.min.x + nav_w, body_bottom),
    );
    let content_rect = Rect::from_min_max(
        Pos2::new(nav_rect.max.x + 1.0, body_top),
        Pos2::new(card_rect.max.x, body_bottom),
    );

    let p = ui.painter();
    p.rect_filled(card_rect, CornerRadius::same(6), BG_CANVAS);
    p.rect_filled(
        header_rect,
        CornerRadius {
            nw: 8,
            ne: 8,
            sw: 0,
            se: 0,
        },
        BG_BAR,
    );
    p.rect_filled(
        footer_rect,
        CornerRadius {
            nw: 0,
            ne: 0,
            sw: 8,
            se: 8,
        },
        BG_BAR,
    );
    p.rect_filled(nav_rect, CornerRadius::ZERO, BG_BAR);

    let div = Stroke::new(1.0, BORDER_SUBTLE);
    p.line_segment([header_rect.left_bottom(), header_rect.right_bottom()], div);
    p.line_segment([footer_rect.left_top(), footer_rect.right_top()], div);
    p.line_segment([nav_rect.right_top(), nav_rect.right_bottom()], div);
    let mut hdr_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(header_rect.shrink2(Vec2::new(16.0, 0.0)))
            .layout(Layout::left_to_right(Align::Center)),
    );
    hdr_ui.label(
        RichText::new("设置")
            .color(TEXT_PRIMARY)
            .size(14.0)
            .strong(),
    );
    hdr_ui.add_space(6.0);
    hdr_ui.label(
        RichText::new(if draft.is_modified(saved_config) {
            "未保存"
        } else {
            "config.toml"
        })
        .color(COLOR_IDLE)
        .size(11.0),
    );
    hdr_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if icon_btn(
            ui,
            Vec2::splat(24.0),
            false,
            TEXT_MUTED,
            TEXT_PRIMARY,
            paint_cross,
        )
        .on_hover_text("关闭设置 (Esc)")
        .clicked()
        {
            outcome = SettingsOutcome::Close;
        }
    });

    let mut nav_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(nav_rect.shrink2(Vec2::new(10.0, 12.0)))
            .layout(Layout::top_down(Align::LEFT)),
    );
    ScrollArea::vertical()
        .id_salt("takt_settings_nav")
        .auto_shrink([false, false])
        .show(&mut nav_ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            for (section, title, icon) in [
                (
                    SettingsSection::Connection,
                    "连接配置",
                    paint_sliders as fn(&egui::Painter, Pos2, Color32),
                ),
                (
                    SettingsSection::Terminal,
                    "外观与终端",
                    paint_settings_terminal,
                ),
                (SettingsSection::Grid, "网格平铺", paint_grid),
                (SettingsSection::Transfer, "文件传输", paint_transfer),
                (SettingsSection::Shortcuts, "快捷键", paint_keyboard),
            ] {
                if nav_item(ui, title, draft.section == section, icon).clicked() {
                    draft.section = section;
                }
            }
        });

    let content_inner = content_rect.shrink2(Vec2::new(16.0, 12.0));
    let mut body_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(content_inner)
            .layout(Layout::top_down(Align::LEFT)),
    );
    body_ui.set_clip_rect(content_rect);
    ScrollArea::vertical()
        .id_salt(("takt_settings_content_scroll", draft.section as u8))
        .auto_shrink([false, false])
        .show(&mut body_ui, |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            let ctx = ui.ctx().clone();
            match draft.section {
                SettingsSection::Connection => show_connection_section(ui, draft, &ctx),
                SettingsSection::Terminal => show_terminal_section(ui, draft),
                SettingsSection::Grid => show_grid_section(ui, draft),
                SettingsSection::Transfer => show_transfer_section(ui, draft, firmware_lock, &ctx),
                SettingsSection::Shortcuts => show_shortcuts_section(ui),
            }
        });

    let mut ftr_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(footer_rect.shrink2(Vec2::new(16.0, 0.0)))
            .layout(Layout::left_to_right(Align::Center)),
    );
    let modified = draft.is_modified(saved_config);
    let ((reset_defaults, discard), save_clicked) = egui::Sides::new().shrink_left().show(
        &mut ftr_ui,
        |ui| {
            let reset = ghost_btn(ui, "恢复默认", TEXT_MUTED, [72.0, 26.0])
                .on_hover_text("将当前草稿重置为默认配置")
                .clicked();
            let discard = modified
                && ghost_btn(ui, "撤销更改", TEXT_MUTED, [72.0, 26.0])
                    .on_hover_text("恢复当前已保存的配置")
                    .clicked();
            if let Some(err) = &draft.error {
                ui.add(
                    egui::Label::new(RichText::new(err).color(COLOR_ERROR).size(11.5)).truncate(),
                )
                .on_hover_text(err);
            }
            (reset, discard)
        },
        |ui| {
            ui.add_enabled_ui(modified, |ui| primary_btn(ui, "保存配置", [84.0, 26.0]))
                .inner
                .on_hover_text("保存配置 (Ctrl+Enter)")
                .clicked()
        },
    );
    if reset_defaults {
        draft.reset_defaults();
    } else if discard {
        let section = draft.section;
        *draft = ConfigDraft::from_config(saved_config);
        draft.section = section;
    }
    if modified && (save_shortcut || save_clicked) {
        match draft.build() {
            Ok(cfg) => {
                draft.error = None;
                outcome = SettingsOutcome::Save(Box::new(cfg));
            }
            Err(err) => {
                draft.section = SettingsSection::Connection;
                draft.error = Some(err);
            }
        }
    }

    outcome
}

fn paint_settings_terminal(painter: &egui::Painter, center: Pos2, color: Color32) {
    paint_terminal_badge(painter, center, 14.0, color);
}

fn nav_item(
    ui: &mut egui::Ui,
    label: &str,
    active: bool,
    paint_icon: impl FnOnce(&egui::Painter, Pos2, Color32),
) -> egui::Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 30.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hovered = resp.hovered();

    if active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(5), BG_HOVER);
        let bar = Rect::from_min_max(
            Pos2::new(rect.min.x, rect.min.y + 6.0),
            Pos2::new(rect.min.x + 2.5, rect.max.y - 6.0),
        );
        ui.painter()
            .rect_filled(bar, CornerRadius::same(1), COLOR_CYAN);
    } else if hovered {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(5),
            Color32::from_rgb(0x1D, 0x21, 0x29),
        );
    }

    let icon_col = if active {
        COLOR_CYAN
    } else if hovered {
        TEXT_PRIMARY
    } else {
        TEXT_MUTED
    };
    let text_col = if active || hovered {
        TEXT_PRIMARY
    } else {
        TEXT_MUTED
    };
    paint_icon(
        ui.painter(),
        Pos2::new(rect.min.x + 18.0, rect.center().y),
        icon_col,
    );
    ui.painter().text(
        Pos2::new(rect.min.x + 34.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(12.5),
        text_col,
    );
    resp
}

fn show_connection_section(ui: &mut egui::Ui, draft: &mut ConfigDraft, ctx: &egui::Context) {
    section_title(ui, "默认连接参数");
    text_row(
        ui,
        "网段前缀",
        "ip_prefix",
        &mut draft.ip_prefix,
        "192.168.10.",
    );
    text_row(ui, "默认端口", "port", &mut draft.port_text, "22");
    if draft
        .port_text
        .trim()
        .parse::<u16>()
        .ok()
        .filter(|v| *v > 0)
        .is_none()
    {
        field_error(ui, "端口范围为 1–65535");
    }
    text_row(
        ui,
        "重连间隔(秒)",
        "interval",
        &mut draft.interval_text,
        "3",
    );
    if draft
        .interval_text
        .trim()
        .parse::<u64>()
        .ok()
        .filter(|v| *v > 0)
        .is_none()
    {
        field_error(ui, "重连间隔必须为正整数");
    }
    text_row(ui, "默认用户名", "username", &mut draft.username, "root");
    password_row(ui, &mut draft.password, &mut draft.show_password);

    hairline_h(ui);
    section_title(ui, "认证与自动化");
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
}

fn show_terminal_section(ui: &mut egui::Ui, draft: &mut ConfigDraft) {
    section_title(ui, "字体与排版");
    slider_row_f32(ui, "基础字号", &mut draft.font_size, 10.0..=24.0, 0.5, "px");
    slider_row_f32(
        ui,
        "行高比例",
        &mut draft.line_height,
        1.05..=1.60,
        0.05,
        "x",
    );

    field_row(ui, "光标样式", |ui| {
        cursor_style_segmented(ui, &mut draft.cursor_style);
    });

    hairline_h(ui);
    section_title(ui, "鼠标与剪贴板交互");
    toggle_switch(
        ui,
        &mut draft.copy_on_select,
        "划选松手自动复制",
        COLOR_ONLINE,
    );
    toggle_switch(
        ui,
        &mut draft.right_click_paste,
        "右键单击粘贴（关闭后显示右键菜单）",
        COLOR_ONLINE,
    );
}

fn show_grid_section(ui: &mut egui::Ui, draft: &mut ConfigDraft) {
    section_title(ui, "网格布局与性能");
    slider_row_f32(ui, "窗格间距", &mut draft.grid_gap_px, 1.0..=6.0, 1.0, "px");
    slider_row_f32(
        ui,
        "多格字号缩减",
        &mut draft.grid_compact_font_delta,
        0.0..=3.0,
        0.2,
        "px",
    );
    slider_row_u64(ui, "平铺刷新率", &mut draft.grid_refresh_hz, 15..=60, "Hz");

    hairline_h(ui);
    section_title(ui, "交互选项");
    toggle_switch(
        ui,
        &mut draft.grid_show_add_slot,
        "末尾空槽显示「+ 新建会话」入口",
        COLOR_CYAN,
    );
}

fn show_transfer_section(
    ui: &mut egui::Ui,
    draft: &mut ConfigDraft,
    firmware_lock: Option<&FirmwareLockInfo>,
    ctx: &egui::Context,
) {
    section_title(ui, "ZModem 静默传输");
    if path_row(
        ui,
        "sz 下载目录",
        "sz_dir",
        &mut draft.sz_download_dir,
        "workspace/downloads",
    ) {
        draft.spawn_dir_picker(ctx.clone());
    }
    if path_row(
        ui,
        "批次锁包固件",
        "batch_fw",
        &mut draft.batch_firmware,
        "选择固件文件...",
    ) {
        draft.spawn_file_picker(PickerTarget::BatchFirmware, ctx.clone());
    }
    toggle_switch(
        ui,
        &mut draft.batch_lock_enabled,
        "开启批次锁包（rz 静默直传）",
        COLOR_CYAN,
    );
    if let Some(lock) = firmware_lock {
        ui.horizontal(|ui| {
            ui.label(RichText::new("当前校验").color(TEXT_MUTED).size(12.0));
            ui.add(
                egui::Label::new(
                    RichText::new(format!("{} · {}", lock.filename, lock.short_sha256))
                        .monospace()
                        .color(COLOR_CYAN)
                        .size(11.5),
                )
                .truncate(),
            )
            .on_hover_text(format!("{} · {}", lock.filename, lock.short_sha256));
        });
    }
}

fn show_shortcuts_section(ui: &mut egui::Ui) {
    section_title(ui, "全局与视图快捷键");
    let items: [(&str, &str); 14] = [
        ("Alt+G / Ctrl+Shift+G", "切换单标签 / 网格平铺视图"),
        ("Ctrl+,", "打开 / 关闭设置界面"),
        ("Ctrl+Shift+L", "聚焦顶栏快速连接地址栏"),
        ("Ctrl+K", "聚焦右侧快捷命令搜索"),
        ("Ctrl+Shift+F", "终端回滚缓冲区搜索"),
        ("Ctrl+T", "新建标签页"),
        ("Ctrl+W", "关闭当前标签页"),
        ("Ctrl+Tab / Ctrl+Shift+Tab", "顺序 / 逆序切换标签页"),
        ("Ctrl+1 .. Ctrl+9", "直接跳转至第 1~9 个标签/窗格"),
        ("Ctrl++ / Ctrl+- / Ctrl+0", "放大 / 缩小 / 重置终端字体"),
        ("Ctrl+Shift+C", "复制终端选区"),
        ("F11", "全屏极简模式（兼容多机监控墙）"),
        ("双击网格顶条", "放大单显该窗格（切回单标签）"),
        ("按住 Shift + 鼠标", "TUI 鼠标模式下临时划选复制/粘贴"),
    ];
    for (keys, desc) in items {
        if ui.available_width() < 420.0 {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.label(
                    RichText::new(keys)
                        .color(TEXT_PRIMARY)
                        .monospace()
                        .size(11.5),
                );
                ui.label(RichText::new(desc).color(TEXT_MUTED).size(12.0));
            });
        } else {
            ui.horizontal(|ui| {
                ui.add_sized(
                    Vec2::new(190.0, 24.0),
                    egui::Label::new(
                        RichText::new(keys)
                            .color(TEXT_PRIMARY)
                            .monospace()
                            .size(11.5),
                    ),
                );
                ui.label(RichText::new(desc).color(TEXT_MUTED).size(12.0));
            });
        }
    }
}

fn section_title(ui: &mut egui::Ui, title: &str) {
    ui.label(RichText::new(title).color(SECTION_TEXT).size(11.0).strong());
}

fn field_error(ui: &mut egui::Ui, message: &str) {
    ui.label(RichText::new(message).color(COLOR_ERROR).size(11.0));
}

fn field_row<R>(ui: &mut egui::Ui, label: &str, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    if ui.available_width() < 350.0 {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            ui.label(RichText::new(label).color(TEXT_MUTED).size(12.0));
            ui.horizontal(body).inner
        })
        .inner
    } else {
        ui.horizontal(|ui| {
            ui.add_sized(
                Vec2::new(96.0, 26.0),
                egui::Label::new(RichText::new(label).color(TEXT_MUTED).size(12.0)),
            );
            body(ui)
        })
        .inner
    }
}

fn cursor_style_segmented(ui: &mut egui::Ui, style: &mut CursorStyle) {
    Frame::NONE
        .fill(BG_BAR)
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::same(2))
        .show(ui, |ui| {
            let item_width = ((ui.available_width() - 4.0) / 3.0).clamp(0.0, 62.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (lbl, val) in [
                    ("方块", CursorStyle::Block),
                    ("竖线", CursorStyle::Bar),
                    ("下划线", CursorStyle::Underline),
                ] {
                    let active = *style == val;
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(item_width, 24.0), Sense::click());
                    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                    if active {
                        ui.painter()
                            .rect_filled(rect, CornerRadius::same(3), BG_HOVER);
                    } else if resp.hovered() {
                        ui.painter().rect_filled(
                            rect,
                            CornerRadius::same(3),
                            Color32::from_rgba_unmultiplied(0x23, 0x28, 0x30, 120),
                        );
                    }
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        lbl,
                        egui::FontId::proportional(11.5),
                        if active { TEXT_PRIMARY } else { TEXT_MUTED },
                    );
                    if resp.clicked() {
                        *style = val;
                    }
                }
            });
        });
}

fn slider_row_f32(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    step: f64,
    suffix: &str,
) {
    field_row(ui, label, |ui| {
        ui.spacing_mut().slider_width = (ui.available_width() - 62.0).clamp(0.0, 180.0);
        ui.add(Slider::new(value, range).step_by(step).show_value(false));
        ui.label(
            RichText::new(format!("{value:.2}{suffix}"))
                .color(TEXT_PRIMARY)
                .monospace()
                .size(11.5),
        );
    });
}

fn slider_row_u64(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut u64,
    range: std::ops::RangeInclusive<u64>,
    suffix: &str,
) {
    field_row(ui, label, |ui| {
        ui.spacing_mut().slider_width = (ui.available_width() - 62.0).clamp(0.0, 180.0);
        ui.add(Slider::new(value, range).show_value(false));
        ui.label(
            RichText::new(format!("{value}{suffix}"))
                .color(TEXT_PRIMARY)
                .monospace()
                .size(11.5),
        );
    });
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
    input_frame(BG_CANVAS, focused, 4, Margin::symmetric(8, 5)).show(ui, |ui| {
        let edit = TextEdit::singleline(value)
            .id(id)
            .password(password)
            .frame(Frame::NONE)
            .desired_width(width)
            .min_size(Vec2::ZERO)
            .hint_text(RichText::new(hint).color(SECTION_TEXT).size(12.0))
            .font(egui::FontId::monospace(12.0))
            .text_color(TEXT_PRIMARY);
        ui.add(edit);
    });
}

fn text_row(ui: &mut egui::Ui, label: &str, id_salt: &str, value: &mut String, hint: &str) {
    field_row(ui, label, |ui| {
        let w = (ui.available_width() - 16.0).max(0.0);
        input_box(ui, id_salt, w, value, hint, false);
    });
}

fn password_row(ui: &mut egui::Ui, value: &mut String, show: &mut bool) {
    field_row(ui, "默认密码", |ui| {
        let w = (ui.available_width() - 44.0 - ui.spacing().item_spacing.x).max(0.0);
        input_box(ui, "password", w, value, "SSH 密码", !*show);
        let tip = if *show {
            "隐藏密码"
        } else {
            "显示密码"
        };
        if icon_btn(
            ui,
            Vec2::new(28.0, 26.0),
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
    field_row(ui, label, |ui| {
        let w = (ui.available_width() - 44.0 - ui.spacing().item_spacing.x).max(0.0);
        input_box(ui, id_salt, w, value, hint, false);
        if icon_btn(
            ui,
            Vec2::new(28.0, 26.0),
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
