use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

pub use crate::releases::{ResultKind, RELEASES_URL};
use eframe::egui;

#[derive(Default)]
pub enum ReleaseCheck {
    #[default]
    Idle,
    Checking(Receiver<ResultKind>),
    Finished(ResultKind),
}

impl ReleaseCheck {
    pub fn start(&mut self, ctx: &egui::Context) {
        let (send, receive) = mpsc::channel();
        let ctx = ctx.clone();
        *self = Self::Checking(receive);
        thread::spawn(move || {
            let _ = send.send(crate::releases::fetch(env!("CARGO_PKG_VERSION")));
            ctx.request_repaint();
        });
    }

    pub fn poll(&mut self) {
        if let Self::Checking(receive) = self {
            match receive.try_recv() {
                Ok(result) => *self = Self::Finished(result),
                Err(TryRecvError::Disconnected) => *self = Self::Finished(ResultKind::Error),
                Err(TryRecvError::Empty) => {}
            }
        }
    }
}
