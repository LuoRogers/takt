use std::path::Path;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Button, Color32, CornerRadius, CursorIcon, Frame, Key, RichText, Stroke, Vec2,
};

use crate::commands::{
    COMMANDS_FILE_NAME, CommandItem, move_command_edge, move_command_step, rename_group,
    save as save_commands,
};
use crate::config::{
    AppConfig, CONFIG_FILE_NAME, IP_HISTORY_CSV_PATH, load_ip_history_csv, resolve_target,
    save as save_config,
};
use crate::ssh_session::ConnectParams;
use crate::ui::cmd_panel::{CmdPanelAction, CmdPanelState, show_cmd_panel};
use crate::ui::session_actions::{DispatchResult, TabSession, dispatch_command, poll_all_tabs};
use crate::ui::settings_popover::FirmwareLockWatcher;
use crate::ui::status_bar::{StatusBarAction, show_status_bar};
use crate::ui::terminal::BG_CANVAS;
pub use crate::ui::top_bar::{BG_BAR, BG_HOVER};
use crate::ui::top_bar::{ConfigDraft, TabVisual, TopBarAction, show_top_bar};

const TOAST_DURATION: Duration = Duration::from_millis(1500);

pub struct TaktApp {
    runtime: tokio::runtime::Handle,
    config: AppConfig,
    commands: Vec<CommandItem>,
    cmd_panel: CmdPanelState,
    tabs: Vec<TabSession>,
    active_tab: usize,
    target_input: String,
    history: Vec<String>,
    history_open: bool,
    config_open: bool,
    config_draft: ConfigDraft,
    firmware_lock: FirmwareLockWatcher,
    zen_mode: bool,
    toast: Option<(String, Instant)>,
    local_error: Option<String>,
    hover_preview: Option<String>,
    focus_terminal_next: bool,
    focus_target_input_next: bool,
}

impl TaktApp {
    pub fn new(
        runtime: tokio::runtime::Handle,
        ctx: egui::Context,
        config: AppConfig,
        commands: Vec<CommandItem>,
        startup_error: Option<String>,
    ) -> Self {
        let mut local_error = startup_error;
        let history = match load_ip_history_csv(Path::new(IP_HISTORY_CSV_PATH)) {
            Ok(list) => list,
            Err(err) => {
                if local_error.is_none() {
                    local_error = Some(err);
                }
                Vec::new()
            }
        };

        let first_tab = TabSession::new_default(&runtime, ctx.clone(), config.transfer.clone());
        let config_draft = ConfigDraft::from_config(&config);

        let mut app = Self {
            runtime,
            config,
            commands,
            cmd_panel: CmdPanelState::default(),
            tabs: vec![first_tab],
            active_tab: 0,
            target_input: String::new(),
            history,
            history_open: false,
            config_open: false,
            config_draft,
            firmware_lock: FirmwareLockWatcher::default(),
            zen_mode: false,
            toast: None,
            local_error,
            hover_preview: None,
            focus_terminal_next: false,
            focus_target_input_next: false,
        };
        app.firmware_lock
            .refresh(&app.runtime, &ctx, &app.config.transfer);
        app
    }

    fn show_toast(&mut self, ctx: &egui::Context, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
        ctx.request_repaint_after(TOAST_DURATION);
    }

    fn push_history(&mut self, entry: String) {
        self.history.retain(|item| item != &entry);
        self.history.insert(0, entry);
        if self.history.len() > 24 {
            self.history.truncate(24);
        }
    }

    fn reload_csv_history(&mut self) {
        match load_ip_history_csv(Path::new(IP_HISTORY_CSV_PATH)) {
            Ok(csv_list) => {
                for entry in csv_list.into_iter().rev() {
                    self.push_history(entry);
                }
            }
            Err(err) => self.local_error = Some(err),
        }
    }

