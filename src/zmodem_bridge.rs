use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use chrono::Local;
use russh::ChannelMsg;
use tokio::sync::mpsc;
use zmodem2::{Action, Event, FileInfo, Position, Receiver, Sender};

use crate::config::TransferConfig;
use crate::ssh_session::{ConnectParams, UiCmd};
use crate::ssh_transport::{ActiveConnection, SharedTerm, resize_term};
use crate::zmodem_util::{
    SpeedTracker, TransferStatus, ZMODEM_CANCEL_SEQ, create_unique_file, sanitize_filename,
};
pub use crate::zmodem_util::{TransferDirection, TransferOutcome, TransferProgress};

const WIRE_TIMEOUT: Duration = Duration::from_secs(10);

#[allow(clippy::too_many_arguments)]
pub(crate) async fn run_zmodem_receive(
    conn: &mut ActiveConnection,
    term: &SharedTerm,
    cmd_rx: &mut mpsc::UnboundedReceiver<UiCmd>,
    mut last_params: Option<&mut ConnectParams>,
    initial_bytes: &[u8],
    download_dir: &Path,
    mut override_name: Option<String>,
    mut on_progress: impl FnMut(TransferProgress),
) -> TransferOutcome {
    let mut rx_buf = initial_bytes.to_vec();
    if let Err(err) = fs::create_dir_all(download_dir) {
        let cancel_err = send_cancel_seq(conn).await;
        return fail_outcome(
            format!("cannot create {}: {err}", download_dir.display()),
            cancel_err,
            None,
            rx_buf,
        );
    }

    let mut receiver = match Receiver::with_flow_control(0, true) {
        Ok(r) => r,
        Err(err) => {
            let cancel_err = send_cancel_seq(conn).await;
            return fail_outcome(
                format!("zmodem receiver init: {err:?}"),
                cancel_err,
                None,
                rx_buf,
            );
        }
    };

    let mut current_file: Option<File> = None;
    let mut current_path: Option<PathBuf> = None;
    let mut current_name = String::new();
    let mut last_saved_name = String::new();
    let mut transferred = 0u64;
    let mut total = 0u64;
    let mut tracker = SpeedTracker::new();

    loop {
        match receiver.poll() {
            Action::WriteWire(bytes) => {
                let len = bytes.len();
                let owned = bytes.to_vec();
                if let Err(err) = conn.channel.data(owned.as_slice()).await {
                    let clean_err = cleanup_partial_file(&mut current_file, &mut current_path);
                    return fail_outcome(
                        format!("SSH write failed: {err}"),
                        None,
                        clean_err,
                        rx_buf,
                    );
                }
                receiver.wire_written(len);
            }
            Action::WriteFile(bytes) => {
                let len = bytes.len();
                let Some(file) = current_file.as_mut() else {
                    let cancel_err = send_cancel_seq(conn).await;
                    return fail_outcome(
                        "received data before file header".to_string(),
                        cancel_err,
                        None,
                        rx_buf,
                    );
                };
                if let Err(err) = file.write_all(bytes) {
                    let clean_err = cleanup_partial_file(&mut current_file, &mut current_path);
                    let cancel_err = send_cancel_seq(conn).await;
                    return fail_outcome(
                        format!("disk write error: {err}"),
                        cancel_err,
                        clean_err,
                        rx_buf,
                    );
                }
                transferred = transferred.saturating_add(len as u64);
                if let Err(err) = receiver.file_written(len) {
                    let clean_err = cleanup_partial_file(&mut current_file, &mut current_path);
                    let cancel_err = send_cancel_seq(conn).await;
                    return fail_outcome(
                        format!("zmodem file_written: {err:?}"),
                        cancel_err,
                        clean_err,
                        rx_buf,
                    );
                }
                tracker.maybe_emit(
                    TransferDirection::Receive,
                    &current_name,
                    transferred,
                    total,
                    false,
                    &mut on_progress,
                );
            }
            Action::Event(Event::FileStarted(info)) => {
                if let Some(clean_err) = cleanup_partial_file(&mut current_file, &mut current_path)
                {
                    let cancel_err = send_cancel_seq(conn).await;
                    return fail_outcome(
                        "failed to remove previous incomplete file".to_string(),
                        cancel_err,
                        Some(clean_err),
                        rx_buf,
                    );
                }
                let clean = match override_name.take() {
                    Some(custom) if !custom.trim().is_empty() => {
                        sanitize_filename(custom.as_bytes())
                    }
                    _ => sanitize_filename(info.name),
                };
                match create_unique_file(download_dir, &clean, Local::now()) {
                    Ok((f, target_path)) => {
                        let saved_name = target_path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or(&clean)
                            .to_string();
                        current_file = Some(f);
                        current_path = Some(target_path);
                        current_name = saved_name.clone();
                        last_saved_name = saved_name;
                        transferred = 0;
                        total = info.size.map_or(0, |p| u64::from(p.get()));
                        tracker = SpeedTracker::new();
                        tracker.maybe_emit(
                            TransferDirection::Receive,
                            &current_name,
                            0,
                            total,
                            true,
                            &mut on_progress,
                        );
                    }
                    Err(err) => {
                        let cancel_err = send_cancel_seq(conn).await;
                        return fail_outcome(
                            format!("create {clean} in {} failed: {err}", download_dir.display()),
                            cancel_err,
                            None,
                            rx_buf,
                        );
                    }
                }
            }
            Action::Event(Event::FileCompleted) => {
                if let Some(mut f) = current_file.take()
                    && let Err(err) = f.flush()
                {
                    drop(f);
                    let clean_err = cleanup_partial_file(&mut current_file, &mut current_path);
                    let cancel_err = send_cancel_seq(conn).await;
                    return fail_outcome(
                        format!("flush failed: {err}"),
                        cancel_err,
                        clean_err,
                        rx_buf,
                    );
                }
                current_path = None;
                tracker.maybe_emit(
                    TransferDirection::Receive,
                    &current_name,
                    transferred,
                    total.max(transferred),
                    true,
                    &mut on_progress,
                );
            }
            Action::Event(Event::SessionCompleted) => {
                if let Some(clean_err) = cleanup_partial_file(&mut current_file, &mut current_path)
                {
                    return fail_outcome(
                        "ZModem session ended with an incomplete file".to_string(),
                        None,
                        Some(clean_err),
                        rx_buf,
                    );
                }
                while let Action::WriteWire(bytes) = receiver.poll() {
                    let len = bytes.len();
                    let owned = bytes.to_vec();
                    if let Err(err) = conn.channel.data(owned.as_slice()).await {
                        return fail_outcome(
                            format!("SSH write failed: {err}"),
                            None,
                            None,
                            rx_buf,
                        );
                    }
                    receiver.wire_written(len);
                }
                let msg = if last_saved_name.is_empty() {
                    "Download complete".to_string()
                } else {
                    format!("Saved {last_saved_name}")
                };
                return TransferOutcome::new(TransferStatus::Completed(msg), rx_buf, None);
            }
            Action::Event(Event::Aborted) => {
                let clean_err = cleanup_partial_file(&mut current_file, &mut current_path);
                return cancel_outcome(None, clean_err, rx_buf);
            }
            Action::Idle => {
                if !rx_buf.is_empty() {
                    match receiver.submit_wire(&rx_buf) {
                        Ok(consumed) if consumed > 0 => {
                            rx_buf.drain(..consumed);
                            continue;
                        }
                        Ok(_) => {}
                        Err(err) => {
                            let clean_err =
                                cleanup_partial_file(&mut current_file, &mut current_path);
                            let cancel_err = send_cancel_seq(conn).await;
                            return fail_outcome(
                                format!("zmodem rx error: {err:?}"),
                                cancel_err,
                                clean_err,
                                rx_buf,
                            );
                        }
                    }
                }
                match wait_next_wire_or_cmd(
                    conn,
                    term,
                    cmd_rx,
                    last_params.as_deref_mut(),
                    &mut rx_buf,
                )
                .await
                {
                    WireWait::Data => {}
                    WireWait::Timeout => {
                        if let Err(err) = receiver.timeout() {
                            let clean_err =
                                cleanup_partial_file(&mut current_file, &mut current_path);
                            let cancel_err = send_cancel_seq(conn).await;
                            return fail_outcome(
                                format!("zmodem timeout: {err:?}"),
                                cancel_err,
                                clean_err,
                                rx_buf,
                            );
                        }
                    }
                    WireWait::Cancel => {
                        let clean_err = cleanup_partial_file(&mut current_file, &mut current_path);
                        let cancel_err = send_cancel_seq(conn).await;
                        return cancel_outcome(cancel_err, clean_err, rx_buf);
                    }
                    WireWait::Closed => {
                        let notice = cleanup_partial_file(&mut current_file, &mut current_path);
                        return TransferOutcome::new(
                            TransferStatus::ConnectionClosed,
                            rx_buf,
                            notice,
                        );
                    }
                    WireWait::Disconnect => {
                        let clean_err = cleanup_partial_file(&mut current_file, &mut current_path);
                        let cancel_err = send_cancel_seq(conn).await;
                        return TransferOutcome::new(
                            TransferStatus::DisconnectRequested,
                            rx_buf,
                            combine_errors(clean_err, cancel_err),
                        );
                    }
                    WireWait::Shutdown => {
                        let notice = cleanup_partial_file(&mut current_file, &mut current_path);
                        return TransferOutcome::new(
                            TransferStatus::ShutdownRequested,
                            rx_buf,
                            notice,
                        );
                    }
                    WireWait::DeferredCmd(cmd) => {
                        let clean_err = cleanup_partial_file(&mut current_file, &mut current_path);
                        let cancel_err = send_cancel_seq(conn).await;
                        return TransferOutcome::new(
                            TransferStatus::DeferredCmd(cmd),
                            rx_buf,
                            combine_errors(clean_err, cancel_err),
                        );
                    }
                    WireWait::ResizeError(err) => {
                        let clean_err = cleanup_partial_file(&mut current_file, &mut current_path);
                        let cancel_err = send_cancel_seq(conn).await;
                        return fail_outcome(err, cancel_err, clean_err, rx_buf);
                    }
                }
            }
            _ => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn run_zmodem_send(
    conn: &mut ActiveConnection,
    term: &SharedTerm,
    cmd_rx: &mut mpsc::UnboundedReceiver<UiCmd>,
    mut last_params: Option<&mut ConnectParams>,
    initial_bytes: &[u8],
    transfer_cfg: &TransferConfig,
    forced_files: Option<Vec<PathBuf>>,
    mut on_progress: impl FnMut(TransferProgress),
) -> TransferOutcome {
    let mut rx_buf = initial_bytes.to_vec();
    let files = match pick_send_files(
        conn,
        term,
        cmd_rx,
        last_params.as_deref_mut(),
        transfer_cfg,
        forced_files,
    )
    .await
    {
        PickResult::Files(list) if !list.is_empty() => list,
        PickResult::Files(_) | PickResult::Canceled => {
            let cancel_err = send_cancel_seq(conn).await;
            return cancel_outcome(cancel_err, None, rx_buf);
        }
        PickResult::Failed(err) => {
            let cancel_err = send_cancel_seq(conn).await;
            return fail_outcome(err, cancel_err, None, rx_buf);
        }
        PickResult::Disconnect => {
            let cancel_err = send_cancel_seq(conn).await;
            return TransferOutcome::new(TransferStatus::DisconnectRequested, rx_buf, cancel_err);
        }
        PickResult::Shutdown => {
            return TransferOutcome::new(TransferStatus::ShutdownRequested, rx_buf, None);
        }
        PickResult::DeferredCmd(cmd) => {
            let cancel_err = send_cancel_seq(conn).await;
            return TransferOutcome::new(TransferStatus::DeferredCmd(cmd), rx_buf, cancel_err);
        }
    };

    let mut sender = match Sender::new() {
        Ok(mut s) => {
            s.set_streaming_window(usize::MAX);
            s
        }
        Err(err) => {
            let cancel_err = send_cancel_seq(conn).await;
            return fail_outcome(
                format!("zmodem sender init: {err:?}"),
                cancel_err,
                None,
                rx_buf,
            );
        }
    };

    let mut file_idx = 0usize;
    let mut active_file: Option<(File, String, u64)> = None;
    let mut last_sent_name = String::new();
    let mut read_buf = vec![0u8; 8 * 1024];
    let mut tracker = SpeedTracker::new();

    if let Err(err) = queue_next_file(&mut sender, &files, &mut file_idx, &mut active_file) {
        let cancel_err = send_cancel_seq(conn).await;
        return fail_outcome(err, cancel_err, None, rx_buf);
    }

    loop {
        match sender.poll() {
            Action::WriteWire(bytes) => {
                let len = bytes.len();
                let owned = bytes.to_vec();
                if let Err(err) = conn.channel.data(owned.as_slice()).await {
                    return fail_outcome(format!("SSH write failed: {err}"), None, None, rx_buf);
                }
                sender.wire_written(len);
            }
            Action::ReadFile { offset, max_len } => {
                let Some((file, name, total)) = active_file.as_mut() else {
                    let cancel_err = send_cancel_seq(conn).await;
                    return fail_outcome(
                        "missing active send file".to_string(),
                        cancel_err,
                        None,
                        rx_buf,
                    );
                };
                if read_buf.len() < max_len {
                    read_buf.resize(max_len, 0);
                }
                let off = u64::from(offset.get());
                if let Err(err) = file.seek(SeekFrom::Start(off)) {
                    let cancel_err = send_cancel_seq(conn).await;
                    return fail_outcome(
                        format!("file seek failed: {err}"),
                        cancel_err,
                        None,
                        rx_buf,
                    );
                }
                let n = match file.read(&mut read_buf[..max_len]) {
                    Ok(n) => n,
                    Err(err) => {
                        let cancel_err = send_cancel_seq(conn).await;
                        return fail_outcome(
                            format!("file read failed: {err}"),
                            cancel_err,
                            None,
                            rx_buf,
                        );
                    }
                };
                if let Err(err) = sender.submit_file(&read_buf[..n]) {
                    let cancel_err = send_cancel_seq(conn).await;
                    return fail_outcome(
                        format!("zmodem submit_file: {err:?}"),
                        cancel_err,
                        None,
                        rx_buf,
                    );
                }
                let sent = off.saturating_add(n as u64);
                tracker.maybe_emit(
                    TransferDirection::Send,
                    name,
                    sent,
                    *total,
                    false,
                    &mut on_progress,
                );
            }
            Action::Event(Event::FileCompleted) => {
                if let Some((_, name, total)) = active_file.take() {
                    last_sent_name = name.clone();
                    tracker.maybe_emit(
                        TransferDirection::Send,
                        &name,
                        total,
                        total,
                        true,
                        &mut on_progress,
                    );
                }
                if file_idx < files.len() {
                    tracker = SpeedTracker::new();
                    if let Err(err) =
                        queue_next_file(&mut sender, &files, &mut file_idx, &mut active_file)
                    {
                        let cancel_err = send_cancel_seq(conn).await;
                        return fail_outcome(err, cancel_err, None, rx_buf);
                    }
                } else if let Err(err) = sender.finish() {
                    let cancel_err = send_cancel_seq(conn).await;
                    return fail_outcome(
                        format!("zmodem finish: {err:?}"),
                        cancel_err,
                        None,
                        rx_buf,
                    );
                }
            }
            Action::Event(Event::SessionCompleted) => {
                while let Action::WriteWire(bytes) = sender.poll() {
                    let len = bytes.len();
                    let owned = bytes.to_vec();
                    if let Err(err) = conn.channel.data(owned.as_slice()).await {
                        return fail_outcome(
                            format!("SSH write failed: {err}"),
                            None,
                            None,
                            rx_buf,
                        );
                    }
                    sender.wire_written(len);
                }
                let msg = if files.len() > 1 {
                    format!("Uploaded {} files", files.len())
                } else {
                    format!("Uploaded {last_sent_name}")
                };
                return TransferOutcome::new(TransferStatus::Completed(msg), rx_buf, None);
            }
            Action::Event(Event::Aborted) => return cancel_outcome(None, None, rx_buf),
            Action::Idle => {
                if !rx_buf.is_empty() {
                    match sender.submit_wire(&rx_buf) {
                        Ok(consumed) if consumed > 0 => {
                            rx_buf.drain(..consumed);
                            continue;
                        }
                        Ok(_) => {}
                        Err(err) => {
                            let cancel_err = send_cancel_seq(conn).await;
                            return fail_outcome(
                                format!("zmodem tx error: {err:?}"),
                                cancel_err,
                                None,
                                rx_buf,
                            );
                        }
                    }
                }
                match wait_next_wire_or_cmd(
                    conn,
                    term,
                    cmd_rx,
                    last_params.as_deref_mut(),
                    &mut rx_buf,
                )
                .await
                {
                    WireWait::Data => {}
                    WireWait::Timeout => {
                        if let Err(err) = sender.timeout() {
                            let cancel_err = send_cancel_seq(conn).await;
                            return fail_outcome(
                                format!("zmodem timeout: {err:?}"),
                                cancel_err,
                                None,
                                rx_buf,
                            );
                        }
                    }
                    WireWait::Cancel => {
                        let cancel_err = send_cancel_seq(conn).await;
                        return cancel_outcome(cancel_err, None, rx_buf);
                    }
                    WireWait::Closed => {
                        return TransferOutcome::new(
                            TransferStatus::ConnectionClosed,
                            rx_buf,
                            None,
                        );
                    }
                    WireWait::Disconnect => {
                        let cancel_err = send_cancel_seq(conn).await;
                        return TransferOutcome::new(
                            TransferStatus::DisconnectRequested,
                            rx_buf,
                            cancel_err,
                        );
                    }
                    WireWait::Shutdown => {
                        return TransferOutcome::new(
                            TransferStatus::ShutdownRequested,
                            rx_buf,
                            None,
                        );
                    }
                    WireWait::DeferredCmd(cmd) => {
                        let cancel_err = send_cancel_seq(conn).await;
                        return TransferOutcome::new(
                            TransferStatus::DeferredCmd(cmd),
                            rx_buf,
                            cancel_err,
                        );
                    }
                    WireWait::ResizeError(err) => {
                        let cancel_err = send_cancel_seq(conn).await;
                        return fail_outcome(err, cancel_err, None, rx_buf);
                    }
                }
            }
            _ => {}
        }
    }
}

fn queue_next_file(
    sender: &mut Sender,
    files: &[PathBuf],
    file_idx: &mut usize,
    active_file: &mut Option<(File, String, u64)>,
) -> Result<(), String> {
    let path = &files[*file_idx];
    *file_idx += 1;

    let file = File::open(path).map_err(|err| format!("open {} failed: {err}", path.display()))?;
    let meta = file
        .metadata()
        .map_err(|err| format!("stat {} failed: {err}", path.display()))?;
    let size_u64 = meta.len();
    let size_u32 = u32::try_from(size_u64)
        .map_err(|_| format!("file {} exceeds 4 GiB ZModem limit", path.display()))?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| format!("invalid filename: {}", path.display()))?
        .to_string();

    let mut info =
        FileInfo::new(name.as_bytes(), Some(Position::new(size_u32))).with_mode(0o100_644);
    if let Ok(modified) = meta.modified()
        && let Ok(dur) = modified.duration_since(UNIX_EPOCH)
        && let Ok(secs) = u32::try_from(dur.as_secs())
    {
        info = info.with_modified(secs);
    }

    sender
        .start_file(info)
        .map_err(|err| format!("zmodem start_file: {err:?}"))?;
    *active_file = Some((file, name, size_u64));
    Ok(())
}

enum PickResult {
    Files(Vec<PathBuf>),
    Canceled,
    Failed(String),
    Disconnect,
    Shutdown,
    DeferredCmd(Box<UiCmd>),
}

async fn pick_send_files(
    conn: &mut ActiveConnection,
    term: &SharedTerm,
    cmd_rx: &mut mpsc::UnboundedReceiver<UiCmd>,
    mut last_params: Option<&mut ConnectParams>,
    cfg: &TransferConfig,
    forced_files: Option<Vec<PathBuf>>,
) -> PickResult {
    if let Some(paths) = forced_files {
        if paths.is_empty() {
            return PickResult::Canceled;
        }
        for path in &paths {
            if !path.is_file() {
                return PickResult::Failed(format!("file not found: {}", path.display()));
            }
        }
        return PickResult::Files(paths);
    }

    if cfg.batch_lock_enabled && !cfg.batch_firmware.trim().is_empty() {
        let path = PathBuf::from(cfg.batch_firmware.trim());
        return if path.is_file() {
            PickResult::Files(vec![path])
        } else {
            PickResult::Failed(format!("locked firmware missing: {}", path.display()))
        };
    }

    let (pick_tx, mut pick_rx) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        let picked = rfd::FileDialog::new().pick_files();
        if pick_tx.send(picked).is_err() {
            eprintln!("rfd pick_files result dropped after transfer cancel");
        }
    });
    loop {
        tokio::select! {
            res = &mut pick_rx => {
                return match res {
                    Ok(Some(list)) => PickResult::Files(list),
                    Ok(None) => PickResult::Canceled,
                    Err(err) => PickResult::Failed(format!("file dialog failed: {err}")),
                };
            }
            cmd = cmd_rx.recv() => {
                match cmd {
                    Some(UiCmd::CancelTransfer) => return PickResult::Canceled,
                    Some(UiCmd::SendBytes(bytes)) if bytes.contains(&0x03) => return PickResult::Canceled,
                    Some(UiCmd::Resize { cols, rows }) => {
                        if let Err(err) = apply_transfer_resize(
                            conn,
                            term,
                            last_params.as_deref_mut(),
                            cols,
                            rows,
                        )
                        .await
                        {
                            return PickResult::Failed(err);
                        }
                    }
                    Some(UiCmd::Disconnect) => return PickResult::Disconnect,
                    Some(UiCmd::Shutdown) | None => return PickResult::Shutdown,
                    Some(other @ (UiCmd::Connect(_) | UiCmd::ReconnectNow | UiCmd::UpdateTransferConfig(_))) => {
                        return PickResult::DeferredCmd(Box::new(other));
                    }
                    Some(UiCmd::ExecCommand { reply, .. }) => {
                        if reply.send(Err("SSH session busy with ZModem transfer".to_string())).is_err() {
                            eprintln!("exec reply receiver dropped during ZModem file pick");
                        }
                    }
                    Some(_) => {}
                }
            }
        }
    }
}

