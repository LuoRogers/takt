use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Frame, Key, ViewportCommand};

use crate::commands::{
    COMMANDS_FILE_NAME, CommandItem, move_command_edge, move_command_step, rename_group,
    save as save_commands,
};
use crate::config::{
    AppConfig, CONFIG_FILE_NAME, IP_HISTORY_CSV_PATH, load_ip_history_csv, resolve_target,
    save as save_config,
};
use crate::connections::{
    CONNECTIONS_FILE_NAME, SavedConnection, filter_saved_connections, save as save_connections,
};
use crate::lua::runner::{clear_lua_log, lua_log_len, snapshot_lua_log};
use crate::ssh::session::{ConnectParams, SessionState};
use crate::ssh::transport::set_repaint_interval_ms;
use crate::ui::commands::{CmdPanelAction, CmdPanelState, show_cmd_panel};
use crate::ui::session_actions::{DispatchResult, TabSession, dispatch_command, poll_all_tabs};
use crate::ui::theme::BG_CANVAS;
use crate::ui::views::connections::{ConnectionDraft, ConnectionViewOutcome, show_connection_view};
use crate::ui::views::grid::{GRID_PAGE_SIZE, GridAction, ViewMode, paginate_grid, show_grid_view};
use crate::ui::views::lua_log::{LuaLogAction, show_lua_log_panel};
use crate::ui::views::settings::{
    ConfigDraft, FirmwareLockWatcher, SettingsOutcome, show_settings_view,
};
use crate::ui::views::welcome::{WelcomeAction, show_welcome_view};
use crate::ui::window::frame::{handle_window_resize, paint_window_border};
use crate::ui::window::status_bar::{StatusBarAction, StatusBarState, show_status_bar};
use crate::ui::window::top_bar::{TabVisual, TopBarAction, TopBarState, show_top_bar};

const TOAST_DURATION: Duration = Duration::from_millis(1500);

pub struct TaktApp {
    runtime: tokio::runtime::Handle,
    config: AppConfig,
    commands: Vec<CommandItem>,
    connections: Vec<SavedConnection>,
    cmd_panel: CmdPanelState,
    tabs: Vec<TabSession>,
    active_tab: usize,
    target_input: String,
    history: Vec<String>,
    history_open: bool,
    history_selected: Option<usize>,
    config_open: bool,
    config_draft: ConfigDraft,
    connection_draft: Option<ConnectionDraft>,
    firmware_lock: FirmwareLockWatcher,
    view_mode: ViewMode,
    grid_page: usize,
    zen_mode: bool,
    toast: Option<(String, Instant)>,
    local_error: Option<String>,
    hover_preview: Option<String>,
    focus_terminal_next: bool,
    focus_target_input_next: bool,
    scroll_active_tab_next: bool,
}

