use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::term::Term;
use alacritty_terminal::vte::ansi;
use eframe::egui;
use russh::Channel;
use russh::client;
use tokio::sync::{mpsc, oneshot, watch};

use crate::config::TransferConfig;
use crate::echo_buffer::EchoBuffer;
use crate::ssh_session::{ConnectParams, SessionSnapshot, SessionState, UiCmd};
use crate::zmodem_util::{ZmodemTrigger, detect_zmodem_trigger};

#[derive(Clone)]
pub struct SessionBridge {
    pub(crate) cmd_tx: mpsc::UnboundedSender<UiCmd>,
    pub(crate) snapshot_rx: watch::Receiver<SessionSnapshot>,
    pub(crate) echo: Arc<EchoBuffer>,
}

impl SessionBridge {
    pub fn echo(&self) -> Arc<EchoBuffer> {
        Arc::clone(&self.echo)
    }

    pub fn snapshot(&self) -> SessionSnapshot {
        self.snapshot_rx.borrow().clone()
    }

    pub fn subscribe_snapshot(&self) -> watch::Receiver<SessionSnapshot> {
        self.snapshot_rx.clone()
    }

    pub fn send_bytes(&self, data: Vec<u8>) -> Result<(), String> {
        self.cmd_tx
            .send(UiCmd::SendBytes(data))
            .map_err(|err| format!("session worker unavailable: {err}"))
    }

    pub fn send_zmodem_file(
        &self,
        path: PathBuf,
        done: oneshot::Sender<bool>,
    ) -> Result<(), String> {
        self.cmd_tx
            .send(UiCmd::SendZmodemFile {
                path,
                done: Some(done),
            })
            .map_err(|err| format!("session worker unavailable: {err}"))
    }

    pub fn expect_zmodem_receive(
        &self,
        save_name: Option<String>,
        done: oneshot::Sender<bool>,
    ) -> Result<(), String> {
        self.cmd_tx
            .send(UiCmd::ExpectZmodemReceive { save_name, done })
            .map_err(|err| format!("session worker unavailable: {err}"))
    }

    pub fn cancel_transfer(&self) -> Result<(), String> {
        self.cmd_tx
            .send(UiCmd::CancelTransfer)
            .map_err(|err| format!("session worker unavailable: {err}"))
    }
}

const SNIFF_TAIL_MAX: usize = 16;

pub(crate) struct WorkerCtx {
    pub snapshot_tx: watch::Sender<SessionSnapshot>,
    pub throttle: RepaintThrottle,
    pub term: SharedTerm,
    pub echo: Arc<EchoBuffer>,
    pub parser: ansi::Processor,
    pub transfer_cfg: TransferConfig,
    pub forced_send_file: Option<(std::path::PathBuf, Option<oneshot::Sender<bool>>)>,
    pub pending_receive: Option<(Option<String>, oneshot::Sender<bool>)>,
    pub connected_epoch: u64,
    pub notice_seq: u64,
    pub last_notice: Option<(u64, String)>,
}

pub(crate) struct ReconnectWait {
    pub attempt: u32,
    pub deadline: tokio::time::Instant,
}

pub(crate) fn sniff_and_feed(
    w: &mut WorkerCtx,
    tail: &mut Vec<u8>,
    chunk: &[u8],
) -> Option<(ZmodemTrigger, Vec<u8>)> {
    let mut combined = Vec::with_capacity(tail.len() + chunk.len());
    combined.extend_from_slice(tail);
    combined.extend_from_slice(chunk);

    if let Some((trigger, start)) = detect_zmodem_trigger(&combined) {
        if start > tail.len() {
            let prefix_len = start - tail.len();
            process_incoming_bytes(&w.term, &w.echo, &mut w.parser, &chunk[..prefix_len]);
            w.throttle.notify();
        }
        return Some((trigger, combined[start..].to_vec()));
    }

    process_incoming_bytes(&w.term, &w.echo, &mut w.parser, chunk);
    w.throttle.notify();

    let keep_from = combined.len().saturating_sub(SNIFF_TAIL_MAX);
    tail.clear();
    tail.extend_from_slice(&combined[keep_from..]);
    None
}

pub(crate) fn process_incoming_bytes(
    term: &SharedTerm,
    echo: &EchoBuffer,
    parser: &mut ansi::Processor,
    bytes: &[u8],
) {
    echo.push_bytes(bytes);
    let mut guard = lock_term(term);
    parser.advance(&mut *guard, bytes);
}

