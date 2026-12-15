use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

static CSV_LOCK: Mutex<()> = Mutex::new(());

struct TransferCancelGuard {
    bridge: SessionBridge,
    armed: bool,
}

impl Drop for TransferCancelGuard {
    fn drop(&mut self) {
        if self.armed
            && let Err(err) = self.bridge.cancel_transfer()
        {
            eprintln!("cancel_transfer on Lua future drop failed: {err}");
        }
    }
}

use chrono::Local;
use eframe::egui;
use mlua::{Lua, MultiValue, Table, Value};
use regex::Regex;
use tokio::sync::{oneshot, watch};

use crate::config::AppConfig;
use crate::echo_buffer::CancelSignal;
use crate::lua_runner::{ConfirmSlot, LuaUiState, PendingConfirm};
use crate::ssh_session::{SessionBridge, SessionState};

#[derive(Clone)]
pub(crate) struct HostContext {
    pub bridge: SessionBridge,
    pub config: AppConfig,
    pub cancel: CancelSignal,
    pub script_name: String,
    pub script_path: PathBuf,
    pub state_tx: watch::Sender<Option<LuaUiState>>,
    pub confirm_slot: ConfirmSlot,
    pub history_dirty: Arc<AtomicBool>,
    pub egui_ctx: egui::Context,
}

pub(crate) fn register_host_apis(lua: &Lua, ctx: HostContext) -> mlua::Result<()> {
    register_term_api(lua, &ctx)?;
    register_xfer_api(lua, &ctx)?;
    register_session_api(lua, &ctx)?;
    register_config_api(lua, &ctx)?;
    register_record_api(lua, &ctx)?;
    register_clipboard_api(lua)?;
    register_ui_api(lua, &ctx)?;
    Ok(())
}

fn register_term_api(lua: &Lua, ctx: &HostContext) -> mlua::Result<()> {
    let tbl = lua.create_table()?;

    let b = ctx.bridge.clone();
    tbl.set(
        "send",
        lua.create_function(move |_, text: String| {
            b.send_bytes(text.into_bytes())
                .map_err(mlua::Error::runtime)
        })?,
    )?;

    let b = ctx.bridge.clone();
    tbl.set(
        "send_line",
        lua.create_function(move |_, mut text: String| {
            text.push('\r');
            b.send_bytes(text.into_bytes())
                .map_err(mlua::Error::runtime)
        })?,
    )?;

    let echo = ctx.bridge.echo();
    tbl.set(
        "mark",
        lua.create_function(move |_, ()| {
            echo.mark();
            Ok(())
        })?,
    )?;

    let echo = ctx.bridge.echo();
    let cancel = ctx.cancel.clone();
    tbl.set(
        "wait_for",
        lua.create_async_function(move |lua, (pattern, timeout_ms): (String, u64)| {
            let echo = Arc::clone(&echo);
            let cancel = cancel.clone();
            async move {
                let re = Regex::new(&pattern)
                    .map_err(|err| mlua::Error::runtime(format!("invalid regex: {err}")))?;
                let matched = echo
                    .wait_for(&re, Duration::from_millis(timeout_ms), &cancel)
                    .await
                    .map_err(mlua::Error::runtime)?;
                let Some(m) = matched else {
                    return Ok(MultiValue::from_vec(vec![Value::Nil]));
                };
                let mut vals = Vec::with_capacity(1 + m.groups.len());
                vals.push(Value::String(lua.create_string(&m.full)?));
                for g in m.groups {
                    vals.push(Value::String(lua.create_string(&g)?));
                }
                Ok(MultiValue::from_vec(vals))
            }
        })?,
    )?;

    let cancel = ctx.cancel.clone();
    tbl.set(
        "sleep",
        lua.create_async_function(move |_, ms: u64| {
            let cancel = cancel.clone();
            async move {
                tokio::select! {
                    () = cancel.cancelled() => Err(mlua::Error::runtime("aborted")),
                    () = tokio::time::sleep(Duration::from_millis(ms)) => Ok(()),
                }
            }
        })?,
    )?;

    lua.globals().set("term", tbl)
}

