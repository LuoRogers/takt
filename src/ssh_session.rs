use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use alacritty_terminal::term::{Config as TermConfig, Term};
use alacritty_terminal::vte::ansi;
use eframe::egui;
use russh::ChannelMsg;
use tokio::sync::{mpsc, watch};

use crate::config::TransferConfig;
use crate::ssh_transport::{
    ActiveConnection, ConnectOutcome, ReconnectWait, RepaintThrottle, WorkerCtx, arm_reconnect,
    close_connection, connect_interruptible, on_unexpected_drop, process_incoming_bytes,
    publish_disconnected, publish_error, publish_snapshot, resize_term, sniff_and_feed,
};
pub use crate::ssh_transport::{SharedTerm, TermEventProxy, TermSize, lock_term};
use crate::zmodem_bridge::{
    TransferOutcome, TransferProgress, run_zmodem_receive, run_zmodem_send,
};
use crate::zmodem_util::ZmodemTrigger;

const DEFAULT_SCROLLBACK_LINES: usize = 10_000;

#[derive(Debug, Clone)]
pub struct ConnectParams {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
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
    #[allow(dead_code)]
    SendZmodemFile(PathBuf),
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
    pub transfer: Option<TransferProgress>,
    pub transfer_notice: Option<(u64, String)>,
}

pub struct SshSessionHandle {
    cmd_tx: mpsc::UnboundedSender<UiCmd>,
    snapshot_rx: watch::Receiver<SessionSnapshot>,
    term: SharedTerm,
}

impl SshSessionHandle {
    pub fn spawn(
        runtime: &tokio::runtime::Handle,
        ctx: egui::Context,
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

        let worker_term = Arc::clone(&term);
        runtime.spawn(session_worker(
            cmd_rx,
            snapshot_tx,
            worker_term,
            ctx,
            transfer_cfg,
        ));

        Self {
            cmd_tx,
            snapshot_rx,
            term,
        }
    }

    pub fn term(&self) -> &SharedTerm {
        &self.term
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
    ctx: egui::Context,
    transfer_cfg: TransferConfig,
) {
    let mut w = WorkerCtx {
        snapshot_tx,
        throttle: RepaintThrottle::new(ctx),
        term,
        parser: ansi::Processor::new(),
        transfer_cfg,
        forced_send_file: None,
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
                                active = None;
                                on_unexpected_drop(&mut w, last_params.as_ref(), format!("SSH write error: {err}"), &mut reconnect_wait);
                            }
                        }
                        UiCmd::Resize { cols, rows } => {
                            resize_term(&w.term, cols, rows, last_params.as_mut());
                            if let Err(err) = conn.channel.window_change(u32::from(cols), u32::from(rows), 0, 0).await {
                                publish_error(&mut w, format!("SSH resize error: {err}"), last_params.as_ref());
                            }
                        }
                        UiCmd::UpdateTransferConfig(cfg) => w.transfer_cfg = cfg,
                        UiCmd::SendZmodemFile(path) => w.forced_send_file = Some(path),
                        UiCmd::CancelTransfer => {}
                        UiCmd::Disconnect => {
                            if let Some(old) = active.take() {
                                close_connection(old).await;
                            }
                            reconnect_wait = None;
                            publish_disconnected(&mut w, last_params.as_ref());
                        }
                        UiCmd::Connect(params) => {
                            if let Some(old) = active.take() {
                                close_connection(old).await;
                            }
                            reconnect_wait = None;
                            pending_connect = Some((params, None));
                        }
                        UiCmd::ReconnectNow => {
                            if let Some(old) = active.take() {
                                close_connection(old).await;
                            }
                            if let Some(params) = last_params.clone() {
                                pending_connect = Some((params, None));
                            }
                        }
                        UiCmd::Shutdown => break,
                    }
                }
                msg = conn.channel.wait() => {
                    match msg {
                        Some(ChannelMsg::Data { data }) | Some(ChannelMsg::ExtendedData { data, .. }) => {
                            if let Some((trigger, init_bytes)) = sniff_and_feed(&mut w, &mut sniff_tail, data.as_ref()) {
                                let outcome = dispatch_zmodem(&mut w, conn, &mut cmd_rx, trigger, &init_bytes).await;
                                sniff_tail.clear();
                                match outcome {
                                    TransferOutcome::Completed(msg) => set_notice_and_publish(&mut w, conn, msg),
                                    TransferOutcome::Canceled => set_notice_and_publish(&mut w, conn, "Transfer canceled".to_string()),
                                    TransferOutcome::Failed(err) => set_notice_and_publish(&mut w, conn, err),
                                    TransferOutcome::ConnectionClosed => {
                                        active = None;
                                        on_unexpected_drop(&mut w, last_params.as_ref(), "connection closed".to_string(), &mut reconnect_wait);
                                    }
                                    TransferOutcome::DisconnectRequested => {
                                        if let Some(old) = active.take() {
                                            close_connection(old).await;
                                        }
                                        reconnect_wait = None;
                                        publish_disconnected(&mut w, last_params.as_ref());
                                    }
                                    TransferOutcome::ShutdownRequested => break,
                                }
                            }
                        }
                        Some(ChannelMsg::Eof | ChannelMsg::Close) | None => {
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
                            reconnect_wait = None;
                            publish_disconnected(&mut w, last_params.as_ref());
                        }
                        UiCmd::Connect(params) => {
                            reconnect_wait = None;
                            pending_connect = Some((params, None));
                        }
                        UiCmd::Resize { cols, rows } => resize_term(&w.term, cols, rows, last_params.as_mut()),
                        UiCmd::UpdateTransferConfig(cfg) => w.transfer_cfg = cfg,
                        UiCmd::SendZmodemFile(path) => w.forced_send_file = Some(path),
                        UiCmd::SendBytes(_) | UiCmd::CancelTransfer => {}
                        UiCmd::Shutdown => break,
                    }
                }
            }
        } else {
            let Some(cmd) = cmd_rx.recv().await else {
                break;
            };
            match cmd {
                UiCmd::Connect(params) => pending_connect = Some((params, None)),
                UiCmd::ReconnectNow => {
                    if let Some(params) = last_params.clone() {
                        pending_connect = Some((params, None));
                    }
                }
                UiCmd::Resize { cols, rows } => {
                    resize_term(&w.term, cols, rows, last_params.as_mut())
                }
                UiCmd::UpdateTransferConfig(cfg) => w.transfer_cfg = cfg,
                UiCmd::SendZmodemFile(path) => w.forced_send_file = Some(path),
                UiCmd::Disconnect => publish_disconnected(&mut w, last_params.as_ref()),
                UiCmd::SendBytes(_) | UiCmd::CancelTransfer => {}
                UiCmd::Shutdown => break,
            }
        }
    }

    if let Some(old) = active {
        close_connection(old).await;
    }
}

