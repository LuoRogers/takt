use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui;

use crate::commands::{Action, CommandItem};
use crate::config::{AppConfig, TransferConfig, format_tab_label};
use crate::lua_runner::{LuaLogBuffer, LuaRunHandle, new_lua_log_buffer};
use crate::ssh_session::{SessionState, SshSessionHandle};
use crate::ui::terminal::TerminalView;

const INITIAL_COLS: u16 = 100;
const INITIAL_ROWS: u16 = 30;

pub struct TabSession {
    pub session: SshSessionHandle,
    pub terminal: TerminalView,
    pub host: Option<String>,
    pub last_notice_seq: u64,
    pub last_connected_epoch: u64,
    pub lua_run: Option<LuaRunHandle>,
    pub lua_log: LuaLogBuffer,
    pub lua_last_script: Option<String>,
    pub lua_last_failed: bool,
    pub lua_log_open: bool,
    pub last_error: Option<String>,
}

impl TabSession {
    pub fn new(
        runtime: &tokio::runtime::Handle,
        ctx: egui::Context,
        transfer_cfg: TransferConfig,
        cols: u16,
        rows: u16,
    ) -> Self {
        let cols = cols.max(2);
        let rows = rows.max(2);
        Self {
            session: SshSessionHandle::spawn(runtime, ctx, cols, rows, transfer_cfg),
            terminal: TerminalView::new(cols, rows),
            host: None,
            last_notice_seq: 0,
            last_connected_epoch: 0,
            lua_run: None,
            lua_log: new_lua_log_buffer(),
            lua_last_script: None,
            lua_last_failed: false,
            lua_log_open: false,
            last_error: None,
        }
    }

    pub fn new_default(
        runtime: &tokio::runtime::Handle,
        ctx: egui::Context,
        transfer_cfg: TransferConfig,
    ) -> Self {
        Self::new(runtime, ctx, transfer_cfg, INITIAL_COLS, INITIAL_ROWS)
    }

    pub fn is_idle(&self) -> bool {
        self.host.is_none() && matches!(self.session.snapshot().state, SessionState::Disconnected)
    }

    pub fn label(&self, ip_prefix: &str) -> String {
        match &self.host {
            Some(host) => format_tab_label(host, ip_prefix),
            None => "新标签".to_string(),
        }
    }

    pub fn launch_lua(
        &mut self,
        runtime: &tokio::runtime::Handle,
        ctx: &egui::Context,
        script_path: PathBuf,
        config: &AppConfig,
    ) {
        self.last_error = None;
        if let Some(prev) = self.lua_run.take() {
            prev.stop();
            if let Err(err) = self.session.cancel_transfer() {
                eprintln!("cancel_transfer while replacing Lua failed: {err}");
            }
        }
        let script_name = script_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("script.lua")
            .to_string();
        self.lua_last_script = Some(script_name);
        self.lua_last_failed = false;
        self.lua_log_open = true;
        let handle = LuaRunHandle::spawn(
            runtime,
            ctx.clone(),
            script_path,
            self.session.bridge(),
            config.clone(),
            Arc::clone(&self.lua_log),
        );
        self.lua_run = Some(handle);
    }

    pub fn stop_active(&mut self) -> Result<(), String> {
        if let Some(lua) = self.lua_run.take() {
            lua.stop();
        }
        self.session.cancel_transfer()
    }
}

pub struct TabPollResult {
    pub toast: Option<String>,
    pub error: Option<String>,
    pub history_dirty: bool,
}

