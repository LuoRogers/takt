use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use regex::Regex;
use tokio::sync::{Notify, watch};

const MAX_ECHO_BYTES: usize = 128 * 1024;

#[derive(Clone)]
pub struct CancelSignal {
    flag: Arc<AtomicBool>,
    tx: Arc<watch::Sender<bool>>,
    rx: watch::Receiver<bool>,
}

impl Default for CancelSignal {
    fn default() -> Self {
        Self::new()
    }
}

impl CancelSignal {
    pub fn new() -> Self {
        let (tx, rx) = watch::channel(false);
        Self {
            flag: Arc::new(AtomicBool::new(false)),
            tx: Arc::new(tx),
            rx,
        }
    }

    pub fn trigger(&self) {
        self.flag.store(true, Ordering::SeqCst);
        self.tx.send_modify(|v| *v = true);
    }

    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::Relaxed)
    }

    pub async fn cancelled(&self) {
        if self.is_cancelled() {
            return;
        }
        let mut rx = self.rx.clone();
        while !*rx.borrow_and_update() {
            if rx.changed().await.is_err() {
                break;
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EchoMatch {
    pub full: String,
    pub groups: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default)]
pub enum AnsiStripState {
    #[default]
    Normal,
    Esc,
    Csi,
    Osc,
    OscEsc,
}

struct EchoInner {
    text: String,
    base_offset: usize,
    cursor: usize,
    strip_state: AnsiStripState,
}

pub struct EchoBuffer {
    inner: Mutex<EchoInner>,
    notify: Notify,
}

impl Default for EchoBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl EchoBuffer {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(EchoInner {
                text: String::new(),
                base_offset: 0,
                cursor: 0,
                strip_state: AnsiStripState::Normal,
            }),
            notify: Notify::new(),
        }
    }

    pub fn push_bytes(&self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let mut state = inner.strip_state;
            let mut cleaned = String::with_capacity(bytes.len());
            strip_ansi_into(bytes, &mut state, &mut cleaned);
            inner.strip_state = state;
            inner.text.push_str(&cleaned);

            if inner.text.len() > MAX_ECHO_BYTES {
                let excess = inner.text.len() - MAX_ECHO_BYTES;
                let mut cut = excess;
                while cut < inner.text.len() && !inner.text.is_char_boundary(cut) {
                    cut += 1;
                }
                inner.text.drain(..cut);
                inner.base_offset = inner.base_offset.saturating_add(cut);
                if inner.cursor < inner.base_offset {
                    inner.cursor = inner.base_offset;
                }
            }
        }
        self.notify.notify_waiters();
    }

    pub fn mark(&self) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.cursor = inner.base_offset.saturating_add(inner.text.len());
    }

    pub async fn wait_for(
        &self,
        regex: &Regex,
        timeout: Duration,
        cancel: &CancelSignal,
    ) -> Result<Option<EchoMatch>, String> {
        let deadline = tokio::time::Instant::now() + timeout;

        loop {
            if cancel.is_cancelled() {
                return Err("aborted".to_string());
            }

            let notified = self.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();

            if let Some(matched) = self.try_match(regex) {
                return Ok(Some(matched));
            }

            let sleep = tokio::time::sleep_until(deadline);
            tokio::pin!(sleep);

            tokio::select! {
                () = cancel.cancelled() => return Err("aborted".to_string()),
                () = &mut sleep => return Ok(None),
                () = &mut notified => {}
            }
        }
    }

    fn try_match(&self, regex: &Regex) -> Option<EchoMatch> {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let start_in_buf = inner.cursor.saturating_sub(inner.base_offset);
        if start_in_buf >= inner.text.len() {
            return None;
        }
        let slice = &inner.text[start_in_buf..];
        let caps = regex.captures(slice)?;
        let m0 = caps.get(0)?;
        let full = m0.as_str().to_string();
        let groups = caps
            .iter()
            .skip(1)
            .map(|g| g.map_or_else(String::new, |m| m.as_str().to_string()))
            .collect();
        inner.cursor = inner.base_offset + start_in_buf + m0.end();
        Some(EchoMatch { full, groups })
    }
}

pub fn strip_ansi_into(bytes: &[u8], state: &mut AnsiStripState, out: &mut String) {
    let mut utf8_chunk: Vec<u8> = Vec::with_capacity(bytes.len());

    for &b in bytes {
        match *state {
            AnsiStripState::Normal => match b {
                0x1B => *state = AnsiStripState::Esc,
                b'\r' | 0x07 | 0x08 => {}
                0x00..=0x08 | 0x0B..=0x0C | 0x0E..=0x1A | 0x1C..=0x1F => {}
                _ => utf8_chunk.push(b),
            },
            AnsiStripState::Esc => match b {
                b'[' => *state = AnsiStripState::Csi,
                b']' => *state = AnsiStripState::Osc,
                b'(' | b')' | b'*' | b'+' => {}
                _ => *state = AnsiStripState::Normal,
            },
            AnsiStripState::Csi => {
                if (0x40..=0x7E).contains(&b) {
                    *state = AnsiStripState::Normal;
                }
            }
            AnsiStripState::Osc => match b {
                0x07 => *state = AnsiStripState::Normal,
                0x1B => *state = AnsiStripState::OscEsc,
                _ => {}
            },
            AnsiStripState::OscEsc => {
                *state = if b == b'\\' {
                    AnsiStripState::Normal
                } else {
                    AnsiStripState::Osc
                };
            }
        }
    }

    if !utf8_chunk.is_empty() {
        out.push_str(&String::from_utf8_lossy(&utf8_chunk));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use regex::Regex;

    use super::{AnsiStripState, CancelSignal, EchoBuffer, EchoMatch, strip_ansi_into};

    #[test]
    fn strips_csi_osc_and_split_escape_sequences() {
        let mut st = AnsiStripState::Normal;
        let mut out = String::new();
        strip_ansi_into(
            b"\x1b[32mroot@ecu\x1b[0m:~# \x1b]0;title\x07",
            &mut st,
            &mut out,
        );
        strip_ansi_into(b"hello \x1b[1;", &mut st, &mut out);
        strip_ansi_into(b"31mworld\x1b[0m\r\n", &mut st, &mut out);
        assert_eq!(out, "root@ecu:~# hello world\n");
    }

    #[tokio::test]
    async fn mark_skips_old_output_and_matches_across_packets() {
        let buf = Arc::new(EchoBuffer::new());
        let cancel = CancelSignal::new();

        buf.push_bytes(b"old inet 192.168.10.1/24\r\n");
        buf.mark();

        let writer = Arc::clone(&buf);
        tokio::spawn(async move {
            writer.push_bytes(b"2: eth0 inet 192.168.");
            tokio::task::yield_now().await;
            writer.push_bytes(b"10.25/24 brd 192.168.10.255\r\n");
        });

        let re = Regex::new(r"inet (\d+\.\d+\.\d+\.\d+)/\d+").expect("valid regex");
        let matched = buf
            .wait_for(&re, Duration::from_secs(2), &cancel)
            .await
            .expect("not cancelled");
        assert_eq!(
            matched,
            Some(EchoMatch {
                full: "inet 192.168.10.25/24".to_string(),
                groups: vec!["192.168.10.25".to_string()],
            })
        );
    }

    #[tokio::test]
    async fn wait_for_returns_none_on_timeout() {
        let buf = EchoBuffer::new();
        let cancel = CancelSignal::new();
        let re = Regex::new("never-appears").expect("valid regex");
        let res = buf
            .wait_for(&re, Duration::from_millis(30), &cancel)
            .await
            .expect("not cancelled");
        assert_eq!(res, None);
    }
}
