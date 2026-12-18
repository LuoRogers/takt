#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod config;
mod connections;
mod echo_buffer;
mod lua;
mod ssh;
mod ui;
mod zmodem;

use std::path::Path;

use gpui_kit::component::TitleBar;
use gpui_kit::{AppContext as _, Bounds, TaskExt as _, WindowBounds, WindowOptions, px, size};

use crate::commands::{COMMANDS_FILE_NAME, load_or_init as load_or_init_commands};
use crate::config::{AppConfig, CONFIG_FILE_NAME, load_or_init};
use crate::connections::{CONNECTIONS_FILE_NAME, load_or_init as load_or_init_connections};
use crate::ui::app::TaktApp;
use crate::ui::theme::apply_takt_theme;

fn main() {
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

    let rt_handle = runtime.handle().clone();

    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            apply_takt_theme(cx);
            ui::app::bind_global_keys(cx);

            let bounds = Bounds::centered(None, size(px(1120.0), px(720.0)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(640.0), px(400.0))),
                ..TitleBar::window_options()
            };

            let config = config.clone();
            let commands = commands.clone();
            let connections = connections.clone();
            let startup_error = startup_error.clone();
            let rt_handle = rt_handle.clone();

            gpui_kit::open_window(options, cx, move |window, cx| {
                window.set_window_title("Takt");
                cx.new(|cx| {
                    TaktApp::new(
                        rt_handle,
                        config,
                        commands,
                        connections,
                        startup_error,
                        window,
                        cx,
                    )
                })
            })
            .detach_and_log_err(cx);
        });
}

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