impl TaktApp {
    pub fn new(
        runtime: tokio::runtime::Handle,
        ctx: egui::Context,
        config: AppConfig,
        commands: Vec<CommandItem>,
        connections: Vec<SavedConnection>,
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
            connections,
            cmd_panel: CmdPanelState::default(),
            tabs: vec![first_tab],
            active_tab: 0,
            target_input: String::new(),
            history,
            history_open: false,
            history_selected: None,
            config_open: false,
            config_draft,
            connection_draft: None,
            firmware_lock: FirmwareLockWatcher::default(),
            view_mode: ViewMode::Tabs,
            grid_page: 0,
            zen_mode: false,
            toast: None,
            local_error,
            hover_preview: None,
            focus_terminal_next: false,
            focus_target_input_next: true,
            scroll_active_tab_next: true,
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
                self.focus_target_input_next = true;
                self.focus_terminal_next = false;
                return;
            }
        };

        let history_host = if resolved.port == self.config.connection.default_port {
            resolved.host.clone()
        } else {
            format!("{}:{}", resolved.host, resolved.port)
        };
        let history_entry = match &resolved.username {
            Some(user) => format!("{user}@{history_host}"),
            None => history_host,
        };
        self.push_history(history_entry);

        let username = resolved
            .username
            .unwrap_or_else(|| self.config.connection.username.clone());
        self.start_connect(
            ctx,
            resolved.host,
            resolved.port,
            username,
            self.config.connection.password.clone(),
            self.config.connection.identity_file.clone(),
            None,
        );
    }

    fn connect_saved(&mut self, ctx: &egui::Context, connection: &SavedConnection) {
        let host = connection.host.trim().to_string();
        if host.is_empty() {
            self.local_error = Some("保存的连接地址为空".to_string());
            return;
        }
        let effective = connection.effective_config(&self.config);
        if effective.connection.default_port == 0 {
            self.local_error = Some("端口范围为 1–65535".to_string());
            return;
        }
        self.start_connect(
            ctx,
            host,
            effective.connection.default_port,
            effective.connection.username,
            effective.connection.password,
            effective.connection.identity_file,
            Some(connection.clone()),
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn start_connect(
        &mut self,
        ctx: &egui::Context,
        host: String,
        port: u16,
        username: String,
        password: String,
        identity_file: String,
        saved_connection: Option<SavedConnection>,
    ) {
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
            self.sync_grid_page_to_active();
        }

        self.local_error = None;
        let auto_reconnect = self.config.connection.auto_reconnect;
        let reconnect_interval_secs = self.config.connection.reconnect_interval_secs;
        let tab = &mut self.tabs[self.active_tab];
        let (cols, rows) = tab.terminal.size();
        tab.host = Some(host.clone());
        tab.saved_connection = saved_connection;

        if let Err(err) = tab.session.connect(ConnectParams {
            host,
            port,
            username,
            password,
            identity_file,
            cols,
            rows,
            auto_reconnect,
            reconnect_interval_secs,
        }) {
            self.local_error = Some(err);
        } else {
            self.target_input.clear();
            self.history_open = false;
            self.history_selected = None;
            self.focus_target_input_next = false;
            self.focus_terminal_next = true;
        }
    }

    fn commit_commands(
        &mut self,
        ctx: &egui::Context,
        next: Vec<CommandItem>,
        toast_msg: &str,
    ) -> bool {
        match save_commands(Path::new(COMMANDS_FILE_NAME), &next) {
            Ok(()) => {
                self.commands = next;
                self.local_error = None;
                self.show_toast(ctx, toast_msg);
                true
            }
            Err(err) => {
                self.local_error = Some(err);
                false
            }
        }
    }

    fn commit_connections(
        &mut self,
        ctx: &egui::Context,
        next: Vec<SavedConnection>,
        toast_msg: &str,
    ) -> bool {
        match save_connections(Path::new(CONNECTIONS_FILE_NAME), &next) {
            Ok(()) => {
                self.connections = next;
                self.local_error = None;
                self.show_toast(ctx, toast_msg);
                true
            }
            Err(err) => {
                self.local_error = Some(err);
                false
            }
        }
    }

    fn open_connection_editor(&mut self, ctx: &egui::Context, draft: ConnectionDraft) {
        self.config_open = false;
        self.history_open = false;
        self.history_selected = None;
        self.connection_draft = Some(draft);
        self.focus_terminal_next = false;
        self.focus_target_input_next = false;
        ctx.request_repaint();
    }

    fn finish_connection_editor(&mut self, preferred_name: Option<&str>) {
        self.connection_draft = None;
        if self.tabs[self.active_tab].is_idle() {
            let saved_matches = filter_saved_connections(&self.connections, &self.target_input);
            let selected = if saved_matches.is_empty() {
                None
            } else {
                Some(
                    preferred_name
                        .and_then(|name| {
                            saved_matches.iter().position(|(_, connection)| {
                                connection.name.trim().eq_ignore_ascii_case(name)
                            })
                        })
                        .unwrap_or(0),
                )
            };
            self.history_open = selected.is_some();
            self.history_selected = selected;
        } else {
            self.target_input.clear();
            self.history_open = false;
            self.history_selected = None;
        }
        self.focus_main_input();
    }

    fn focus_main_input(&mut self) {
        let idle = self.tabs[self.active_tab].is_idle();
        self.focus_terminal_next = !idle;
        self.focus_target_input_next = idle;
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
        self.sync_grid_page_to_active();
        self.local_error = None;
        self.config_open = false;
        self.history_open = false;
        self.target_input.clear();
        self.focus_terminal_next = false;
        self.focus_target_input_next = true;
    }

    fn sync_grid_page_to_active(&mut self) {
        self.grid_page = self.active_tab / GRID_PAGE_SIZE;
        self.scroll_active_tab_next = true;
    }

    fn toggle_view_mode(&mut self) {
        self.view_mode = match self.view_mode {
            ViewMode::Tabs => {
                self.sync_grid_page_to_active();
                ViewMode::Grid
            }
            ViewMode::Grid => ViewMode::Tabs,
        };
        self.history_open = false;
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
        self.sync_grid_page_to_active();
        self.local_error = None;
        self.focus_terminal_next = !self.tabs[self.active_tab].is_idle();
        self.focus_target_input_next = !self.focus_terminal_next;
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
        let Some(tab) = self.tabs.get(idx).filter(|tab| tab.host.is_some()) else {
            return;
        };
        let saved_connection = tab.saved_connection.clone();
        let snapshot = tab.session.snapshot();
        let target = match (snapshot.username.as_deref(), snapshot.target.as_deref()) {
            (Some(user), Some(target)) => format!("{user}@{target}"),
            (_, Some(target)) => target.to_owned(),
            _ => tab.host.clone().expect("target tab has a host"),
        };
        self.add_new_tab(ctx);
        if let Some(connection) = saved_connection {
            self.connect_saved(ctx, &connection);
        } else {
            self.connect_target(ctx, &target);
        }
    }

    fn draft_for_tab_connection(&self, idx: usize) -> Option<ConnectionDraft> {
        let tab = self.tabs.get(idx)?;
        let host = tab.host.as_ref()?.trim().to_string();
        if host.is_empty() {
            return None;
        }
        if let Some(saved) = &tab.saved_connection {
            if !saved.name.trim().is_empty()
                && let Some(saved_idx) = self
                    .connections
                    .iter()
                    .position(|item| item.name.trim().eq_ignore_ascii_case(saved.name.trim()))
            {
                return Some(ConnectionDraft::from_saved(
                    saved_idx,
                    &self.connections[saved_idx],
                    &self.config.connection,
                ));
            }
            let mut draft = ConnectionDraft::from_saved(0, saved, &self.config.connection);
            draft.edit_idx = None;
            return Some(draft);
        }

        let snapshot = tab.session.snapshot();
        let mut draft = ConnectionDraft::new(&self.config.connection);
        draft.host = host;
        let port = snapshot
            .target
            .as_deref()
            .and_then(|target| target.rsplit_once(':'))
            .and_then(|(_, port)| port.parse::<u16>().ok());
        if let Some(port) = port {
            draft.port_text = port.to_string();
        }
        if let Some(user) = snapshot.username.as_deref() {
            let user = user.trim();
            if !user.is_empty() {
                draft.username = user.to_string();
            }
        }
        Some(draft)
    }

    fn delete_saved_connection(&mut self, ctx: &egui::Context, idx: usize) {
        let Some(removed) = self.connections.get(idx).cloned() else {
            return;
        };
        let mut next = self.connections.clone();
        next.remove(idx);
        if self.commit_connections(ctx, next, "连接已删除") {
            let query = self.target_input.trim();
            if !query.is_empty()
                && (query.eq_ignore_ascii_case(removed.name.trim())
                    || query.eq_ignore_ascii_case(removed.host.trim()))
            {
                self.target_input.clear();
            }
            self.history_open = false;
            self.history_selected = None;
            self.focus_main_input();
        }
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
        self.sync_grid_page_to_active();
    }

    fn handle_global_shortcuts(&mut self, ctx: &egui::Context) {
        if self.connection_draft.is_some() {
            return;
        }
        let mut toggle_zen = false;
        let mut toggle_grid = false;
        let mut toggle_settings = false;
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
            let alt_g = consume_alt_g_shortcuts(&mut i.events);
            if i.consume_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, Key::G) || alt_g {
                toggle_grid = true;
            }
            if i.consume_key(egui::Modifiers::CTRL, Key::Comma) {
                toggle_settings = true;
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
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(self.zen_mode));
            self.history_open = false;
            self.config_open = false;
            self.scroll_active_tab_next = true;
            self.focus_terminal_next = true;
        }
        if toggle_grid {
            self.config_open = false;
            self.toggle_view_mode();
        }
        if toggle_settings {
            if self.zen_mode {
                self.zen_mode = false;
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
            }
            self.config_open = !self.config_open;
            self.history_open = false;
            if !self.config_open {
                self.focus_terminal_next = true;
            }
        }
        if focus_cmd_search {
            if self.zen_mode {
                self.zen_mode = false;
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
            }
            self.cmd_panel.open = true;
            self.config_open = false;
            self.history_open = false;
            self.focus_terminal_next = false;
            self.cmd_panel.focus_search_next = true;
        }
        if open_term_search {
            self.config_open = false;
            self.history_open = false;
            self.tabs[self.active_tab].terminal.open_search();
        }
        if focus_addr {
            if self.zen_mode {
                self.zen_mode = false;
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
            }
            self.config_open = false;
            self.focus_terminal_next = false;
            self.focus_target_input_next = true;
        }
        if new_tab {
            self.add_new_tab(ctx);
        }
        if let Some(n) = jump_tab
            && n < self.tabs.len()
        {
            self.active_tab = n;
            self.sync_grid_page_to_active();
            self.local_error = None;
            self.focus_terminal_next = !self.tabs[n].is_idle();
            self.focus_target_input_next = !self.focus_terminal_next;
        }
        if cycle_dir != 0 && self.tabs.len() > 1 {
            let len = self.tabs.len() as i32;
            self.active_tab = ((self.active_tab as i32 + cycle_dir).rem_euclid(len)) as usize;
            self.sync_grid_page_to_active();
            self.local_error = None;
            self.focus_terminal_next = !self.tabs[self.active_tab].is_idle();
            self.focus_target_input_next = !self.focus_terminal_next;
        }
        if close_current {
            self.close_tab(ctx, self.active_tab);
        }
    }
}