async fn dispatch_zmodem(
    w: &mut WorkerCtx,
    conn: &mut ActiveConnection,
    cmd_rx: &mut mpsc::UnboundedReceiver<UiCmd>,
    trigger: ZmodemTrigger,
    initial_bytes: &[u8],
) -> TransferOutcome {
    let target = Some(conn.target.clone());
    let username = Some(conn.username.clone());
    let tx = w.snapshot_tx.clone();
    let notice = w.last_notice.clone();
    let throttle_ctx = w.throttle.ctx().clone();

    let mut on_progress = move |progress: TransferProgress| {
        if tx
            .send(SessionSnapshot {
                state: SessionState::Connected,
                target: target.clone(),
                username: username.clone(),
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
            run_zmodem_receive(conn, cmd_rx, initial_bytes, dir, &mut on_progress).await
        }
        ZmodemTrigger::SendRz => {
            let forced = w.forced_send_file.take();
            let cfg = w.transfer_cfg.clone();
            run_zmodem_send(conn, cmd_rx, initial_bytes, &cfg, forced, &mut on_progress).await
        }
    }
}

fn set_notice_and_publish(w: &mut WorkerCtx, conn: &ActiveConnection, msg: String) {
    w.notice_seq = w.notice_seq.saturating_add(1);
    w.last_notice = Some((w.notice_seq, msg));
    publish_snapshot(
        w,
        SessionSnapshot {
            state: SessionState::Connected,
            target: Some(conn.target.clone()),
            username: Some(conn.username.clone()),
            transfer: None,
            transfer_notice: w.last_notice.clone(),
        },
    );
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
            transfer: None,
            transfer_notice: w.last_notice.clone(),
        },
    ) {
        return ConnectOutcome::Shutdown;
    }

    let outcome = connect_interruptible(cmd_rx, &w.term, params).await;
    if let ConnectOutcome::Connected(conn) = outcome {
        let banner = if reconnect_attempt.is_some() {
            format!("\r\n[takt] Reconnected {target}\r\n")
        } else {
            format!("\r\n[takt] Connected {target}\r\n")
        };
        process_incoming_bytes(&w.term, &mut w.parser, banner.as_bytes());
        publish_snapshot(
            w,
            SessionSnapshot {
                state: SessionState::Connected,
                target: Some(conn.target.clone()),
                username: Some(conn.username.clone()),
                transfer: None,
                transfer_notice: w.last_notice.clone(),
            },
        );
        return ConnectOutcome::Connected(conn);
    }
    outcome
}
