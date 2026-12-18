use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use alacritty_terminal::term::{Config as TermConfig, Term};
use alacritty_terminal::vte::ansi;
use russh::ChannelMsg;
use tokio::sync::{mpsc, oneshot, watch};

use super::transport::{
    ActiveConnection, ConnectOutcome, ReconnectWait, RepaintThrottle, WorkerCtx, arm_reconnect,
    clear_pending_zmodem, close_connection, connect_interruptible, on_unexpected_drop,
    process_incoming_bytes, publish_disconnected, publish_error, publish_snapshot,
    reply_exec_error, resize_term, sniff_and_feed, spawn_exec_command,
};
pub use super::transport::{
    ExecResult, RepaintSignal, SessionBridge, SharedTerm, TermEventProxy, TermSize, lock_term,
};
use crate::config::TransferConfig;
use crate::echo_buffer::{CancelSignal, EchoBuffer};
use crate::zmodem::bridge::{TransferOutcome, TransferProgress};
use crate::zmodem::util::TransferStatus;
use crate::zmodem::util::dispatch_zmodem;

const DEFAULT_SCROLLBACK_LINES: usize = 10_000;

#[derive(Debug, Clone)]
pub struct ConnectParams {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    pub identity_file: String,
    pub cols: u16,
    pub rows: u16,
    pub auto_reconnect: bool,
    pub reconnect_interval_secs: u64,
}

