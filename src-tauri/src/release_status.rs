use crate::{
    releases::{self, ResultKind, RELEASES_URL},
    sysutil,
};
use serde::Serialize;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, State};

#[derive(Clone, Default)]
pub struct Releases(Arc<Mutex<Status>>);

#[derive(Default)]
enum Status {
    #[default]
    Idle,
    Checking,
    Finished(ResultKind),
}

#[derive(Serialize)]
pub struct Snapshot {
    version: String,
    status: &'static str,
    available: Option<String>,
}

impl Releases {
    pub fn start(&self, version: String) {
        let mut status = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if matches!(*status, Status::Checking) {
            return;
        }
        *status = Status::Checking;
        drop(status);
        let state = self.clone();
        std::thread::spawn(move || {
            let result = releases::fetch(&version);
            *state.0.lock().unwrap_or_else(|e| e.into_inner()) = Status::Finished(result);
        });
    }
}

#[tauri::command]
pub fn release_check(app: AppHandle, state: State<'_, Releases>) {
    state.start(app.package_info().version.to_string());
}

#[tauri::command]
pub fn release_snapshot(app: AppHandle, state: State<'_, Releases>) -> Snapshot {
    let status = state.0.lock().unwrap_or_else(|e| e.into_inner());
    let (status, available) = match &*status {
        Status::Idle => ("idle", None),
        Status::Checking => ("checking", None),
        Status::Finished(ResultKind::Current) => ("current", None),
        Status::Finished(ResultKind::Available(tag)) => ("available", Some(tag.clone())),
        Status::Finished(ResultKind::Unpublished) => ("unpublished", None),
        Status::Finished(ResultKind::Error) => ("error", None),
    };
    Snapshot {
        version: app.package_info().version.to_string(),
        status,
        available,
    }
}

#[tauri::command]
pub fn release_open(state: State<'_, Releases>) -> Result<(), &'static str> {
    if !matches!(
        *state.0.lock().unwrap_or_else(|e| e.into_inner()),
        Status::Finished(ResultKind::Available(_))
    ) {
        return Err("Verifique se existe uma nova versão.");
    }
    sysutil::open_url(RELEASES_URL)
        .then_some(())
        .ok_or("Não foi possível abrir o GitHub.")
}
