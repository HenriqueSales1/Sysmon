 use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::SystemTime;
#[cfg(test)]
use std::time::Duration;

use eframe::egui;

#[path = "../../../../src-tauri/src/cleanup/browser.rs"]
mod browser;
#[path = "../../../../src-tauri/src/cleanup/catalog.rs"]
mod catalog;
#[path = "../../../../src-tauri/src/cleanup/filesystem.rs"]
mod filesystem;
#[path = "../../../../src-tauri/src/cleanup/orphan_names.rs"]
mod orphan_names;
use orphan_names::{installed_names, is_protected_orphan_name};
#[path = "../../../../src-tauri/src/cleanup/walk.rs"]
mod walk;

pub use filesystem::fmt_bytes;
pub use catalog::{Category, BROWSER_CACHE};
use browser::close_browsers;
use catalog::{env_path, Kind};
use walk::Stats;
#[cfg(test)]
use {catalog::Target, walk::Filter};
use crate::sysutil;

const ORPHAN_MIN_IDLE_DAYS: u64 = 180;
const ORPHAN_MAX_FILES: u64 = 20_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Status {
    #[default]
    Idle,
    Scanning,
    Cleaning,
}

#[derive(Clone, Debug, Default)]
pub struct CatResult {
    pub bytes: u64,
    pub files: u64,
}

#[derive(Clone, Debug)]
pub struct Orphan {
    pub path: PathBuf,
    pub name: String,
    pub bytes: u64,
    pub reason: String,
}

#[derive(Default)]
pub struct CleanerState {
    pub status: Status,
    pub progress: String,
    pub scanned: bool,
    pub results: HashMap<String, CatResult>,
    pub orphans: Vec<Orphan>,
    pub report: Option<String>,
}

pub type CleanerHandle = Arc<Mutex<CleanerState>>;

fn lock(h: &CleanerHandle) -> std::sync::MutexGuard<'_, CleanerState> {
    h.lock().unwrap_or_else(|e| e.into_inner())
}

fn set_progress(h: &CleanerHandle, ctx: &egui::Context, text: &str) {
    lock(h).progress = text.to_string();
    ctx.request_repaint();
}

 fn begin(h: &CleanerHandle, status: Status) -> bool {
    let mut s = lock(h);
    if s.status != Status::Idle {
        return false;
    }
    s.status = status;
    s.report = None;
    true
}

fn finish(h: &CleanerHandle, ctx: &egui::Context) {
    let mut s = lock(h);
    s.status = Status::Idle;
    s.progress.clear();
    drop(s);
    ctx.request_repaint();
}


fn scan_category(cat: &Category) -> CatResult {
    let stats = catalog::estimate(cat).unwrap_or_default();
    CatResult { bytes: stats.bytes, files: stats.files }
}

fn subdirs(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| walk::is_plain_dir(p)).collect())
        .unwrap_or_default()
}

pub fn categories() -> Vec<Category> {
    catalog::discover().0
}

fn orphan_roots() -> Vec<PathBuf> {
    ["LOCALAPPDATA", "APPDATA"].iter().filter_map(|n| env_path(n)).collect()
}

fn scan_orphans() -> Vec<Orphan> {
    let Ok(installed) = installed_names() else { return Vec::new(); };
    let mut out = Vec::new();
    for root in orphan_roots() {
        for dir in subdirs(&root) {
            let name = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if is_protected_orphan_name(&name) {
                continue;
            }
            let info = filesystem::dir_info(&dir, ORPHAN_MAX_FILES);
            if info.truncated {
                continue;
            }
            let reason = if info.files == 0 {
                Some("Pasta sem arquivos".to_string())
            } else {
                let idle_days = info
                    .newest
                    .and_then(|n| SystemTime::now().duration_since(n).ok())
                    .map(|d| d.as_secs() / 86_400);
                match idle_days {
                    Some(days)
                        if days >= ORPHAN_MIN_IDLE_DAYS
                            && !filesystem::matches_installed(&filesystem::norm(&name), &installed) =>
                    {
                        Some(format!("Sem programa instalado correspondente; sem uso há {days} dias"))
                    }
                    _ => None,
                }
            };
            if let Some(reason) = reason {
                out.push(Orphan { path: dir, name, bytes: info.bytes, reason });
            }
        }
    }
    out.sort_by_key(|o| std::cmp::Reverse(o.bytes));
    out
}

