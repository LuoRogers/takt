use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::{Entity, Subscription};

use crate::commands::{Action, CommandItem};
use crate::config::{AppConfig, TransferConfig, format_tab_label};
use crate::connections::SavedConnection;
use crate::lua::runner::{LuaLogBuffer, LuaRunHandle, new_lua_log_buffer};
use crate::ssh::session::{RepaintSignal, SessionState, SshSessionHandle};
use crate::ui::terminal::TerminalView;

const INITIAL_COLS: u16 = 100;
const INITIAL_ROWS: u16 = 30;

pub struct TabSession {
    pub id: u64,
    pub session: Arc<SshSessionHandle>,
    pub repaint: RepaintSignal,
    pub terminal: Option<Entity<TerminalView>>,
    pub terminal_sub: Option<Subscription>,
    pub host: Option<String>,
    pub saved_connection: Option<SavedConnection>,
    pub last_notice_seq: u64,
    pub last_connected_epoch: u64,
    pub lua_run: Option<LuaRunHandle>,
    pub lua_log: LuaLogBuffer,
    pub lua_last_script: Option<String>,
    pub lua_last_failed: bool,
    pub lua_last_stopped: bool,
    pub lua_log_open: bool,
    pub lua_confirm_seen: bool,
    pub last_error: Option<String>,
}

impl TabSession {
    pub fn new(
        id: u64,
        runtime: &tokio::runtime::Handle,
        repaint: RepaintSignal,
        transfer_cfg: TransferConfig,
        cols: u16,
        rows: u16,
    ) -> Self {
        let cols = cols.max(2);
        let rows = rows.max(2);
        let session = Arc::new(SshSessionHandle::spawn(
            runtime,
            repaint.clone(),
            cols,
            rows,
            transfer_cfg,
        ));
        Self {
            id,
            session,
            repaint,
            terminal: None,
            terminal_sub: None,
            host: None,
            saved_connection: None,
            last_notice_seq: 0,
            last_connected_epoch: 0,
            lua_run: None,
            lua_log: new_lua_log_buffer(),
            lua_last_script: None,
            lua_last_failed: false,
            lua_last_stopped: false,
            lua_log_open: false,
            lua_confirm_seen: false,
            last_error: None,
        }
    }

    pub fn new_default(
        id: u64,
        runtime: &tokio::runtime::Handle,
        repaint: RepaintSignal,
        transfer_cfg: TransferConfig,
    ) -> Self {
        Self::new(
            id,
            runtime,
            repaint,
            transfer_cfg,
            INITIAL_COLS,
            INITIAL_ROWS,
        )
    }

    pub fn is_idle(&self) -> bool {
        self.host.is_none() && matches!(self.session.snapshot().state, SessionState::Disconnected)
    }

    pub fn label(&self, ip_prefix: &str, default_port: u16) -> String {
        if let Some(saved) = &self.saved_connection {
            let name = saved.name.trim();
            if !name.is_empty() {
                return name.to_string();
            }
        }
        let Some(host) = &self.host else {
            return "新标签".to_string();
        };
        let mut label = format_tab_label(host, ip_prefix);
        let port = self
            .session
            .snapshot()
            .target
            .as_deref()
            .and_then(|target| target.rsplit_once(':'))
            .and_then(|(_, port)| port.parse::<u16>().ok());
        if let Some(port) = port
            && port != default_port
        {
            label.push_str(&format!(":{port}"));
        }
        label
    }

    pub fn tooltip(&self) -> Option<String> {
        let snap = self.session.snapshot();
        let endpoint = match (snap.username.as_deref(), snap.target.as_deref()) {
            (Some(user), Some(target)) => Some(format!("{user}@{target}")),
            (_, Some(target)) => Some(target.to_string()),
            _ => None,
        };
        if let Some(saved) = &self.saved_connection {
            let name = saved.name.trim();
            if !name.is_empty() {
                return Some(match endpoint {
                    Some(endpoint) => format!("{name} · {endpoint}"),
                    None => name.to_string(),
                });
            }
        }
        endpoint
    }