    fn connect_target(&mut self, ctx: &egui::Context, raw_input: &str) {
        let resolved = match resolve_target(
            raw_input,
            &self.config.connection.ip_prefix,
            self.config.connection.default_port,
        ) {
            Ok(r) => r,
            Err(err) => {
                self.local_error = Some(err);
                return;
            }
        };

        if !self.tabs[self.active_tab].is_idle() {
            let (cols, rows) = self.tabs[self.active_tab].terminal.size();
            let tab = TabSession::new(
                &self.runtime,
                ctx.clone(),
                self.config.transfer.clone(),
                cols,
                rows,
            );
            self.tabs.push(tab);
            self.active_tab = self.tabs.len() - 1;
        }

        let history_entry = if resolved.port == self.config.connection.default_port {
            resolved.host.clone()
        } else {
            format!("{}:{}", resolved.host, resolved.port)
        };
        self.push_history(history_entry);

        self.local_error = None;
        let tab = &mut self.tabs[self.active_tab];
        let (cols, rows) = tab.terminal.size();
        tab.host = Some(resolved.host.clone());

        let username = resolved
            .username
            .unwrap_or_else(|| self.config.connection.username.clone());

        if let Err(err) = tab.session.connect(ConnectParams {
            host: resolved.host,
            port: resolved.port,
            username,
            password: self.config.connection.password.clone(),
            identity_file: self.config.connection.identity_file.clone(),
            cols,
            rows,
            auto_reconnect: self.config.connection.auto_reconnect,
            reconnect_interval_secs: self.config.connection.reconnect_interval_secs,
        }) {
            self.local_error = Some(err);
        } else {
            self.target_input.clear();
            self.focus_terminal_next = true;
        }
    }

    fn persist_commands(&mut self, ctx: &egui::Context, toast_msg: &str) {
        match save_commands(Path::new(COMMANDS_FILE_NAME), &self.commands) {
            Ok(()) => {
                self.local_error = None;
                self.show_toast(ctx, toast_msg);
            }
            Err(err) => self.local_error = Some(err),
        }
    }

    fn add_new_tab(&mut self, ctx: &egui::Context) {
        let (cols, rows) = self.tabs[self.active_tab].terminal.size();
        let tab = TabSession::new(
            &self.runtime,
            ctx.clone(),
            self.config.transfer.clone(),
            cols,
            rows,
        );
        self.tabs.push(tab);
        self.active_tab = self.tabs.len() - 1;
        self.local_error = None;
        self.focus_terminal_next = true;
    }

