use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use chrono::Local;
use russh::ChannelMsg;
use tokio::sync::mpsc;
use zmodem2::{Action, Event, FileInfo, Position, Receiver, Sender};

use crate::config::TransferConfig;
use crate::ssh_session::UiCmd;
use crate::ssh_transport::ActiveConnection;
use crate::zmodem_util::{SpeedTracker, ZMODEM_CANCEL_SEQ, resolve_unique_path, sanitize_filename};
pub use crate::zmodem_util::{TransferDirection, TransferOutcome, TransferProgress};

const WIRE_TIMEOUT: Duration = Duration::from_secs(10);

pub(crate) async fn run_zmodem_receive(
    conn: &mut ActiveConnection,
    cmd_rx: &mut mpsc::UnboundedReceiver<UiCmd>,
    initial_bytes: &[u8],
    download_dir: &Path,
    mut override_name: Option<String>,
    mut on_progress: impl FnMut(TransferProgress),
) -> TransferOutcome {
    if let Err(err) = fs::create_dir_all(download_dir) {
        send_cancel_seq(conn).await;
        return TransferOutcome::Failed(format!("cannot create {}: {err}", download_dir.display()));
    }

    let mut receiver = match Receiver::with_flow_control(0, true) {
        Ok(r) => r,
        Err(err) => {
            send_cancel_seq(conn).await;
            return TransferOutcome::Failed(format!("zmodem receiver init: {err:?}"));
        }
    };

    let mut rx_buf = initial_bytes.to_vec();
    let mut current_file: Option<File> = None;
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
                    return TransferOutcome::Failed(format!("SSH write failed: {err}"));
                }
                receiver.wire_written(len);
            }
            Action::WriteFile(bytes) => {
                let len = bytes.len();
                let Some(file) = current_file.as_mut() else {
                    send_cancel_seq(conn).await;
                    return TransferOutcome::Failed("received data before file header".to_string());
                };
                if let Err(err) = file.write_all(bytes) {
                    drop(current_file.take());
                    send_cancel_seq(conn).await;
                    return TransferOutcome::Failed(format!("disk write error: {err}"));
                }
                transferred = transferred.saturating_add(len as u64);
                if let Err(err) = receiver.file_written(len) {
                    drop(current_file.take());
                    send_cancel_seq(conn).await;
                    return TransferOutcome::Failed(format!("zmodem file_written: {err:?}"));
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
                let clean = match override_name.take() {
                    Some(custom) if !custom.trim().is_empty() => {
                        sanitize_filename(custom.as_bytes())
                    }
                    _ => sanitize_filename(info.name),
                };
                let target_path = resolve_unique_path(download_dir, &clean, Local::now());
                let saved_name = target_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(&clean)
                    .to_string();
                match File::create(&target_path) {
                    Ok(f) => {
                        current_file = Some(f);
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
                        send_cancel_seq(conn).await;
                        return TransferOutcome::Failed(format!(
                            "create {} failed: {err}",
                            target_path.display()
                        ));
                    }
                }
            }
            Action::Event(Event::FileCompleted) => {
                if let Some(mut f) = current_file.take()
                    && let Err(err) = f.flush()
                {
                    send_cancel_seq(conn).await;
                    return TransferOutcome::Failed(format!("flush failed: {err}"));
                }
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
                drop(current_file.take());
                while let Action::WriteWire(bytes) = receiver.poll() {
                    let len = bytes.len();
                    let owned = bytes.to_vec();
                    if let Err(err) = conn.channel.data(owned.as_slice()).await {
                        return TransferOutcome::Failed(format!("SSH write failed: {err}"));
                    }
                    receiver.wire_written(len);
                }
                let msg = if last_saved_name.is_empty() {
                    "Download complete".to_string()
                } else {
                    format!("Saved {last_saved_name}")
                };
                return TransferOutcome::Completed {
                    msg,
                    trailing: rx_buf,
                };
            }
            Action::Event(Event::Aborted) => {
                drop(current_file.take());
                return TransferOutcome::Canceled;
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
                            drop(current_file.take());
                            send_cancel_seq(conn).await;
                            return TransferOutcome::Failed(format!("zmodem rx error: {err:?}"));
                        }
                    }
                }
                match wait_next_wire_or_cmd(conn, cmd_rx, &mut rx_buf).await {
                    WireWait::Data => {}
                    WireWait::Timeout => {
                        if let Err(err) = receiver.timeout() {
                            drop(current_file.take());
                            send_cancel_seq(conn).await;
                            return TransferOutcome::Failed(format!("zmodem timeout: {err:?}"));
                        }
                    }
                    WireWait::Cancel => {
                        drop(current_file.take());
                        send_cancel_seq(conn).await;
                        return TransferOutcome::Canceled;
                    }
                    WireWait::Closed => return TransferOutcome::ConnectionClosed,
                    WireWait::Disconnect => {
                        drop(current_file.take());
                        send_cancel_seq(conn).await;
                        return TransferOutcome::DisconnectRequested;
                    }
                    WireWait::Shutdown => {
                        drop(current_file.take());
                        return TransferOutcome::ShutdownRequested;
                    }
                }
            }
            _ => {}
        }
    }
}

