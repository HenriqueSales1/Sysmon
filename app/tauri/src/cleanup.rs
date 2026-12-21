#[path = "../../../src/cleaner/browser.rs"]
mod browser;
#[allow(dead_code)]
#[path = "../../../src/cleaner/catalog.rs"]
mod catalog;
mod channel;
mod files;
#[allow(dead_code)]
#[path = "../../../src/cleaner/filesystem.rs"]
mod filesystem;
#[path = "../../../src/cleaner/orphan_names.rs"]
mod orphan_names;
pub mod orphans;
mod system;
pub use system::worker as system_worker;
#[allow(dead_code)]
#[path = "../../../src/cleaner/walk.rs"]
mod walk;

use crate::sysutil;
use catalog::{Category, Kind, BROWSER_CACHE};
use files::Inventory;
use serde::Serialize;
use std::sync::{Arc, Mutex, MutexGuard};
use tauri::{AppHandle, State};
use walk::Stats;

#[derive(Default, Clone)]
pub struct Scan(Arc<Mutex<Session>>);

#[derive(Default)]
struct Session {
    view: Snapshot,
    plans: Vec<Plan>,
    orphans: orphans::Review,
    access: Option<system::Access>,
    exiting: bool,
}

#[derive(Default, Clone, Serialize)]
pub struct Snapshot {
    revision: u64,
    running: bool,
    cleaning: bool,
    measuring: bool,
    authorizing: bool,
    system_ms: u64,
    notice: Option<&'static str>,
    current: Option<&'static str>,
    rows: Vec<Row>,
    report: Vec<Outcome>,
    error: Option<&'static str>,
}

#[derive(Clone, Serialize)]
struct Row {
    locked: bool,
    id: &'static str,
    name: &'static str,
    bytes: Option<u64>,
    items: Option<u64>,
    note: Option<&'static str>,
}

struct Plan {
    category: Category,
    row: Row,
    inventory: Inventory,
    remote: bool,
}

#[derive(Clone, Serialize)]
struct Outcome {
    name: &'static str,
    estimated: u64,
    bytes: u64,
    items: u64,
    skipped: u64,
    note: Option<&'static str>,
}

impl Scan {
    fn lock(&self) -> MutexGuard<'_, Session> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn request_exit(&self) -> bool {
        let mut s = self.lock();
        s.exiting = true;
        s.view.cleaning
    }

    fn begin(&self, selection: Option<(u64, &[String])>) -> Result<Vec<Plan>, &'static str> {
        let mut s = self.lock();
        if s.exiting || s.view.running {
            return Err("Aguarde o fim da operação atual.");
        }
        s.expire();
        let mut plans = Vec::new();
        if let Some((revision, ids)) = selection {
            if s.view.error.is_some()
                || s.view.revision != revision
                || ids.is_empty()
                || s.plans
                    .iter()
                    .filter(|p| {
                        p.row.bytes.is_some_and(|b| b > 0) && ids.iter().any(|id| id == p.row.id)
                    })
                    .count()
                    != ids.len()
            {
                return Err("Seleção inválida ou desatualizada. Analise os arquivos novamente.");
            }
            plans = std::mem::take(&mut s.plans)
                .into_iter()
                .filter(|p| ids.iter().any(|id| id == p.row.id))
                .collect();
        }
        s.plans.clear();
        s.view = Snapshot {
            revision: s.view.revision + 1,
            running: true,
            cleaning: selection.is_some(),
            rows: if selection.is_some() {
                std::mem::take(&mut s.view.rows)
            } else {
                vec![]
            },
            ..Snapshot::default()
        };
        Ok(plans)
    }

    fn analyze(&self, categories: Vec<Category>, elevated: bool, discovery_skips: u64) {
        {
            let mut s = self.lock();
            s.view.measuring = true;
            s.view.rows.clear();
        }
        for category in categories {
            self.lock().view.current = Some(category.name);
            let plan = measure(category, elevated, discovery_skips);
            let mut s = self.lock();
            s.view.rows.push(plan.row.clone());
            s.plans.push(plan);
        }
    }

    fn finish(&self, failed: bool) -> bool {
        let mut s = self.lock();
        if failed {
            s.view.error = Some(if s.view.cleaning {
                "Limpeza interrompida. O relatório pode estar incompleto. Analise novamente."
            } else {
                "Análise interrompida. Tente novamente."
            });
        }
        s.view.running = false;
        s.view.cleaning = false;
        s.view.measuring = false;
        s.view.current = None;
        s.exiting
    }
}

fn measure(category: Category, elevated: bool, discovery_skips: u64) -> Plan {
    let mut row = Row {
        locked: category.needs_admin && !elevated,
        id: category.id,
        name: category.name,
        bytes: None,
        items: None,
        note: None,
    };
    let mut inventory = Inventory::default();
    if row.locked {
        row.note = Some("Requer administrador");
    } else {
        let stats = match &category.kind {
            Kind::Folders(targets) => {
                let (files, stats) = Inventory::measure(targets);
                inventory = files;
                Some(stats)
            }
            Kind::RecycleBin => catalog::estimate(&category),
        };
        if let Some(stats) = stats {
            row.set_stats(stats, category.id == BROWSER_CACHE && discovery_skips > 0);
        } else {
            row.note = Some("Consulta indisponível");
        }
    }
    Plan {
        category,
        row,
        inventory,
        remote: false,
    }
}

