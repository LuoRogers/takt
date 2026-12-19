use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::resizable::{h_resizable, resizable_panel, v_resizable};
use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::commands::{
    COMMANDS_FILE_NAME, CommandItem, duplicate_command, move_command_edge, move_command_step,
    save as save_commands,
};
use crate::config::{
    AppConfig, FirmwareLockInfo, IP_HISTORY_CSV_PATH, load_ip_history_csv, resolve_target,
    short_code_hint,
};
use crate::connections::{
    CONNECTIONS_FILE_NAME, SavedConnection, filter_saved_connections, save as save_connections,
};
use crate::lua::runner::{clear_lua_log, lua_log_len, snapshot_lua_log};
use crate::ssh::session::{ConnectParams, RepaintSignal, SessionState};
use crate::ssh::transport::set_repaint_interval_ms;
use crate::ui::commands::{CmdPanelEvent, CommandPanel};
use crate::ui::session_actions::{DispatchResult, TabSession, dispatch_command, poll_all_tabs};
use crate::ui::terminal::{TerminalView, TerminalViewEvent};
use crate::ui::theme::bg_canvas;
use crate::ui::views::connections::{
    ConnectionEditorState, ConnectionUiAction, render_connection_editor,
};
use crate::ui::views::grid::{GridAction, ViewMode, paginate_grid, render_grid_view};
use crate::ui::views::lua_log::{LuaLogAction, render_lua_log_panel};
use crate::ui::views::settings::{GlobalConfigState, SettingsUiAction, render_settings_view};
use crate::ui::views::welcome::{WelcomeAction, render_welcome_view};
use crate::ui::window::address_popup::{
    filtered_history, render_suggestions_popup, selected_suggestion_action,
};
use crate::ui::window::status_bar::{StatusBarAction, StatusBarRenderState, render_status_bar};
use crate::ui::window::top_bar::{TabVisual, TopBarAction, TopBarRenderState, render_top_bar};
use crate::zmodem::util::compute_short_sha256;

const TOAST_DURATION: Duration = Duration::from_millis(1600);

actions!(
    takt,
    [
        FocusCmdSearch,
        FocusAddressBar,
        NewTab,
        CloseTab,
        ToggleSettings,
        ToggleZen,
        ToggleGrid,
        ToggleLuaLog,
    ]
);

pub fn bind_global_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-k", FocusCmdSearch, None),
        KeyBinding::new("ctrl-shift-l", FocusAddressBar, None),
        KeyBinding::new("ctrl-t", NewTab, None),
        KeyBinding::new("ctrl-w", CloseTab, None),
        KeyBinding::new("ctrl-,", ToggleSettings, None),
        KeyBinding::new("f11", ToggleZen, None),
        KeyBinding::new("alt-g", ToggleGrid, None),
        KeyBinding::new("ctrl-shift-g", ToggleGrid, None),
        KeyBinding::new("ctrl-shift-j", ToggleLuaLog, None),
    ]);
}

pub struct TaktApp {
    runtime: tokio::runtime::Handle,
    config: AppConfig,
    seen_config_rev: u64,
    commands: Vec<CommandItem>,
    saved_connections: Vec<SavedConnection>,
    history: Vec<String>,
    tabs: Vec<TabSession>,
    active_tab: usize,
    next_tab_id: u64,
    view_mode: ViewMode,
    grid_page: usize,
    zen_mode: bool,
    broadcast: bool,
    cmd_panel_open: bool,
    settings_open: bool,
    connection_editor: Option<ConnectionEditorState>,
    suggestions_open: bool,
    suggestion_selected: Option<usize>,
    address_input: Entity<InputState>,
    cmd_panel: Entity<CommandPanel>,
    cmd_preview: Option<String>,
    firmware_lock: Option<FirmwareLockInfo>,
    global_error: Option<String>,
    toast: Option<(String, Instant)>,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
    _poll_task: Task<()>,
}

impl TaktApp {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        runtime: tokio::runtime::Handle,
        config: AppConfig,
        commands: Vec<CommandItem>,
        saved_connections: Vec<SavedConnection>,
        startup_error: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let firmware_lock = compute_firmware_lock(&config);
        GlobalConfigState::init(config.clone(), cx);

        let history = load_ip_history_csv(Path::new(IP_HISTORY_CSV_PATH)).unwrap_or_default();
        let focus_handle = cx.focus_handle();