    pub fn effective_config(&self, base: &AppConfig) -> AppConfig {
        match &self.saved_connection {
            Some(saved) => saved.effective_config(base),
            None => base.clone(),
        }
    }

    pub fn launch_lua(
        &mut self,
        runtime: &tokio::runtime::Handle,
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
        self.lua_last_stopped = false;
        self.lua_log_open = true;
        self.lua_confirm_seen = false;
        let handle = LuaRunHandle::spawn(
            runtime,
            self.repaint.clone(),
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
            self.lua_last_stopped = true;
            self.lua_last_failed = false;
            self.lua_confirm_seen = false;
        }
        self.session.cancel_transfer()
    }
}

pub struct TabPollResult {
    pub toast: Option<String>,
    pub history_dirty: bool,
}

pub fn poll_all_tabs(
    tabs: &mut [TabSession],
    active_tab: usize,
    runtime: &tokio::runtime::Handle,
    config: &AppConfig,
) -> TabPollResult {
    let mut result = TabPollResult {
        toast: None,
        history_dirty: false,
    };
    for (idx, tab) in tabs.iter_mut().enumerate() {
        let snap = tab.session.snapshot();

        if snap.state == SessionState::Connected && snap.connected_epoch > tab.last_connected_epoch
        {
            tab.last_connected_epoch = snap.connected_epoch;
            tab.last_error = None;
            if tab.lua_run.is_none() {
                let effective = tab.effective_config(config);
                let login_script = effective.connection.login_script.trim();
                if !login_script.is_empty() {
                    tab.launch_lua(runtime, PathBuf::from(login_script), &effective);
                }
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
                tab.lua_last_stopped = false;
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
        let pending_confirm = tab
            .lua_run
            .as_ref()
            .is_some_and(|lua| lua.pending_confirm_message().is_some());
        if pending_confirm && !tab.lua_confirm_seen {
            tab.lua_log_open = true;
        }
        tab.lua_confirm_seen = pending_confirm;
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
                        let effective = tab.effective_config(config);
                        tab.launch_lua(runtime, script.clone(), &effective);
                        launched += 1;
                    }
                }
                if launched == 0 {
                    DispatchResult::Toast("当前无已连接会话".to_string())
                } else {
                    DispatchResult::Toast(format!("已群发脚本 ({launched})"))
                }
            } else {
                let effective = tabs[active_tab].effective_config(config);
                tabs[active_tab].launch_lua(runtime, script.clone(), &effective);
                DispatchResult::Ok
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::TabSession;
    use crate::config::{AppConfig, TransferConfig};
    use crate::connections::SavedConnection;
    use crate::ssh::session::RepaintSignal;

    #[test]
    fn saved_connection_drives_tab_name_and_effective_session_config() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        let mut tab = TabSession::new_default(
            1,
            runtime.handle(),
            RepaintSignal::new(),
            TransferConfig::default(),
        );
        assert_eq!(tab.label("192.168.10.", 22), "新标签");

        tab.host = Some("192.168.10.25".to_string());
        assert_eq!(tab.label("192.168.10.", 22), ".25");
        tab.saved_connection = Some(SavedConnection {
            name: "CBOX".to_string(),
            host: "192.168.10.25".to_string(),
            port: Some(2222),
            username: Some("admin".to_string()),
            password: Some("device-secret".to_string()),
            identity_file: Some("keys/cbox".to_string()),
            login_script: Some("scripts/cbox.lua".to_string()),
        });
        assert_eq!(tab.label("192.168.10.", 22), "CBOX");

        let base = AppConfig::default();
        let effective = tab.effective_config(&base);
        assert_eq!(effective.connection.default_port, 2222);
        assert_eq!(effective.connection.username, "admin");
        assert_eq!(effective.connection.password, "device-secret");
        assert_eq!(effective.connection.identity_file, "keys/cbox");
        assert_eq!(effective.connection.login_script, "scripts/cbox.lua");
        assert_eq!(
            effective.terminal, base.terminal,
            "unrelated global settings stay inherited"
        );

        tab.saved_connection = None;
        assert_eq!(tab.label("192.168.10.", 22), ".25");
        assert_eq!(
            tab.effective_config(&base).connection.password,
            base.connection.password
        );
    }
}
