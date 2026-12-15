use std::fs::{File, OpenOptions};
use std::io::{self, ErrorKind, Read};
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

pub struct TransferOutcome {
    pub status: TransferStatus,
    pub trailing: Vec<u8>,
    pub notice: Option<String>,
}

pub enum TransferStatus {
    Completed(String),
    Canceled(String),
    Failed(String),
    ConnectionClosed,
    DisconnectRequested,
    ShutdownRequested,
    DeferredCmd(Box<crate::ssh_session::UiCmd>),
}

impl TransferOutcome {
    pub fn new(status: TransferStatus, trailing: Vec<u8>, notice: Option<String>) -> Self {
        Self {
            status,
            trailing,
            notice,
        }
    }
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

/// Returns how many trailing bytes at the end of `data` could be the start of a
/// ZModem hex header (`**\x18B00` / `*\x18B00` / `**\x18B01` / `*\x18B01`) split
/// across SSH packets. Normal terminal output returns `0` immediately.
pub fn trailing_zmodem_prefix_len(data: &[u8]) -> usize {
    const PATTERNS: [&[u8]; 4] = [b"**\x18B00", b"**\x18B01", ZRQINIT_HEX, ZRINIT_HEX];
    let max_hold = data.len().min(5);
    for len in (1..=max_hold).rev() {
        let suffix = &data[data.len() - len..];
        if PATTERNS
            .iter()
            .any(|pat| pat.len() > len && pat.starts_with(suffix))
        {
            return len;
        }
    }
    0
}

/// Splits an incoming SSH chunk with `pending` trailing prefix under strict
/// single-ownership semantics: every byte goes EITHER to terminal output OR to
/// ZModem, never both.
pub fn split_sniff_chunk(
    pending: &mut Vec<u8>,
    chunk: &[u8],
) -> (Vec<u8>, Option<(ZmodemTrigger, Vec<u8>)>) {
    let mut combined = Vec::with_capacity(pending.len() + chunk.len());
    combined.extend_from_slice(pending);
    combined.extend_from_slice(chunk);

    if let Some((trigger, start)) = detect_zmodem_trigger(&combined) {
        let to_term = combined[..start].to_vec();
        let to_zmodem = combined[start..].to_vec();
        pending.clear();
        return (to_term, Some((trigger, to_zmodem)));
    }

    let hold = trailing_zmodem_prefix_len(&combined);
    let emit_len = combined.len() - hold;
    let to_term = combined[..emit_len].to_vec();
    pending.clear();
    if hold > 0 {
        pending.extend_from_slice(&combined[emit_len..]);
    }
    (to_term, None)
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

/// Atomically creates a non-colliding file inside `dir` using `create_new(true)`
/// to eliminate TOCTOU races when concurrent sessions receive the same filename.
pub fn create_unique_file(
    dir: &Path,
    filename: &str,
    now: DateTime<Local>,
) -> io::Result<(File, PathBuf)> {
    let direct = dir.join(filename);
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&direct)
    {
        Ok(f) => return Ok((f, direct)),
        Err(err) if err.kind() == ErrorKind::AlreadyExists => {}
        Err(err) => return Err(err),
    }

    let (stem, ext) = split_stem_and_ext(filename);
    let stamp = now.format("%Y%m%d_%H%M%S");
    let first = dir.join(format!("{stem}_{stamp}{ext}"));
    match OpenOptions::new().write(true).create_new(true).open(&first) {
        Ok(f) => return Ok((f, first)),
        Err(err) if err.kind() == ErrorKind::AlreadyExists => {}
        Err(err) => return Err(err),
    }

    let mut suffix = 1u32;
    loop {
        let candidate = dir.join(format!("{stem}_{stamp}_{suffix}{ext}"));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(f) => return Ok((f, candidate)),
            Err(err) if err.kind() == ErrorKind::AlreadyExists => suffix += 1,
            Err(err) => return Err(err),
        }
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
    last_params: Option<&mut crate::ssh_session::ConnectParams>,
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
                &w.term,
                cmd_rx,
                last_params,
                initial_bytes,
                dir,
                override_name,
                &mut on_progress,
            )
            .await;
            if let Some(tx) = done_tx
                && tx
                    .send(matches!(&outcome.status, TransferStatus::Completed(_)))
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
                &w.term,
                cmd_rx,
                last_params,
                initial_bytes,
                &cfg,
                forced,
                &mut on_progress,
            )
            .await;
            if let Some(tx) = done_tx
                && tx
                    .send(matches!(&outcome.status, TransferStatus::Completed(_)))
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
        ZmodemTrigger, compute_short_sha256, create_unique_file, detect_zmodem_trigger,
        sanitize_filename, split_sniff_chunk, split_stem_and_ext, trailing_zmodem_prefix_len,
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

        // Trailing partial prefix detection for split SSH chunks
        assert_eq!(trailing_zmodem_prefix_len(b"normal prompt$ "), 0);
        assert_eq!(trailing_zmodem_prefix_len(b"hello *"), 1);
        assert_eq!(trailing_zmodem_prefix_len(b"hello **"), 2);
        assert_eq!(trailing_zmodem_prefix_len(b"hello **\x18B0"), 5);
        assert_eq!(trailing_zmodem_prefix_len(b"hello *\x18B"), 3);

        // Single-ownership split test: header split across two chunks never leaks to terminal
        let mut pending = Vec::new();
        let (out1, trig1) = split_sniff_chunk(&mut pending, b"rz\r**");
        assert_eq!(out1, b"rz\r");
        assert!(trig1.is_none());
        assert_eq!(pending, b"**");

        let (out2, trig2) = split_sniff_chunk(&mut pending, b"\x18B00000000000000\r\n");
        assert!(out2.is_empty());
        assert!(pending.is_empty());
        let (kind, payload) = trig2.expect("trigger on second chunk");
        assert_eq!(kind, ZmodemTrigger::ReceiveSz);
        assert_eq!(payload, b"**\x18B00000000000000\r\n");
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
        let (_, p1) = create_unique_file(&dir, "fw.tar.gz", dt).expect("atomic 1");
        assert_eq!(p1, dir.join("fw_20261214_215510.tar.gz"));
        let (_, p2) = create_unique_file(&dir, "fw.tar.gz", dt).expect("atomic 2");
        assert_eq!(p2, dir.join("fw_20261214_215510_1.tar.gz"));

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