pub(crate) async fn run_zmodem_send(
    conn: &mut ActiveConnection,
    cmd_rx: &mut mpsc::UnboundedReceiver<UiCmd>,
    initial_bytes: &[u8],
    transfer_cfg: &TransferConfig,
    forced_files: Option<Vec<PathBuf>>,
    mut on_progress: impl FnMut(TransferProgress),
) -> TransferOutcome {
    let files = match pick_send_files(cmd_rx, transfer_cfg, forced_files).await {
        PickResult::Files(list) if !list.is_empty() => list,
        PickResult::Files(_) | PickResult::Canceled => {
            send_cancel_seq(conn).await;
            return TransferOutcome::Canceled;
        }
        PickResult::Failed(err) => {
            send_cancel_seq(conn).await;
            return TransferOutcome::Failed(err);
        }
        PickResult::Disconnect => {
            send_cancel_seq(conn).await;
            return TransferOutcome::DisconnectRequested;
        }
        PickResult::Shutdown => return TransferOutcome::ShutdownRequested,
    };

    let mut sender = match Sender::new() {
        Ok(mut s) => {
            s.set_streaming_window(usize::MAX);
            s
        }
        Err(err) => {
            send_cancel_seq(conn).await;
            return TransferOutcome::Failed(format!("zmodem sender init: {err:?}"));
        }
    };

    let mut rx_buf = initial_bytes.to_vec();
    let mut file_idx = 0usize;
    let mut active_file: Option<(File, String, u64)> = None;
    let mut last_sent_name = String::new();
    let mut read_buf = vec![0u8; 8 * 1024];
    let mut tracker = SpeedTracker::new();

    if let Err(err) = queue_next_file(&mut sender, &files, &mut file_idx, &mut active_file) {
        send_cancel_seq(conn).await;
        return TransferOutcome::Failed(err);
    }

    loop {
        match sender.poll() {
            Action::WriteWire(bytes) => {
                let len = bytes.len();
                let owned = bytes.to_vec();
                if let Err(err) = conn.channel.data(owned.as_slice()).await {
                    return TransferOutcome::Failed(format!("SSH write failed: {err}"));
                }
                sender.wire_written(len);
            }
            Action::ReadFile { offset, max_len } => {
                let Some((file, name, total)) = active_file.as_mut() else {
                    send_cancel_seq(conn).await;
                    return TransferOutcome::Failed("missing active send file".to_string());
                };
                if read_buf.len() < max_len {
                    read_buf.resize(max_len, 0);
                }
                let off = u64::from(offset.get());
                if let Err(err) = file.seek(SeekFrom::Start(off)) {
                    send_cancel_seq(conn).await;
                    return TransferOutcome::Failed(format!("file seek failed: {err}"));
                }
                let n = match file.read(&mut read_buf[..max_len]) {
                    Ok(n) => n,
                    Err(err) => {
                        send_cancel_seq(conn).await;
                        return TransferOutcome::Failed(format!("file read failed: {err}"));
                    }
                };
                if let Err(err) = sender.submit_file(&read_buf[..n]) {
                    send_cancel_seq(conn).await;
                    return TransferOutcome::Failed(format!("zmodem submit_file: {err:?}"));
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
                        send_cancel_seq(conn).await;
                        return TransferOutcome::Failed(err);
                    }
                } else if let Err(err) = sender.finish() {
                    send_cancel_seq(conn).await;
                    return TransferOutcome::Failed(format!("zmodem finish: {err:?}"));
                }
            }
            Action::Event(Event::SessionCompleted) => {
                while let Action::WriteWire(bytes) = sender.poll() {
                    let len = bytes.len();
                    let owned = bytes.to_vec();
                    if let Err(err) = conn.channel.data(owned.as_slice()).await {
                        return TransferOutcome::Failed(format!("SSH write failed: {err}"));
                    }
                    sender.wire_written(len);
                }
                let msg = if files.len() > 1 {
                    format!("Uploaded {} files", files.len())
                } else {
                    format!("Uploaded {last_sent_name}")
                };
                return TransferOutcome::Completed {
                    msg,
                    trailing: rx_buf,
                };
            }
            Action::Event(Event::Aborted) => return TransferOutcome::Canceled,
            Action::Idle => {
                if !rx_buf.is_empty() {
                    match sender.submit_wire(&rx_buf) {
                        Ok(consumed) if consumed > 0 => {
                            rx_buf.drain(..consumed);
                            continue;
                        }
                        Ok(_) => {}
                        Err(err) => {
                            send_cancel_seq(conn).await;
                            return TransferOutcome::Failed(format!("zmodem tx error: {err:?}"));
                        }
                    }
                }
                match wait_next_wire_or_cmd(conn, cmd_rx, &mut rx_buf).await {
                    WireWait::Data => {}
                    WireWait::Timeout => {
                        if let Err(err) = sender.timeout() {
                            send_cancel_seq(conn).await;
                            return TransferOutcome::Failed(format!("zmodem timeout: {err:?}"));
                        }
                    }
                    WireWait::Cancel => {
                        send_cancel_seq(conn).await;
                        return TransferOutcome::Canceled;
                    }
                    WireWait::Closed => return TransferOutcome::ConnectionClosed,
                    WireWait::Disconnect => {
                        send_cancel_seq(conn).await;
                        return TransferOutcome::DisconnectRequested;
                    }
                    WireWait::Shutdown => return TransferOutcome::ShutdownRequested,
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
}

async fn pick_send_files(
    cmd_rx: &mut mpsc::UnboundedReceiver<UiCmd>,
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
                    Some(UiCmd::Disconnect) => return PickResult::Disconnect,
                    Some(UiCmd::Shutdown) | None => return PickResult::Shutdown,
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
}

async fn wait_next_wire_or_cmd(
    conn: &mut ActiveConnection,
    cmd_rx: &mut mpsc::UnboundedReceiver<UiCmd>,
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
                    Some(UiCmd::Disconnect) => return WireWait::Disconnect,
                    Some(UiCmd::Shutdown) | None => return WireWait::Shutdown,
                    Some(_) => {}
                }
            }
        }
    }
}

async fn send_cancel_seq(conn: &mut ActiveConnection) {
    if let Err(err) = conn.channel.data(ZMODEM_CANCEL_SEQ).await {
        eprintln!("failed to send ZModem cancel sequence: {err}");
    }
}