fn register_xfer_api(lua: &Lua, ctx: &HostContext) -> mlua::Result<()> {
    let tbl = lua.create_table()?;

    let b = ctx.bridge.clone();
    let cancel = ctx.cancel.clone();
    tbl.set(
        "rz_file",
        lua.create_async_function(move |_, local_path: String| {
            let b = b.clone();
            let cancel = cancel.clone();
            async move {
                let (tx, rx) = oneshot::channel();
                b.send_zmodem_file(PathBuf::from(local_path), tx)
                    .map_err(mlua::Error::runtime)?;
                let mut guard = TransferCancelGuard {
                    bridge: b,
                    armed: true,
                };
                tokio::select! {
                    () = cancel.cancelled() => Err(mlua::Error::runtime("aborted")),
                    res = rx => {
                        guard.armed = false;
                        Ok(res.unwrap_or(false))
                    }
                }
            }
        })?,
    )?;

    let b = ctx.bridge.clone();
    let cancel = ctx.cancel.clone();
    tbl.set(
        "sz_save",
        lua.create_async_function(move |_, save_name: Option<String>| {
            let b = b.clone();
            let cancel = cancel.clone();
            async move {
                let (tx, rx) = oneshot::channel();
                b.expect_zmodem_receive(save_name, tx)
                    .map_err(mlua::Error::runtime)?;
                let mut guard = TransferCancelGuard {
                    bridge: b,
                    armed: true,
                };
                tokio::select! {
                    () = cancel.cancelled() => Err(mlua::Error::runtime("aborted")),
                    res = rx => {
                        guard.armed = false;
                        Ok(res.unwrap_or(false))
                    }
                }
            }
        })?,
    )?;

    lua.globals().set("xfer", tbl)
}

fn register_session_api(lua: &Lua, ctx: &HostContext) -> mlua::Result<()> {
    let tbl = lua.create_table()?;

    let b = ctx.bridge.clone();
    tbl.set(
        "ip",
        lua.create_function(move |_, ()| {
            let snap = b.snapshot();
            let ip = snap
                .target
                .as_deref()
                .map(|t| t.split(':').next().unwrap_or(t).to_string())
                .unwrap_or_default();
            Ok(ip)
        })?,
    )?;

    let b = ctx.bridge.clone();
    let cancel = ctx.cancel.clone();
    tbl.set(
        "wait_reconnect",
        lua.create_async_function(move |_, timeout_ms: u64| {
            let b = b.clone();
            let cancel = cancel.clone();
            async move {
                let mut rx = b.subscribe_snapshot();
                let start_epoch = rx.borrow().connected_epoch;
                let deadline = tokio::time::Instant::now() + Duration::from_millis(timeout_ms);
                let sleep = tokio::time::sleep_until(deadline);
                tokio::pin!(sleep);

                loop {
                    tokio::select! {
                        () = cancel.cancelled() => return Err(mlua::Error::runtime("aborted")),
                        () = &mut sleep => return Ok(false),
                        changed = rx.changed() => {
                            if changed.is_err() {
                                return Ok(false);
                            }
                            let snap = rx.borrow().clone();
                            if snap.state == SessionState::Connected
                                && snap.connected_epoch > start_epoch
                            {
                                return Ok(true);
                            }
                        }
                    }
                }
            }
        })?,
    )?;

    lua.globals().set("session", tbl)
}

fn register_config_api(lua: &Lua, ctx: &HostContext) -> mlua::Result<()> {
    let tbl = lua.create_table()?;
    let cfg = ctx.config.clone();
    tbl.set(
        "get",
        lua.create_function(move |_, key: String| {
            let val: Option<String> = match key.as_str() {
                "ip_prefix" => Some(cfg.connection.ip_prefix.clone()),
                "default_port" => Some(cfg.connection.default_port.to_string()),
                "username" => Some(cfg.connection.username.clone()),
                "password" => Some(cfg.connection.password.clone()),
                "login_script" => Some(cfg.connection.login_script.clone()),
                "sz_download_dir" => Some(cfg.transfer.sz_download_dir.clone()),
                "batch_firmware" => Some(cfg.transfer.batch_firmware.clone()),
                _ => None,
            };
            Ok(val)
        })?,
    )?;
    lua.globals().set("config", tbl)
}

fn register_record_api(lua: &Lua, ctx: &HostContext) -> mlua::Result<()> {
    let tbl = lua.create_table()?;
    let dirty = Arc::clone(&ctx.history_dirty);
    let egui_ctx = ctx.egui_ctx.clone();
    tbl.set(
        "append_csv",
        lua.create_function(
            move |_, (path, dedup_key, cols_tbl): (String, String, Table)| {
                let mut cols = Vec::new();
                for pair in cols_tbl.sequence_values::<Value>() {
                    let v = pair?;
                    let text = match v {
                        Value::String(s) => s.to_str()?.to_string(),
                        Value::Integer(n) => n.to_string(),
                        Value::Number(f) => f.to_string(),
                        Value::Boolean(b) => b.to_string(),
                        _ => String::new(),
                    };
                    cols.push(text);
                }
                let appended = append_csv_dedup(Path::new(&path), &dedup_key, &cols)
                    .map_err(mlua::Error::runtime)?;
                if appended {
                    dirty.store(true, Ordering::Release);
                    egui_ctx.request_repaint();
                }
                Ok(appended)
            },
        )?,
    )?;
    lua.globals().set("record", tbl)
}