    fn close_tab(&mut self, ctx: &egui::Context, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        let (cols, rows) = self.tabs[idx].terminal.size();
        let mut removed = self.tabs.remove(idx);
        if let Some(lua) = removed.lua_run.take() {
            lua.stop();
        }
        removed.session.shutdown();

        if self.tabs.is_empty() {
            self.tabs.push(TabSession::new(
                &self.runtime,
                ctx.clone(),
                self.config.transfer.clone(),
                cols,
                rows,
            ));
            self.active_tab = 0;
        } else if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        } else if idx < self.active_tab {
            self.active_tab -= 1;
        }
        self.local_error = None;
        self.focus_terminal_next = true;
    }

    fn close_other_tabs(&mut self, ctx: &egui::Context, keep_idx: usize) {
        if keep_idx >= self.tabs.len() {
            return;
        }
        for idx in (0..self.tabs.len()).rev() {
            if idx != keep_idx {
                self.close_tab(ctx, idx);
            }
        }
    }

    fn duplicate_tab(&mut self, ctx: &egui::Context, idx: usize) {
        let Some(host) = self.tabs.get(idx).and_then(|t| t.host.clone()) else {
            return;
        };
        self.add_new_tab(ctx);
        self.connect_target(ctx, &host);
    }

    fn move_tab(&mut self, idx: usize, delta: i32) {
        let target = idx as i32 + delta;
        if target < 0 || (target as usize) >= self.tabs.len() {
            return;
        }
        let target = target as usize;
        self.tabs.swap(idx, target);
        if self.active_tab == idx {
            self.active_tab = target;
        } else if self.active_tab == target {
            self.active_tab = idx;
        }
    }

    fn handle_global_shortcuts(&mut self, ctx: &egui::Context) {
        let mut toggle_zen = false;
        let mut focus_cmd_search = false;
        let mut open_term_search = false;
        let mut focus_addr = false;
        let mut new_tab = false;
        let mut cycle_dir: i32 = 0;
        let mut jump_tab: Option<usize> = None;
        let mut close_current = false;
        let overlay_open = self.config_open
            || self.history_open
            || self.cmd_panel.editor.is_some()
            || self.cmd_panel.renaming_group.is_some()
            || self.tabs[self.active_tab].terminal.is_search_open();

        ctx.input_mut(|i| {
            if i.consume_key(egui::Modifiers::NONE, Key::F11) {
                toggle_zen = true;
            }
            if i.consume_key(egui::Modifiers::CTRL, Key::K) {
                focus_cmd_search = true;
            }
            if i.consume_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, Key::F) {
                open_term_search = true;
            }
            if i.consume_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, Key::L) {
                focus_addr = true;
            }
            if !overlay_open {
                if i.consume_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, Key::Tab) {
                    cycle_dir = -1;
                } else if i.consume_key(egui::Modifiers::CTRL, Key::Tab) {
                    cycle_dir = 1;
                }
                if i.consume_key(egui::Modifiers::CTRL, Key::W) {
                    close_current = true;
                }
                if i.consume_key(egui::Modifiers::CTRL, Key::T) {
                    new_tab = true;
                }
                let num_keys = [
                    Key::Num1,
                    Key::Num2,
                    Key::Num3,
                    Key::Num4,
                    Key::Num5,
                    Key::Num6,
                    Key::Num7,
                    Key::Num8,
                    Key::Num9,
                ];
                for (n, key) in num_keys.into_iter().enumerate() {
                    if i.consume_key(egui::Modifiers::CTRL, key) {
                        jump_tab = Some(n);
                        break;
                    }
                }
            }
        });

        if toggle_zen {
            self.zen_mode = !self.zen_mode;
            self.history_open = false;
            self.config_open = false;
            self.focus_terminal_next = true;
        }
        if focus_cmd_search {
            self.zen_mode = false;
            self.cmd_panel.open = true;
            self.cmd_panel.focus_search_next = true;
        }
        if open_term_search {
            self.tabs[self.active_tab].terminal.open_search();
        }
        if focus_addr {
            self.zen_mode = false;
            self.focus_target_input_next = true;
        }
        if new_tab {
            self.add_new_tab(ctx);
        }
        if let Some(n) = jump_tab
            && n < self.tabs.len()
        {
            self.active_tab = n;
            self.local_error = None;
            self.focus_terminal_next = true;
        }
        if cycle_dir != 0 && self.tabs.len() > 1 {
            let len = self.tabs.len() as i32;
            self.active_tab = ((self.active_tab as i32 + cycle_dir).rem_euclid(len)) as usize;
            self.local_error = None;
            self.focus_terminal_next = true;
        }
        if close_current {
            self.close_tab(ctx, self.active_tab);
        }
    }
}

