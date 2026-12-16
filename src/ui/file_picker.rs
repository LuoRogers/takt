//! Non-blocking native file pickers shared by settings, command and
//! connection forms. Native dialogs run on a worker thread and report back
//! through a channel, avoiding synchronization with sleeps.

use std::path::PathBuf;
use std::sync::mpsc;

use eframe::egui;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickResult {
    Picked(Vec<PathBuf>),
    Cancelled,
}

#[derive(Default)]
pub struct FilePicker {
    rx: Option<mpsc::Receiver<Option<Vec<PathBuf>>>>,
}

impl FilePicker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_pending(&self) -> bool {
        self.rx.is_some()
    }

    pub fn pick_file(&mut self, ctx: &egui::Context) -> bool {
        self.spawn(ctx, |dialog| dialog.pick_file().map(|path| vec![path]))
    }

    pub fn pick_files(&mut self, ctx: &egui::Context) -> bool {
        self.spawn(ctx, |dialog| dialog.pick_files())
    }

    pub fn pick_folder(&mut self, ctx: &egui::Context) -> bool {
        self.spawn(ctx, |dialog| dialog.pick_folder().map(|path| vec![path]))
    }

    pub fn pick_lua_script(&mut self, ctx: &egui::Context) -> bool {
        self.spawn(ctx, |dialog| {
            dialog
                .add_filter("Lua 脚本", &["lua"])
                .pick_file()
                .map(|path| vec![path])
        })
    }

    pub fn poll(&mut self) -> Option<PickResult> {
        let rx = self.rx.as_ref()?;
        match rx.try_recv() {
            Ok(Some(paths)) => {
                self.rx = None;
                Some(PickResult::Picked(paths))
            }
            Ok(None) | Err(mpsc::TryRecvError::Disconnected) => {
                self.rx = None;
                Some(PickResult::Cancelled)
            }
            Err(mpsc::TryRecvError::Empty) => None,
        }
    }

    fn spawn(
        &mut self,
        ctx: &egui::Context,
        choose: impl FnOnce(rfd::FileDialog) -> Option<Vec<PathBuf>> + Send + 'static,
    ) -> bool {
        if self.rx.is_some() {
            return false;
        }
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let picked = choose(rfd::FileDialog::new());
            if tx.send(picked).is_ok() {
                ctx.request_repaint();
            }
        });
        true
    }
}