pub(crate) fn publish_snapshot(w: &mut WorkerCtx, snapshot: SessionSnapshot) -> bool {
    if w.snapshot_tx.send(snapshot).is_err() {
        return false;
    }
    w.throttle.force();
    true
}

pub(crate) fn publish_disconnected(w: &mut WorkerCtx, params: Option<&ConnectParams>) {
    publish_snapshot(
        w,
        SessionSnapshot {
            state: SessionState::Disconnected,
            target: params.map(|p| format!("{}:{}", p.host, p.port)),
            username: params.map(|p| p.username.clone()),
            connected_epoch: w.connected_epoch,
            transfer: None,
            transfer_notice: w.last_notice.clone(),
        },
    );
}

pub(crate) fn publish_error(w: &mut WorkerCtx, msg: String, params: Option<&ConnectParams>) {
    publish_snapshot(
        w,
        SessionSnapshot {
            state: SessionState::Error(msg),
            target: params.map(|p| format!("{}:{}", p.host, p.port)),
            username: params.map(|p| p.username.clone()),
            connected_epoch: w.connected_epoch,
            transfer: None,
            transfer_notice: w.last_notice.clone(),
        },
    );
}

pub(crate) fn on_unexpected_drop(
    w: &mut WorkerCtx,
    last_params: Option<&ConnectParams>,
    reason: String,
    reconnect_wait: &mut Option<ReconnectWait>,
) {
    if let Some(params) = last_params
        && params.auto_reconnect
    {
        arm_reconnect(w, params, 1, reason, reconnect_wait);
        return;
    }
    publish_disconnected(w, last_params);
}

pub(crate) fn arm_reconnect(
    w: &mut WorkerCtx,
    params: &ConnectParams,
    attempt: u32,
    reason: String,
    reconnect_wait: &mut Option<ReconnectWait>,
) {
    let delay = Duration::from_secs(params.reconnect_interval_secs.max(1));
    *reconnect_wait = Some(ReconnectWait {
        attempt,
        deadline: tokio::time::Instant::now() + delay,
    });
    publish_snapshot(
        w,
        SessionSnapshot {
            state: SessionState::Reconnecting { attempt, reason },
            target: Some(format!("{}:{}", params.host, params.port)),
            username: Some(params.username.clone()),
            connected_epoch: w.connected_epoch,
            transfer: None,
            transfer_notice: w.last_notice.clone(),
        },
    );
}

const MIN_REPAINT_INTERVAL: Duration = Duration::from_millis(16);

#[derive(Clone)]
pub struct TermEventProxy {
    pub(crate) cmd_tx: mpsc::UnboundedSender<UiCmd>,
}

impl EventListener for TermEventProxy {
    fn send_event(&self, event: Event) {
        if let Event::PtyWrite(text) = event
            && !self.cmd_tx.is_closed()
            && let Err(err) = self.cmd_tx.send(UiCmd::SendBytes(text.into_bytes()))
        {
            eprintln!("failed to forward PtyWrite to SSH session: {err}");
        }
    }
}

pub type SharedTerm = Arc<Mutex<Term<TermEventProxy>>>;

pub fn lock_term(term: &SharedTerm) -> MutexGuard<'_, Term<TermEventProxy>> {
    term.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[derive(Debug, Clone, Copy)]
pub struct TermSize {
    pub cols: usize,
    pub rows: usize,
}

impl Dimensions for TermSize {
    fn total_lines(&self) -> usize {
        self.rows
    }

    fn screen_lines(&self) -> usize {
        self.rows
    }

    fn columns(&self) -> usize {
        self.cols
    }
}

pub(crate) fn resize_term(
    term: &SharedTerm,
    cols: u16,
    rows: u16,
    last_params: Option<&mut ConnectParams>,
) {
    if let Some(params) = last_params {
        params.cols = cols;
        params.rows = rows;
    }
    let size = TermSize {
        cols: usize::from(cols.max(2)),
        rows: usize::from(rows.max(2)),
    };
    let mut guard = lock_term(term);
    guard.resize(size);
}

pub(crate) struct RepaintThrottle {
    ctx: egui::Context,
    last_repaint: Option<Instant>,
}

impl RepaintThrottle {
    pub fn new(ctx: egui::Context) -> Self {
        Self {
            ctx,
            last_repaint: None,
        }
    }