impl eframe::App for TaktApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if let Some(err) = self.firmware_lock.poll() {
            self.local_error = Some(err);
        }
        self.handle_global_shortcuts(&ctx);

        let polled = poll_all_tabs(
            &mut self.tabs,
            self.active_tab,
            &self.runtime,
            &ctx,
            &self.config,
        );
        if polled.history_dirty {
            self.reload_csv_history();
        }
        if let Some(msg) = polled.toast {
            self.show_toast(&ctx, msg);
        }
        if let Some(err) = polled.error {
            self.local_error = Some(err);
        }

        if let Some((_, since)) = &self.toast {
            let elapsed = since.elapsed();
            if elapsed >= TOAST_DURATION {
                self.toast = None;
            } else {
                ctx.request_repaint_after(TOAST_DURATION - elapsed);
            }
        }

        if !self.zen_mode {
            let tab_visuals: Vec<TabVisual> = self
                .tabs
                .iter()
                .enumerate()
                .map(|(idx, tab)| TabVisual {
                    label: tab.label(&self.config.connection.ip_prefix),
                    state: tab.session.snapshot().state,
                    has_target: tab.host.is_some(),
                    active: idx == self.active_tab,
                })
                .collect();

            match show_top_bar(
                ui,
                &self.config,
                &mut self.target_input,
                &mut self.focus_target_input_next,
                &self.history,
                &tab_visuals,
                self.cmd_panel.open,
                &mut self.history_open,
                &mut self.config_open,
                &mut self.config_draft,
            ) {
                TopBarAction::None => {}
                TopBarAction::ConnectInput => {
                    let input = self.target_input.clone();
                    self.connect_target(&ctx, &input);
                }
                TopBarAction::ConnectHistory(entry) => self.connect_target(&ctx, &entry),
                TopBarAction::SelectTab(idx) if idx < self.tabs.len() => {
                    self.active_tab = idx;
                    self.local_error = None;
                    self.focus_terminal_next = true;
                }
                TopBarAction::SelectTab(_) => {}
                TopBarAction::CloseTab(idx) => self.close_tab(&ctx, idx),
                TopBarAction::CloseOtherTabs(idx) => self.close_other_tabs(&ctx, idx),
                TopBarAction::DuplicateTab(idx) => self.duplicate_tab(&ctx, idx),
                TopBarAction::ReconnectTab(idx) if idx < self.tabs.len() => {
                    self.active_tab = idx;
                    self.local_error = None;
                    if let Err(err) = self.tabs[idx].session.reconnect_now() {
                        self.local_error = Some(err);
                    } else {
                        self.focus_terminal_next = true;
                    }
                }
                TopBarAction::ReconnectTab(_) => {}
                TopBarAction::ClearTab(idx) if idx < self.tabs.len() => {
                    let tab = &self.tabs[idx];
                    tab.terminal.clear_buffer(&tab.session);
                    self.show_toast(&ctx, "已清空缓冲");
                }
                TopBarAction::ClearTab(_) => {}
                TopBarAction::MoveTab(idx, delta) => self.move_tab(idx, delta),
                TopBarAction::NewTab => self.add_new_tab(&ctx),
                TopBarAction::ToggleCmdPanel => {
                    self.cmd_panel.open = !self.cmd_panel.open;
                    self.focus_terminal_next = true;
                }
                TopBarAction::SaveConfig(new_cfg) => {
                    let transfer_changed = new_cfg.transfer != self.config.transfer;
                    self.config = new_cfg;
                    for tab in &self.tabs {
                        if let Err(err) = tab
                            .session
                            .update_transfer_config(self.config.transfer.clone())
                        {
                            self.local_error = Some(err);
                        }
                    }
                    if transfer_changed {
                        self.firmware_lock
                            .refresh(&self.runtime, &ctx, &self.config.transfer);
                    }
                    match save_config(Path::new(CONFIG_FILE_NAME), &self.config) {
                        Ok(()) => {
                            self.local_error = None;
                            self.show_toast(&ctx, "已保存");
                        }
                        Err(err) => self.local_error = Some(err),
                    }
                }
            }
        }

        let active = &self.tabs[self.active_tab];
        let snapshot = active.session.snapshot();
        let has_target = active.host.is_some();
        let term_size = active.terminal.size();
        let zoom_pct = active.terminal.zoom_pct();
        let is_logging = active.session.is_logging();
        let lua_state = active.lua_run.as_ref().and_then(|r| r.ui_state());
        let pending_confirm = active
            .lua_run
            .as_ref()
            .and_then(|r| r.pending_confirm_message());
        let effective_err = self.local_error.as_deref().or(active.last_error.as_deref());
        let toast_str = self.toast.as_ref().map(|(m, _)| m.as_str());

        match show_status_bar(
            ui,
            &snapshot,
            has_target,
            term_size,
            zoom_pct,
            is_logging,
            self.zen_mode,
            self.cmd_panel.broadcast,
            self.firmware_lock.info(),
            lua_state.as_ref(),
            pending_confirm.as_deref(),
            self.hover_preview.as_deref(),
            effective_err,
            toast_str,
        ) {
            StatusBarAction::None => {}
            StatusBarAction::Reconnect => {
                self.local_error = None;
                if let Err(err) = self.tabs[self.active_tab].session.reconnect_now() {
                    self.local_error = Some(err);
                } else {
                    self.focus_terminal_next = true;
                }
            }
            StatusBarAction::Disconnect => {
                self.local_error = None;
                if let Err(err) = self.tabs[self.active_tab].session.disconnect() {
                    self.local_error = Some(err);
                }
            }
            StatusBarAction::StopActive => {
                if let Err(err) = self.tabs[self.active_tab].stop_active() {
                    self.local_error = Some(err);
                }
            }
            StatusBarAction::ConfirmYes => {
                if let Some(lua) = &self.tabs[self.active_tab].lua_run {
                    lua.answer_confirm(true);
                }
            }
            StatusBarAction::ConfirmNo => {
                if let Some(lua) = &self.tabs[self.active_tab].lua_run {
                    lua.answer_confirm(false);
                }
            }
            StatusBarAction::ToggleLogging => {
                let tab = &self.tabs[self.active_tab];
                match tab.session.toggle_logging(tab.host.as_deref()) {
                    Ok(Some(path)) => {
                        let name = path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("session.log");
                        self.show_toast(&ctx, format!("开始录制: {name}"));
                    }
                    Ok(None) => self.show_toast(&ctx, "已停止录制"),
                    Err(err) => self.local_error = Some(err),
                }
            }
            StatusBarAction::ResetZoom => {
                self.tabs[self.active_tab].terminal.reset_zoom();
                self.focus_terminal_next = true;
            }
        }

        let running_lua_path = self.tabs[self.active_tab]
            .lua_run
            .as_ref()
            .map(|r| r.script_path().clone());
        let new_hover_preview = if !self.zen_mode && self.cmd_panel.open {
            let cmd_out = show_cmd_panel(
                ui,
                &self.commands,
                &mut self.cmd_panel,
                running_lua_path.as_deref(),
            );
            match cmd_out.action {
                CmdPanelAction::None => {}
                CmdPanelAction::Execute(idx) => {
                    if let Some(item) = self.commands.get(idx).cloned() {
                        match dispatch_command(
                            &mut self.tabs,
                            self.active_tab,
                            &item,
                            self.cmd_panel.broadcast,
                            &self.runtime,
                            &ctx,
                            &self.config,
                        ) {
                            DispatchResult::Ok => self.local_error = None,
                            DispatchResult::Toast(m) => {
                                self.local_error = None;
                                self.show_toast(&ctx, m);
                            }
                            DispatchResult::Error(err) => self.local_error = Some(err),
                        }
                        self.focus_terminal_next = true;
                    }
                }
                CmdPanelAction::TogglePin(idx) => {
                    if let Some(item) = self.commands.get_mut(idx) {
                        item.pinned = !item.pinned;
                        if let Some(draft) = self.cmd_panel.editor.as_mut()
                            && draft.edit_idx == Some(idx)
                        {
                            draft.pinned = item.pinned;
                        }
                        self.persist_commands(&ctx, "已保存");
                    }
                }
                CmdPanelAction::Upsert(edit_idx, item) => {
                    match edit_idx {
                        Some(idx) if idx < self.commands.len() => self.commands[idx] = item,
                        _ => self.commands.push(item),
                    }
                    self.persist_commands(&ctx, "已保存");
                }
                CmdPanelAction::Delete(idx) => {
                    if idx < self.commands.len() {
                        self.commands.remove(idx);
                        self.persist_commands(&ctx, "已删除");
                    }
                }
                CmdPanelAction::MoveStep { idx, group, delta } => {
                    if move_command_step(&mut self.commands, idx, group.as_deref(), delta) {
                        self.persist_commands(&ctx, "已调整顺序");
                    }
                }
                CmdPanelAction::MoveEdge { idx, group, to_top } => {
                    if move_command_edge(&mut self.commands, idx, group.as_deref(), to_top) {
                        self.persist_commands(&ctx, "已调整顺序");
                    }
                }
                CmdPanelAction::RenameGroup { old_name, new_name } => {
                    let n = rename_group(&mut self.commands, &old_name, &new_name);
                    if n > 0 {
                        self.persist_commands(&ctx, &format!("已重命名分组 ({n})"));
                    }
                }
                CmdPanelAction::ReturnFocusToTerminal => self.focus_terminal_next = true,
            }
            cmd_out.hover_preview
        } else {
            None
        };
        if new_hover_preview != self.hover_preview {
            self.hover_preview = new_hover_preview;
            ctx.request_repaint();
        }

        let mut quick_connect_target: Option<String> = None;
        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(BG_CANVAS))
            .show(ui, |ui| {
                if self.tabs[self.active_tab].is_idle() {
                    quick_connect_target = show_idle_quick_connect(ui, &self.history);
                    return;
                }
                let focus_now = self.focus_terminal_next;
                self.focus_terminal_next = false;
                let tab = &mut self.tabs[self.active_tab];
                let outcome = tab.terminal.show(ui, &tab.session, focus_now);
                if outcome.copied {
                    self.show_toast(&ctx, "已复制");
                }
                if let Some(err) = outcome.error {
                    self.local_error = Some(err);
                }
            });
        if let Some(target) = quick_connect_target {
            self.connect_target(&ctx, &target);
        }
    }
}