        let hint = short_code_hint(&config.connection.ip_prefix);
        let address_input = cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        let cmd_panel = cx.new(|cx| CommandPanel::new(commands.clone(), window, cx));

        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe_in(
            &address_input,
            window,
            |this, state, event, window, cx| match event {
                InputEvent::Focus => {}
                InputEvent::Change => {
                    let query = state.read(cx).value().to_string();
                    if query.trim().is_empty() {
                        this.suggestions_open = false;
                        this.suggestion_selected = None;
                    } else {
                        this.suggestions_open = true;
                        this.sync_suggestion_highlight(&query);
                    }
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    let query = state.read(cx).value().to_string();
                    let saved = filter_saved_connections(&this.saved_connections, &query);
                    let recent = filtered_history(&this.history, &query);
                    if this.suggestions_open
                        && let Some(act) =
                            selected_suggestion_action(&saved, &recent, this.suggestion_selected)
                    {
                        this.handle_top_bar_action(act, window, cx);
                    } else {
                        this.handle_top_bar_action(TopBarAction::Connect, window, cx);
                    }
                }
                _ => {}
            },
        ));

        subscriptions.push(
            cx.subscribe_in(&cmd_panel, window, |this, _, event, window, cx| {
                this.handle_cmd_panel_event(event.clone(), window, cx);
            }),
        );

        let mut app = Self {
            runtime,
            config,
            seen_config_rev: 0,
            commands,
            saved_connections,
            history,
            tabs: Vec::new(),
            active_tab: 0,
            next_tab_id: 1,
            view_mode: ViewMode::Tabs,
            grid_page: 0,
            zen_mode: false,
            broadcast: false,
            cmd_panel_open: true,
            settings_open: false,
            connection_editor: None,
            suggestions_open: false,
            suggestion_selected: None,
            address_input,
            cmd_panel,
            cmd_preview: None,
            firmware_lock,
            global_error: startup_error,
            toast: None,
            focus_handle,
            _subscriptions: subscriptions,
            _poll_task: Task::ready(()),
        };

        app.spawn_tab(window, cx);
        app.focus_address_bar(window, cx);

        app._poll_task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                let alive = this
                    .update(cx, |app, cx| {
                        app.poll_background_state(cx);
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        });

        app
    }

    fn poll_background_state(&mut self, cx: &mut Context<Self>) {
        let mut changed = false;

        // Sync live settings changes from GlobalConfigState
        let (rev, next_cfg, cfg_err) = {
            let g = cx.global::<GlobalConfigState>();
            (g.revision, g.config.clone(), g.last_error.clone())
        };
        if rev != self.seen_config_rev {
            self.seen_config_rev = rev;
            self.config = next_cfg;
            if let Some(err) = cfg_err {
                self.global_error = Some(err);
            }
            self.firmware_lock = compute_firmware_lock(&self.config);
            self.apply_config_to_tabs(cx);
            self.sync_repaint_interval();
            changed = true;
        }

        // Expire toast
        if let Some((_, at)) = &self.toast
            && at.elapsed() >= TOAST_DURATION
        {
            self.toast = None;
            changed = true;
        }

        let poll = poll_all_tabs(&mut self.tabs, self.active_tab, &self.runtime, &self.config);
        if let Some(msg) = poll.toast {
            self.show_toast(msg);
            changed = true;
        }
        if poll.history_dirty {
            if let Ok(list) = load_ip_history_csv(Path::new(IP_HISTORY_CSV_PATH)) {
                self.history = list;
            }
            changed = true;
        }

        self.sync_cmd_panel_target(cx);

        // Notify UI if any tab has active Lua/transfer or state transitions
        let active_busy = self.tabs.get(self.active_tab).is_some_and(|t| {
            t.lua_run.is_some()
                || t.session.snapshot().transfer.is_some()
                || !matches!(
                    t.session.snapshot().state,
                    SessionState::Connected | SessionState::Disconnected
                )
        });
        if changed || active_busy {
            cx.notify();
        }
    }

    fn spawn_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) -> usize {
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        let repaint = RepaintSignal::new();
        let mut tab = TabSession::new_default(
            id,
            &self.runtime,
            repaint.clone(),
            self.config.transfer.clone(),
        );
        let term_entity = cx.new(|cx| {
            TerminalView::new(
                Arc::clone(&tab.session),
                repaint,
                self.config.terminal.clone(),
                window,
                cx,
            )
        });
        let sub = cx.subscribe_in(&term_entity, window, |this, _, ev, _, cx| match ev {
            TerminalViewEvent::Copied => {
                this.show_toast("Copied".to_string());
                cx.notify();
            }
            TerminalViewEvent::Cleared => {
                this.show_toast("已清屏".to_string());
                cx.notify();
            }
            TerminalViewEvent::Error(err) => {
                if let Some(tab) = this.tabs.get_mut(this.active_tab) {
                    tab.last_error = Some(err.clone());
                } else {
                    this.global_error = Some(err.clone());
                }
                cx.notify();
            }
            TerminalViewEvent::Focused => {
                if this.suggestions_open {
                    this.suggestions_open = false;
                    cx.notify();
                }
            }
        });
        tab.terminal = Some(term_entity);
        tab.terminal_sub = Some(sub);
        self.tabs.push(tab);
        self.tabs.len() - 1
    }

    fn apply_config_to_tabs(&self, cx: &mut Context<Self>) {
        let delta = if self.view_mode == ViewMode::Grid {
            -self.config.grid.compact_font_delta
        } else {
            0.0
        };
        for tab in &self.tabs {
            if let Err(err) = tab
                .session
                .update_transfer_config(self.config.transfer.clone())
            {
                eprintln!("update_transfer_config failed: {err}");
            }
            if let Some(tv) = tab.terminal.as_ref() {
                tv.update(cx, |v, cx| {
                    v.set_terminal_config(self.config.terminal.clone(), delta);
                    cx.notify();
                });
            }
        }
    }

    fn sync_repaint_interval(&self) {
        let ms = if self.view_mode == ViewMode::Grid {
            (1000 / self.config.grid.refresh_hz.max(10)).max(16)
        } else {
            16
        };
        set_repaint_interval_ms(ms);
    }

    fn sync_cmd_panel_target(&self, cx: &mut Context<Self>) {
        let connected_count = self
            .tabs
            .iter()
            .filter(|t| matches!(t.session.snapshot().state, SessionState::Connected))
            .count();
        let (label, can_exec) = if self.broadcast {
            (
                format!("群发目标 ({connected_count} 已连接)"),
                connected_count > 0,
            )
        } else if let Some(tab) = self.tabs.get(self.active_tab) {
            let connected = matches!(tab.session.snapshot().state, SessionState::Connected);
            let name = tab.label(
                &self.config.connection.ip_prefix,
                self.config.connection.default_port,
            );
            (
                if connected {
                    format!("目标: {name}")
                } else {
                    "当前标签未连接".to_string()
                },
                connected,
            )
        } else {
            ("未连接".to_string(), false)
        };
        self.cmd_panel.update(cx, |panel, cx| {
            panel.set_target_context(self.broadcast, label, can_exec, cx);
        });
    }

    fn show_toast(&mut self, msg: String) {
        self.toast = Some((msg, Instant::now()));
    }

    fn focus_address_bar(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.address_input.update(cx, |i, cx| i.focus(window, cx));
    }

    fn focus_main_input(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get(self.active_tab) {
            if tab.is_idle() {
                self.focus_address_bar(window, cx);
            } else if let Some(tv) = tab.terminal.as_ref() {
                let handle = tv.read(cx).focus_handle(cx);
                window.focus(&handle, cx);
            }
        }
    }

    fn sync_suggestion_highlight(&mut self, query: &str) {
        let saved = filter_saved_connections(&self.saved_connections, query);
        let recent = filtered_history(&self.history, query);
        if !query.trim().is_empty() && !saved.is_empty() {
            self.suggestion_selected = Some(0);
        } else if saved.is_empty() && recent.is_empty() {
            self.suggestion_selected = None;
        } else if let Some(sel) = self.suggestion_selected
            && sel >= saved.len() + recent.len()
        {
            self.suggestion_selected = None;
        }
    }

    fn start_connect_raw(
        &mut self,
        raw_input: &str,
        saved: Option<SavedConnection>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let base_cfg = match &saved {
            Some(s) => s.effective_config(&self.config),
            None => self.config.clone(),
        };
        let resolved = match resolve_target(
            raw_input,
            &base_cfg.connection.ip_prefix,
            base_cfg.connection.default_port,
        ) {
            Ok(r) => r,
            Err(err) => {
                self.global_error = Some(err);
                cx.notify();
                return;
            }
        };

        let target_idx = if self.tabs.get(self.active_tab).is_some_and(|t| t.is_idle()) {
            self.active_tab
        } else {
            let idx = self.spawn_tab(window, cx);
            self.active_tab = idx;
            idx
        };

        let (cols, rows) = self.tabs[target_idx]
            .terminal
            .as_ref()
            .map_or((100, 30), |tv| tv.read(cx).current_size());
        let username = resolved
            .username
            .clone()
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| base_cfg.connection.username.clone());

        let params = ConnectParams {
            host: resolved.host.clone(),
            port: resolved.port,
            username: username.clone(),
            password: base_cfg.connection.password.clone(),
            identity_file: base_cfg.connection.identity_file.clone(),
            cols,
            rows,
            auto_reconnect: base_cfg.connection.auto_reconnect,
            reconnect_interval_secs: base_cfg.connection.reconnect_interval_secs,
        };

        let tab = &mut self.tabs[target_idx];
        tab.host = Some(resolved.host.clone());
        tab.saved_connection = saved;
        tab.last_error = None;
        tab.last_connected_epoch = 0;

        if let Err(err) = tab.session.connect(params) {
            tab.last_error = Some(err);
        } else {
            let hist_entry = if let Some(u) = &resolved.username
                && !u.is_empty()
            {
                if resolved.port != self.config.connection.default_port {
                    format!("{u}@{}:{}", resolved.host, resolved.port)
                } else {
                    format!("{u}@{}", resolved.host)
                }
            } else if resolved.port != self.config.connection.default_port {
                format!("{}:{}", resolved.host, resolved.port)
            } else {
                resolved.host.clone()
            };
            self.history.retain(|h| h != &hist_entry);
            self.history.insert(0, hist_entry);
        }

        self.suggestions_open = false;
        self.suggestion_selected = None;
        self.settings_open = false;
        self.connection_editor = None;
        self.global_error = None;
        self.address_input.update(cx, |i, cx| {
            i.set_value("", window, cx);
        });
        if let Some(tv) = self.tabs[target_idx].terminal.as_ref() {
            let handle = tv.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        }
        cx.notify();
    }

    fn close_tab_at(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if idx >= self.tabs.len() {
            return;
        }
        self.suggestions_open = false;
        self.suggestion_selected = None;
        if self.tabs.len() == 1 {
            let new_idx = self.spawn_tab(window, cx);
            self.tabs.remove(0);
            self.active_tab = new_idx.saturating_sub(1);
            self.focus_address_bar(window, cx);
        } else {
            self.tabs.remove(idx);
            if self.active_tab >= self.tabs.len() {
                self.active_tab = self.tabs.len() - 1;
            }
            self.focus_main_input(window, cx);
        }
        let page_info = paginate_grid(self.tabs.len(), self.grid_page);
        self.grid_page = page_info.page;
        cx.notify();
    }

    fn delete_saved_connection(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx >= self.saved_connections.len() {
            return;
        }
        let mut next = self.saved_connections.clone();
        let removed = next.remove(idx);
        match save_connections(Path::new(CONNECTIONS_FILE_NAME), &next) {
            Ok(()) => {
                self.saved_connections = next;
                self.show_toast(format!("已删除连接 {}", removed.name));
            }
            Err(err) => {
                self.global_error = Some(err);
            }
        }
        cx.notify();
    }

    fn handle_top_bar_action(
        &mut self,
        action: TopBarAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            TopBarAction::Connect => {
                let raw = self.address_input.read(cx).value().trim().to_string();
                if !raw.is_empty() {
                    self.start_connect_raw(&raw, None, window, cx);
                }
            }
            TopBarAction::ConnectHistory(entry) => {
                self.start_connect_raw(&entry, None, window, cx);
            }
            TopBarAction::ConnectSaved(idx) => {
                if let Some(conn) = self.saved_connections.get(idx).cloned() {
                    let host = conn.host.clone();
                    self.start_connect_raw(&host, Some(conn), window, cx);
                }
            }
            TopBarAction::NewSavedConnection => {
                self.suggestions_open = false;
                self.settings_open = false;
                self.connection_editor = Some(ConnectionEditorState::new_blank(
                    &self.config.connection,
                    None,
                    None,
                    None,
                    window,
                    cx,
                ));
                cx.notify();
            }
            TopBarAction::EditSavedConnection(idx) => {
                if let Some(conn) = self.saved_connections.get(idx).cloned() {
                    self.suggestions_open = false;
                    self.settings_open = false;
                    self.connection_editor = Some(ConnectionEditorState::from_saved(
                        idx,
                        &conn,
                        &self.config.connection,
                        window,
                        cx,
                    ));
                    cx.notify();
                }
            }
            TopBarAction::DeleteSavedConnection(idx) => {
                self.delete_saved_connection(idx, cx);
            }
            TopBarAction::SaveAddressAsConnection => {
                let raw = self.address_input.read(cx).value().trim().to_string();
                let (host, port, user) = match resolve_target(
                    &raw,
                    &self.config.connection.ip_prefix,
                    self.config.connection.default_port,
                ) {
                    Ok(r) => (Some(r.host), Some(r.port), r.username),
                    Err(_) => (Some(raw), None, None),
                };
                self.suggestions_open = false;
                self.settings_open = false;
                self.connection_editor = Some(ConnectionEditorState::new_blank(
                    &self.config.connection,
                    host.as_deref(),
                    port,
                    user.as_deref(),
                    window,
                    cx,
                ));
                cx.notify();
            }
            TopBarAction::SaveTabConnection(idx) => {
                if let Some(tab) = self.tabs.get(idx) {
                    if let Some(saved) = &tab.saved_connection
                        && let Some(pos) = self
                            .saved_connections
                            .iter()
                            .position(|c| c.name == saved.name)
                    {
                        self.handle_top_bar_action(
                            TopBarAction::EditSavedConnection(pos),
                            window,
                            cx,
                        );
                        return;
                    }
                    let snap = tab.session.snapshot();
                    let host = tab.host.clone();
                    let port = snap
                        .target
                        .as_deref()
                        .and_then(|t| t.rsplit_once(':'))
                        .and_then(|(_, p)| p.parse::<u16>().ok());
                    let user = snap.username.clone();
                    self.suggestions_open = false;
                    self.settings_open = false;
                    self.connection_editor = Some(ConnectionEditorState::new_blank(
                        &self.config.connection,
                        host.as_deref(),
                        port,
                        user.as_deref(),
                        window,
                        cx,
                    ));
                    cx.notify();
                }
            }
            TopBarAction::DuplicateTab(idx) => {
                if let Some(tab) = self.tabs.get(idx) {
                    let host = tab.host.clone();
                    let saved = tab.saved_connection.clone();
                    if let Some(host) = host {
                        let new_idx = self.spawn_tab(window, cx);
                        self.active_tab = new_idx;
                        self.start_connect_raw(&host, saved, window, cx);
                    }
                }
            }
            TopBarAction::ToggleSuggestions => {
                self.suggestions_open = !self.suggestions_open;
                if self.suggestions_open {
                    let q = self.address_input.read(cx).value().to_string();
                    self.sync_suggestion_highlight(&q);
                }
                cx.notify();
            }
            TopBarAction::SelectTab(idx) => {
                if idx < self.tabs.len() {
                    self.active_tab = idx;
                    self.settings_open = false;
                    self.connection_editor = None;
                    self.suggestions_open = false;
                    self.focus_main_input(window, cx);
                    cx.notify();
                }
            }
            TopBarAction::CloseTab(idx) => {
                self.close_tab_at(idx, window, cx);
            }
            TopBarAction::NewTab => {
                let idx = self.spawn_tab(window, cx);
                self.active_tab = idx;
                self.settings_open = false;
                self.connection_editor = None;
                self.suggestions_open = false;
                self.suggestion_selected = None;
                self.focus_address_bar(window, cx);
                cx.notify();
            }
            TopBarAction::ToggleViewMode => {
                self.view_mode = match self.view_mode {
                    ViewMode::Tabs => ViewMode::Grid,
                    ViewMode::Grid => ViewMode::Tabs,
                };
                self.apply_config_to_tabs(cx);
                self.sync_repaint_interval();
                cx.notify();
            }
            TopBarAction::GridPrevPage => {
                self.grid_page = self.grid_page.saturating_sub(1);
                cx.notify();
            }
            TopBarAction::GridNextPage => {
                let page_info = paginate_grid(self.tabs.len(), self.grid_page + 1);
                self.grid_page = page_info.page;
                cx.notify();
            }
            TopBarAction::ToggleBroadcast => {
                self.broadcast = !self.broadcast;
                self.sync_cmd_panel_target(cx);
                cx.notify();
            }
            TopBarAction::ToggleCmdPanel => {
                self.cmd_panel_open = !self.cmd_panel_open;
                cx.notify();
            }
            TopBarAction::ToggleSettings => {
                self.settings_open = !self.settings_open;
                if self.settings_open {
                    self.connection_editor = None;
                    self.suggestions_open = false;
                } else {
                    self.focus_main_input(window, cx);
                }
                cx.notify();
            }
        }
    }

    fn handle_status_bar_action(
        &mut self,
        action: StatusBarAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            StatusBarAction::StopActive => {
                if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                    match tab.stop_active() {
                        Ok(()) => self.show_toast("已急停".to_string()),
                        Err(err) => tab.last_error = Some(err),
                    }
                    cx.notify();
                }
            }
            StatusBarAction::ToggleLuaLog => {
                if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                    tab.lua_log_open = !tab.lua_log_open;
                    cx.notify();
                }
            }
            StatusBarAction::ToggleLogging => {
                if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                    let host = tab.host.clone();
                    match tab.session.toggle_logging(host.as_deref()) {
                        Ok(Some(path)) => {
                            let name = path
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("session.log");
                            self.show_toast(format!("开始录制 {name}"));
                        }
                        Ok(None) => self.show_toast("已停止录制".to_string()),
                        Err(err) => tab.last_error = Some(err),
                    }
                    cx.notify();
                }
            }
            StatusBarAction::ReconnectNow => {
                if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                    if let Err(err) = tab.session.reconnect_now() {
                        tab.last_error = Some(err);
                    }
                    self.focus_main_input(window, cx);
                    cx.notify();
                }
            }
            StatusBarAction::DisconnectNow => {
                if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                    if let Err(err) = tab.session.disconnect() {
                        tab.last_error = Some(err);
                    }
                    cx.notify();
                }
            }
            StatusBarAction::DismissError => {
                if let Some(tab) = self.tabs.get_mut(self.active_tab)
                    && tab.last_error.is_some()
                {
                    tab.last_error = None;
                } else {
                    self.global_error = None;
                }
                cx.notify();
            }
            StatusBarAction::CopyStatus(text) => {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                self.show_toast("Copied".to_string());
                cx.notify();
            }
        }
    }

    fn handle_cmd_panel_event(
        &mut self,
        event: CmdPanelEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            CmdPanelEvent::Execute(idx) => {
                if let Some(item) = self.commands.get(idx).cloned() {
                    match dispatch_command(
                        &mut self.tabs,
                        self.active_tab,
                        &item,
                        self.broadcast,
                        &self.runtime,
                        &self.config,
                    ) {
                        DispatchResult::Ok => {}
                        DispatchResult::Toast(msg) => self.show_toast(msg),
                        DispatchResult::Error(err) => {
                            if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                                tab.last_error = Some(err);
                            } else {
                                self.global_error = Some(err);
                            }
                        }
                    }
                    cx.notify();
                }
            }
            CmdPanelEvent::NoConnection => {
                self.show_toast("当前无已连接会话".to_string());
                cx.notify();
            }
            CmdPanelEvent::ToggleBroadcast => {
                self.handle_top_bar_action(TopBarAction::ToggleBroadcast, window, cx);
            }
            CmdPanelEvent::SaveCommand { edit_idx, item } => {
                let mut next = self.commands.clone();
                if let Some(i) = edit_idx {
                    if i < next.len() {
                        next[i] = item;
                    }
                } else {
                    next.push(item);
                }
                match save_commands(Path::new(COMMANDS_FILE_NAME), &next) {
                    Ok(()) => {
                        self.commands = next.clone();
                        self.cmd_panel.update(cx, |p, cx| {
                            p.set_commands(next, cx);
                            p.close_editor_after_save(cx);
                        });
                        self.show_toast("命令已保存".to_string());
                        self.focus_main_input(window, cx);
                    }
                    Err(err) => {
                        self.cmd_panel.update(cx, |p, cx| {
                            p.set_editor_error(err, cx);
                        });
                    }
                }
                cx.notify();
            }
            CmdPanelEvent::DeleteCommand(idx) => {
                if idx < self.commands.len() {
                    let mut next = self.commands.clone();
                    next.remove(idx);
                    match save_commands(Path::new(COMMANDS_FILE_NAME), &next) {
                        Ok(()) => {
                            self.commands = next.clone();
                            self.cmd_panel.update(cx, |p, cx| {
                                p.set_commands(next, cx);
                                p.close_editor_after_save(cx);
                            });
                            self.show_toast("命令已删除".to_string());
                            self.focus_main_input(window, cx);
                        }
                        Err(err) => {
                            self.cmd_panel.update(cx, |p, cx| {
                                p.set_editor_error(err, cx);
                            });
                        }
                    }
                    cx.notify();
                }
            }
            CmdPanelEvent::TogglePin(idx) => {
                if idx < self.commands.len() {
                    let mut next = self.commands.clone();
                    next[idx].pinned = !next[idx].pinned;
                    self.commit_commands(next, cx);
                }
            }
            CmdPanelEvent::MoveStep { idx, up } => {
                let mut next = self.commands.clone();
                if move_command_step(&mut next, idx, None, if up { -1 } else { 1 }) {
                    self.commit_commands(next, cx);
                }
            }
            CmdPanelEvent::MoveEdge { idx, top } => {
                let mut next = self.commands.clone();
                if move_command_edge(&mut next, idx, None, top) {
                    self.commit_commands(next, cx);
                }
            }
            CmdPanelEvent::Duplicate(idx) => {
                if let Some(dup) = duplicate_command(&self.commands, idx) {
                    let mut next = self.commands.clone();
                    next.insert((idx + 1).min(next.len()), dup);
                    self.commit_commands(next, cx);
                }
            }
            CmdPanelEvent::HoverPreview(preview) => {
                self.cmd_preview = preview;
                cx.notify();
            }
            CmdPanelEvent::ReturnFocusTerminal => {
                self.focus_main_input(window, cx);
            }
        }
    }

    fn commit_commands(&mut self, next: Vec<CommandItem>, cx: &mut Context<Self>) {
        match save_commands(Path::new(COMMANDS_FILE_NAME), &next) {
            Ok(()) => {
                self.commands = next.clone();
                self.cmd_panel.update(cx, |p, cx| p.set_commands(next, cx));
            }
            Err(err) => {
                self.global_error = Some(err);
            }
        }
        cx.notify();
    }

    fn handle_connection_action(
        &mut self,
        action: ConnectionUiAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            ConnectionUiAction::Save => {
                let Some(ed) = self.connection_editor.as_mut() else {
                    return;
                };
                match ed.build_saved(&self.config.connection, &self.saved_connections, cx) {
                    Ok(saved) => {
                        let edit_idx = ed.edit_idx;
                        let mut next = self.saved_connections.clone();
                        if let Some(i) = edit_idx {
                            if i < next.len() {
                                next[i] = saved;
                            }
                        } else {
                            next.push(saved);
                        }
                        match save_connections(Path::new(CONNECTIONS_FILE_NAME), &next) {
                            Ok(()) => {
                                self.saved_connections = next;
                                self.connection_editor = None;
                                self.show_toast("连接已保存".to_string());
                                self.focus_main_input(window, cx);
                            }
                            Err(err) => {
                                if let Some(ed) = self.connection_editor.as_mut() {
                                    ed.validation_error = Some(err);
                                }
                            }
                        }
                    }
                    Err(err) => {
                        ed.validation_error = Some(err);
                    }
                }
                cx.notify();
            }
            ConnectionUiAction::Cancel => {
                let is_dirty = self
                    .connection_editor
                    .as_ref()
                    .is_some_and(|e| e.is_dirty(cx));
                if is_dirty {
                    if let Some(ed) = self.connection_editor.as_mut() {
                        if ed.confirm_discard {
                            self.connection_editor = None;
                            self.focus_main_input(window, cx);
                        } else {
                            ed.confirm_discard = true;
                        }
                    }
                } else {
                    self.connection_editor = None;
                    self.focus_main_input(window, cx);
                }
                cx.notify();
            }
            ConnectionUiAction::ConfirmDiscard => {
                self.connection_editor = None;
                self.focus_main_input(window, cx);
                cx.notify();
            }
            ConnectionUiAction::CancelDiscard => {
                if let Some(ed) = self.connection_editor.as_mut() {
                    ed.confirm_discard = false;
                    cx.notify();
                }
            }
            ConnectionUiAction::PickKeyFile => {
                self.pick_path_into_conn_editor(false, window, cx);
            }
            ConnectionUiAction::PickLoginScript => {
                self.pick_path_into_conn_editor(true, window, cx);
            }
            ConnectionUiAction::RequestDelete => {
                if let Some(ed) = self.connection_editor.as_mut() {
                    ed.confirm_delete = true;
                    cx.notify();
                }
            }
            ConnectionUiAction::CancelDelete => {
                if let Some(ed) = self.connection_editor.as_mut() {
                    ed.confirm_delete = false;
                    cx.notify();
                }
            }
            ConnectionUiAction::ConfirmDelete => {
                if let Some(idx) = self.connection_editor.as_ref().and_then(|e| e.edit_idx) {
                    self.delete_saved_connection(idx, cx);
                    self.connection_editor = None;
                    self.focus_main_input(window, cx);
                    cx.notify();
                }
            }
        }
    }

    fn pick_path_into_conn_editor(
        &mut self,
        is_script: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        let wh = window.window_handle();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(first) = paths.into_iter().next()
            {
                let val = first.to_string_lossy().to_string();
                let _ = cx.update_window(wh, |_, window, cx| {
                    let _ = this.update(cx, |app, cx| {
                        if let Some(ed) = app.connection_editor.as_mut() {
                            let target = if is_script {
                                &ed.script_input
                            } else {
                                &ed.key_input
                            };
                            target.update(cx, |i, cx| i.set_value(val.clone(), window, cx));
                            cx.notify();
                        }
                    });
                });
            }
        })
        .detach();
    }

    fn handle_settings_action(
        &mut self,
        action: SettingsUiAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            SettingsUiAction::Close => {
                self.settings_open = false;
                self.focus_main_input(window, cx);
                cx.notify();
            }
            SettingsUiAction::PickIdentityFile => {
                self.pick_path_for_setting(false, |cfg, p| cfg.connection.identity_file = p, cx);
            }
            SettingsUiAction::PickLoginScript => {
                self.pick_path_for_setting(false, |cfg, p| cfg.connection.login_script = p, cx);
            }
            SettingsUiAction::PickDownloadDir => {
                self.pick_path_for_setting(true, |cfg, p| cfg.transfer.sz_download_dir = p, cx);
            }
            SettingsUiAction::PickBatchFirmware => {
                self.pick_path_for_setting(false, |cfg, p| cfg.transfer.batch_firmware = p, cx);
            }
        }
    }

    fn pick_path_for_setting(
        &mut self,
        directories: bool,
        setter: impl FnOnce(&mut AppConfig, String) + 'static,
        cx: &mut Context<Self>,
    ) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: !directories,
            directories,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(first) = paths.into_iter().next()
            {
                let path_str = first.to_string_lossy().to_string();
                let _ = this.update(cx, |app, cx| {
                    GlobalConfigState::update_and_save(cx, |cfg| setter(cfg, path_str));
                    app.poll_background_state(cx);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn handle_lua_log_action(
        &mut self,
        action: LuaLogAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.get_mut(self.active_tab) else {
            return;
        };
        match action {
            LuaLogAction::Confirm(accepted) => {
                if let Some(lua) = tab.lua_run.as_ref() {
                    lua.answer_confirm(accepted);
                }
            }
            LuaLogAction::CopyAll => {
                let entries = snapshot_lua_log(&tab.lua_log);
                let joined = entries
                    .into_iter()
                    .map(|e| format!("[{}] {}", e.time, e.text))
                    .collect::<Vec<_>>()
                    .join("\n");
                cx.write_to_clipboard(ClipboardItem::new_string(joined));
                self.show_toast("Copied".to_string());
            }
            LuaLogAction::Clear => {
                clear_lua_log(&tab.lua_log);
            }
            LuaLogAction::Close => {
                tab.lua_log_open = false;
                self.focus_main_input(window, cx);
            }
        }
        cx.notify();
    }

    fn handle_grid_action(
        &mut self,
        action: GridAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            GridAction::Focus(idx) => {
                if idx < self.tabs.len() {
                    self.active_tab = idx;
                    self.focus_main_input(window, cx);
                    cx.notify();
                }
            }
            GridAction::DrillDown(idx) => {
                if idx < self.tabs.len() {
                    self.active_tab = idx;
                    self.view_mode = ViewMode::Tabs;
                    self.apply_config_to_tabs(cx);
                    self.sync_repaint_interval();
                    self.focus_main_input(window, cx);
                    cx.notify();
                }
            }
            GridAction::Close(idx) => {
                self.close_tab_at(idx, window, cx);
            }
            GridAction::New => {
                let idx = self.spawn_tab(window, cx);
                self.active_tab = idx;
                self.view_mode = ViewMode::Tabs;
                self.apply_config_to_tabs(cx);
                self.sync_repaint_interval();
                self.focus_address_bar(window, cx);
                cx.notify();
            }
        }
    }

    fn handle_welcome_action(
        &mut self,
        action: WelcomeAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            WelcomeAction::ConnectSaved(idx) => {
                self.handle_top_bar_action(TopBarAction::ConnectSaved(idx), window, cx);
            }
            WelcomeAction::ConnectHistory(entry) => {
                self.handle_top_bar_action(TopBarAction::ConnectHistory(entry), window, cx);
            }
            WelcomeAction::NewConnection => {
                self.handle_top_bar_action(TopBarAction::NewSavedConnection, window, cx);
            }
            WelcomeAction::EditConnection(idx) => {
                self.handle_top_bar_action(TopBarAction::EditSavedConnection(idx), window, cx);
            }
            WelcomeAction::DeleteConnection(idx) => {
                self.delete_saved_connection(idx, cx);
            }
            WelcomeAction::OpenSettings => {
                self.handle_top_bar_action(TopBarAction::ToggleSettings, window, cx);
            }
        }
    }

    fn handle_global_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.suggestions_open {
            let query = self.address_input.read(cx).value().to_string();
            let total = filter_saved_connections(&self.saved_connections, &query).len()
                + filtered_history(&self.history, &query).len();
            match event.keystroke.key.as_str() {
                "escape" => {
                    self.suggestions_open = false;
                    cx.notify();
                    cx.stop_propagation();
                }
                "down" if total > 0 => {
                    self.suggestion_selected =
                        Some(self.suggestion_selected.map_or(0, |i| (i + 1) % total));
                    cx.notify();
                    cx.stop_propagation();
                }
                "up" if total > 0 => {
                    self.suggestion_selected = Some(
                        self.suggestion_selected
                            .and_then(|i| i.checked_sub(1))
                            .unwrap_or(total - 1),
                    );
                    cx.notify();
                    cx.stop_propagation();
                }
                _ => {}
            }
            return;
        }
        if event.keystroke.key == "down"
            && self
                .address_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
        {
            let query = self.address_input.read(cx).value().to_string();
            self.suggestions_open = true;
            self.sync_suggestion_highlight(&query);
            if self.suggestion_selected.is_none() {
                let total = filter_saved_connections(&self.saved_connections, &query).len()
                    + filtered_history(&self.history, &query).len();
                if total > 0 {
                    self.suggestion_selected = Some(0);
                }
            }
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if event.keystroke.key == "escape" {
            if self.connection_editor.is_some() {
                self.handle_connection_action(ConnectionUiAction::Cancel, window, cx);
                cx.stop_propagation();
            } else if self.settings_open {
                self.settings_open = false;
                self.focus_main_input(window, cx);
                cx.notify();
                cx.stop_propagation();
            }
        }
    }
}

