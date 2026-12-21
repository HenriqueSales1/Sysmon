use super::{
    filesystem::{self, DirInfo},
    orphan_names, walk, Scan,
};
use serde::Serialize;
use std::{
    fs, io,
    path::{Path, PathBuf},
};
use tauri::{AppHandle, State};
use windows_sys::Win32::UI::Shell::{FOLDERID_LocalAppData, FOLDERID_RoamingAppData};

const MIN_IDLE_DAYS: u64 = 180;
const MAX_ENTRIES: u64 = 20_000;

#[derive(Clone)]
struct Candidate {
    path: PathBuf,
    info: DirInfo,
    reason: String,
}

fn roots() -> io::Result<Vec<PathBuf>> {
    let mut paths = vec![
        crate::sysutil::known_folder(&FOLDERID_LocalAppData)?,
        crate::sysutil::known_folder(&FOLDERID_RoamingAppData)?,
    ];
    paths.sort();
    paths.dedup();
    Ok(paths)
}

fn candidate(path: &Path, installed: &[String]) -> Option<Candidate> {
    let name = path.file_name()?.to_str()?;
    if orphan_names::is_protected_orphan_name(name)
        || filesystem::matches_installed(&filesystem::norm(name), installed)
    {
        return None;
    }
    let info = filesystem::dir_info(path, MAX_ENTRIES);
    if info.truncated {
        return None;
    }
    let reason = if info.files == 0 {
        "Pasta sem arquivos".to_owned()
    } else {
        let days = info.newest?.elapsed().ok()?.as_secs() / 86_400;
        if days < MIN_IDLE_DAYS {
            return None;
        }
        format!("Sem correspondência no registro; última alteração há {days} dias")
    };
    Some(Candidate {
        path: path.to_owned(),
        info,
        reason,
    })
}

fn find(roots: &[PathBuf], installed: &[String]) -> io::Result<Vec<Candidate>> {
    let mut candidates = Vec::new();
    for root in roots {
        let _guard = walk::lock_directory_path(root)?;
        for entry in fs::read_dir(root)? {
            let path = entry?.path();
            if walk::is_plain_dir(&path) {
                if let Some(item) = candidate(&path, installed) {
                    candidates.push(item);
                }
            }
        }
    }
    candidates.sort_by(|a, b| b.info.bytes.cmp(&a.info.bytes).then(a.path.cmp(&b.path)));
    Ok(candidates)
}

fn discover() -> Result<Vec<Candidate>, String> {
    let root = roots()
        .map_err(|e| format!("Não foi possível identificar as pastas de aplicativos: {e}"))?;
    let installed = orphan_names::installed_names()
        .map_err(|e| format!("Não foi possível consultar os aplicativos registrados: {e}"))?;
    find(&root, &installed).map_err(|e| format!("Análise de possíveis órfãos indisponível: {e}"))
}

fn move_one(
    item: &Candidate,
    roots: &[PathBuf],
    installed: &[String],
    move_to_bin: impl FnOnce(&Path) -> bool,
) -> MoveResult {
    let moved = item
        .path
        .parent()
        .filter(|p| roots.iter().any(|r| r == *p))
        .and_then(|parent| walk::lock_directory_path(parent).ok())
        .is_some_and(|_guard| {
            walk::is_plain_dir(&item.path)
                && candidate(&item.path, installed).is_some_and(|current| current.info == item.info)
                && move_to_bin(&item.path)
                && fs::symlink_metadata(&item.path)
                    .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
        });
    MoveResult {
        path: item.path.clone(),
        moved,
        note: if moved {
            "Movida para a Lixeira."
        } else {
            "Movimentação sem confirmação. A pasta pode ter mudado ou estar em uso."
        },
    }
}

#[derive(Clone, Serialize)]
struct MoveResult {
    path: PathBuf,
    moved: bool,
    note: &'static str,
}

#[derive(Default)]
pub(super) struct Review {
    revision: u64,
    scanned: bool,
    running: bool,
    candidates: Vec<Candidate>,
    report: Vec<MoveResult>,
    error: Option<String>,
}

#[derive(Serialize)]
pub struct View {
    revision: u64,
    scanned: bool,
    running: bool,
    busy: bool,
    rows: Vec<Row>,
    report: Vec<MoveResult>,
    error: Option<String>,
}