fn register_clipboard_api(lua: &Lua) -> mlua::Result<()> {
    let tbl = lua.create_table()?;
    tbl.set(
        "set",
        lua.create_function(|_, text: String| {
            let mut cb = arboard::Clipboard::new()
                .map_err(|err| mlua::Error::runtime(format!("clipboard init: {err}")))?;
            cb.set_text(text)
                .map_err(|err| mlua::Error::runtime(format!("clipboard set: {err}")))
        })?,
    )?;
    lua.globals().set("clipboard", tbl)
}

fn register_ui_api(lua: &Lua, ctx: &HostContext) -> mlua::Result<()> {
    let tbl = lua.create_table()?;

    let state_tx = ctx.state_tx.clone();
    let script_name = ctx.script_name.clone();
    let script_path = ctx.script_path.clone();
    let egui_ctx = ctx.egui_ctx.clone();
    tbl.set(
        "status",
        lua.create_function(move |_, msg: String| {
            if state_tx
                .send(Some(LuaUiState {
                    script_name: script_name.clone(),
                    script_path: script_path.clone(),
                    status: msg,
                }))
                .is_ok()
            {
                egui_ctx.request_repaint();
            }
            Ok(())
        })?,
    )?;

    let slot = Arc::clone(&ctx.confirm_slot);
    let cancel = ctx.cancel.clone();
    let egui_ctx = ctx.egui_ctx.clone();
    tbl.set(
        "confirm",
        lua.create_async_function(move |_, msg: String| {
            let slot = Arc::clone(&slot);
            let cancel = cancel.clone();
            let egui_ctx = egui_ctx.clone();
            async move {
                let (tx, rx) = oneshot::channel();
                {
                    let mut guard = slot.lock().unwrap_or_else(|e| e.into_inner());
                    *guard = Some(PendingConfirm::new(msg, tx));
                }
                egui_ctx.request_repaint();

                let res = tokio::select! {
                    () = cancel.cancelled() => Err(mlua::Error::runtime("aborted")),
                    ans = rx => Ok(ans.unwrap_or(false)),
                };
                if res.is_err() {
                    let mut guard = slot.lock().unwrap_or_else(|e| e.into_inner());
                    *guard = None;
                    egui_ctx.request_repaint();
                }
                res
            }
        })?,
    )?;

    lua.globals().set("ui", tbl)
}

pub fn append_csv_dedup(path: &Path, dedup_key: &str, cols: &[String]) -> Result<bool, String> {
    let _lock = CSV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|err| format!("create dir {} failed: {err}", parent.display()))?;
    }

    let key = dedup_key.trim();
    if !key.is_empty() && path.exists() {
        let existing = fs::read_to_string(path)
            .map_err(|err| format!("read {} failed: {err}", path.display()))?;
        if existing
            .lines()
            .any(|line| parse_csv_cells(line).iter().any(|cell| cell == key))
        {
            return Ok(false);
        }
    }

    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|err| format!("open {} failed: {err}", path.display()))?;

    let ts = Local::now().format("%Y-%m-%dT%H:%M:%S");
    let mut line = ts.to_string();
    for col in cols {
        line.push(',');
        if col.contains(',') || col.contains('"') {
            line.push('"');
            line.push_str(&col.replace('"', "\"\""));
            line.push('"');
        } else {
            line.push_str(col);
        }
    }
    writeln!(file, "{line}").map_err(|err| format!("write {} failed: {err}", path.display()))?;
    Ok(true)
}

fn parse_csv_cells(line: &str) -> Vec<String> {
    let mut cells = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' if in_quotes => {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cur.push('"');
                } else {
                    in_quotes = false;
                }
            }
            '"' => in_quotes = true,
            ',' if !in_quotes => {
                cells.push(cur.trim().to_string());
                cur.clear();
            }
            _ => cur.push(ch),
        }
    }
    cells.push(cur.trim().to_string());
    cells
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::append_csv_dedup;

    #[test]
    fn appends_and_deduplicates_csv_rows() {
        let uniq = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("takt_csv_test_{uniq}"));
        let csv_path = dir.join("ip_list.csv");

        let cols1 = vec!["192.168.10.25".to_string(), "4a:9c:21:08:7e:f4".to_string()];
        assert_eq!(
            append_csv_dedup(&csv_path, "192.168.10.25", &cols1),
            Ok(true)
        );
        assert_eq!(
            append_csv_dedup(&csv_path, "192.168.10.25", &cols1),
            Ok(false)
        );

        let cols2 = vec!["192.168.10.26".to_string(), "aa:bb:cc:dd:ee:ff".to_string()];
        assert_eq!(
            append_csv_dedup(&csv_path, "192.168.10.26", &cols2),
            Ok(true)
        );

        let content = fs::read_to_string(&csv_path).expect("read csv");
        assert_eq!(content.lines().count(), 2);

        fs::remove_dir_all(&dir).expect("cleanup");
    }
}