    pub fn notify(&mut self) {
        let now = Instant::now();
        match self.last_repaint {
            Some(last) if now.duration_since(last) < MIN_REPAINT_INTERVAL => {
                self.ctx
                    .request_repaint_after(MIN_REPAINT_INTERVAL - now.duration_since(last));
            }
            _ => {
                self.last_repaint = Some(now);
                self.ctx.request_repaint();
            }
        }
    }

    pub fn force(&mut self) {
        self.last_repaint = Some(Instant::now());
        self.ctx.request_repaint();
    }

    pub fn ctx(&self) -> &egui::Context {
        &self.ctx
    }
}

pub(crate) struct AcceptAllHandler;

impl client::Handler for AcceptAllHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        _server_public_key: &russh::keys::PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        Ok(true)
    }
}

pub(crate) struct ActiveConnection {
    pub handle: client::Handle<AcceptAllHandler>,
    pub channel: Channel<client::Msg>,
    pub target: String,
    pub username: String,
}

pub(crate) enum ConnectOutcome {
    Connected(ActiveConnection),
    Failed(String),
    UserDisconnected,
    Replace(ConnectParams),
    Shutdown,
}

pub(crate) async fn connect_interruptible(
    cmd_rx: &mut mpsc::UnboundedReceiver<UiCmd>,
    term: &SharedTerm,
    params: &ConnectParams,
) -> ConnectOutcome {
    let connect_fut = open_ssh_connection(params);
    tokio::pin!(connect_fut);

    loop {
        tokio::select! {
            res = &mut connect_fut => {
                return match res {
                    Ok(conn) => ConnectOutcome::Connected(conn),
                    Err(err) => ConnectOutcome::Failed(err),
                };
            }
            cmd = cmd_rx.recv() => {
                match cmd {
                    Some(UiCmd::Disconnect) => return ConnectOutcome::UserDisconnected,
                    Some(UiCmd::Connect(new_params)) => return ConnectOutcome::Replace(new_params),
                    Some(UiCmd::Resize { cols, rows }) => resize_term(term, cols, rows, None),
                    Some(UiCmd::Shutdown) | None => return ConnectOutcome::Shutdown,
                    Some(
                        UiCmd::ReconnectNow
                        | UiCmd::SendBytes(_)
                        | UiCmd::UpdateTransferConfig(_)
                        | UiCmd::SendZmodemFile { .. }
                        | UiCmd::ExpectZmodemReceive { .. }
                        | UiCmd::CancelTransfer,
                    ) => {}
                }
            }
        }
    }
}

async fn open_ssh_connection(params: &ConnectParams) -> Result<ActiveConnection, String> {
    let config = Arc::new(client::Config {
        inactivity_timeout: Some(Duration::from_secs(3600)),
        keepalive_interval: Some(Duration::from_secs(15)),
        ..client::Config::default()
    });

    let mut handle = client::connect(
        config,
        (params.host.as_str(), params.port),
        AcceptAllHandler,
    )
    .await
    .map_err(|err| format!("connect {}:{} failed: {err}", params.host, params.port))?;

    let auth_res = handle
        .authenticate_password(&params.username, &params.password)
        .await
        .map_err(|err| format!("auth error: {err}"))?;

    if !auth_res.success() {
        return Err(format!("authentication rejected for {}", params.username));
    }

    let channel = handle
        .channel_open_session()
        .await
        .map_err(|err| format!("open session failed: {err}"))?;

    channel
        .request_pty(
            true,
            "xterm-256color",
            u32::from(params.cols.max(2)),
            u32::from(params.rows.max(2)),
            0,
            0,
            &[],
        )
        .await
        .map_err(|err| format!("request PTY failed: {err}"))?;

    channel
        .request_shell(true)
        .await
        .map_err(|err| format!("request shell failed: {err}"))?;

    Ok(ActiveConnection {
        handle,
        channel,
        target: format!("{}:{}", params.host, params.port),
        username: params.username.clone(),
    })
}

pub(crate) async fn close_connection(conn: ActiveConnection) {
    if let Err(err) = conn.channel.eof().await {
        eprintln!("SSH channel eof error: {err}");
    }
    if let Err(err) = conn
        .handle
        .disconnect(russh::Disconnect::ByApplication, "closed by user", "en")
        .await
    {
        eprintln!("SSH disconnect error: {err}");
    }
}
