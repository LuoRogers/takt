use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use eframe::egui;
use mlua::{HookTriggers, Lua, VmState};
use tokio::sync::{oneshot, watch};

use crate::config::AppConfig;
pub use crate::echo_buffer::CancelSignal;
use crate::lua_api::{HostContext, register_host_apis};
use crate::ssh_session::SessionBridge;

const HOOK_INSTRUCTION_STEP: u32 = 200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LuaUiState {
    pub script_name: String,
    pub script_path: PathBuf,
    pub status: String,
}

pub struct PendingConfirm {
    pub message: String,
    tx: oneshot::Sender<bool>,
}

impl PendingConfirm {
    pub fn new(message: String, tx: oneshot::Sender<bool>) -> Self {
        Self { message, tx }
    }

    pub fn respond(self, accepted: bool) {
        if self.tx.send(accepted).is_err() {
            eprintln!("confirm receiver dropped before UI response");
        }
    }
}

pub type ConfirmSlot = Arc<Mutex<Option<PendingConfirm>>>;

pub struct LuaRunHandle {
    cancel: CancelSignal,
    state_rx: watch::Receiver<Option<LuaUiState>>,
    finish_rx: watch::Receiver<Option<Result<String, String>>>,
    confirm_slot: ConfirmSlot,
    history_dirty: Arc<AtomicBool>,
    script_path: PathBuf,
}

impl LuaRunHandle {
    pub fn spawn(
        runtime: &tokio::runtime::Handle,
        ctx: egui::Context,
        script_path: PathBuf,
        bridge: SessionBridge,
        config: AppConfig,
    ) -> Self {
        let cancel = CancelSignal::new();
        let script_name = script_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("script.lua")
            .to_string();

        let initial_state = LuaUiState {
            script_name: script_name.clone(),
            script_path: script_path.clone(),
            status: "Running".to_string(),
        };
        let (state_tx, state_rx) = watch::channel(Some(initial_state));
        let (finish_tx, finish_rx) = watch::channel(None);
        let confirm_slot: ConfirmSlot = Arc::new(Mutex::new(None));
        let history_dirty = Arc::new(AtomicBool::new(false));

        let host_ctx = HostContext {
            bridge,
            config,
            cancel: cancel.clone(),
            script_name: script_name.clone(),
            script_path: script_path.clone(),
            state_tx: state_tx.clone(),
            confirm_slot: Arc::clone(&confirm_slot),
            history_dirty: Arc::clone(&history_dirty),
            egui_ctx: ctx.clone(),
        };

        runtime.spawn(async move {
            let outcome = run_lua_script(host_ctx).await;
            if finish_tx.send(Some(outcome)).is_ok() {
                ctx.request_repaint();
            }
            if state_tx.send(None).is_ok() {
                ctx.request_repaint();
            }
        });

        Self {
            cancel,
            state_rx,
            finish_rx,
            confirm_slot,
            history_dirty,
            script_path,
        }
    }

    pub fn ui_state(&self) -> Option<LuaUiState> {
        self.state_rx.borrow().clone()
    }

    pub fn script_path(&self) -> &PathBuf {
        &self.script_path
    }

    pub fn pending_confirm_message(&self) -> Option<String> {
        let guard = self.confirm_slot.lock().unwrap_or_else(|e| e.into_inner());
        guard.as_ref().map(|p| p.message.clone())
    }

    pub fn answer_confirm(&self, accepted: bool) {
        let pending = {
            let mut guard = self.confirm_slot.lock().unwrap_or_else(|e| e.into_inner());
            guard.take()
        };
        if let Some(p) = pending {
            p.respond(accepted);
        }
    }

    pub fn take_history_dirty(&self) -> bool {
        self.history_dirty.swap(false, Ordering::AcqRel)
    }

    pub fn take_finished(&self) -> Option<Result<String, String>> {
        self.finish_rx.borrow().clone()
    }

    pub fn stop(&self) {
        self.cancel.trigger();
        self.answer_confirm(false);
    }
}

impl Drop for LuaRunHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

async fn run_lua_script(host_ctx: HostContext) -> Result<String, String> {
    let source = fs::read_to_string(&host_ctx.script_path)
        .map_err(|err| format!("read {} failed: {err}", host_ctx.script_path.display()))?;

    let lua = Lua::new();
    install_cancel_hook(&lua, host_ctx.cancel.clone())?;
    register_host_apis(&lua, host_ctx.clone())
        .map_err(|err| format!("register Lua APIs failed: {err}"))?;

    let cancel = host_ctx.cancel.clone();
    let script_name = host_ctx.script_name.clone();
    let exec_fut = lua.load(&source).set_name(&script_name).exec_async();

    tokio::select! {
        res = exec_fut => match res {
            Ok(()) => Ok(format!("Done: {script_name}")),
            Err(err) => {
                if cancel.is_cancelled() {
                    Err(format!("Stopped: {script_name}"))
                } else {
                    Err(format!("Lua error ({script_name}): {err}"))
                }
            }
        },
        () = cancel.cancelled() => Err(format!("Stopped: {script_name}")),
    }
}

pub(crate) fn install_cancel_hook(lua: &Lua, cancel: CancelSignal) -> Result<(), String> {
    let triggers = HookTriggers::new().every_nth_instruction(HOOK_INSTRUCTION_STEP);
    lua.set_hook(triggers, move |_lua, _debug| {
        if cancel.is_cancelled() {
            Err(mlua::Error::runtime("aborted"))
        } else {
            Ok(VmState::Continue)
        }
    })
    .map_err(|err| format!("install Lua cancel hook failed: {err}"))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use mlua::Lua;

    use super::{CancelSignal, install_cancel_hook};

    #[tokio::test]
    async fn kills_infinite_lua_loop_on_cancel() {
        let cancel = CancelSignal::new();
        let trigger = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(30)).await;
            trigger.trigger();
        });

        let result = tokio::task::spawn_blocking(move || {
            let lua = Lua::new();
            install_cancel_hook(&lua, cancel).expect("hook installed");
            lua.load("while true do end").exec()
        })
        .await
        .expect("task joined");

        assert!(result.is_err());
    }
}