#[derive(Debug)]
pub enum UiCmd {
    Connect(ConnectParams),
    ReconnectNow,
    Disconnect,
    SendBytes(Vec<u8>),
    Resize {
        cols: u16,
        rows: u16,
    },
    UpdateTransferConfig(TransferConfig),
    SendZmodemFiles {
        paths: Vec<PathBuf>,
        done: Option<oneshot::Sender<bool>>,
    },
    ExpectZmodemReceive {
        save_name: Option<String>,
        done: oneshot::Sender<bool>,
    },
    ExecCommand {
        cmd: String,
        stdin: Option<Vec<u8>>,
        timeout: Duration,
        cancel: CancelSignal,
        reply: oneshot::Sender<Result<ExecResult, String>>,
    },
    CancelTransfer,
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum SessionState {
    #[default]
    Disconnected,
    Connecting,
    Connected,
    Reconnecting {
        attempt: u32,
        reason: String,
    },
    Error(String),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct SessionSnapshot {
    pub state: SessionState,
    pub target: Option<String>,
    pub username: Option<String>,
    pub connected_epoch: u64,
    pub transfer: Option<TransferProgress>,
    pub transfer_notice: Option<(u64, String)>,
}

pub struct SshSessionHandle {
    cmd_tx: mpsc::UnboundedSender<UiCmd>,
    snapshot_rx: watch::Receiver<SessionSnapshot>,
    term: SharedTerm,
    term_generation: Arc<AtomicU64>,
    echo: Arc<EchoBuffer>,
}

impl SshSessionHandle {
    pub fn spawn(
        runtime: &tokio::runtime::Handle,
        repaint: RepaintSignal,
        cols: u16,
        rows: u16,
        transfer_cfg: TransferConfig,
    ) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (snapshot_tx, snapshot_rx) = watch::channel(SessionSnapshot::default());

        let term_config = TermConfig {
            scrolling_history: DEFAULT_SCROLLBACK_LINES,
            ..TermConfig::default()
        };
        let size = TermSize {
            cols: usize::from(cols.max(2)),
            rows: usize::from(rows.max(2)),
        };
        let proxy = TermEventProxy {
            cmd_tx: cmd_tx.clone(),
        };
        let term = Arc::new(Mutex::new(Term::new(term_config, &size, proxy)));
        let echo = Arc::new(EchoBuffer::new());

        let worker_term = Arc::clone(&term);
        let term_generation = Arc::new(AtomicU64::new(0));
        let worker_generation = Arc::clone(&term_generation);
        let worker_echo = Arc::clone(&echo);
        runtime.spawn(session_worker(
            cmd_rx,
            snapshot_tx,
            worker_term,
            worker_generation,
            worker_echo,
            repaint,
            transfer_cfg,
        ));

        Self {
            cmd_tx,
            snapshot_rx,
            term,
            term_generation,
            echo,
        }
    }

    pub fn bridge(&self) -> SessionBridge {
        SessionBridge {
            cmd_tx: self.cmd_tx.clone(),
            snapshot_rx: self.snapshot_rx.clone(),
            echo: Arc::clone(&self.echo),
        }
    }

    pub fn term(&self) -> &SharedTerm {
        &self.term
    }

    /// Monotonic revision of the terminal grid. It advances on received bytes
    /// and local grid mutations (clear/resize requests), so cached views can
    /// drop stale data.
    pub fn term_generation(&self) -> u64 {
        self.term_generation.load(Ordering::Acquire)
    }

    pub(crate) fn bump_term_generation(&self) {
        self.term_generation.fetch_add(1, Ordering::Release);
    }

    pub fn is_logging(&self) -> bool {
        self.echo.is_logging()
    }

    pub fn toggle_logging(&self, host_hint: Option<&str>) -> Result<Option<PathBuf>, String> {
        if self.echo.is_logging() {
            self.echo.set_log_file(None)?;
            return Ok(None);
        }
        let host_part: String = host_hint
            .unwrap_or("session")
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let ts = chrono::Local::now().format("%Y%m%d_%H%M%S");
        let path = PathBuf::from("workspace")
            .join("logs")
            .join(format!("{host_part}_{ts}.log"));
        self.echo.set_log_file(Some(path.clone()))?;
        Ok(Some(path))
    }

    pub fn snapshot(&self) -> SessionSnapshot {
        self.snapshot_rx.borrow().clone()
    }

    pub fn connect(&self, params: ConnectParams) -> Result<(), String> {
        self.send_cmd(UiCmd::Connect(params))
    }

    pub fn reconnect_now(&self) -> Result<(), String> {
        self.send_cmd(UiCmd::ReconnectNow)
    }

    pub fn disconnect(&self) -> Result<(), String> {
        self.send_cmd(UiCmd::Disconnect)
    }

    pub fn send_bytes(&self, data: Vec<u8>) -> Result<(), String> {
        self.send_cmd(UiCmd::SendBytes(data))
    }

    pub fn resize(&self, cols: u16, rows: u16) -> Result<(), String> {
        self.send_cmd(UiCmd::Resize { cols, rows })
    }

    pub fn update_transfer_config(&self, cfg: TransferConfig) -> Result<(), String> {
        self.send_cmd(UiCmd::UpdateTransferConfig(cfg))
    }

    pub fn queue_zmodem_files(&self, paths: Vec<PathBuf>) -> Result<(), String> {
        self.send_cmd(UiCmd::SendZmodemFiles { paths, done: None })
    }

    pub fn cancel_transfer(&self) -> Result<(), String> {
        self.send_cmd(UiCmd::CancelTransfer)
    }

    pub fn shutdown(&self) {
        if !self.cmd_tx.is_closed()
            && let Err(err) = self.cmd_tx.send(UiCmd::Shutdown)
        {
            eprintln!("session shutdown signal failed: {err}");
        }
    }

    fn send_cmd(&self, cmd: UiCmd) -> Result<(), String> {
        self.cmd_tx
            .send(cmd)
            .map_err(|err| format!("session worker unavailable: {err}"))
    }
}

impl Drop for SshSessionHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

async fn session_worker(
    mut cmd_rx: mpsc::UnboundedReceiver<UiCmd>,
    snapshot_tx: watch::Sender<SessionSnapshot>,
    term: SharedTerm,
    term_generation: Arc<AtomicU64>,
    echo: Arc<EchoBuffer>,
    repaint: RepaintSignal,
    transfer_cfg: TransferConfig,
) {
    let mut w = WorkerCtx {
        snapshot_tx,
        throttle: RepaintThrottle::new(repaint),
        term,
        term_generation,
        echo,
        parser: ansi::Processor::new(),
        transfer_cfg,
        forced_send_files: None,
        pending_receive: None,
        connected_epoch: 0,
        notice_seq: 0,
        last_notice: None,
    };
    let mut active: Option<ActiveConnection> = None;
    let mut last_params: Option<ConnectParams> = None;
    let mut reconnect_wait: Option<ReconnectWait> = None;
    let mut pending_connect: Option<(ConnectParams, Option<u32>)> = None;
    let mut sniff_tail: Vec<u8> = Vec::with_capacity(16);

    loop {
        if let Some((params, attempt)) = pending_connect.take() {
            last_params = Some(params.clone());
            sniff_tail.clear();
            match attempt_connect(&mut w, &mut cmd_rx, &params, attempt).await {
                ConnectOutcome::Connected(conn) => {
                    active = Some(conn);
                    reconnect_wait = None;
                }
                ConnectOutcome::Failed(err) => {
                    if let Some(prev) = attempt
                        && params.auto_reconnect
                    {
                        arm_reconnect(
                            &mut w,
                            &params,
                            prev.saturating_add(1),
                            err,
                            &mut reconnect_wait,
                        );
                    } else {
                        publish_error(&mut w, err, Some(&params));
                    }
                }
                ConnectOutcome::UserDisconnected => {
                    reconnect_wait = None;
                    publish_disconnected(&mut w, last_params.as_ref());
                }
                ConnectOutcome::Replace(new_params) => pending_connect = Some((new_params, None)),
                ConnectOutcome::Shutdown => break,
            }
            continue;
        }

        if let Some(conn) = active.as_mut() {
            tokio::select! {
                cmd = cmd_rx.recv() => {
                    let Some(cmd) = cmd else { break; };
                    match cmd {
                        UiCmd::SendBytes(data) => {
                            if let Err(err) = conn.channel.data(data.as_slice()).await {
                                flush_sniff_tail(&mut w, &mut sniff_tail);
                                active = None;
                                on_unexpected_drop(&mut w, last_params.as_ref(), format!("SSH write error: {err}"), &mut reconnect_wait);
                            }
                        }
                        UiCmd::Resize { cols, rows } => {
                            resize_term(&w.term, cols, rows, last_params.as_mut());
                            if let Err(err) = conn.channel.window_change(u32::from(cols), u32::from(rows), 0, 0).await {
                                flush_sniff_tail(&mut w, &mut sniff_tail);
                                active = None;
                                on_unexpected_drop(&mut w, last_params.as_ref(), format!("SSH resize error: {err}"), &mut reconnect_wait);
                            }
                        }
                        UiCmd::UpdateTransferConfig(cfg) => w.transfer_cfg = cfg,
                        UiCmd::SendZmodemFiles { paths, done } => {
                            w.forced_send_files = Some((paths, done));
                        }
                        UiCmd::ExpectZmodemReceive { save_name, done } => {
                            w.pending_receive = Some((save_name, done));
                        }
                        UiCmd::ExecCommand {
                            cmd,
                            stdin,
                            timeout,
                            cancel,
                            reply,
                        } => {
                            spawn_exec_command(&conn.handle, cmd, stdin, timeout, cancel, reply)
                                .await;
                        }
                        UiCmd::CancelTransfer => clear_pending_zmodem(&mut w),
                        UiCmd::Disconnect => {
                            flush_sniff_tail(&mut w, &mut sniff_tail);
                            clear_pending_zmodem(&mut w);
                            if let Some(old) = active.take() {
                                close_connection(old).await;
                            }
                            reconnect_wait = None;
                            publish_disconnected(&mut w, last_params.as_ref());
                        }
                        UiCmd::Connect(params) => {
                            flush_sniff_tail(&mut w, &mut sniff_tail);
                            clear_pending_zmodem(&mut w);
                            if let Some(old) = active.take() {
                                close_connection(old).await;
                            }
                            reconnect_wait = None;
                            pending_connect = Some((params, None));
                        }
                        UiCmd::ReconnectNow => {
                            flush_sniff_tail(&mut w, &mut sniff_tail);
                            if let Some(old) = active.take() {
                                close_connection(old).await;
                            }
                            if let Some(params) = last_params.clone() {
                                pending_connect = Some((params, None));
                            }
                        }
                        UiCmd::Shutdown => {
                            flush_sniff_tail(&mut w, &mut sniff_tail);
                            break;
                        }
                    }
                }
                () = wait_sniff_flush(!sniff_tail.is_empty()) => {
                    flush_sniff_tail(&mut w, &mut sniff_tail);
                }
                msg = conn.channel.wait() => {
                    match msg {
                        Some(ChannelMsg::Data { data }) | Some(ChannelMsg::ExtendedData { data, .. }) => {
                            if let Some((trigger, init_bytes)) = sniff_and_feed(&mut w, &mut sniff_tail, data.as_ref()) {
                                let outcome = dispatch_zmodem(&mut w, conn, &mut cmd_rx, last_params.as_mut(), trigger, &init_bytes).await;
                                sniff_tail.clear();
                                let TransferOutcome {
                                    status,
                                    trailing,
                                    notice,
                                } = outcome;
                                if !trailing.is_empty() {
                                    process_incoming_bytes(
                                        &w.term,
                                        &w.term_generation,
                                        &w.echo,
                                        &mut w.parser,
                                        &trailing,
                                    );
                                }
                                match status {
                                    TransferStatus::Completed(msg)
                                    | TransferStatus::Canceled(msg)
                                    | TransferStatus::Failed(msg) => {
                                        set_notice_and_publish(
                                            &mut w,
                                            conn,
                                            combine_transfer_notice(msg, notice),
                                        );
                                    }
                                    TransferStatus::ConnectionClosed => {
                                        let reason = combine_transfer_notice(
                                            "connection closed".to_string(),
                                            notice,
                                        );
                                        record_transfer_notice(&mut w, reason.clone());
                                        active = None;
                                        on_unexpected_drop(&mut w, last_params.as_ref(), reason, &mut reconnect_wait);
                                    }
                                    TransferStatus::DisconnectRequested => {
                                        if let Some(msg) = notice {
                                            record_transfer_notice(&mut w, msg);
                                        }
                                        if let Some(old) = active.take() {
                                            close_connection(old).await;
                                        }
                                        reconnect_wait = None;
                                        publish_disconnected(&mut w, last_params.as_ref());
                                    }
                                    TransferStatus::ShutdownRequested => break,
                                    TransferStatus::DeferredCmd(cmd) => match *cmd {
                                        UiCmd::Connect(params) => {
                                            if let Some(msg) = notice {
                                                record_transfer_notice(&mut w, msg);
                                            }
                                            if let Some(old) = active.take() {
                                                close_connection(old).await;
                                            }
                                            clear_pending_zmodem(&mut w);
                                            reconnect_wait = None;
                                            last_params = Some(params.clone());
                                            pending_connect = Some((params, None));
                                        }
                                        UiCmd::ReconnectNow => {
                                            if let Some(msg) = notice {
                                                record_transfer_notice(&mut w, msg);
                                            }
                                            if let Some(old) = active.take() {
                                                close_connection(old).await;
                                            }
                                            clear_pending_zmodem(&mut w);
                                            reconnect_wait = None;
                                            if let Some(params) = last_params.clone() {
                                                pending_connect = Some((params, None));
                                            }
                                        }
                                        UiCmd::UpdateTransferConfig(cfg) => {
                                            w.transfer_cfg = cfg;
                                            set_notice_and_publish(
                                                &mut w,
                                                conn,
                                                combine_transfer_notice(
                                                    "Transfer canceled".to_string(),
                                                    notice,
                                                ),
                                            );
                                        }
                                        _ => {}
                                    },
                                }
                            }
                        }
                        Some(ChannelMsg::Eof | ChannelMsg::Close) | None => {
                            flush_sniff_tail(&mut w, &mut sniff_tail);
                            active = None;
                            on_unexpected_drop(&mut w, last_params.as_ref(), "connection closed".to_string(), &mut reconnect_wait);
                        }
                        Some(_) => {}
                    }
                }
            }
        } else if let Some(wait) = reconnect_wait.as_ref() {
            let sleep = tokio::time::sleep_until(wait.deadline);
            let attempt = wait.attempt;
            tokio::pin!(sleep);
            tokio::select! {
                () = &mut sleep => {
                    reconnect_wait = None;
                    if let Some(params) = last_params.clone() {
                        pending_connect = Some((params, Some(attempt)));
                    }
                }
                cmd = cmd_rx.recv() => {
                    let Some(cmd) = cmd else { break; };
                    match cmd {
                        UiCmd::ReconnectNow => {
                            reconnect_wait = None;
                            if let Some(params) = last_params.clone() {
                                pending_connect = Some((params, None));
                            }
                        }
                        UiCmd::Disconnect => {
                            clear_pending_zmodem(&mut w);
                            reconnect_wait = None;
                            publish_disconnected(&mut w, last_params.as_ref());
                        }
                        UiCmd::Connect(params) => {
                            clear_pending_zmodem(&mut w);
                            reconnect_wait = None;
                            pending_connect = Some((params, None));
                        }
                        UiCmd::Resize { cols, rows } => resize_term(&w.term, cols, rows, last_params.as_mut()),
                        UiCmd::UpdateTransferConfig(cfg) => w.transfer_cfg = cfg,
                        UiCmd::SendZmodemFiles { paths, done } => {
                            w.forced_send_files = Some((paths, done));
                        }
                        UiCmd::ExpectZmodemReceive { save_name, done } => {
                            w.pending_receive = Some((save_name, done));
                        }
                        UiCmd::ExecCommand { reply, .. } => {
                            reply_exec_error(reply, "SSH session is reconnecting");
                        }
                        UiCmd::SendBytes(_) => {}
                        UiCmd::CancelTransfer => clear_pending_zmodem(&mut w),
                        UiCmd::Shutdown => break,
                    }
                }
            }
        } else {
            let Some(cmd) = cmd_rx.recv().await else {
                break;
            };
            match cmd {
                UiCmd::Connect(params) => {
                    clear_pending_zmodem(&mut w);
                    pending_connect = Some((params, None));
                }
                UiCmd::ReconnectNow => {
                    if let Some(params) = last_params.clone() {
                        pending_connect = Some((params, None));
                    }
                }
                UiCmd::Resize { cols, rows } => {
                    resize_term(&w.term, cols, rows, last_params.as_mut())
                }
                UiCmd::UpdateTransferConfig(cfg) => w.transfer_cfg = cfg,
                UiCmd::SendZmodemFiles { paths, done } => {
                    w.forced_send_files = Some((paths, done));
                }
                UiCmd::ExpectZmodemReceive { save_name, done } => {
                    w.pending_receive = Some((save_name, done));
                }
                UiCmd::ExecCommand { reply, .. } => {
                    reply_exec_error(reply, "SSH session is not connected");
                }
                UiCmd::Disconnect => {
                    clear_pending_zmodem(&mut w);
                    publish_disconnected(&mut w, last_params.as_ref());
                }
                UiCmd::SendBytes(_) => {}
                UiCmd::CancelTransfer => clear_pending_zmodem(&mut w),
                UiCmd::Shutdown => break,
            }
        }
    }

    if let Some(old) = active {
        close_connection(old).await;
    }
}

fn set_notice_and_publish(w: &mut WorkerCtx, conn: &ActiveConnection, msg: String) {
    record_transfer_notice(w, msg);
    publish_snapshot(
        w,
        SessionSnapshot {
            state: SessionState::Connected,
            target: Some(conn.target.clone()),
            username: Some(conn.username.clone()),
            connected_epoch: w.connected_epoch,
            transfer: None,
            transfer_notice: w.last_notice.clone(),
        },
    );
}

fn record_transfer_notice(w: &mut WorkerCtx, msg: String) {
    w.notice_seq = w.notice_seq.saturating_add(1);
    w.last_notice = Some((w.notice_seq, msg));
}

fn combine_transfer_notice(msg: String, notice: Option<String>) -> String {
    match notice {
        Some(notice) => format!("{msg} ({notice})"),
        None => msg,
    }
}

async fn attempt_connect(
    w: &mut WorkerCtx,
    cmd_rx: &mut mpsc::UnboundedReceiver<UiCmd>,
    params: &ConnectParams,
    reconnect_attempt: Option<u32>,
) -> ConnectOutcome {
    let target = format!("{}:{}", params.host, params.port);
    resize_term(&w.term, params.cols, params.rows, None);

    let state = match reconnect_attempt {
        Some(attempt) => SessionState::Reconnecting {
            attempt,
            reason: "reconnecting".to_string(),
        },
        None => SessionState::Connecting,
    };
    if !publish_snapshot(
        w,
        SessionSnapshot {
            state,
            target: Some(target.clone()),
            username: Some(params.username.clone()),
            connected_epoch: w.connected_epoch,
            transfer: None,
            transfer_notice: w.last_notice.clone(),
        },
    ) {
        return ConnectOutcome::Shutdown;
    }

    let outcome = connect_interruptible(cmd_rx, w, params).await;
    if let ConnectOutcome::Connected(conn) = outcome {
        w.connected_epoch = w.connected_epoch.saturating_add(1);
        let banner = if reconnect_attempt.is_some() {
            format!("\r\n[takt] Reconnected {target}\r\n")
        } else {
            format!("\r\n[takt] Connected {target}\r\n")
        };
        process_incoming_bytes(
            &w.term,
            &w.term_generation,
            &w.echo,
            &mut w.parser,
            banner.as_bytes(),
        );
        publish_snapshot(
            w,
            SessionSnapshot {
                state: SessionState::Connected,
                target: Some(conn.target.clone()),
                username: Some(conn.username.clone()),
                connected_epoch: w.connected_epoch,
                transfer: None,
                transfer_notice: w.last_notice.clone(),
            },
        );
        return ConnectOutcome::Connected(conn);
    }
    outcome
}

async fn wait_sniff_flush(has_pending: bool) {
    if has_pending {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    } else {
        std::future::pending::<()>().await;
    }
}

fn flush_sniff_tail(w: &mut WorkerCtx, sniff_tail: &mut Vec<u8>) {
    if !sniff_tail.is_empty() {
        process_incoming_bytes(
            &w.term,
            &w.term_generation,
            &w.echo,
            &mut w.parser,
            sniff_tail,
        );
        sniff_tail.clear();
        w.throttle.notify();
    }
}