impl Row {
    fn set_stats(&mut self, stats: Stats, incomplete: bool) {
        let partial = incomplete || stats.skipped > 0;
        if partial && stats.files == 0 {
            self.note = Some("Sem leitura disponível");
        } else {
            self.bytes = Some(stats.bytes);
            self.items = Some(stats.files);
            self.note = partial.then_some("Leitura parcial");
        }
    }
}

fn empty_bin(
    expected: (u64, u64),
    query: impl Fn() -> Option<(u64, u64)>,
    empty: impl Fn() -> bool,
) -> Result<Stats, &'static str> {
    if query() != Some(expected) {
        return Err("A Lixeira mudou ou está indisponível. Analise novamente.");
    }
    if !empty() || query() != Some((0, 0)) {
        return Err("Não foi possível confirmar o esvaziamento. Espaço não contabilizado.");
    }
    Ok(Stats {
        bytes: expected.0,
        files: expected.1,
        skipped: 0,
    })
}

impl Plan {
    fn execute(&self, elevated: bool, close: Option<fn() -> bool>) -> Outcome {
        let result = if self.category.needs_admin && !elevated {
            Err("Requer administrador.")
        } else if self.row.id == BROWSER_CACHE && close.is_none() {
            Err("Cache preservado por sua escolha.")
        } else if self.row.id == BROWSER_CACHE && !close.is_some_and(|f| f()) {
            Err("Cache preservado. Não foi possível confirmar o fechamento dos navegadores.")
        } else {
            match &self.category.kind {
                Kind::Folders(targets) => Ok(self.inventory.remove(targets)),
                Kind::RecycleBin => empty_bin(
                    (
                        self.row.bytes.unwrap_or_default(),
                        self.row.items.unwrap_or_default(),
                    ),
                    sysutil::recycle_bin_info,
                    sysutil::empty_recycle_bin,
                ),
            }
        };
        self.outcome(result)
    }

    fn outcome(&self, result: Result<Stats, &'static str>) -> Outcome {
        let mut outcome = Outcome {
            name: self.row.name,
            estimated: self.row.bytes.unwrap_or_default(),
            bytes: 0,
            items: 0,
            skipped: self.row.items.unwrap_or_default(),
            note: None,
        };
        match result {
            Ok(stats) => {
                outcome.bytes = stats.bytes;
                outcome.items = stats.files;
                outcome.skipped = stats.skipped;
                if stats.skipped > 0 {
                    outcome.note = Some("Itens em uso, protegidos, alterados ou ausentes.");
                }
            }
            Err(note) => outcome.note = Some(note),
        }
        outcome
    }
}

#[tauri::command]
pub fn cleanup_snapshot(scan: State<'_, Scan>) -> Snapshot {
    let mut session = scan.lock();
    if !session.view.running {
        session.expire();
    }
    session.view.clone()
}

#[tauri::command]
pub fn cleanup_system(scan: State<'_, Scan>, revision: u64) -> Result<(), &'static str> {
    let mut s = scan.lock();
    if !s.view.running {
        s.expire();
    }
    if s.exiting
        || s.view.running
        || s.view.error.is_some()
        || s.view.revision != revision
        || s.access.is_some()
        || !s.plans.iter().any(|p| p.row.locked)
        || sysutil::is_elevated()
    {
        return Err("Analise os arquivos novamente antes de incluir as categorias do sistema.");
    }
    s.view.running = true;
    s.view.authorizing = true;
    s.view.notice = None;
    drop(s);
    let scan = scan.inner().clone();
    tauri::async_runtime::spawn(async move {
        let result = tauri::async_runtime::spawn_blocking(|| {
            channel::launch().and_then(system::Access::open)
        })
        .await
        .unwrap_or(Err("Solicitação de permissão interrompida."));
        scan.lock().install(result);
    });
    Ok(())
}

fn launch(app: AppHandle, scan: Scan, plans: Vec<Plan>, close_browsers: bool) {
    tauri::async_runtime::spawn(async move {
        let worker = scan.clone();
        let result = tauri::async_runtime::spawn_blocking(move || {
            let elevated = sysutil::is_elevated();
            let close = close_browsers.then_some(browser::close_browsers as fn() -> bool);
            let access = worker.lock().access.take();
            if plans.iter().any(|p| p.remote) {
                worker.lock().view.current = Some("categorias do sistema");
                let outcomes = system::Access::apply(access, &plans);
                worker.lock().view.report.extend(outcomes);
            } else {
                drop(access);
            }
            for plan in plans.into_iter().filter(|p| !p.remote) {
                worker.lock().view.current = Some(plan.row.name);
                let outcome = plan.execute(elevated, close);
                worker.lock().view.report.push(outcome);
            }
            worker.lock().view.current = None;
            let (categories, skipped) = catalog::discover();
            worker.analyze(categories, elevated, skipped);
        })
        .await;
        if scan.finish(result.is_err()) {
            crate::packages::quit(&app);
        }
    });
}

#[tauri::command]
pub fn cleanup_analyze(app: AppHandle, scan: State<'_, Scan>) -> Result<(), &'static str> {
    let plans = scan.begin(None)?;
    launch(app, scan.inner().clone(), plans, false);
    Ok(())
}

#[tauri::command]
pub fn cleanup_apply(
    app: AppHandle,
    scan: State<'_, Scan>,
    revision: u64,
    ids: Vec<String>,
    close_browsers: bool,
) -> Result<(), &'static str> {
    let plans = scan.begin(Some((revision, &ids)))?;
    launch(app, scan.inner().clone(), plans, close_browsers);
    Ok(())
}

#[cfg(test)]
mod tests;
