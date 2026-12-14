use std::path::Path;
use std::time::{Duration, Instant};

use eframe::egui::{self, Frame, Key};

use crate::commands::{Action, COMMANDS_FILE_NAME, CommandItem, save as save_commands};
use crate::config::{
    AppConfig, CONFIG_FILE_NAME, IP_HISTORY_CSV_PATH, TransferConfig, format_tab_label,
    load_ip_history_csv, resolve_target, save as save_config,
};
use crate::ssh_session::{ConnectParams, SessionState, SshSessionHandle};
use crate::ui::cmd_panel::{CmdPanelAction, CmdPanelState, show_cmd_panel};
use crate::ui::settings_popover::FirmwareLockWatcher;
use crate::ui::status_bar::{StatusBarAction, show_status_bar};
use crate::ui::terminal::{BG_CANVAS, TerminalView};
pub use crate::ui::top_bar::{BG_BAR, BG_HOVER};
use crate::ui::top_bar::{ConfigDraft, TabVisual, TopBarAction, show_top_bar};

const TOAST_DURATION: Duration = Duration::from_millis(1500);
const INITIAL_COLS: u16 = 100;
const INITIAL_ROWS: u16 = 30;

struct TabSession {
    session: SshSessionHandle,
    terminal: TerminalView,
    host: Option<String>,
    last_notice_seq: u64,
}

impl TabSession {
    fn new(
        runtime: &tokio::runtime::Handle,
        ctx: egui::Context,
        transfer_cfg: TransferConfig,
    ) -> Self {
        Self {
            session: SshSessionHandle::spawn(
                runtime,
                ctx,
                INITIAL_COLS,
                INITIAL_ROWS,
                transfer_cfg,
            ),
            terminal: TerminalView::new(INITIAL_COLS, INITIAL_ROWS),
            host: None,
            last_notice_seq: 0,
        }
    }

    fn is_idle(&self) -> bool {
        self.host.is_none() && matches!(self.session.snapshot().state, SessionState::Disconnected)
    }