pub fn scan(h: &CleanerHandle, ctx: &egui::Context, cats: Vec<Category>) {
    if !begin(h, Status::Scanning) {
        return;
    }
    let (h, ctx) = (h.clone(), ctx.clone());
    thread::spawn(move || {
        let elevated = sysutil::is_elevated();
        let mut results = HashMap::new();
        for cat in cats.iter().filter(|c| !c.needs_admin || elevated) {
            set_progress(&h, &ctx, &format!("Analisando: {}", cat.name));
            results.insert(cat.id.to_string(), scan_category(cat));
        }
        set_progress(&h, &ctx, "Procurando possíveis órfãos...");
        let orphans = scan_orphans();
        {
            let mut s = lock(&h);
            s.results = results;
            s.orphans = orphans;
            s.scanned = true;
        }
        finish(&h, &ctx);
    });
}


fn clean_category(cat: &Category) -> Stats {
    match &cat.kind {
        Kind::Folders(targets) => {
            let mut st = Stats::default();
            for t in targets {
                filesystem::sweep(&t.path, &t.filter, t.min_age, true, &mut st);
            }
            st
        }
        Kind::RecycleBin => {
            let (bytes, items) = sysutil::recycle_bin_info().unwrap_or_default();
            if sysutil::empty_recycle_bin() {
                Stats { bytes, files: items, skipped: 0 }
            } else {
                Stats { bytes: 0, files: 0, skipped: items }
            }
        }
    }
}

fn clean_selected(
    h: &CleanerHandle,
    ctx: &egui::Context,
    cats: &[Category],
    allow_browser_close: bool,
    close_browsers: impl Fn() -> bool,
) -> (Stats, String) {
    let mut browser_note = String::new();
    let mut total = Stats::default();
    for cat in cats {
        if cat.id == BROWSER_CACHE {
            if !allow_browser_close {
                browser_note = " O cache dos navegadores foi pulado.".into();
                continue;
            }
            set_progress(h, ctx, "Fechando navegadores…");
            if !close_browsers() {
                browser_note = " O cache foi preservado porque não foi possível confirmar que os navegadores fecharam.".into();
                continue;
            }
        }
        set_progress(h, ctx, &format!("Limpando: {}", cat.name));
        let st = clean_category(cat);
        if cat.id == BROWSER_CACHE {
            browser_note = format!(" Cache dos navegadores: {} em {} itens.", filesystem::fmt_bytes(st.bytes), st.files);
        }
        total.bytes += st.bytes;
        total.files += st.files;
        total.skipped += st.skipped;
    }
    (total, browser_note)
}

pub fn clean(h: &CleanerHandle, ctx: &egui::Context, cats: Vec<Category>, allow_browser_close: bool) {
    let elevated = sysutil::is_elevated();
    let cats: Vec<Category> = cats.into_iter().filter(|c| !c.needs_admin || elevated).collect();
    if cats.is_empty() || !begin(h, Status::Cleaning) {
        return;
    }
    let (h, ctx) = (h.clone(), ctx.clone());
    thread::spawn(move || {
        let (total, browser_note) = clean_selected(&h, &ctx, &cats, allow_browser_close, close_browsers);
        set_progress(&h, &ctx, "Atualizando tamanhos...");
        let fresh: Vec<(String, CatResult)> =
            cats.iter().map(|c| (c.id.to_string(), scan_category(c))).collect();
        {
            let mut s = lock(&h);
            for (id, r) in fresh {
                s.results.insert(id, r);
            }
            s.report = Some(format!(
                "Liberados {} em {} itens.{}{browser_note}",
                filesystem::fmt_bytes(total.bytes),
                total.files,
                if total.skipped > 0 {
                    format!(" {} itens foram pulados (em uso ou sem permissão).", total.skipped)
                } else {
                    String::new()
                }
            ));
        }
        finish(&h, &ctx);
    });
}


fn same_dir(a: &Path, b: &Path) -> bool {
    if let (Ok(ca), Ok(cb)) = (fs::canonicalize(a), fs::canonicalize(b)) {
        return ca == cb;
    }
    a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy())
}

 fn is_orphan_candidate_in(path: &Path, roots: &[PathBuf]) -> bool {
    let Some(parent) = path.parent() else { return false };
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else { return false };
    if is_protected_orphan_name(name) {
        return false;
    }
    roots.iter().any(|r| same_dir(parent, r))
}