fn show_idle_quick_connect(ui: &mut egui::Ui, history: &[String]) -> Option<String> {
    let mut picked = None;
    let muted = Color32::from_rgb(0x6E, 0x76, 0x81);
    let primary = Color32::from_rgb(0xC9, 0xD1, 0xD9);
    let border = Color32::from_rgb(0x28, 0x2E, 0x38);

    let top_pad = ((ui.available_height() - 120.0) * 0.42).max(24.0);
    ui.vertical_centered(|ui| {
        ui.add_space(top_pad);
        ui.allocate_ui(Vec2::new(480.0, 180.0), |ui| {
            ui.vertical_centered(|ui| {
                ui.spacing_mut().item_spacing.y = 12.0;
                ui.label(RichText::new("Takt").color(primary).size(20.0).strong());

                if !history.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                        for entry in history.iter().take(6) {
                            let btn = Button::new(
                                RichText::new(entry).color(primary).monospace().size(12.0),
                            )
                            .fill(BG_BAR)
                            .stroke(Stroke::new(1.0, border))
                            .corner_radius(CornerRadius::same(4))
                            .min_size(Vec2::new(0.0, 26.0));
                            if ui
                                .add(btn)
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .clicked()
                            {
                                picked = Some(entry.clone());
                            }
                        }
                    });
                }

                ui.label(
                    RichText::new(
                        "Ctrl+Shift+L 地址栏  ·  Ctrl+Shift+F 搜索  ·  Ctrl+K 命令  ·  Ctrl+T 新标签  ·  F11 极简模式",
                    )
                    .color(muted)
                    .size(11.5),
                );
            });
        });
    });
    picked
}