    fn label(&self, ip_prefix: &str) -> String {
        match &self.host {
            Some(host) => format_tab_label(host, ip_prefix),
            None => "New".to_string(),
        }
    }
}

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

        let first_tab = TabSession::new(&runtime, ctx.clone(), config.transfer.clone());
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
            let tab = TabSession::new(&self.runtime, ctx.clone(), self.config.transfer.clone());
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

    fn execute_command(&mut self, ctx: &egui::Context, idx: usize) {
        let Some(item) = self.commands.get(idx).cloned() else {
            return;
        };

        match item.action {
            Action::Send { text, enter } => {
                let mut payload = text.into_bytes();
                if enter {
                    payload.push(b'\r');
                }
                if self.cmd_panel.broadcast {
                    let mut sent_count = 0usize;
                    let mut first_err: Option<String> = None;
                    for tab in &self.tabs {
                        if matches!(tab.session.snapshot().state, SessionState::Connected) {
                            match tab.session.send_bytes(payload.clone()) {
                                Ok(()) => sent_count += 1,
                                Err(err) if first_err.is_none() => first_err = Some(err),
                                Err(_) => {}
                            }
                        }
                    }
                    if let Some(err) = first_err {
                        self.local_error = Some(err);
                    } else if sent_count == 0 {
                        self.show_toast(ctx, "No connected sessions");
                    } else {
                        self.local_error = None;
                        self.show_toast(ctx, format!("Broadcast ({sent_count})"));
                    }
                } else {
                    match self.tabs[self.active_tab].session.send_bytes(payload) {
                        Ok(()) => self.local_error = None,
                        Err(err) => self.local_error = Some(err),
                    }
                }
                self.focus_terminal_next = true;
            }
            Action::Lua { .. } => {
                self.show_toast(ctx, "Lua engine not enabled yet");
                self.focus_terminal_next = true;
            }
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
        let tab = TabSession::new(&self.runtime, ctx.clone(), self.config.transfer.clone());
        self.tabs.push(tab);
        self.active_tab = self.tabs.len() - 1;
        self.focus_terminal_next = true;
    }

    fn close_tab(&mut self, ctx: &egui::Context, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        let removed = self.tabs.remove(idx);
        removed.session.shutdown();

        if self.tabs.is_empty() {
            self.tabs.push(TabSession::new(
                &self.runtime,
                ctx.clone(),
                self.config.transfer.clone(),
            ));
            self.active_tab = 0;
        } else if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        } else if idx < self.active_tab {
            self.active_tab -= 1;
        }
        self.focus_terminal_next = true;
    }

    fn handle_global_shortcuts(&mut self, ctx: &egui::Context) {
        let mut toggle_zen = false;
        let mut focus_cmd_search = false;
        let mut cycle_dir: i32 = 0;
        let mut close_current = false;

        ctx.input_mut(|i| {
            if i.consume_key(egui::Modifiers::NONE, Key::F11) {
                toggle_zen = true;
            }
            if i.consume_key(egui::Modifiers::CTRL, Key::K) {
                focus_cmd_search = true;
            }
            if i.consume_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, Key::Tab) {
                cycle_dir = -1;
            } else if i.consume_key(egui::Modifiers::CTRL, Key::Tab) {
                cycle_dir = 1;
            }
            if i.consume_key(egui::Modifiers::CTRL, Key::W) {
                close_current = true;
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
        if cycle_dir != 0 && self.tabs.len() > 1 {
            let len = self.tabs.len() as i32;
            self.active_tab = ((self.active_tab as i32 + cycle_dir).rem_euclid(len)) as usize;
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
                    self.focus_terminal_next = true;
                }
                TopBarAction::SelectTab(_) => {}
                TopBarAction::CloseTab(idx) => self.close_tab(&ctx, idx),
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
                            self.show_toast(&ctx, "Saved");
                        }
                        Err(err) => self.local_error = Some(err),
                    }
                }
            }
        }

        let snapshot = self.tabs[self.active_tab].session.snapshot();
        if let Some((seq, msg)) = &snapshot.transfer_notice
            && *seq > self.tabs[self.active_tab].last_notice_seq
        {
            self.tabs[self.active_tab].last_notice_seq = *seq;
            self.show_toast(&ctx, msg.clone());
        }

        let has_target = self.tabs[self.active_tab].host.is_some();
        let toast_str = self.toast.as_ref().map(|(m, _)| m.as_str());
        match show_status_bar(
            ui,
            &snapshot,
            has_target,
            self.zen_mode,
            self.cmd_panel.broadcast,
            self.firmware_lock.info(),
            self.hover_preview.as_deref(),
            self.local_error.as_deref(),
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
            StatusBarAction::StopTransfer => {
                if let Err(err) = self.tabs[self.active_tab].session.cancel_transfer() {
                    self.local_error = Some(err);
                }
            }
        }

        let new_hover_preview = if !self.zen_mode && self.cmd_panel.open {
            let cmd_out = show_cmd_panel(ui, &self.commands, &mut self.cmd_panel);
            match cmd_out.action {
                CmdPanelAction::None => {}
                CmdPanelAction::Execute(idx) => self.execute_command(&ctx, idx),
                CmdPanelAction::TogglePin(idx) => {
                    if let Some(item) = self.commands.get_mut(idx) {
                        item.pinned = !item.pinned;
                        self.persist_commands(&ctx, "Saved");
                    }
                }
                CmdPanelAction::Upsert(edit_idx, item) => {
                    match edit_idx {
                        Some(idx) if idx < self.commands.len() => self.commands[idx] = item,
                        _ => self.commands.push(item),
                    }
                    self.persist_commands(&ctx, "Saved");
                }
                CmdPanelAction::Delete(idx) => {
                    if idx < self.commands.len() {
                        self.commands.remove(idx);
                        self.persist_commands(&ctx, "Deleted");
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

        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(BG_CANVAS))
            .show(ui, |ui| {
                let focus_now = self.focus_terminal_next;
                self.focus_terminal_next = false;
                let tab = &mut self.tabs[self.active_tab];
                let outcome = tab.terminal.show(ui, &tab.session, focus_now);
                if outcome.copied {
                    self.show_toast(&ctx, "Copied");
                }
                if let Some(err) = outcome.error {
                    self.local_error = Some(err);
                }
            });
    }
}