fn consume_alt_g_shortcuts(events: &mut Vec<egui::Event>) -> bool {
    let mut consumed = false;
    let mut index = 0;
    while index < events.len() {
        let is_alt_g = matches!(
            &events[index],
            egui::Event::Key {
                key: Key::G,
                pressed: true,
                modifiers,
                ..
            } if modifiers.matches_logically(egui::Modifiers::ALT)
        );
        if !is_alt_g {
            index += 1;
            continue;
        }

        events.remove(index);
        if index < events.len()
            && matches!(
                &events[index],
                egui::Event::Text(text) if text.eq_ignore_ascii_case("g")
            )
        {
            events.remove(index);
        }
        consumed = true;
    }
    consumed
}

impl eframe::App for TaktApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        handle_window_resize(&ctx, self.history_open);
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

        let page_info = paginate_grid(self.tabs.len(), self.grid_page);
        self.grid_page = page_info.page;
        let grid_interval = (1000 / self.config.grid.refresh_hz.clamp(15, 60)).max(16);
        let repaint_ms = if self.view_mode == ViewMode::Grid && page_info.visible_count() >= 2 {
            grid_interval
        } else {
            16
        };
        set_repaint_interval_ms(repaint_ms);

        if !self.zen_mode {
            let tab_visuals: Vec<TabVisual> = self
                .tabs
                .iter()
                .enumerate()
                .map(|(idx, tab)| {
                    let snap = tab.session.snapshot();
                    TabVisual {
                        label: tab.label(
                            &self.config.connection.ip_prefix,
                            self.config.connection.default_port,
                        ),
                        tooltip: tab.tooltip(),
                        state: snap.state,
                        has_target: tab.host.is_some(),
                        active: idx == self.active_tab,
                        lua_waiting: tab
                            .lua_run
                            .as_ref()
                            .is_some_and(|run| run.pending_confirm_message().is_some()),
                        lua_failed: tab.lua_last_failed,
                    }
                })
                .collect();
            let grid_page_badge = if self.view_mode == ViewMode::Grid && page_info.total_pages > 1 {
                Some((page_info.page, page_info.total_pages))
            } else {
                None
            };

            let scroll_active_tab = self.scroll_active_tab_next;
            self.scroll_active_tab_next = false;
            let top_action = show_top_bar(
                ui,
                TopBarState {
                    config: &self.config,
                    target_input: &mut self.target_input,
                    focus_target_input: &mut self.focus_target_input_next,
                    history: &self.history,
                    saved_connections: &self.connections,
                    tabs: &tab_visuals,
                    grid_mode: self.view_mode == ViewMode::Grid,
                    grid_page: grid_page_badge,
                    cmd_panel_open: self.cmd_panel.open,
                    config_open: self.config_open,
                    history_open: &mut self.history_open,
                    history_selected: &mut self.history_selected,
                    scroll_active_tab,
                },
            );
            if self.connection_draft.is_none() {
                match top_action {
                    TopBarAction::None => {}
                    TopBarAction::ConnectInput => {
                        let input = self.target_input.clone();
                        self.connect_target(&ctx, &input);
                    }
                    TopBarAction::ConnectHistory(entry) => self.connect_target(&ctx, &entry),
                    TopBarAction::ConnectSaved(idx) => {
                        if let Some(connection) = self.connections.get(idx).cloned() {
                            self.connect_saved(&ctx, &connection);
                        }
                    }
                    TopBarAction::NewSavedConnection => {
                        let draft = ConnectionDraft::new(&self.config.connection);
                        self.open_connection_editor(&ctx, draft);
                    }
                    TopBarAction::EditSavedConnection(idx) => {
                        let draft = self.connections.get(idx).map(|connection| {
                            ConnectionDraft::from_saved(idx, connection, &self.config.connection)
                        });
                        if let Some(draft) = draft {
                            self.open_connection_editor(&ctx, draft);
                        }
                    }
                    TopBarAction::DeleteSavedConnection(idx) => {
                        self.delete_saved_connection(&ctx, idx);
                    }
                    TopBarAction::SaveAddressAsConnection => {
                        let raw_input = self.target_input.clone();
                        match resolve_target(
                            &raw_input,
                            &self.config.connection.ip_prefix,
                            self.config.connection.default_port,
                        ) {
                            Ok(_) => {
                                let draft = ConnectionDraft::from_target_input(
                                    &raw_input,
                                    &self.config.connection,
                                );
                                self.open_connection_editor(&ctx, draft);
                            }
                            Err(err) => {
                                self.local_error = Some(err);
                                self.focus_target_input_next = true;
                                self.focus_terminal_next = false;
                            }
                        }
                    }
                    TopBarAction::SelectTab(idx) if idx < self.tabs.len() => {
                        self.active_tab = idx;
                        self.sync_grid_page_to_active();
                        self.local_error = None;
                        self.history_open = false;
                        self.focus_terminal_next = !self.tabs[idx].is_idle();
                        self.focus_target_input_next = !self.focus_terminal_next;
                    }
                    TopBarAction::SelectTab(_) => {}
                    TopBarAction::CloseTab(idx) => self.close_tab(&ctx, idx),
                    TopBarAction::CloseOtherTabs(idx) => self.close_other_tabs(&ctx, idx),
                    TopBarAction::DuplicateTab(idx) => self.duplicate_tab(&ctx, idx),
                    TopBarAction::SaveTabConnection(idx) => {
                        if let Some(draft) = self.draft_for_tab_connection(idx) {
                            self.open_connection_editor(&ctx, draft);
                        }
                    }
                    TopBarAction::ReconnectTab(idx) if idx < self.tabs.len() => {
                        self.active_tab = idx;
                        self.sync_grid_page_to_active();
                        self.local_error = None;
                        if let Err(err) = self.tabs[idx].session.reconnect_now() {
                            self.local_error = Some(err);
                        } else {
                            self.focus_terminal_next = true;
                            self.scroll_active_tab_next = true;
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
                    TopBarAction::ToggleViewMode => self.toggle_view_mode(),
                    TopBarAction::StepGridPage(delta) => {
                        let next = (self.grid_page as i32 + delta)
                            .clamp(0, page_info.total_pages.saturating_sub(1) as i32)
                            as usize;
                        if next != self.grid_page {
                            self.grid_page = next;
                            let next_page = paginate_grid(self.tabs.len(), self.grid_page);
                            if self.active_tab < next_page.start || self.active_tab >= next_page.end
                            {
                                self.active_tab =
                                    next_page.start.min(self.tabs.len().saturating_sub(1));
                            }
                            self.scroll_active_tab_next = true;
                            self.focus_terminal_next = true;
                        }
                    }
                    TopBarAction::ToggleCmdPanel => {
                        self.config_open = false;
                        self.cmd_panel.open = !self.cmd_panel.open;
                        self.focus_terminal_next = true;
                    }
                    TopBarAction::ToggleSettings => {
                        self.config_open = !self.config_open;
                        self.history_open = false;
                        if !self.config_open {
                            self.focus_terminal_next = true;
                        }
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
        let lua_running = lua_state.is_some();
        let lua_has_logs = lua_log_len(&active.lua_log) > 0;
        let lua_failed = active.lua_last_failed;
        let lua_stopped = active.lua_last_stopped;
        let lua_log_open = active.lua_log_open;
        let lua_script_name = active.lua_last_script.clone();
        let effective_err = self.local_error.as_deref().or(active.last_error.as_deref());
        let toast_str = self.toast.as_ref().map(|(m, _)| m.as_str());

        match show_status_bar(
            ui,
            StatusBarState {
                snapshot: &snapshot,
                has_target,
                term_size,
                zoom_pct,
                is_logging,
                zen_mode: self.zen_mode,
                broadcast: self.cmd_panel.broadcast,
                firmware_lock: self.firmware_lock.info(),
                lua_running,
                lua_waiting: pending_confirm.is_some(),
                lua_has_logs,
                lua_failed,
                lua_stopped,
                lua_log_open,
                hover_preview: self.hover_preview.as_deref(),
                local_error: effective_err,
                toast: toast_str,
            },
        ) {
            StatusBarAction::None => {}
            StatusBarAction::DismissError => {
                self.local_error = None;
                self.tabs[self.active_tab].last_error = None;
            }
            StatusBarAction::CopyStatus(text) => {
                match arboard::Clipboard::new().and_then(|mut cb| cb.set_text(text)) {
                    Ok(()) => self.show_toast(&ctx, "已复制"),
                    Err(err) => self.local_error = Some(format!("剪贴板写入失败: {err}")),
                }
            }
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
            StatusBarAction::ToggleLuaLog => {
                let tab = &mut self.tabs[self.active_tab];
                tab.lua_log_open = !tab.lua_log_open;
                if !tab.lua_log_open {
                    self.focus_terminal_next = true;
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
            StatusBarAction::ExitZen => {
                self.zen_mode = false;
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
                self.scroll_active_tab_next = true;
                self.focus_terminal_next = true;
            }
        }

        let running_lua_path = self.tabs[self.active_tab]
            .lua_run
            .as_ref()
            .map(|r| r.script_path().clone());
        let new_hover_preview = if !self.zen_mode
            && !self.config_open
            && self.connection_draft.is_none()
            && self.cmd_panel.open
        {
            let connected_targets: Vec<String> = self
                .tabs
                .iter()
                .filter_map(|tab| {
                    let snap = tab.session.snapshot();
                    (snap.state == SessionState::Connected)
                        .then_some(snap.target)
                        .flatten()
                })
                .collect();
            let current_target = (snapshot.state == SessionState::Connected)
                .then_some(snapshot.target.as_deref())
                .flatten();
            let cmd_out = show_cmd_panel(
                ui,
                &self.commands,
                &mut self.cmd_panel,
                running_lua_path.as_deref(),
                current_target,
                &connected_targets,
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
                        self.focus_main_input();
                    }
                }
                CmdPanelAction::TogglePin(idx) => {
                    if idx < self.commands.len() {
                        let mut next = self.commands.clone();
                        next[idx].pinned = !next[idx].pinned;
                        let pinned = next[idx].pinned;
                        if self.commit_commands(&ctx, next, "已保存")
                            && let Some(draft) = self.cmd_panel.editor.as_mut()
                            && draft.edit_idx == Some(idx)
                        {
                            draft.pinned = pinned;
                        }
                    }
                }
                CmdPanelAction::Upsert(edit_idx, item) => {
                    let mut next = self.commands.clone();
                    let valid = match edit_idx {
                        Some(idx) if idx < next.len() => {
                            next[idx] = item;
                            true
                        }
                        Some(_) => false,
                        None => {
                            next.push(item);
                            true
                        }
                    };
                    if !valid {
                        self.local_error = Some("命令已不存在，无法保存".to_string());
                    } else if self.commit_commands(&ctx, next, "已保存") {
                        self.cmd_panel.editor = None;
                        self.focus_main_input();
                    }
                }
                CmdPanelAction::Delete(idx) => {
                    if idx < self.commands.len() {
                        let mut next = self.commands.clone();
                        next.remove(idx);
                        if self.commit_commands(&ctx, next, "已删除") {
                            self.cmd_panel.editor = None;
                            self.focus_main_input();
                        }
                    }
                }
                CmdPanelAction::MoveStep { idx, group, delta } => {
                    let mut next = self.commands.clone();
                    if move_command_step(&mut next, idx, group.as_deref(), delta) {
                        self.commit_commands(&ctx, next, "已调整顺序");
                    }
                }
                CmdPanelAction::MoveEdge { idx, group, to_top } => {
                    let mut next = self.commands.clone();
                    if move_command_edge(&mut next, idx, group.as_deref(), to_top) {
                        self.commit_commands(&ctx, next, "已调整顺序");
                    }
                }
                CmdPanelAction::RenameGroup { old_name, new_name } => {
                    let mut next = self.commands.clone();
                    let n = rename_group(&mut next, &old_name, &new_name);
                    if n > 0 {
                        let new_name = new_name.trim().to_string();
                        if self.commit_commands(&ctx, next, &format!("已重命名分组 ({n})")) {
                            if let Some(draft) = self.cmd_panel.editor.as_mut()
                                && draft.group == old_name
                            {
                                draft.group = new_name;
                            }
                        } else if self.cmd_panel.selected_group.as_deref()
                            == Some(new_name.as_str())
                        {
                            self.cmd_panel.selected_group = Some(old_name);
                        }
                    }
                }
                CmdPanelAction::NoConnection => {
                    let msg = if self.cmd_panel.broadcast {
                        "当前无已连接会话"
                    } else {
                        "当前标签未连接"
                    };
                    self.show_toast(&ctx, msg);
                }
                CmdPanelAction::ReturnFocusToTerminal => self.focus_main_input(),
            }
            if cmd_out.return_focus_terminal {
                self.focus_main_input();
            }
            cmd_out.hover_preview
        } else {
            None
        };
        if new_hover_preview != self.hover_preview {
            self.hover_preview = new_hover_preview;
            ctx.request_repaint();
        }

        let show_lua_panel = !self.config_open
            && self.connection_draft.is_none()
            && self.tabs[self.active_tab].lua_log_open;
        if show_lua_panel {
            let entries = snapshot_lua_log(&self.tabs[self.active_tab].lua_log);
            match show_lua_log_panel(
                ui,
                egui::Id::new((
                    "lua_log",
                    Arc::as_ptr(&self.tabs[self.active_tab].lua_log) as usize,
                )),
                lua_script_name.as_deref(),
                lua_state.as_ref(),
                lua_failed,
                lua_stopped,
                pending_confirm.as_deref(),
                &entries,
            ) {
                LuaLogAction::None => {}
                LuaLogAction::Stop => {
                    if let Err(err) = self.tabs[self.active_tab].stop_active() {
                        self.local_error = Some(err);
                    }
                }
                LuaLogAction::ConfirmYes => {
                    if let Some(lua) = &self.tabs[self.active_tab].lua_run {
                        lua.answer_confirm(true);
                    }
                }
                LuaLogAction::ConfirmNo => {
                    if let Some(lua) = &self.tabs[self.active_tab].lua_run {
                        lua.answer_confirm(false);
                    }
                }
                LuaLogAction::CopyAll => {
                    let text: String = entries
                        .iter()
                        .map(|e| format!("[{}] {}", e.time, e.text))
                        .collect::<Vec<_>>()
                        .join("\n");
                    match arboard::Clipboard::new().and_then(|mut cb| cb.set_text(text)) {
                        Ok(()) => self.show_toast(&ctx, "已复制 Lua 日志"),
                        Err(err) => self.local_error = Some(format!("剪贴板写入失败: {err}")),
                    }
                }
                LuaLogAction::Clear => {
                    clear_lua_log(&self.tabs[self.active_tab].lua_log);
                    self.tabs[self.active_tab].lua_last_failed = false;
                    self.tabs[self.active_tab].lua_last_stopped = false;
                }
                LuaLogAction::Close => {
                    self.tabs[self.active_tab].lua_log_open = false;
                    self.focus_terminal_next = true;
                }
            }
        }

        let mut welcome_action = WelcomeAction::None;
        let mut grid_action = GridAction::None;
        let mut settings_outcome = SettingsOutcome::None;
        let mut connection_outcome = ConnectionViewOutcome::None;
        let grid_page_now = paginate_grid(self.tabs.len(), self.grid_page);
        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(BG_CANVAS))
            .show(ui, |ui| {
                if let Some(draft) = self.connection_draft.as_mut() {
                    connection_outcome =
                        show_connection_view(ui, draft, &self.config.connection, &self.connections);
                    return;
                }
                if self.config_open {
                    settings_outcome = show_settings_view(
                        ui,
                        &mut self.config_draft,
                        &self.config,
                        self.firmware_lock.info(),
                    );
                    return;
                }
                if self.view_mode == ViewMode::Grid {
                    let focus_now = self.focus_terminal_next;
                    self.focus_terminal_next = false;
                    let out = show_grid_view(
                        ui,
                        &mut self.tabs,
                        self.active_tab,
                        grid_page_now,
                        &self.config.connection.ip_prefix,
                        self.config.connection.default_port,
                        &self.config.terminal,
                        &self.config.grid,
                        self.cmd_panel.broadcast,
                        focus_now,
                    );
                    if out.copied {
                        self.show_toast(&ctx, "已复制");
                    } else if out.cleared {
                        self.show_toast(&ctx, "已清空缓冲");
                    }
                    if let Some(err) = out.error {
                        self.local_error = Some(err);
                    }
                    grid_action = out.action;
                    return;
                }
                if self.tabs[self.active_tab].is_idle() {
                    welcome_action =
                        show_welcome_view(ui, &self.config, &self.history, &self.connections);
                    return;
                }
                let focus_now = self.focus_terminal_next;
                self.focus_terminal_next = false;
                let tab = &mut self.tabs[self.active_tab];
                let outcome = tab
                    .terminal
                    .show(ui, &tab.session, focus_now, &self.config.terminal);
                if outcome.copied {
                    self.show_toast(&ctx, "已复制");
                } else if outcome.cleared {
                    self.show_toast(&ctx, "已清空缓冲");
                }
                if let Some(err) = outcome.error {
                    self.local_error = Some(err);
                }
            });
        match connection_outcome {
            ConnectionViewOutcome::None => {}
            ConnectionViewOutcome::Save(edit_idx, connection) => {
                let saved_name = connection.name.clone();
                let mut next = self.connections.clone();
                let valid = match edit_idx {
                    Some(idx) if idx < next.len() => {
                        next[idx] = connection;
                        true
                    }
                    Some(_) => false,
                    None => {
                        next.push(connection);
                        true
                    }
                };
                if !valid {
                    self.local_error = Some("连接已不存在，无法保存".to_string());
                } else if self.commit_connections(&ctx, next, "连接已保存") {
                    if self.tabs[self.active_tab].is_idle() {
                        self.target_input = saved_name.clone();
                    }
                    self.finish_connection_editor(Some(&saved_name));
                }
            }
            ConnectionViewOutcome::Delete(idx) => {
                if idx < self.connections.len() {
                    let mut next = self.connections.clone();
                    next.remove(idx);
                    if self.commit_connections(&ctx, next, "连接已删除") {
                        self.target_input.clear();
                        self.finish_connection_editor(None);
                    }
                }
            }
            ConnectionViewOutcome::Cancel => {
                self.finish_connection_editor(None);
            }
        }
        match settings_outcome {
            SettingsOutcome::None => {}
            SettingsOutcome::Close => {
                self.config_open = false;
                self.focus_terminal_next = true;
            }
            SettingsOutcome::Save(new_cfg) => {
                let new_cfg = *new_cfg;
                if let Err(err) = save_config(Path::new(CONFIG_FILE_NAME), &new_cfg) {
                    self.local_error = Some(err);
                    paint_window_border(&ctx);
                    return;
                }
                let transfer_changed = new_cfg.transfer != self.config.transfer;
                self.config = new_cfg;
                let section = self.config_draft.section;
                self.config_draft = ConfigDraft::from_config(&self.config);
                self.config_draft.section = section;
                self.config_open = false;
                let mut session_err: Option<String> = None;
                if transfer_changed {
                    for tab in &self.tabs {
                        if let Err(err) = tab
                            .session
                            .update_transfer_config(self.config.transfer.clone())
                            && session_err.is_none()
                        {
                            session_err = Some(err);
                        }
                    }
                    self.firmware_lock
                        .refresh(&self.runtime, &ctx, &self.config.transfer);
                }
                match session_err {
                    None => {
                        self.local_error = None;
                        self.show_toast(&ctx, "配置已保存");
                    }
                    Some(err) => {
                        self.local_error = Some(format!("配置已保存，但会话同步失败: {err}"));
                    }
                }
                self.focus_terminal_next = true;
            }
        }
        match grid_action {
            GridAction::None => {}
            GridAction::FocusTab(idx) if idx < self.tabs.len() => {
                self.active_tab = idx;
                self.sync_grid_page_to_active();
                self.local_error = None;
                self.focus_terminal_next = true;
            }
            GridAction::FocusTab(_) => {}
            GridAction::DrillDownTab(idx) if idx < self.tabs.len() => {
                self.active_tab = idx;
                self.sync_grid_page_to_active();
                self.view_mode = ViewMode::Tabs;
                self.local_error = None;
                self.focus_terminal_next = true;
            }
            GridAction::DrillDownTab(_) => {}
            GridAction::CloseTab(idx) => self.close_tab(&ctx, idx),
            GridAction::NewTab => self.add_new_tab(&ctx),
        }
        match welcome_action {
            WelcomeAction::None => {}
            WelcomeAction::Connect(target) => self.connect_target(&ctx, &target),
            WelcomeAction::ConnectSaved(idx) => {
                if let Some(connection) = self.connections.get(idx).cloned() {
                    self.connect_saved(&ctx, &connection);
                }
            }
            WelcomeAction::NewConnection => {
                let draft = ConnectionDraft::new(&self.config.connection);
                self.open_connection_editor(&ctx, draft);
            }
            WelcomeAction::EditConnection(idx) => {
                let draft = self.connections.get(idx).map(|connection| {
                    ConnectionDraft::from_saved(idx, connection, &self.config.connection)
                });
                if let Some(draft) = draft {
                    self.open_connection_editor(&ctx, draft);
                }
            }
            WelcomeAction::DeleteConnection(idx) => {
                self.delete_saved_connection(&ctx, idx);
            }
            WelcomeAction::OpenSettings => {
                self.config_open = true;
                self.history_open = false;
            }
        }

        paint_window_border(&ctx);
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Event, Key, Modifiers};

    use super::consume_alt_g_shortcuts;

    fn alt_g_key() -> Event {
        Event::Key {
            key: Key::G,
            physical_key: Some(Key::G),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::ALT,
        }
    }

    #[test]
    fn alt_g_consumes_only_its_adjacent_text() {
        let mut events = vec![
            alt_g_key(),
            Event::Text("g".to_string()),
            Event::Key {
                key: Key::G,
                physical_key: Some(Key::G),
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            },
            Event::Text("g".to_string()),
        ];

        assert!(consume_alt_g_shortcuts(&mut events));
        assert_eq!(
            events,
            vec![
                Event::Key {
                    key: Key::G,
                    physical_key: Some(Key::G),
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                },
                Event::Text("g".to_string()),
            ]
        );
    }
}