enum WireWait {
    Data,
    Timeout,
    Cancel,
    Closed,
    Disconnect,
    Shutdown,
    DeferredCmd(Box<UiCmd>),
    ResizeError(String),
}

async fn wait_next_wire_or_cmd(
    conn: &mut ActiveConnection,
    term: &SharedTerm,
    cmd_rx: &mut mpsc::UnboundedReceiver<UiCmd>,
    mut last_params: Option<&mut ConnectParams>,
    rx_buf: &mut Vec<u8>,
) -> WireWait {
    let deadline = tokio::time::sleep(WIRE_TIMEOUT);
    tokio::pin!(deadline);

    loop {
        tokio::select! {
            () = &mut deadline => return WireWait::Timeout,
            msg = conn.channel.wait() => {
                match msg {
                    Some(ChannelMsg::Data { data }) | Some(ChannelMsg::ExtendedData { data, .. }) => {
                        rx_buf.extend_from_slice(data.as_ref());
                        return WireWait::Data;
                    }
                    Some(ChannelMsg::Eof | ChannelMsg::Close) | None => return WireWait::Closed,
                    Some(_) => {}
                }
            }
            cmd = cmd_rx.recv() => {
                match cmd {
                    Some(UiCmd::CancelTransfer) => return WireWait::Cancel,
                    Some(UiCmd::SendBytes(bytes)) if bytes.contains(&0x03) => return WireWait::Cancel,
                    Some(UiCmd::Resize { cols, rows }) => {
                        if let Err(err) = apply_transfer_resize(
                            conn,
                            term,
                            last_params.as_deref_mut(),
                            cols,
                            rows,
                        )
                        .await
                        {
                            return WireWait::ResizeError(err);
                        }
                    }
                    Some(UiCmd::Disconnect) => return WireWait::Disconnect,
                    Some(UiCmd::Shutdown) | None => return WireWait::Shutdown,
                    Some(other @ (UiCmd::Connect(_) | UiCmd::ReconnectNow | UiCmd::UpdateTransferConfig(_))) => {
                        return WireWait::DeferredCmd(Box::new(other));
                    }
                    Some(UiCmd::ExecCommand { reply, .. }) => {
                        if reply.send(Err("SSH session busy with ZModem transfer".to_string())).is_err() {
                            eprintln!("exec reply receiver dropped during ZModem transfer");
                        }
                    }
                    Some(_) => {}
                }
            }
        }
    }
}

