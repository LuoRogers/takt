use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use chrono::{DateTime, Local};
use sha2::{Digest, Sha256};

const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferDirection {
    Send,
    Receive,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TransferProgress {
    pub direction: TransferDirection,
    pub filename: String,
    pub transferred_bytes: u64,
    pub total_bytes: u64,
    pub speed_bps: f64,
}

pub enum TransferOutcome {
    Completed { msg: String, trailing: Vec<u8> },
    Canceled,
    Failed(String),
    ConnectionClosed,
    DisconnectRequested,
    ShutdownRequested,
}

pub(crate) struct SpeedTracker {
    started: Instant,
    last_emit: Option<Instant>,
}

impl SpeedTracker {
    pub fn new() -> Self {
        Self {
            started: Instant::now(),
            last_emit: None,
        }
    }

    pub fn maybe_emit(
        &mut self,
        direction: TransferDirection,
        filename: &str,
        transferred: u64,
        total: u64,
        force: bool,
        on_progress: &mut dyn FnMut(TransferProgress),
    ) {
        let now = Instant::now();
        if !force
            && let Some(last) = self.last_emit
            && now.duration_since(last) < PROGRESS_INTERVAL
        {
            return;
        }
        self.last_emit = Some(now);
        let secs = now.duration_since(self.started).as_secs_f64().max(0.05);
        on_progress(TransferProgress {
            direction,
            filename: filename.to_string(),
            transferred_bytes: transferred,
            total_bytes: total,
            speed_bps: (transferred as f64) / secs,
        });
    }
}

/// Standard lrzsz `canit()` abort sequence: 10×CAN (`0x18`) + 10×BS (`0x08`).
pub const ZMODEM_CANCEL_SEQ: &[u8] =
    b"\x18\x18\x18\x18\x18\x18\x18\x18\x18\x18\x08\x08\x08\x08\x08\x08\x08\x08\x08\x08";

const ZRQINIT_HEX: &[u8] = b"*\x18B00";
const ZRINIT_HEX: &[u8] = b"*\x18B01";
const COMPOUND_EXTS: &[&str] = &[".tar.gz", ".tar.xz", ".tar.bz2", ".tar.zst", ".tar.lz4"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZmodemTrigger {
    /// Remote sent `ZRQINIT` (`sz` on remote) -> local receives file.
    ReceiveSz,
    /// Remote sent `ZRINIT` (`rz` on remote) -> local sends file.
    SendRz,
}

/// Scans a byte slice (typically a sliding tail window + new chunk) for a ZModem
/// hex header start (`*\x18B00` for `ZRQINIT`, `*\x18B01` for `ZRINIT`).
/// Returns `(trigger, start_offset_in_slice)` so the caller can feed from that offset.
pub fn detect_zmodem_trigger(data: &[u8]) -> Option<(ZmodemTrigger, usize)> {
    if data.len() < ZRQINIT_HEX.len() {
        return None;
    }
    for (idx, win) in data.windows(ZRQINIT_HEX.len()).enumerate() {
        if win == ZRQINIT_HEX {
            let start = idx.saturating_sub(usize::from(idx > 0 && data[idx - 1] == b'*'));
            return Some((ZmodemTrigger::ReceiveSz, start));
        }
        if win == ZRINIT_HEX {
            let start = idx.saturating_sub(usize::from(idx > 0 && data[idx - 1] == b'*'));
            return Some((ZmodemTrigger::SendRz, start));
        }
    }
    None
}

/// Decodes raw wire filename bytes with UTF-8 tolerance, strips any directory/path
/// traversal components, and replaces Windows-illegal characters with `_`.
pub fn sanitize_filename(raw: &[u8]) -> String {
    let decoded = String::from_utf8_lossy(raw);
    let leaf = decoded
        .rsplit(['/', '\\'])
        .find(|part| !part.is_empty() && *part != "." && *part != "..")
        .unwrap_or("");

    let mut cleaned = String::with_capacity(leaf.len());
    for ch in leaf.chars() {
        if ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
            cleaned.push('_');
        } else {
            cleaned.push(ch);
        }
    }

    let trimmed = cleaned.trim().trim_end_matches(['.', ' ']);
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        "download.bin".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Splits a filename into `(stem, ext_with_leading_dot)` while preserving
/// compound archive extensions such as `.tar.gz`.
pub fn split_stem_and_ext(filename: &str) -> (&str, &str) {
    let lower = filename.to_ascii_lowercase();
    for compound in COMPOUND_EXTS {
        if lower.ends_with(compound) && filename.len() > compound.len() {
            let split_at = filename.len() - compound.len();
            return (&filename[..split_at], &filename[split_at..]);
        }
    }
    match filename.rfind('.') {
        Some(dot) if dot > 0 && dot + 1 < filename.len() => (&filename[..dot], &filename[dot..]),
        _ => (filename, ""),
    }
}

/// Resolves a non-colliding path inside `dir`. If `dir/filename` already exists,
/// appends `_YYYYMMDD_HHMMSS` before the extension (supporting `.tar.gz` etc.).
pub fn resolve_unique_path(dir: &Path, filename: &str, now: DateTime<Local>) -> PathBuf {
    let direct = dir.join(filename);
    if !direct.exists() {
        return direct;
    }

    let (stem, ext) = split_stem_and_ext(filename);
    let stamp = now.format("%Y%m%d_%H%M%S");
    let first = dir.join(format!("{stem}_{stamp}{ext}"));
    if !first.exists() {
        return first;
    }

    let mut suffix = 1u32;
    loop {
        let candidate = dir.join(format!("{stem}_{stamp}_{suffix}{ext}"));
        if !candidate.exists() {
            return candidate;
        }
        suffix += 1;
    }
}

/// Streams a file in 64 KiB chunks and returns the first 6 lowercase hex chars of SHA-256.
pub fn compute_short_sha256(path: &Path) -> Result<String, String> {
    let mut file = File::open(path)
        .map_err(|err| format!("failed to open {} for SHA-256: {err}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|err| format!("failed to read {} for SHA-256: {err}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    Ok(format!(
        "{:02x}{:02x}{:02x}",
        digest[0], digest[1], digest[2]
    ))
}

pub(crate) async fn dispatch_zmodem(
    w: &mut crate::ssh_transport::WorkerCtx,
    conn: &mut crate::ssh_transport::ActiveConnection,
    cmd_rx: &mut tokio::sync::mpsc::UnboundedReceiver<crate::ssh_session::UiCmd>,
    trigger: ZmodemTrigger,
    initial_bytes: &[u8],
) -> TransferOutcome {
    let target = Some(conn.target.clone());
    let username = Some(conn.username.clone());
    let connected_epoch = w.connected_epoch;
    let tx = w.snapshot_tx.clone();
    let notice = w.last_notice.clone();
    let throttle_ctx = w.throttle.ctx().clone();

    let mut on_progress = move |progress: TransferProgress| {
        if tx
            .send(crate::ssh_session::SessionSnapshot {
                state: crate::ssh_session::SessionState::Connected,
                target: target.clone(),
                username: username.clone(),
                connected_epoch,
                transfer: Some(progress),
                transfer_notice: notice.clone(),
            })
            .is_ok()
        {
            throttle_ctx.request_repaint();
        }
    };

    match trigger {
        ZmodemTrigger::ReceiveSz => {
            let dir = Path::new(w.transfer_cfg.sz_download_dir.trim());
            let dir = if dir.as_os_str().is_empty() {
                Path::new("workspace/downloads")
            } else {
                dir
            };
            let (override_name, done_tx) = match w.pending_receive.take() {
                Some((name, tx)) => (name, Some(tx)),
                None => (None, None),
            };
            let outcome = crate::zmodem_bridge::run_zmodem_receive(
                conn,
                cmd_rx,
                initial_bytes,
                dir,
                override_name,
                &mut on_progress,
            )
            .await;
            if let Some(tx) = done_tx
                && tx
                    .send(matches!(outcome, TransferOutcome::Completed { .. }))
                    .is_err()
            {
                eprintln!("sz_save waiter dropped before completion");
            }
            outcome
        }
        ZmodemTrigger::SendRz => {
            let (forced, done_tx) = match w.forced_send_files.take() {
                Some((paths, tx)) => (Some(paths), tx),
                None => (None, None),
            };
            let cfg = w.transfer_cfg.clone();
            let outcome = crate::zmodem_bridge::run_zmodem_send(
                conn,
                cmd_rx,
                initial_bytes,
                &cfg,
                forced,
                &mut on_progress,
            )
            .await;
            if let Some(tx) = done_tx
                && tx
                    .send(matches!(outcome, TransferOutcome::Completed { .. }))
                    .is_err()
            {
                eprintln!("rz_file waiter dropped before completion");
            }
            outcome
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    use chrono::{Local, TimeZone};

    use super::{
        ZmodemTrigger, compute_short_sha256, detect_zmodem_trigger, resolve_unique_path,
        sanitize_filename, split_stem_and_ext,
    };

    #[test]
    fn detects_zrqinit_and_zrinit_headers() {
        let sz = b"rz\r**\x18B00000000000000\r\n";
        assert_eq!(
            detect_zmodem_trigger(sz),
            Some((ZmodemTrigger::ReceiveSz, 3))
        );

        let rz = b"waiting...\r\n*\x18B0100000023be50\r\n";
        assert_eq!(detect_zmodem_trigger(rz), Some((ZmodemTrigger::SendRz, 12)));

        assert_eq!(detect_zmodem_trigger(b"normal terminal output"), None);
    }

    #[test]
    fn sanitizes_traversal_illegal_chars_and_invalid_utf8() {
        assert_eq!(sanitize_filename(b"../../etc/passwd"), "passwd");
        assert_eq!(sanitize_filename(b"C:\\temp\\a:b*c?.log"), "a_b_c_.log");
        assert_eq!(sanitize_filename(b"../.."), "download.bin");
        assert_eq!(sanitize_filename(b"log_\xff_ok.txt"), "log_\u{fffd}_ok.txt");
    }

    #[test]
    fn splits_compound_and_simple_extensions() {
        assert_eq!(
            split_stem_and_ext("app_v2.4.1.tar.gz"),
            ("app_v2.4.1", ".tar.gz")
        );
        assert_eq!(split_stem_and_ext("ecu.log"), ("ecu", ".log"));
        assert_eq!(split_stem_and_ext("Makefile"), ("Makefile", ""));
    }

    #[test]
    fn resolves_unique_path_with_timestamp_for_existing_tar_gz() {
        let uniq = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("takt_zmodem_test_{uniq}"));
        fs::create_dir_all(&dir).expect("create temp dir");

        let existing = dir.join("fw.tar.gz");
        fs::write(&existing, b"hello").expect("write existing");

        let dt = Local
            .with_ymd_and_hms(2026, 12, 14, 21, 55, 10)
            .single()
            .expect("valid local dt");
        let resolved = resolve_unique_path(&dir, "fw.tar.gz", dt);
        assert_eq!(resolved, dir.join("fw_20261214_215510.tar.gz"));

        let sha = compute_short_sha256(&existing).expect("sha256");
        assert_eq!(sha, "2cf24d");

        fs::remove_dir_all(&dir).expect("cleanup temp dir");
    }

    #[test]
    fn zmodem2_sender_receiver_loopback_transfer_and_cancel() {
        use zmodem2::{Action, Event, FileInfo, Position, Receiver, Sender};

        let payload: Vec<u8> = (0..131_072u32)
            .map(|i| ((i * 29 + 7) & 0xFF) as u8)
            .collect();
        let mut sender = Sender::new().expect("sender");
        sender.set_streaming_window(usize::MAX);
        sender
            .start_file(FileInfo::new(
                b"ecu_fw.bin",
                Some(Position::new(payload.len() as u32)),
            ))
            .expect("start_file");
        let mut receiver = Receiver::with_flow_control(0, true).expect("receiver");

        let mut s_to_r: Vec<u8> = Vec::new();
        let mut r_to_s: Vec<u8> = Vec::new();
        let mut received: Vec<u8> = Vec::new();
        let mut s_done = false;
        let mut r_done = false;

        for _ in 0..2000 {
            match sender.poll() {
                Action::WriteWire(b) => {
                    s_to_r.extend_from_slice(b);
                    let n = b.len();
                    sender.wire_written(n);
                }
                Action::ReadFile { offset, max_len } => {
                    let off = offset.get() as usize;
                    let end = (off + max_len).min(payload.len());
                    sender.submit_file(&payload[off..end]).expect("submit_file");
                }
                Action::Event(Event::FileCompleted) => sender.finish().expect("finish"),
                Action::Event(Event::SessionCompleted) => s_done = true,
                Action::Idle if !r_to_s.is_empty() => {
                    let n = sender.submit_wire(&r_to_s).expect("sender submit_wire");
                    r_to_s.drain(..n);
                }
                _ => {}
            }

            match receiver.poll() {
                Action::WriteWire(b) => {
                    r_to_s.extend_from_slice(b);
                    let n = b.len();
                    receiver.wire_written(n);
                }
                Action::WriteFile(b) => {
                    received.extend_from_slice(b);
                    let n = b.len();
                    receiver.file_written(n).expect("file_written");
                }
                Action::Event(Event::SessionCompleted) => r_done = true,
                Action::Idle if !s_to_r.is_empty() => {
                    let n = receiver.submit_wire(&s_to_r).expect("receiver submit_wire");
                    s_to_r.drain(..n);
                }
                _ => {}
            }

            if s_done && r_done {
                break;
            }
        }

        assert!(s_done && r_done, "ZModem loopback did not complete");
        assert_eq!(received, payload, "ZModem loopback payload mismatch");
    }
}
