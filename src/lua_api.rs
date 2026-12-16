use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Local;
use eframe::egui;
use mlua::{Lua, MultiValue, Table, Value};
use regex::Regex;
use tokio::sync::{oneshot, watch};

use crate::config::{AppConfig, IP_HISTORY_CSV_PATH};
use crate::echo_buffer::CancelSignal;
use crate::lua_runner::{
    ConfirmSlot, LuaLogBuffer, LuaLogLevel, LuaUiState, PendingConfirm, push_lua_log,
};
use crate::ssh_session::{SessionBridge, SessionState};

static FS_WRITE_LOCK: Mutex<()> = Mutex::new(());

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
    pub log_buf: LuaLogBuffer,
    pub egui_ctx: egui::Context,
}

pub(crate) fn register_host_apis(lua: &Lua, ctx: HostContext) -> mlua::Result<()> {
    register_print_api(lua, &ctx)?;
    register_term_api(lua, &ctx)?;
    register_fs_api(lua, &ctx)?;
    register_re_api(lua)?;
    register_xfer_api(lua, &ctx)?;
    register_session_api(lua, &ctx)?;
    register_config_api(lua, &ctx)?;
    register_clipboard_api(lua)?;
    register_time_api(lua)?;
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

    let b = ctx.bridge.clone();
    tbl.set(
        "ctrl_c",
        lua.create_function(move |_, ()| b.send_bytes(vec![0x03]).map_err(mlua::Error::runtime))?,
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
    tbl.set(
        "read",
        lua.create_function(move |_, ()| Ok(echo.read_since_mark()))?,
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

    let echo = ctx.bridge.echo();
    let cancel = ctx.cancel.clone();
    tbl.set(
        "expect",
        lua.create_async_function(move |lua, (patterns_tbl, timeout_ms): (Table, u64)| {
            let echo = Arc::clone(&echo);
            let cancel = cancel.clone();
            let parsed: mlua::Result<Vec<String>> =
                patterns_tbl.sequence_values::<String>().collect();
            async move {
                let raw_patterns = parsed?;
                if raw_patterns.is_empty() {
                    return Err(mlua::Error::runtime(
                        "term.expect requires at least 1 pattern",
                    ));
                }
                let mut compiled = Vec::with_capacity(raw_patterns.len());
                for pat in raw_patterns {
                    let re = Regex::new(&pat)
                        .map_err(|err| mlua::Error::runtime(format!("invalid regex: {err}")))?;
                    compiled.push(re);
                }
                let hit = echo
                    .wait_for_any(&compiled, Duration::from_millis(timeout_ms), &cancel)
                    .await
                    .map_err(mlua::Error::runtime)?;
                let Some((idx, m)) = hit else {
                    return Ok(MultiValue::from_vec(vec![Value::Nil]));
                };
                let mut vals = Vec::with_capacity(2 + m.groups.len());
                vals.push(Value::Integer((idx + 1) as i64));
                vals.push(Value::String(lua.create_string(&m.full)?));
                for g in m.groups {
                    vals.push(Value::String(lua.create_string(&g)?));
                }
                Ok(MultiValue::from_vec(vals))
            }
        })?,
    )?;

    let b = ctx.bridge.clone();
    let cancel = ctx.cancel.clone();
    tbl.set(
        "exec",
        lua.create_async_function(move |lua, (cmd, opts): (String, Value)| {
            let parsed = parse_exec_opts(opts);
            let b = b.clone();
            let cancel = cancel.clone();
            async move {
                let (timeout, stdin) = parsed?;
                let res = b
                    .exec_command(cmd, stdin, timeout, cancel)
                    .await
                    .map_err(mlua::Error::runtime)?;
                if res.timed_out {
                    return Ok(MultiValue::from_vec(vec![
                        Value::Nil,
                        Value::Nil,
                        Value::String(lua.create_string("timeout")?),
                    ]));
                }
                let code_val = match res.exit_code {
                    Some(code) => Value::Integer(i64::from(code)),
                    None => Value::Nil,
                };
                Ok(MultiValue::from_vec(vec![
                    Value::String(lua.create_string(&res.stdout)?),
                    code_val,
                    Value::String(lua.create_string(&res.stderr)?),
                ]))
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

fn register_fs_api(lua: &Lua, ctx: &HostContext) -> mlua::Result<()> {
    let tbl = lua.create_table()?;

    tbl.set(
        "read",
        lua.create_function(|lua, raw_path: String| {
            let path = resolve_fs_path(&raw_path)?;
            if !path.exists() {
                return Ok(Value::Nil);
            }
            let content = fs::read_to_string(&path).map_err(|err| {
                mlua::Error::runtime(format!("fs.read {} failed: {err}", path.display()))
            })?;
            Ok(Value::String(lua.create_string(&content)?))
        })?,
    )?;

    let dirty = Arc::clone(&ctx.history_dirty);
    let egui_ctx = ctx.egui_ctx.clone();
    tbl.set(
        "write",
        lua.create_function(move |_, (raw_path, content): (String, String)| {
            let path = resolve_fs_path(&raw_path)?;
            fs_write_locked(&path, &content).map_err(mlua::Error::runtime)?;
            if is_ip_history_path(&raw_path, &path) {
                dirty.store(true, Ordering::Release);
                egui_ctx.request_repaint();
            }
            Ok(())
        })?,
    )?;

    let dirty = Arc::clone(&ctx.history_dirty);
    let egui_ctx = ctx.egui_ctx.clone();
    tbl.set(
        "append",
        lua.create_function(move |_, (raw_path, content): (String, String)| {
            let path = resolve_fs_path(&raw_path)?;
            fs_append_locked(&path, &content).map_err(mlua::Error::runtime)?;
            if is_ip_history_path(&raw_path, &path) {
                dirty.store(true, Ordering::Release);
                egui_ctx.request_repaint();
            }
            Ok(())
        })?,
    )?;

    let dirty = Arc::clone(&ctx.history_dirty);
    let egui_ctx = ctx.egui_ctx.clone();
    tbl.set(
        "append_unique",
        lua.create_function(move |_, (raw_path, key, line): (String, String, String)| {
            let path = resolve_fs_path(&raw_path)?;
            let added =
                fs_append_unique_locked(&path, &key, &line).map_err(mlua::Error::runtime)?;
            if added && is_ip_history_path(&raw_path, &path) {
                dirty.store(true, Ordering::Release);
                egui_ctx.request_repaint();
            }
            Ok(added)
        })?,
    )?;

    tbl.set(
        "exists",
        lua.create_function(|_, raw_path: String| {
            let path = resolve_fs_path(&raw_path)?;
            Ok(path.exists())
        })?,
    )?;

    tbl.set(
        "list",
        lua.create_function(|lua, raw_dir: String| {
            let dir = resolve_fs_path(&raw_dir)?;
            let mut names = Vec::new();
            for entry in fs::read_dir(&dir).map_err(|err| {
                mlua::Error::runtime(format!("fs.list {} failed: {err}", dir.display()))
            })? {
                let entry = entry.map_err(|err| mlua::Error::runtime(err.to_string()))?;
                if let Some(name) = entry.file_name().to_str() {
                    names.push(name.to_string());
                }
            }
            names.sort();
            let list = lua.create_table()?;
            for (i, name) in names.into_iter().enumerate() {
                list.set(i + 1, name)?;
            }
            Ok(list)
        })?,
    )?;

    tbl.set(
        "mkdir",
        lua.create_function(|_, raw_dir: String| {
            let dir = resolve_fs_path(&raw_dir)?;
            fs::create_dir_all(&dir).map_err(|err| {
                mlua::Error::runtime(format!("fs.mkdir {} failed: {err}", dir.display()))
            })
        })?,
    )?;

    tbl.set(
        "remove",
        lua.create_function(|_, raw_path: String| {
            let path = resolve_fs_path(&raw_path)?;
            if !path.exists() {
                return Ok(false);
            }
            fs::remove_file(&path).map_err(|err| {
                mlua::Error::runtime(format!("fs.remove {} failed: {err}", path.display()))
            })?;
            Ok(true)
        })?,
    )?;

    lua.globals().set("fs", tbl)
}

fn register_re_api(lua: &Lua) -> mlua::Result<()> {
    let tbl = lua.create_table()?;

    tbl.set(
        "match",
        lua.create_function(|lua, (pattern, text): (String, String)| {
            let re = Regex::new(&pattern)
                .map_err(|err| mlua::Error::runtime(format!("invalid regex: {err}")))?;
            let Some(caps) = re.captures(&text) else {
                return Ok(MultiValue::from_vec(vec![Value::Nil]));
            };
            let mut vals = Vec::with_capacity(caps.len());
            for i in 0..caps.len() {
                let s = caps.get(i).map(|m| m.as_str()).unwrap_or("");
                vals.push(Value::String(lua.create_string(s)?));
            }
            Ok(MultiValue::from_vec(vals))
        })?,
    )?;

    tbl.set(
        "find_all",
        lua.create_function(|lua, (pattern, text): (String, String)| {
            let re = Regex::new(&pattern)
                .map_err(|err| mlua::Error::runtime(format!("invalid regex: {err}")))?;
            let out = lua.create_table()?;
            let has_group = re.captures_len() > 1;
            for (i, caps) in re.captures_iter(&text).enumerate() {
                let s = if has_group {
                    caps.get(1).or_else(|| caps.get(0))
                } else {
                    caps.get(0)
                }
                .map(|m| m.as_str())
                .unwrap_or("");
                out.set(i + 1, s)?;
            }
            Ok(out)
        })?,
    )?;

    tbl.set(
        "replace",
        lua.create_function(|_, (pattern, text, rep): (String, String, String)| {
            let re = Regex::new(&pattern)
                .map_err(|err| mlua::Error::runtime(format!("invalid regex: {err}")))?;
            Ok(re.replace_all(&text, rep.as_str()).into_owned())
        })?,
    )?;

    lua.globals().set("re", tbl)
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
            async move { await_zmodem_send(b, vec![PathBuf::from(local_path)], cancel).await }
        })?,
    )?;

    let b = ctx.bridge.clone();
    let cancel = ctx.cancel.clone();
    tbl.set(
        "rz_files",
        lua.create_async_function(move |_, paths_tbl: Table| {
            let b = b.clone();
            let cancel = cancel.clone();
            let parsed: mlua::Result<Vec<PathBuf>> = paths_tbl
                .sequence_values::<String>()
                .map(|r| r.map(PathBuf::from))
                .collect();
            async move {
                let paths = parsed?;
                if paths.is_empty() {
                    return Err(mlua::Error::runtime(
                        "xfer.rz_files requires at least 1 path",
                    ));
                }
                await_zmodem_send(b, paths, cancel).await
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

async fn await_zmodem_send(
    b: SessionBridge,
    paths: Vec<PathBuf>,
    cancel: CancelSignal,
) -> mlua::Result<bool> {
    let (tx, rx) = oneshot::channel();
    b.send_zmodem_files(paths, tx)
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
    tbl.set(
        "port",
        lua.create_function(move |_, ()| {
            let snap = b.snapshot();
            let port = snap
                .target
                .as_deref()
                .and_then(|t| t.rsplit_once(':'))
                .and_then(|(_, p)| p.parse::<u16>().ok())
                .unwrap_or(22);
            Ok(port)
        })?,
    )?;

    let b = ctx.bridge.clone();
    tbl.set(
        "user",
        lua.create_function(move |_, ()| Ok(b.snapshot().username.unwrap_or_default()))?,
    )?;

    let b = ctx.bridge.clone();
    tbl.set(
        "target",
        lua.create_function(move |_, ()| Ok(b.snapshot().target.unwrap_or_default()))?,
    )?;

    let b = ctx.bridge.clone();
    tbl.set(
        "is_connected",
        lua.create_function(move |_, ()| Ok(b.snapshot().state == SessionState::Connected))?,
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
                "identity_file" => Some(cfg.connection.identity_file.clone()),
                "login_script" => Some(cfg.connection.login_script.clone()),
                "sz_download_dir" => Some(cfg.transfer.sz_download_dir.clone()),
                "batch_firmware" => Some(cfg.transfer.batch_firmware.clone()),
                _ => None,
            };
            Ok(val)
        })?,
    )?;

    let cfg = ctx.config.clone();
    tbl.set(
        "all",
        lua.create_function(move |lua, ()| {
            let out = lua.create_table()?;
            out.set("ip_prefix", cfg.connection.ip_prefix.clone())?;
            out.set("default_port", cfg.connection.default_port)?;
            out.set("username", cfg.connection.username.clone())?;
            out.set("password", cfg.connection.password.clone())?;
            out.set("identity_file", cfg.connection.identity_file.clone())?;
            out.set("login_script", cfg.connection.login_script.clone())?;
            out.set("sz_download_dir", cfg.transfer.sz_download_dir.clone())?;
            out.set("batch_firmware", cfg.transfer.batch_firmware.clone())?;
            Ok(out)
        })?,
    )?;

    lua.globals().set("config", tbl)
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
    tbl.set(
        "get",
        lua.create_function(|_, ()| {
            let mut cb = arboard::Clipboard::new()
                .map_err(|err| mlua::Error::runtime(format!("clipboard init: {err}")))?;
            cb.get_text()
                .map_err(|err| mlua::Error::runtime(format!("clipboard get: {err}")))
        })?,
    )?;
    lua.globals().set("clipboard", tbl)
}

fn register_time_api(lua: &Lua) -> mlua::Result<()> {
    let tbl = lua.create_table()?;
    tbl.set(
        "now",
        lua.create_function(|_, fmt: Option<String>| {
            let f = fmt.as_deref().unwrap_or("%Y-%m-%dT%H:%M:%S");
            Ok(Local::now().format(f).to_string())
        })?,
    )?;
    tbl.set(
        "unix",
        lua.create_function(|_, ()| Ok(Local::now().timestamp()))?,
    )?;
    lua.globals().set("time", tbl)
}

fn register_ui_api(lua: &Lua, ctx: &HostContext) -> mlua::Result<()> {
    let tbl = lua.create_table()?;

    let state_tx = ctx.state_tx.clone();
    let script_name = ctx.script_name.clone();
    let script_path = ctx.script_path.clone();
    let log_buf = Arc::clone(&ctx.log_buf);
    let egui_ctx = ctx.egui_ctx.clone();
    tbl.set(
        "status",
        lua.create_function(move |_, msg: String| {
            push_lua_log(&log_buf, LuaLogLevel::Info, msg.clone());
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
    let log_buf = Arc::clone(&ctx.log_buf);
    let egui_ctx = ctx.egui_ctx.clone();
    tbl.set(
        "confirm",
        lua.create_async_function(move |_, msg: String| {
            let slot = Arc::clone(&slot);
            let cancel = cancel.clone();
            let log_buf = Arc::clone(&log_buf);
            let egui_ctx = egui_ctx.clone();
            async move {
                push_lua_log(&log_buf, LuaLogLevel::Info, format!("等待确认: {msg}"));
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
                match &res {
                    Ok(true) => push_lua_log(&log_buf, LuaLogLevel::Info, "用户已确认"),
                    Ok(false) => push_lua_log(&log_buf, LuaLogLevel::Info, "用户已取消"),
                    Err(_) => {
                        let mut guard = slot.lock().unwrap_or_else(|e| e.into_inner());
                        *guard = None;
                        egui_ctx.request_repaint();
                    }
                }
                res
            }
        })?,
    )?;

    lua.globals().set("ui", tbl)
}

fn register_print_api(lua: &Lua, ctx: &HostContext) -> mlua::Result<()> {
    let log_buf = Arc::clone(&ctx.log_buf);
    let egui_ctx = ctx.egui_ctx.clone();
    let print_fn = lua.create_function(move |_, args: MultiValue| {
        let mut parts = Vec::with_capacity(args.len());
        for val in args {
            let s = match val {
                Value::Nil => "nil".to_string(),
                Value::Boolean(b) => b.to_string(),
                Value::Integer(n) => n.to_string(),
                Value::Number(n) => n.to_string(),
                Value::String(s) => s.to_string_lossy(),
                other => format!("{other:?}"),
            };
            parts.push(s);
        }
        push_lua_log(&log_buf, LuaLogLevel::Info, parts.join("\t"));
        egui_ctx.request_repaint();
        Ok(())
    })?;
    lua.globals().set("print", print_fn)
}

fn parse_exec_opts(val: Value) -> mlua::Result<(Duration, Option<Vec<u8>>)> {
    const DEFAULT_EXEC_TIMEOUT_MS: u64 = 15_000;
    match val {
        Value::Nil => Ok((Duration::from_millis(DEFAULT_EXEC_TIMEOUT_MS), None)),
        Value::Integer(ms) if ms >= 0 => Ok((Duration::from_millis(ms as u64), None)),
        Value::Number(ms) if ms.is_finite() && ms >= 0.0 => {
            Ok((Duration::from_millis(ms as u64), None))
        }
        Value::Table(tbl) => {
            let timeout_ms = match tbl.get::<Value>("timeout")? {
                Value::Nil => DEFAULT_EXEC_TIMEOUT_MS,
                Value::Integer(ms) if ms >= 0 => ms as u64,
                Value::Number(ms) if ms.is_finite() && ms >= 0.0 => ms as u64,
                _ => {
                    return Err(mlua::Error::runtime(
                        "term.exec opts.timeout must be a non-negative number",
                    ));
                }
            };
            let stdin = match tbl.get::<Value>("stdin")? {
                Value::Nil => None,
                Value::String(s) => Some(s.as_bytes().to_vec()),
                _ => {
                    return Err(mlua::Error::runtime(
                        "term.exec opts.stdin must be a string",
                    ));
                }
            };
            Ok((Duration::from_millis(timeout_ms), stdin))
        }
        _ => Err(mlua::Error::runtime(
            "term.exec 2nd argument must be a timeout number or options table",
        )),
    }
}

fn resolve_fs_path(raw: &str) -> mlua::Result<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(mlua::Error::runtime("empty path"));
    }
    let p = PathBuf::from(trimmed);
    if p.is_absolute() {
        Ok(p)
    } else {
        let cwd = std::env::current_dir()
            .map_err(|err| mlua::Error::runtime(format!("resolve cwd failed: {err}")))?;
        Ok(cwd.join(p))
    }
}

fn is_ip_history_path(raw: &str, resolved: &Path) -> bool {
    let norm = raw.replace('\\', "/");
    if norm == IP_HISTORY_CSV_PATH || norm.ends_with("/ip_list.csv") {
        return true;
    }
    resolved
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("ip_list.csv"))
}

fn fs_write_locked(path: &Path, content: &str) -> Result<(), String> {
    let _guard = FS_WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ensure_parent_dir(path)?;
    fs::write(path, content).map_err(|err| format!("fs.write {} failed: {err}", path.display()))
}

fn fs_append_locked(path: &Path, content: &str) -> Result<(), String> {
    let _guard = FS_WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ensure_parent_dir(path)?;
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|err| format!("fs.append open {} failed: {err}", path.display()))?;
    file.write_all(content.as_bytes())
        .map_err(|err| format!("fs.append write {} failed: {err}", path.display()))
}

fn fs_append_unique_locked(path: &Path, key: &str, line: &str) -> Result<bool, String> {
    let _guard = FS_WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ensure_parent_dir(path)?;
    let needle = key.trim();
    if !needle.is_empty() && path.exists() {
        let existing = fs::read_to_string(path)
            .map_err(|err| format!("fs.append_unique read {} failed: {err}", path.display()))?;
        let exists = existing
            .lines()
            .filter_map(csv_second_column)
            .any(|cell| cell == needle);
        if exists {
            return Ok(false);
        }
    }
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|err| format!("fs.append_unique open {} failed: {err}", path.display()))?;
    file.write_all(line.as_bytes())
        .map_err(|err| format!("fs.append_unique write {} failed: {err}", path.display()))?;
    Ok(true)
}

fn csv_second_column(line: &str) -> Option<&str> {
    line.trim_end_matches('\r')
        .split(',')
        .nth(1)
        .map(|cell| cell.trim().trim_matches('"').trim())
}

fn ensure_parent_dir(path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|err| format!("create dir {} failed: {err}", parent.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    use std::time::Duration;

    use mlua::{Lua, Value};

    use super::{fs_append_locked, fs_append_unique_locked, fs_write_locked, parse_exec_opts};

    #[test]
    fn parses_term_exec_timeout_and_stdin_options() {
        let lua = Lua::new();
        assert_eq!(
            parse_exec_opts(Value::Nil).expect("nil"),
            (Duration::from_millis(15_000), None)
        );
        assert_eq!(
            parse_exec_opts(Value::Integer(3_000)).expect("int"),
            (Duration::from_millis(3_000), None)
        );
        let tbl = lua.create_table().expect("table");
        tbl.set("timeout", 8_000).expect("set timeout");
        tbl.set("stdin", "secret\n").expect("set stdin");
        assert_eq!(
            parse_exec_opts(Value::Table(tbl)).expect("table"),
            (Duration::from_millis(8_000), Some(b"secret\n".to_vec()))
        );
        assert!(parse_exec_opts(Value::Integer(-1)).is_err());
        assert!(parse_exec_opts(Value::Boolean(true)).is_err());
    }

    #[test]
    fn fs_write_and_append_create_parents_cleanly() {
        let uniq = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("takt_fs_test_{uniq}"));
        let file = dir.join("nested").join("report.txt");

        fs_write_locked(&file, "line1\n").expect("write");
        fs_append_locked(&file, "line2\n").expect("append");
        assert_eq!(fs::read_to_string(&file).expect("read"), "line1\nline2\n");

        let csv = dir.join("hosts.csv");
        assert_eq!(
            fs_append_unique_locked(&csv, "192.168.1.250", "2026-01-01,192.168.1.250,aa\n"),
            Ok(true)
        );
        // Must not treat 192.168.1.25 as duplicate of 192.168.1.250
        assert_eq!(
            fs_append_unique_locked(&csv, "192.168.1.25", "2026-01-01,192.168.1.25,bb\n"),
            Ok(true)
        );
        assert_eq!(
            fs_append_unique_locked(&csv, "192.168.1.25", "2026-01-01,192.168.1.25,cc\n"),
            Ok(false)
        );
        assert_eq!(
            fs_append_unique_locked(&csv, "aa", "2026-01-02,other,aa\n"),
            Ok(true)
        );

        fs::remove_dir_all(&dir).expect("cleanup");
    }
}