async fn apply_transfer_resize(
    conn: &mut ActiveConnection,
    term: &SharedTerm,
    last_params: Option<&mut ConnectParams>,
    cols: u16,
    rows: u16,
) -> Result<(), String> {
    resize_term(term, cols, rows, last_params);
    conn.channel
        .window_change(u32::from(cols), u32::from(rows), 0, 0)
        .await
        .map_err(|err| format!("SSH resize error: {err}"))
}

fn cleanup_partial_file(file: &mut Option<File>, path: &mut Option<PathBuf>) -> Option<String> {
    drop(file.take());
    if let Some(p) = path.take()
        && let Err(err) = fs::remove_file(&p)
        && err.kind() != std::io::ErrorKind::NotFound
    {
        return Some(format!(
            "failed to remove partial file {}: {err}",
            p.display()
        ));
    }
    None
}

async fn send_cancel_seq(conn: &mut ActiveConnection) -> Option<String> {
    conn.channel
        .data(ZMODEM_CANCEL_SEQ)
        .await
        .err()
        .map(|err| format!("cancel seq write failed: {err}"))
}

fn combine_errors(first: Option<String>, second: Option<String>) -> Option<String> {
    let errors: Vec<String> = [first, second].into_iter().flatten().collect();
    (!errors.is_empty()).then(|| errors.join("; "))
}

fn cancel_outcome(
    cancel_err: Option<String>,
    clean_err: Option<String>,
    trailing: Vec<u8>,
) -> TransferOutcome {
    let mut extras = Vec::new();
    if let Some(e) = clean_err {
        extras.push(e);
    }
    if let Some(e) = cancel_err {
        extras.push(e);
    }
    if extras.is_empty() {
        TransferOutcome::new(
            TransferStatus::Canceled("Transfer canceled".to_string()),
            trailing,
            None,
        )
    } else {
        TransferOutcome::new(
            TransferStatus::Failed(format!("Transfer canceled ({})", extras.join("; "))),
            trailing,
            None,
        )
    }
}

fn fail_outcome(
    base: String,
    cancel_err: Option<String>,
    clean_err: Option<String>,
    trailing: Vec<u8>,
) -> TransferOutcome {
    let mut extras = Vec::new();
    if let Some(e) = clean_err {
        extras.push(e);
    }
    if let Some(e) = cancel_err {
        extras.push(e);
    }
    let msg = if extras.is_empty() {
        base
    } else {
        format!("{base} ({})", extras.join("; "))
    };
    TransferOutcome::new(TransferStatus::Failed(msg), trailing, None)
}