pub fn poll_all_tabs(
    tabs: &mut [TabSession],
    active_tab: usize,
    runtime: &tokio::runtime::Handle,
    ctx: &egui::Context,
    config: &AppConfig,
) -> TabPollResult {
    let mut result = TabPollResult {
        toast: None,
        error: None,
        history_dirty: false,
    };
    let login_script = config.connection.login_script.trim();

    for (idx, tab) in tabs.iter_mut().enumerate() {
        let snap = tab.session.snapshot();

        if snap.state == SessionState::Connected && snap.connected_epoch > tab.last_connected_epoch
        {
            tab.last_connected_epoch = snap.connected_epoch;
            tab.last_error = None;
            if !login_script.is_empty() && tab.lua_run.is_none() {
                tab.launch_lua(runtime, ctx, PathBuf::from(login_script), config);
            }
        }

        if let Some((seq, msg)) = snap.transfer_notice
            && seq > tab.last_notice_seq
        {
            tab.last_notice_seq = seq;
            if idx == active_tab {
                result.toast = Some(msg);
            }
        }

        if let Some(lua) = tab.lua_run.as_ref() {
            if lua.take_history_dirty() {
                result.history_dirty = true;
            }
            if let Some(finished) = lua.take_finished() {
                tab.lua_run = None;
                match finished {
                    Ok(msg) => {
                        tab.lua_last_failed = false;
                        if idx == active_tab {
                            result.toast = Some(msg);
                        }
                    }
                    Err(_err) => {
                        tab.lua_last_failed = true;
                        tab.lua_log_open = true;
                    }
                }
            }
        }
    }

    result
}

pub enum DispatchResult {
    Ok,
    Toast(String),
    Error(String),
}

pub fn dispatch_command(
    tabs: &mut [TabSession],
    active_tab: usize,
    item: &CommandItem,
    broadcast: bool,
    runtime: &tokio::runtime::Handle,
    ctx: &egui::Context,
    config: &AppConfig,
) -> DispatchResult {
    match &item.action {
        Action::Send {
            text,
            enter,
            rz_files,
        } => {
            for path in rz_files {
                if !path.is_file() {
                    return DispatchResult::Error(format!("绑定文件不存在: {}", path.display()));
                }
            }
            let normalized = text.replace("\r\n", "\r").replace('\n', "\r");
            let mut payload = normalized.into_bytes();
            if *enter {
                payload.push(b'\r');
            }
            if broadcast {
                let mut sent = 0usize;
                let mut first_err: Option<String> = None;
                for tab in tabs.iter() {
                    if matches!(tab.session.snapshot().state, SessionState::Connected) {
                        if !rz_files.is_empty()
                            && let Err(err) = tab.session.queue_zmodem_files(rz_files.clone())
                        {
                            if first_err.is_none() {
                                first_err = Some(err);
                            }
                            continue;
                        }
                        match tab.session.send_bytes(payload.clone()) {
                            Ok(()) => sent += 1,
                            Err(err) if first_err.is_none() => first_err = Some(err),
                            Err(_) => {}
                        }
                    }
                }
                if let Some(err) = first_err {
                    DispatchResult::Error(err)
                } else if sent == 0 {
                    DispatchResult::Toast("当前无已连接会话".to_string())
                } else {
                    DispatchResult::Toast(format!("已群发 ({sent})"))
                }
            } else {
                if !rz_files.is_empty()
                    && let Err(err) = tabs[active_tab]
                        .session
                        .queue_zmodem_files(rz_files.clone())
                {
                    return DispatchResult::Error(err);
                }
                match tabs[active_tab].session.send_bytes(payload) {
                    Ok(()) => DispatchResult::Ok,
                    Err(err) => DispatchResult::Error(err),
                }
            }
        }
        Action::Lua { script } => {
            if broadcast {
                let mut launched = 0usize;
                for tab in tabs.iter_mut() {
                    if matches!(tab.session.snapshot().state, SessionState::Connected) {
                        tab.launch_lua(runtime, ctx, script.clone(), config);
                        launched += 1;
                    }
                }
                if launched == 0 {
                    DispatchResult::Toast("当前无已连接会话".to_string())
                } else {
                    DispatchResult::Toast(format!("已群发脚本 ({launched})"))
                }
            } else {
                tabs[active_tab].launch_lua(runtime, ctx, script.clone(), config);
                DispatchResult::Ok
            }
        }
    }
}
