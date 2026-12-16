#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod config;
mod connections;
mod echo_buffer;
mod lua;
mod ssh;
mod ui;
mod zmodem;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, Stroke, Visuals};

use crate::commands::{COMMANDS_FILE_NAME, load_or_init as load_or_init_commands};
use crate::config::{AppConfig, CONFIG_FILE_NAME, load_or_init};
use crate::connections::{CONNECTIONS_FILE_NAME, load_or_init as load_or_init_connections};
use crate::ui::app::{BG_BAR, BG_HOVER, TaktApp};
use crate::ui::terminal::BG_CANVAS;

fn main() -> eframe::Result {
    ensure_portable_cwd();

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("failed to initialize tokio runtime");

    let (config, mut startup_error) = match load_or_init(Path::new(CONFIG_FILE_NAME)) {
        Ok(cfg) => (cfg, None),
        Err(err) => (AppConfig::default(), Some(err)),
    };

    let commands = match load_or_init_commands(Path::new(COMMANDS_FILE_NAME)) {
        Ok(list) => list,
        Err(err) => {
            if startup_error.is_none() {
                startup_error = Some(err);
            }
            Vec::new()
        }
    };

    let connections = match load_or_init_connections(Path::new(CONNECTIONS_FILE_NAME)) {
        Ok(list) => list,
        Err(err) => {
            if startup_error.is_none() {
                startup_error = Some(err);
            }
            Vec::new()
        }
    };

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Takt")
        .with_decorations(false)
        .with_inner_size([1120.0, 720.0])
        .with_min_inner_size([640.0, 400.0]);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")) {
        viewport = viewport.with_icon(Arc::new(icon));
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    let rt_handle = runtime.handle().clone();
    eframe::run_native(
        "Takt",
        options,
        Box::new(move |cc| {
            apply_win11_dark_titlebar(cc);
            configure_fonts(&cc.egui_ctx);
            configure_theme(&cc.egui_ctx);
            Ok(Box::new(TaktApp::new(
                rt_handle,
                cc.egui_ctx.clone(),
                config,
                commands,
                connections,
                startup_error,
            )))
        }),
    )
}

fn configure_theme(ctx: &egui::Context) {
    let popup_bg = Color32::from_rgb(0x1C, 0x20, 0x27);
    let popup_border = Color32::from_rgb(0x2D, 0x33, 0x3F);

    let mut visuals = Visuals::dark();
    visuals.window_fill = popup_bg;
    visuals.panel_fill = BG_BAR;
    visuals.extreme_bg_color = BG_CANVAS;
    visuals.faint_bg_color = BG_BAR;
    visuals.code_bg_color = BG_CANVAS;

    visuals.widgets.noninteractive.bg_fill = popup_bg;
    visuals.widgets.noninteractive.weak_bg_fill = popup_bg;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, popup_border);

    visuals.widgets.inactive.bg_fill = Color32::TRANSPARENT;
    visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    visuals.widgets.inactive.bg_stroke = Stroke::NONE;
    visuals.widgets.inactive.expansion = 0.0;

    visuals.widgets.hovered.bg_fill = BG_HOVER;
    visuals.widgets.hovered.weak_bg_fill = BG_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::NONE;
    visuals.widgets.hovered.expansion = 0.0;

    visuals.widgets.active.bg_fill = BG_HOVER;
    visuals.widgets.active.weak_bg_fill = BG_HOVER;
    visuals.widgets.active.bg_stroke = Stroke::NONE;
    visuals.widgets.active.expansion = 0.0;

    visuals.selection.bg_fill = Color32::from_rgb(0x26, 0x4F, 0x78);
    visuals.selection.stroke = Stroke::new(1.0, Color32::from_rgb(0xE6, 0xED, 0xF3));
    visuals.window_stroke = Stroke::new(1.0, popup_border);

    ctx.options_mut(|o| o.theme_preference = egui::ThemePreference::Dark);
    ctx.set_visuals_of(egui::Theme::Dark, visuals.clone());
    ctx.set_visuals_of(egui::Theme::Light, visuals);
    ctx.all_styles_mut(|style| {
        style.interaction.selectable_labels = false;
    });
}

fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    if let Some((name, bytes)) = load_first_existing_font(&mono_font_candidates()) {
        fonts
            .font_data
            .insert(name.clone(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, name);
    }

    if let Some((name, bytes)) = load_first_existing_font(&cjk_font_candidates()) {
        fonts
            .font_data
            .insert(name.clone(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, name.clone());
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .push(name);
    }

    ctx.set_fonts(fonts);
}

fn mono_font_candidates() -> Vec<(&'static str, PathBuf)> {
    let mut list = Vec::new();
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        let user_fonts = PathBuf::from(local_app_data).join("Microsoft/Windows/Fonts");
        list.push((
            "jetbrains_mono_user",
            user_fonts.join("JetBrainsMono-Regular.ttf"),
        ));
        list.push(("cascadia_mono_user", user_fonts.join("CascadiaMono.ttf")));
    }
    let sys_fonts = PathBuf::from(r"C:\Windows\Fonts");
    list.push((
        "jetbrains_mono",
        sys_fonts.join("JetBrainsMono-Regular.ttf"),
    ));
    list.push(("cascadia_mono", sys_fonts.join("CascadiaMono.ttf")));
    list.push(("consolas", sys_fonts.join("consola.ttf")));
    list
}

fn cjk_font_candidates() -> Vec<(&'static str, PathBuf)> {
    let sys_fonts = PathBuf::from(r"C:\Windows\Fonts");
    vec![("ms_yahei_ui", sys_fonts.join("msyh.ttc"))]
}

fn load_first_existing_font(candidates: &[(&str, PathBuf)]) -> Option<(String, Vec<u8>)> {
    for (name, path) in candidates {
        if path.exists() {
            match fs::read(path) {
                Ok(bytes) => return Some(((*name).to_string(), bytes)),
                Err(err) => eprintln!("failed to read font {}: {err}", path.display()),
            }
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn apply_win11_dark_titlebar(cc: &eframe::CreationContext<'_>) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
        DwmSetWindowAttribute,
    };

    let Ok(handle) = cc.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return;
    };
    let hwnd = win32.hwnd.get() as *mut std::ffi::c_void;
    let enabled: i32 = 1;
    // SAFETY: `hwnd` is a valid top-level Win32 window handle obtained from eframe,
    // and `enabled` points to a 4-byte BOOL value as required by DWMWA_USE_IMMERSIVE_DARK_MODE.
    let hr = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&raw const enabled).cast(),
            std::mem::size_of::<i32>() as u32,
        )
    };
    if hr < 0 {
        eprintln!("DwmSetWindowAttribute(DWMWA_USE_IMMERSIVE_DARK_MODE) failed: 0x{hr:08x}");
    }

    let corner_pref: i32 = DWMWCP_ROUND;
    // SAFETY: `corner_pref` is a valid 4-byte DWM_WINDOW_CORNER_PREFERENCE enum value.
    let hr_corner = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&raw const corner_pref).cast(),
            std::mem::size_of::<i32>() as u32,
        )
    };
    if hr_corner < 0 {
        eprintln!(
            "DwmSetWindowAttribute(DWMWA_WINDOW_CORNER_PREFERENCE) failed: 0x{hr_corner:08x}"
        );
    }
}

#[cfg(not(target_os = "windows"))]
fn apply_win11_dark_titlebar(_cc: &eframe::CreationContext<'_>) {}

fn ensure_portable_cwd() {
    if cfg!(debug_assertions) || std::env::var_os("CARGO_MANIFEST_DIR").is_some() {
        return;
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
        && let Err(err) = std::env::set_current_dir(dir)
    {
        eprintln!("failed to switch working dir to {}: {err}", dir.display());
    }
}