#[derive(Serialize)]
struct Row {
    id: usize,
    path: PathBuf,
    bytes: u64,
    reason: String,
}

impl Review {
    fn targets(&self, revision: u64, ids: &[usize]) -> Result<Vec<Candidate>, &'static str> {
        if revision != self.revision || ids.is_empty() || !self.scanned || self.error.is_some() {
            return Err("Revise a lista de possíveis órfãos novamente.");
        }
        let mut unique = std::collections::HashSet::new();
        ids.iter()
            .map(|&id| {
                self.candidates
                    .get(id)
                    .filter(|_| unique.insert(id))
                    .cloned()
                    .ok_or("Seleção inválida ou desatualizada.")
            })
            .collect()
    }
}

#[tauri::command]
pub fn cleanup_orphan_snapshot(scan: State<'_, Scan>) -> View {
    let state = scan.lock();
    let o = &state.orphans;
    View {
        revision: o.revision,
        scanned: o.scanned,
        running: o.running,
        busy: state.view.running,
        rows: o
            .candidates
            .iter()
            .enumerate()
            .map(|(id, c)| Row {
                id,
                path: c.path.clone(),
                bytes: c.info.bytes,
                reason: c.reason.clone(),
            })
            .collect(),
        report: o.report.clone(),
        error: o.error.clone(),
    }
}

fn ready(state: &super::Session) -> Result<(), &'static str> {
    if state.exiting || state.view.running {
        Err("Aguarde a conclusão da operação atual.")
    } else {
        Ok(())
    }
}

fn launch(app: AppHandle, scan: Scan, targets: Vec<Candidate>) {
    tauri::async_runtime::spawn(async move {
        let result = tauri::async_runtime::spawn_blocking(move || {
            let report = if targets.is_empty() {
                vec![]
            } else {
                match (roots(), orphan_names::installed_names()) {
                    (Ok(roots), Ok(installed)) => targets
                        .iter()
                        .map(|item| {
                            move_one(
                                item,
                                &roots,
                                &installed,
                                crate::sysutil::move_to_recycle_bin,
                            )
                        })
                        .collect(),
                    _ => targets
                        .into_iter()
                        .map(|item| MoveResult {
                            path: item.path,
                            moved: false,
                            note:
                                "Não foi possível revalidar as pastas e os aplicativos instalados.",
                        })
                        .collect(),
                }
            };
            (discover(), report)
        })
        .await;
        let exiting = {
            let mut state = scan.lock();
            let o = &mut state.orphans;
            o.running = false;
            o.scanned = true;
            match result {
                Ok((found, report)) => {
                    o.report = report;
                    match found {
                        Ok(items) => o.candidates = items,
                        Err(e) => o.error = Some(e),
                    }
                }
                Err(_) => o.error = Some("Operação interrompida. Faça uma nova análise.".into()),
            }
            state.view.running = false;
            state.view.cleaning = false;
            state.view.current = None;
            state.exiting
        };
        if exiting {
            crate::packages::quit(&app);
        }
    });
}

#[tauri::command]
pub fn cleanup_orphan_scan(app: AppHandle, scan: State<'_, Scan>) -> Result<(), &'static str> {
    let mut state = scan.lock();
    ready(&state)?;
    state.orphans = Review {
        revision: state.orphans.revision + 1,
        running: true,
        ..Default::default()
    };
    state.view.running = true;
    state.view.current = Some("possíveis órfãos");
    drop(state);
    launch(app, scan.inner().clone(), vec![]);
    Ok(())
}

#[tauri::command]
pub fn cleanup_orphan_move(
    app: AppHandle,
    scan: State<'_, Scan>,
    revision: u64,
    ids: Vec<usize>,
) -> Result<(), &'static str> {
    let mut state = scan.lock();
    ready(&state)?;
    let targets = state.orphans.targets(revision, &ids)?;
    state.orphans = Review {
        revision: revision + 1,
        running: true,
        ..Default::default()
    };
    // Moving a folder can change the recycle-bin estimate and invalidate the system inventory.
    state.access = None;
    state.plans.clear();
    state.view = super::Snapshot {
        revision: state.view.revision + 1,
        running: true,
        cleaning: true,
        current: Some("pastas para a Lixeira"),
        ..Default::default()
    };
    drop(state);
    launch(app, scan.inner().clone(), targets);
    Ok(())
}

#[cfg(test)]
mod tests;
