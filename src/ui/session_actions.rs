use std::path::PathBuf;

use eframe::egui;

use crate::commands::{Action, CommandItem};
use crate::config::{AppConfig, TransferConfig, format_tab_label};
use crate::lua_runner::LuaRunHandle;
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
}

impl TabSession {
    pub fn new(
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
            last_connected_epoch: 0,
            lua_run: None,
        }
    }

    pub fn is_idle(&self) -> bool {
        self.host.is_none() && matches!(self.session.snapshot().state, SessionState::Disconnected)
    }

    pub fn label(&self, ip_prefix: &str) -> String {
        match &self.host {
            Some(host) => format_tab_label(host, ip_prefix),
            None => "New".to_string(),
        }
    }

    pub fn launch_lua(
        &mut self,
        runtime: &tokio::runtime::Handle,
        ctx: &egui::Context,
        script_path: PathBuf,
        config: &AppConfig,
    ) {
        if let Some(prev) = self.lua_run.take() {
            prev.stop();
        }
        let handle = LuaRunHandle::spawn(
            runtime,
            ctx.clone(),
            script_path,
            self.session.bridge(),
            config.clone(),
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
            if !login_script.is_empty() {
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
                if idx == active_tab {
                    match finished {
                        Ok(msg) => result.toast = Some(msg),
                        Err(err) => result.error = Some(err),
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
        Action::Send { text, enter } => {
            let mut payload = text.as_bytes().to_vec();
            if *enter {
                payload.push(b'\r');
            }
            if broadcast {
                let mut sent = 0usize;
                let mut first_err: Option<String> = None;
                for tab in tabs.iter() {
                    if matches!(tab.session.snapshot().state, SessionState::Connected) {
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
                    DispatchResult::Toast("No connected sessions".to_string())
                } else {
                    DispatchResult::Toast(format!("Broadcast ({sent})"))
                }
            } else {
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
                    DispatchResult::Toast("No connected sessions".to_string())
                } else {
                    DispatchResult::Toast(format!("Broadcast Lua ({launched})"))
                }
            } else {
                tabs[active_tab].launch_lua(runtime, ctx, script.clone(), config);
                DispatchResult::Ok
            }
        }
    }
}
