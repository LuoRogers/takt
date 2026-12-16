use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::term::Term;
use alacritty_terminal::vte::ansi;
use eframe::egui;
use russh::client;
use russh::{Channel, ChannelMsg};
use tokio::sync::{mpsc, oneshot, watch};

use super::session::{ConnectParams, SessionSnapshot, SessionState, UiCmd};
use crate::config::TransferConfig;
use crate::echo_buffer::{CancelSignal, EchoBuffer};
use crate::zmodem::util::{ZmodemTrigger, split_sniff_chunk};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecResult {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: Option<u32>,
    pub timed_out: bool,
}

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

    pub fn send_zmodem_files(
        &self,
        paths: Vec<PathBuf>,
        done: oneshot::Sender<bool>,
    ) -> Result<(), String> {
        self.cmd_tx
            .send(UiCmd::SendZmodemFiles {
                paths,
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

    pub async fn exec_command(
        &self,
        cmd: String,
        stdin: Option<Vec<u8>>,
        timeout: Duration,
        cancel: CancelSignal,
    ) -> Result<ExecResult, String> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.cmd_tx
            .send(UiCmd::ExecCommand {
                cmd,
                stdin,
                timeout,
                cancel: cancel.clone(),
                reply: reply_tx,
            })
            .map_err(|err| format!("session worker unavailable: {err}"))?;
        tokio::select! {
            () = cancel.cancelled() => Err("aborted".to_string()),
            res = reply_rx => res.map_err(|_| "SSH session closed during exec".to_string())?,
        }
    }
}

pub(crate) struct WorkerCtx {
    pub snapshot_tx: watch::Sender<SessionSnapshot>,
    pub throttle: RepaintThrottle,
    pub term: SharedTerm,
    pub term_generation: Arc<AtomicU64>,
    pub echo: Arc<EchoBuffer>,
    pub parser: ansi::Processor,
    pub transfer_cfg: TransferConfig,
    pub forced_send_files: Option<(Vec<std::path::PathBuf>, Option<oneshot::Sender<bool>>)>,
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
    pending: &mut Vec<u8>,
    chunk: &[u8],
) -> Option<(ZmodemTrigger, Vec<u8>)> {
    let (to_term, trigger) = split_sniff_chunk(pending, chunk);
    if !to_term.is_empty() {
        process_incoming_bytes(
            &w.term,
            &w.term_generation,
            &w.echo,
            &mut w.parser,
            &to_term,
        );
        w.throttle.notify();
    }
    trigger
}

pub(crate) fn process_incoming_bytes(
    term: &SharedTerm,
    term_generation: &AtomicU64,
    echo: &EchoBuffer,
    parser: &mut ansi::Processor,
    bytes: &[u8],
) {
    echo.push_bytes(bytes);
    let mut guard = lock_term(term);
    parser.advance(&mut *guard, bytes);
    term_generation.fetch_add(1, Ordering::Release);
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

static REPAINT_INTERVAL_MS: AtomicU64 = AtomicU64::new(16);

pub fn set_repaint_interval_ms(ms: u64) {
    REPAINT_INTERVAL_MS.store(ms.clamp(16, 100), Ordering::Relaxed);
}

fn current_repaint_interval() -> Duration {
    Duration::from_millis(REPAINT_INTERVAL_MS.load(Ordering::Relaxed))
}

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
    scheduled: bool,
}

impl RepaintThrottle {
    pub fn new(ctx: egui::Context) -> Self {
        Self {
            ctx,
            last_repaint: None,
            scheduled: false,
        }
    }

    pub fn notify(&mut self) {
        let now = Instant::now();
        let min_interval = current_repaint_interval();
        match self.last_repaint {
            Some(last) if now.duration_since(last) < min_interval => {
                if !self.scheduled {
                    self.scheduled = true;
                    self.ctx
                        .request_repaint_after(min_interval - now.duration_since(last));
                }
            }
            _ => {
                self.last_repaint = Some(now);
                self.scheduled = false;
                self.ctx.request_repaint();
            }
        }
    }

    pub fn force(&mut self) {
        self.last_repaint = Some(Instant::now());
        self.scheduled = false;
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
    w: &mut WorkerCtx,
    params: &ConnectParams,
) -> ConnectOutcome {
    let connect_fut = tokio::time::timeout(Duration::from_secs(10), open_ssh_connection(params));
    tokio::pin!(connect_fut);

    loop {
        tokio::select! {
            res = &mut connect_fut => {
                return match res {
                    Ok(Ok(conn)) => ConnectOutcome::Connected(conn),
                    Ok(Err(err)) => ConnectOutcome::Failed(err),
                    Err(_) => ConnectOutcome::Failed(format!(
                        "connect {}:{} timed out (10s)",
                        params.host, params.port
                    )),
                };
            }
            cmd = cmd_rx.recv() => {
                match cmd {
                    Some(UiCmd::Disconnect) => return ConnectOutcome::UserDisconnected,
                    Some(UiCmd::Connect(new_params)) => return ConnectOutcome::Replace(new_params),
                    Some(UiCmd::Resize { cols, rows }) => resize_term(&w.term, cols, rows, None),
                    Some(UiCmd::UpdateTransferConfig(cfg)) => w.transfer_cfg = cfg,
                    Some(UiCmd::SendZmodemFiles { paths, done }) => {
                        w.forced_send_files = Some((paths, done));
                    }
                    Some(UiCmd::ExpectZmodemReceive { save_name, done }) => {
                        w.pending_receive = Some((save_name, done));
                    }
                    Some(UiCmd::ExecCommand { reply, .. }) => {
                        reply_exec_error(reply, "SSH session is connecting");
                    }
                    Some(UiCmd::CancelTransfer) => clear_pending_zmodem(w),
                    Some(UiCmd::Shutdown) | None => return ConnectOutcome::Shutdown,
                    Some(UiCmd::ReconnectNow | UiCmd::SendBytes(_)) => {}
                }
            }
        }
    }
}

pub(crate) fn clear_pending_zmodem(w: &mut WorkerCtx) {
    if let Some((_, Some(tx))) = w.forced_send_files.take()
        && tx.send(false).is_err()
    {
        eprintln!("cleared forced_send_files waiter already dropped");
    }
    if let Some((_, tx)) = w.pending_receive.take()
        && tx.send(false).is_err()
    {
        eprintln!("cleared pending_receive waiter already dropped");
    }
}

async fn open_ssh_connection(params: &ConnectParams) -> Result<ActiveConnection, String> {
    let config = Arc::new(client::Config {
        inactivity_timeout: Some(Duration::from_secs(3600)),
        keepalive_interval: Some(Duration::from_secs(15)),
        keepalive_max: 3,
        ..client::Config::default()
    });

    let mut handle = client::connect(
        config,
        (params.host.as_str(), params.port),
        AcceptAllHandler,
    )
    .await
    .map_err(|err| format!("connect {}:{} failed: {err}", params.host, params.port))?;

    let mut authenticated = false;
    let mut key_error: Option<String> = None;
    let key_path = params.identity_file.trim();
    if !key_path.is_empty() {
        match russh::keys::load_secret_key(key_path, None) {
            Ok(key) => match handle.best_supported_rsa_hash().await {
                Ok(hash_alg) => {
                    let pk =
                        russh::keys::PrivateKeyWithHashAlg::new(Arc::new(key), hash_alg.flatten());
                    match handle.authenticate_publickey(&params.username, pk).await {
                        Ok(res) => authenticated = res.success(),
                        Err(err) => key_error = Some(format!("publickey auth error: {err}")),
                    }
                }
                Err(err) => key_error = Some(format!("negotiate key hash failed: {err}")),
            },
            Err(err) => key_error = Some(format!("load SSH key {key_path} failed: {err}")),
        }
    }

    if !authenticated {
        match handle
            .authenticate_password(&params.username, &params.password)
            .await
        {
            Ok(auth_res) => authenticated = auth_res.success(),
            Err(err) => {
                return Err(match key_error {
                    Some(ke) => format!("{ke}; password auth error: {err}"),
                    None => format!("auth error: {err}"),
                });
            }
        }
    }

    if !authenticated {
        return Err(match key_error {
            Some(ke) => format!("{ke}; password rejected for {}", params.username),
            None => format!("authentication rejected for {}", params.username),
        });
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
    let close_fut = async {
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
    };
    if tokio::time::timeout(Duration::from_secs(2), close_fut)
        .await
        .is_err()
    {
        eprintln!("SSH close_connection timed out after 2s");
    }
}

pub(crate) fn reply_exec_error(reply: oneshot::Sender<Result<ExecResult, String>>, reason: &str) {
    if reply.send(Err(reason.to_string())).is_err() {
        eprintln!("exec reply receiver dropped: {reason}");
    }
}

pub(crate) async fn spawn_exec_command(
    handle: &client::Handle<AcceptAllHandler>,
    cmd: String,
    stdin: Option<Vec<u8>>,
    timeout: Duration,
    cancel: CancelSignal,
    reply: oneshot::Sender<Result<ExecResult, String>>,
) {
    let deadline = tokio::time::Instant::now() + timeout;
    let open_res = tokio::select! {
        () = cancel.cancelled() => {
            reply_exec_error(reply, "aborted");
            return;
        }
        () = tokio::time::sleep_until(deadline) => {
            if reply.send(Ok(ExecResult {
                stdout: String::new(),
                stderr: String::new(),
                exit_code: None,
                timed_out: true,
            })).is_err() {
                eprintln!("exec reply receiver dropped on open timeout");
            }
            return;
        }
        res = handle.channel_open_session() => res,
    };

    let channel = match open_res {
        Ok(ch) => ch,
        Err(err) => {
            reply_exec_error(reply, &format!("open SSH exec channel failed: {err}"));
            return;
        }
    };

    tokio::spawn(async move {
        let outcome = run_exec_channel(channel, &cmd, stdin.as_deref(), deadline, &cancel).await;
        if reply.send(outcome).is_err() {
            eprintln!("exec reply receiver dropped before completion");
        }
    });
}

async fn run_exec_channel(
    mut channel: Channel<client::Msg>,
    cmd: &str,
    stdin: Option<&[u8]>,
    deadline: tokio::time::Instant,
    cancel: &CancelSignal,
) -> Result<ExecResult, String> {
    let exec_res = tokio::select! {
        () = cancel.cancelled() => {
            close_exec_channel(&channel).await;
            return Err("aborted".to_string());
        }
        () = tokio::time::sleep_until(deadline) => {
            close_exec_channel(&channel).await;
            return Ok(ExecResult {
                stdout: String::new(),
                stderr: String::new(),
                exit_code: None,
                timed_out: true,
            });
        }
        res = channel.exec(true, cmd.as_bytes()) => res,
    };
    if let Err(err) = exec_res {
        close_exec_channel(&channel).await;
        return Err(format!("SSH exec request failed: {err}"));
    }

    if let Some(input) = stdin
        && !input.is_empty()
    {
        let write_res = tokio::select! {
            () = cancel.cancelled() => {
                close_exec_channel(&channel).await;
                return Err("aborted".to_string());
            }
            () = tokio::time::sleep_until(deadline) => {
                close_exec_channel(&channel).await;
                return Ok(ExecResult {
                    stdout: String::new(),
                    stderr: String::new(),
                    exit_code: None,
                    timed_out: true,
                });
            }
            res = channel.data(input) => res,
        };
        if let Err(err) = write_res {
            close_exec_channel(&channel).await;
            return Err(format!("SSH exec stdin write failed: {err}"));
        }
    }

    let eof_res = tokio::select! {
        () = cancel.cancelled() => {
            close_exec_channel(&channel).await;
            return Err("aborted".to_string());
        }
        () = tokio::time::sleep_until(deadline) => {
            close_exec_channel(&channel).await;
            return Ok(ExecResult {
                stdout: String::new(),
                stderr: String::new(),
                exit_code: None,
                timed_out: true,
            });
        }
        res = channel.eof() => res,
    };
    if let Err(err) = eof_res {
        close_exec_channel(&channel).await;
        return Err(format!("SSH exec stdin eof failed: {err}"));
    }

    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut exit_code: Option<u32> = None;

    loop {
        tokio::select! {
            () = cancel.cancelled() => {
                close_exec_channel(&channel).await;
                return Err("aborted".to_string());
            }
            () = tokio::time::sleep_until(deadline) => {
                close_exec_channel(&channel).await;
                return Ok(ExecResult {
                    stdout: String::from_utf8_lossy(&stdout).into_owned(),
                    stderr: String::from_utf8_lossy(&stderr).into_owned(),
                    exit_code,
                    timed_out: true,
                });
            }
            msg = channel.wait() => {
                match msg {
                    Some(ChannelMsg::Data { data }) => {
                        stdout.extend_from_slice(data.as_ref());
                    }
                    Some(ChannelMsg::ExtendedData { data, ext }) => {
                        if ext == 1 {
                            stderr.extend_from_slice(data.as_ref());
                        }
                    }
                    Some(ChannelMsg::ExitStatus { exit_status }) => {
                        exit_code = Some(exit_status);
                    }
                    Some(ChannelMsg::Failure) => {
                        close_exec_channel(&channel).await;
                        return Err("remote SSH server rejected exec request".to_string());
                    }
                    Some(ChannelMsg::Close) | None => break,
                    Some(_) => {}
                }
            }
        }
    }

    Ok(ExecResult {
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
        exit_code,
        timed_out: false,
    })
}

async fn close_exec_channel(channel: &Channel<client::Msg>) {
    match tokio::time::timeout(Duration::from_secs(1), channel.close()).await {
        Ok(Ok(())) => {}
        Ok(Err(err)) => eprintln!("SSH exec channel close error: {err}"),
        Err(_) => eprintln!("SSH exec channel close timed out"),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU64, Ordering};

    use alacritty_terminal::term::{Config as TermConfig, Term};
    use alacritty_terminal::vte::ansi;
    use tokio::sync::mpsc;

    use super::{EchoBuffer, TermEventProxy, TermSize, process_incoming_bytes};

    #[test]
    fn incoming_bytes_advance_term_generation() {
        let (cmd_tx, _cmd_rx) = mpsc::unbounded_channel();
        let term = std::sync::Arc::new(Mutex::new(Term::new(
            TermConfig::default(),
            &TermSize { cols: 20, rows: 3 },
            TermEventProxy { cmd_tx },
        )));
        let echo = std::sync::Arc::new(EchoBuffer::new());
        let mut parser: ansi::Processor = ansi::Processor::new();
        let generation = AtomicU64::new(0);

        echo.mark();
        process_incoming_bytes(&term, &generation, &echo, &mut parser, b"hello");
        assert_eq!(generation.load(Ordering::Acquire), 1);
        process_incoming_bytes(&term, &generation, &echo, &mut parser, b" world");
        assert_eq!(generation.load(Ordering::Acquire), 2);
        assert_eq!(echo.read_since_mark(), "hello world");
    }
}