fn is_orphan_candidate(path: &Path) -> bool {
    is_orphan_candidate_in(path, &orphan_roots())
}

fn recycle_orphan(path: &Path) -> bool {
    let Some(parent) = path.parent().filter(|_| is_orphan_candidate(path)) else {
        return false;
    };
    let Ok(_parents) = walk::lock_directory_path(parent) else {
        return false;
    };
    walk::is_plain_dir(path) && sysutil::move_to_recycle_bin(path)
}

pub fn trash_orphans(h: &CleanerHandle, ctx: &egui::Context, paths: Vec<PathBuf>) {
    if !begin(h, Status::Cleaning) {
        return;
    }
    let (h, ctx) = (h.clone(), ctx.clone());
    thread::spawn(move || {
        let (mut moved, mut failed) = (0usize, 0usize);
        for p in &paths {
            set_progress(&h, &ctx, &format!("Movendo para a Lixeira: {}", p.display()));
            if recycle_orphan(p) {
                moved += 1;
            } else {
                failed += 1;
            }
        }
        set_progress(&h, &ctx, "Atualizando a lista...");
        let orphans = scan_orphans();
        {
            let mut s = lock(&h);
            s.orphans = orphans;
            s.report = Some(format!(
                "{moved} pasta(s) movida(s) para a Lixeira.{}",
                if failed > 0 { format!(" {failed} não puderam ser movidas.") } else { String::new() }
            ));
        }
        finish(&h, &ctx);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declining_browser_close_skips_cache_removal() {
        let handle = CleanerHandle::default();
        clean(
            &handle,
            &egui::Context::default(),
            vec![Category {
                id: BROWSER_CACHE,
                name: "Cache de teste",
                desc: "",
                needs_admin: false,
                default_on: false,
                kind: Kind::Folders(Vec::new()),
            }],
            false,
        );

        let until = std::time::Instant::now() + Duration::from_secs(3);
        loop {
            {
                let state = lock(&handle);
                if state.status == Status::Idle {
                    assert!(state.report.as_deref().unwrap().contains("O cache dos navegadores foi pulado."));
                    break;
                }
            }
            assert!(std::time::Instant::now() < until);
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn failed_browser_close_preserves_cache_and_counts_only_other_files() {
        let root = std::env::temp_dir().join(format!("sysmon-close-failure-{}", std::process::id()));
        let cache = root.join("Profile/Cache");
        let other = root.join("other");
        fs::create_dir_all(&cache).unwrap();
        fs::create_dir_all(&other).unwrap();
        fs::write(cache.join("marker"), b"cache").unwrap();
        fs::write(other.join("marker"), b"123").unwrap();
        let category = |id, path| Category {
            id, name: id, desc: "", needs_admin: false, default_on: true,
            kind: Kind::Folders(vec![Target { path, filter: Filter::All, min_age: None }]),
        };
        let cats = [category(BROWSER_CACHE, cache.clone()), category("other", other.clone())];
        let (removed, note) = clean_selected(
            &CleanerHandle::default(), &egui::Context::default(), &cats, true, || false,
        );
        assert_eq!(fs::read(cache.join("marker")).unwrap(), b"cache");
        assert!(!other.join("marker").exists());
        assert_eq!((removed.files, removed.bytes), (1, 3));
        assert!(note.contains("preservado"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn orphan_candidate_validation() {
        let roots = vec![PathBuf::from(r"C:\Users\User\AppData\Local")];
        assert!(is_orphan_candidate_in(
            Path::new(r"C:\Users\User\AppData\Local\OldApp"),
            &roots
        ));
        assert!(!is_orphan_candidate_in(
            Path::new(r"C:\Users\User\AppData\Local\Microsoft"),
            &roots
        ));
        assert!(!is_orphan_candidate_in(
            Path::new(r"C:\Users\User\AppData\Local\.hidden"),
            &roots
        ));
        assert!(!is_orphan_candidate_in(
            Path::new(r"C:\Users\User\AppData\Local\OldApp\Sub"),
            &roots
        ));
    }
}