impl Render for TaktApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let app_entity = cx.entity().clone();
        let page_info = paginate_grid(self.tabs.len(), self.grid_page);

        let tab_visuals: Vec<TabVisual> = self
            .tabs
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let snap = t.session.snapshot();
                let lua_waiting = t
                    .lua_run
                    .as_ref()
                    .is_some_and(|l| l.pending_confirm_message().is_some());
                TabVisual {
                    id: t.id,
                    label: t.label(
                        &self.config.connection.ip_prefix,
                        self.config.connection.default_port,
                    ),
                    tooltip: t.tooltip(),
                    state: snap.state,
                    active: i == self.active_tab,
                    lua_waiting,
                    lua_failed: t.lua_last_failed,
                    can_save: t.host.is_some(),
                }
            })
            .collect();

        let address_text = self.address_input.read(cx).value().to_string();

        let top_bar_el = if !self.zen_mode {
            let app_cb = app_entity.clone();
            Some(
                render_top_bar(
                    TopBarRenderState {
                        config: &self.config,
                        address_input: &self.address_input,
                        address_text: &address_text,
                        tabs: &tab_visuals,
                        is_grid: self.view_mode == ViewMode::Grid,
                        grid_page: page_info.page,
                        grid_total_pages: page_info.total_pages,
                        cmd_panel_open: self.cmd_panel_open,
                        settings_open: self.settings_open,
                    },
                    move |act, window, cx| {
                        app_cb.update(cx, |this, cx| this.handle_top_bar_action(act, window, cx));
                    },
                    window,
                    cx,
                )
                .into_any_element(),
            )
        } else {
            None
        };

        // Main center workspace
        let center_content: AnyElement = if let Some(ed) = self.connection_editor.as_ref() {
            let app_cb = app_entity.clone();
            render_connection_editor(
                ed,
                move |act, window, cx| {
                    app_cb.update(cx, |this, cx| {
                        this.handle_connection_action(act, window, cx);
                    });
                },
                cx,
            )
            .into_any_element()
        } else if self.settings_open {
            let app_cb = app_entity.clone();
            render_settings_view(
                move |act, window, cx| {
                    app_cb.update(cx, |this, cx| {
                        this.handle_settings_action(act, window, cx);
                    });
                },
                cx,
            )
            .into_any_element()
        } else if self.view_mode == ViewMode::Grid {
            let app_cb = app_entity.clone();
            render_grid_view(
                &self.tabs,
                self.active_tab,
                page_info,
                &self.config.connection.ip_prefix,
                self.config.connection.default_port,
                &self.config.grid,
                self.broadcast,
                move |act, window, cx| {
                    app_cb.update(cx, |this, cx| this.handle_grid_action(act, window, cx));
                },
                cx,
            )
            .into_any_element()
        } else if let Some(tab) = self.tabs.get(self.active_tab) {
            if tab.is_idle() {
                let app_cb = app_entity.clone();
                render_welcome_view(
                    &self.config,
                    &self.history,
                    &self.saved_connections,
                    move |act, window, cx| {
                        app_cb.update(cx, |this, cx| {
                            this.handle_welcome_action(act, window, cx);
                        });
                    },
                    cx,
                )
                .into_any_element()
            } else {
                let term_el: AnyElement = tab
                    .terminal
                    .as_ref()
                    .map(|tv| tv.clone().into_any_element())
                    .unwrap_or_else(|| div().size_full().bg(bg_canvas()).into_any_element());

                if tab.lua_log_open {
                    let entries = snapshot_lua_log(&tab.lua_log);
                    let lua_state = tab.lua_run.as_ref().and_then(|l| l.ui_state());
                    let pending_confirm = tab
                        .lua_run
                        .as_ref()
                        .and_then(|l| l.pending_confirm_message());
                    let app_cb = app_entity.clone();
                    let lua_panel = render_lua_log_panel(
                        tab.lua_last_script.as_deref(),
                        lua_state.as_ref(),
                        tab.lua_last_failed,
                        tab.lua_last_stopped,
                        pending_confirm.as_deref(),
                        &entries,
                        move |act, window, cx| {
                            app_cb.update(cx, |this, cx| {
                                this.handle_lua_log_action(act, window, cx);
                            });
                        },
                        cx,
                    );
                    v_resizable("takt-term-lua-split")
                        .child(resizable_panel().child(term_el))
                        .child(
                            resizable_panel()
                                .size(px(200.0))
                                .size_range(px(120.0)..px(460.0))
                                .child(lua_panel),
                        )
                        .into_any_element()
                } else {
                    term_el
                }
            }
        } else {
            div().size_full().bg(bg_canvas()).into_any_element()
        };

        let show_drawer = !self.zen_mode
            && self.cmd_panel_open
            && !self.settings_open
            && self.connection_editor.is_none();

        let body_el: AnyElement = if show_drawer {
            h_resizable("takt-main-split")
                .child(resizable_panel().child(center_content))
                .child(
                    resizable_panel()
                        .size(px(310.0))
                        .size_range(px(240.0)..px(480.0))
                        .child(self.cmd_panel.clone()),
                )
                .into_any_element()
        } else {
            center_content
        };

        // Status bar
        let active_tab_ref = self.tabs.get(self.active_tab);
        let default_snap = crate::ssh::session::SessionSnapshot::default();
        let active_snap = active_tab_ref
            .map(|t| t.session.snapshot())
            .unwrap_or(default_snap);
        let term_size = active_tab_ref
            .and_then(|t| t.terminal.as_ref())
            .map_or((100, 30), |tv| tv.read(cx).current_size());
        let lua_state = active_tab_ref.and_then(|t| t.lua_run.as_ref().and_then(|l| l.ui_state()));
        let lua_waiting = active_tab_ref.is_some_and(|t| {
            t.lua_run
                .as_ref()
                .is_some_and(|l| l.pending_confirm_message().is_some())
        });
        let lua_failed = active_tab_ref.is_some_and(|t| t.lua_last_failed);
        let lua_log_open = active_tab_ref.is_some_and(|t| t.lua_log_open);
        let has_lua_log = active_tab_ref.is_some_and(|t| lua_log_len(&t.lua_log) > 0);
        let is_logging = active_tab_ref.is_some_and(|t| t.session.is_logging());
        let active_err = active_tab_ref
            .and_then(|t| t.last_error.as_deref())
            .or(self.global_error.as_deref());
        let toast_str = self.toast.as_ref().map(|(s, _)| s.as_str());

        let status_cb = app_entity.clone();
        let status_bar_el = render_status_bar(
            StatusBarRenderState {
                snapshot: &active_snap,
                term_size,
                lua_state: lua_state.as_ref(),
                lua_waiting,
                lua_failed,
                lua_log_open,
                has_lua_log,
                is_logging,
                firmware_lock: self.firmware_lock.as_ref(),
                error: active_err,
                toast: toast_str,
                cmd_preview: self.cmd_preview.as_deref(),
            },
            move |act, window, cx| {
                status_cb.update(cx, |this, cx| {
                    this.handle_status_bar_action(act, window, cx);
                });
            },
            cx,
        );

        let suggestions_overlay = if self.suggestions_open && !self.zen_mode {
            let app_cb = app_entity.clone();
            Some(
                div()
                    .absolute()
                    .top(px(48.0))
                    .left(px(80.0))
                    .child(render_suggestions_popup(
                        &self.saved_connections,
                        &self.history,
                        &address_text,
                        &self.config.connection,
                        self.suggestion_selected,
                        move |act, window, cx| {
                            app_cb.update(cx, |this, cx| {
                                this.handle_top_bar_action(act, window, cx);
                            });
                        },
                        cx,
                    )),
            )
        } else {
            None
        };

        let root_fg = cx.theme().foreground;
        v_flex()
            .relative()
            .size_full()
            .bg(bg_canvas())
            .text_color(root_fg)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_global_key_down))
            .on_action(cx.listener(|this, _: &FocusCmdSearch, window, cx| {
                if this.connection_editor.is_some() {
                    return;
                }
                this.zen_mode = false;
                this.settings_open = false;
                this.cmd_panel_open = true;
                this.cmd_panel
                    .update(cx, |p, cx| p.focus_search(window, cx));
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &FocusAddressBar, window, cx| {
                if this.connection_editor.is_some() {
                    return;
                }
                this.zen_mode = false;
                this.focus_address_bar(window, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &NewTab, window, cx| {
                if this.connection_editor.is_none() {
                    this.handle_top_bar_action(TopBarAction::NewTab, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| {
                if this.connection_editor.is_none() {
                    let idx = this.active_tab;
                    this.close_tab_at(idx, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleSettings, window, cx| {
                if this.connection_editor.is_none() {
                    this.handle_top_bar_action(TopBarAction::ToggleSettings, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleZen, _, cx| {
                this.zen_mode = !this.zen_mode;
                if this.zen_mode {
                    this.suggestions_open = false;
                }
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleGrid, window, cx| {
                if this.connection_editor.is_none() && !this.settings_open {
                    this.handle_top_bar_action(TopBarAction::ToggleViewMode, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleLuaLog, window, cx| {
                if this.connection_editor.is_none() {
                    this.handle_status_bar_action(StatusBarAction::ToggleLuaLog, window, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.suggestions_open {
                        this.suggestions_open = false;
                        cx.notify();
                    }
                }),
            )
            .when_some(top_bar_el, |root, bar| root.child(bar))
            .child(div().flex_1().min_h_0().w_full().child(body_el))
            .child(status_bar_el)
            .when_some(suggestions_overlay, |root, pop| root.child(pop))
    }
}

fn compute_firmware_lock(config: &AppConfig) -> Option<FirmwareLockInfo> {
    if !config.transfer.batch_lock_enabled {
        return None;
    }
    let raw = config.transfer.batch_firmware.trim();
    if raw.is_empty() {
        return None;
    }
    let path = PathBuf::from(raw);
    if !path.is_file() {
        return None;
    }
    let short_sha256 = compute_short_sha256(&path).ok()?;
    let filename = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(raw)
        .to_string();
    Some(FirmwareLockInfo {
        filename,
        short_sha256,
    })
}
