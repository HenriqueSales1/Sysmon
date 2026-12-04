 use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime};

use eframe::egui;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use winreg::RegKey;

mod filesystem;

pub use filesystem::fmt_bytes;
use filesystem::{Filter, Stats};
use crate::sysutil;

pub const BROWSER_CACHE: &str = "browsers";

const CHROMIUM_PROFILES: &[(&str, &str)] = &[
    ("chrome.exe", "Google/Chrome/User Data"),
    ("msedge.exe", "Microsoft/Edge/User Data"),
    ("brave.exe", "BraveSoftware/Brave-Browser/User Data"),
];

const FIREFOX_PROFILES: &[(&str, &str)] = &[
    ("firefox.exe", "Mozilla/Firefox/Profiles"),
    ("zen.exe", "zen/Profiles"),
];

const DAY: Duration = Duration::from_secs(86_400);
 const ORPHAN_MIN_IDLE_DAYS: u64 = 180;
const ORPHAN_MAX_FILES: u64 = 20_000;


#[derive(Clone, Debug)]
pub struct Target {
    pub path: PathBuf,
    pub filter: Filter,
    pub min_age: Option<Duration>,
}

#[derive(Clone, Debug)]
pub enum Kind {
    Folders(Vec<Target>),
    RecycleBin,
}

#[derive(Clone, Debug)]
pub struct Category {
    pub id: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
    pub needs_admin: bool,
    pub default_on: bool,
    pub kind: Kind,
}

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute())
}

fn target(path: PathBuf, filter: Filter, min_age: Option<Duration>) -> Option<Target> {
    filesystem::is_safe_root(&path).then_some(Target { path, filter, min_age })
}

fn push_all(v: &mut Vec<Target>, path: PathBuf, min_age: Option<Duration>) {
    if let Some(t) = target(path, Filter::All, min_age) {
        v.push(t);
    }
}

 fn subdirs(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| filesystem::is_plain_dir(p)).collect())
        .unwrap_or_default()
}

 fn chromium_cache(user_data: PathBuf, v: &mut Vec<Target>) {
    for profile in subdirs(&user_data) {
        let name = profile.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if name == "Default" || name.starts_with("Profile ") {
            for sub in ["Cache", "Code Cache", "GPUCache"] {
                push_all(v, profile.join(sub), None);
            }
        }
    }
}

pub fn categories() -> Vec<Category> {
    let local = env_path("LOCALAPPDATA");
    let windir = env_path("SystemRoot");
    let program_data = env_path("ProgramData");
    let mut cats = Vec::new();

    let mut t = Vec::new();
    let temp = std::env::temp_dir();
    let leaf = temp.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    if leaf == "temp" || leaf == "tmp" {
        push_all(&mut t, temp, Some(DAY));
    }
    cats.push(Category {
        id: "temp_user",
        name: "Temporários do usuário",
        desc: "Arquivos da pasta temporária do usuário com mais de 1 dia.",
        needs_admin: false,
        default_on: true,
        kind: Kind::Folders(t),
    });

    let mut t = Vec::new();
    if let Some(w) = &windir {
        push_all(&mut t, w.join("Temp"), Some(DAY));
    }
    cats.push(Category {
        id: "temp_windows",
        name: "Temporários do Windows",
        desc: "Pasta Windows\\Temp (arquivos com mais de 1 dia).",
        needs_admin: true,
        default_on: true,
        kind: Kind::Folders(t),
    });

    let mut t = Vec::new();
    if let Some(l) = &local {
        if let Some(x) = target(
            l.join("Microsoft").join("Windows").join("Explorer"),
            Filter::NamePrefix(&["thumbcache_", "iconcache_"]),
            None,
        ) {
            t.push(x);
        }
    }
    cats.push(Category {
        id: "thumbs",
        name: "Cache de miniaturas e ícones",
        desc: "O Explorer recria o cache sozinho; arquivos em uso são pulados.",
        needs_admin: false,
        default_on: true,
        kind: Kind::Folders(t),
    });

    let mut t = Vec::new();
    if let Some(w) = &windir {
        push_all(&mut t, w.join("SoftwareDistribution").join("Download"), None);
    }
    cats.push(Category {
        id: "winupdate",
        name: "Cache do Windows Update",
        desc: "Pacotes já baixados de atualizações (SoftwareDistribution\\Download).",
        needs_admin: true,
        default_on: true,
        kind: Kind::Folders(t),
    });

    cats.push(Category {
        id: "recycle",
        name: "Lixeira",
        desc: "Esvazia a Lixeira de todas as unidades. Não dá para desfazer.",
        needs_admin: false,
        default_on: false,
        kind: Kind::RecycleBin,
    });

    let mut t = Vec::new();
    if let Some(l) = &local {
        for &(_, user_data) in CHROMIUM_PROFILES {
            chromium_cache(l.join(user_data), &mut t);
        }
        for &(_, profiles) in FIREFOX_PROFILES {
            for profile in subdirs(&l.join(profiles)) {
                push_all(&mut t, profile.join("cache2"), None);
            }
        }
    }
    cats.push(Category {
        id: BROWSER_CACHE,
        name: "Cache dos navegadores",
        desc: "O cache só é limpo após confirmar que os navegadores compatíveis foram fechados.",
        needs_admin: false,
        default_on: true,
        kind: Kind::Folders(t),
    });

    let mut t = Vec::new();
    if let Some(l) = &local {
        for sub in ["ReportArchive", "ReportQueue", "Temp"] {
            push_all(&mut t, l.join("Microsoft").join("Windows").join("WER").join(sub), None);
        }
        push_all(&mut t, l.join("CrashDumps"), None);
    }
    cats.push(Category {
        id: "wer_user",
        name: "Relatórios de erro e despejos (usuário)",
        desc: "Relatórios do Windows Error Reporting e CrashDumps do usuário.",
        needs_admin: false,
        default_on: true,
        kind: Kind::Folders(t),
    });

    let mut t = Vec::new();
    if let Some(p) = &program_data {
        for sub in ["ReportArchive", "ReportQueue", "Temp"] {
            push_all(&mut t, p.join("Microsoft").join("Windows").join("WER").join(sub), None);
        }
    }
    if let Some(w) = &windir {
        push_all(&mut t, w.join("Minidump"), None);
    }
    cats.push(Category {
        id: "wer_system",
        name: "Relatórios de erro e despejos (sistema)",
        desc: "Relatórios do sistema e minidumps de travamentos (Windows\\Minidump).",
        needs_admin: true,
        default_on: true,
        kind: Kind::Folders(t),
    });

    let mut t = Vec::new();
    if let Some(l) = &local {
        push_all(&mut t, l.join("D3DSCache"), None);
        push_all(&mut t, l.join("NVIDIA").join("DXCache"), None);
        push_all(&mut t, l.join("NVIDIA").join("GLCache"), None);
        push_all(&mut t, l.join("AMD").join("DxCache"), None);
    }
    cats.push(Category {
        id: "shaders",
        name: "Cache de shaders (jogos)",
        desc: "Opcional: os jogos podem ficar mais lentos na primeira abertura enquanto recriam o cache.",
        needs_admin: false,
        default_on: false,
        kind: Kind::Folders(t),
    });

    cats
}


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
    match &cat.kind {
        Kind::Folders(targets) => {
            let mut st = Stats::default();
            for t in targets {
                filesystem::sweep(&t.path, &t.filter, t.min_age, false, &mut st);
            }
            CatResult { bytes: st.bytes, files: st.files }
        }
        Kind::RecycleBin => {
            let (bytes, items) = sysutil::recycle_bin_info();
            CatResult { bytes, files: items }
        }
    }
}

 fn installed_names() -> Vec<String> {
    let mut out = Vec::new();
    let uninstall = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
    let uninstall32 = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";
    for (hive, path) in [
        (HKEY_LOCAL_MACHINE, uninstall),
        (HKEY_LOCAL_MACHINE, uninstall32),
        (HKEY_CURRENT_USER, uninstall),
    ] {
        let Ok(key) = RegKey::predef(hive).open_subkey(path) else { continue };
        for sub in key.enum_keys().flatten() {
            let Ok(k) = key.open_subkey(&sub) else { continue };
            for field in ["DisplayName", "Publisher"] {
                if let Ok(v) = k.get_value::<String, _>(field) {
                    out.push(filesystem::norm(&v));
                }
            }
            if let Ok(loc) = k.get_value::<String, _>("InstallLocation") {
                if let Some(n) = Path::new(loc.trim_end_matches('\\')).file_name() {
                    out.push(filesystem::norm(&n.to_string_lossy()));
                }
            }
        }
    }
    out.retain(|s| s.len() >= 3);
    out.sort();
    out.dedup();
    out
}

 const NEVER_SUGGEST: &[&str] = &[
    "microsoft", "packages", "programs", "temp", "windowsapps", "virtualstore",
    "connecteddevicesplatform", "publishers", "comms", "d3dscache", "crashdumps",
    "tempstate", "placeholdertilelogofolder", "diagnostics", "peernetworking",
    "elevateddiagnostics", "apps", "history",
];

fn is_protected_orphan_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    name.starts_with('.') || NEVER_SUGGEST.contains(&lower.as_str())
}

fn orphan_roots() -> Vec<PathBuf> {
    ["LOCALAPPDATA", "APPDATA"].iter().filter_map(|n| env_path(n)).collect()
}

fn scan_orphans() -> Vec<Orphan> {
    let installed = installed_names();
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
            let (bytes, items) = sysutil::recycle_bin_info();
            if sysutil::empty_recycle_bin() {
                Stats { bytes, files: items, skipped: 0 }
            } else {
                Stats { bytes: 0, files: 0, skipped: items }
            }
        }
    }
}

fn supported_browser(name: &OsStr) -> bool {
    CHROMIUM_PROFILES
        .iter()
        .chain(FIREFOX_PROFILES)
        .any(|&(executable, _)| name.eq_ignore_ascii_case(OsStr::new(executable)))
}

fn close_browsers() -> bool {
    let refresh = ProcessRefreshKind::nothing().with_user(UpdateKind::OnlyIfNotSet);
    let mut system = System::new();
    if system.refresh_processes_specifics(ProcessesToUpdate::All, true, refresh) == 0 {
        return false;
    }
    let current = Pid::from_u32(std::process::id());
    let Some(user) = system.process(current).and_then(|p| p.user_id()).cloned() else {
        return false;
    };
    for process in system.processes().values().filter(|p| supported_browser(p.name())) {
        if process.user_id() == Some(&user) {
            use windows_sys::Win32::Foundation::CloseHandle;
            use windows_sys::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
            unsafe {
                let handle = OpenProcess(PROCESS_TERMINATE, 0, process.pid().as_u32());
                if !handle.is_null() {
                    TerminateProcess(handle, 1);
                    CloseHandle(handle);
                }
            }
        }
    }

    let mut previously_clear = false;
    for _ in 0..20 {
        if system.refresh_processes_specifics(ProcessesToUpdate::All, true, refresh) == 0
            || system.process(current).is_none()
        {
            return false;
        }
        let clear = !system.processes().values().any(|p| {
            supported_browser(p.name()) && p.user_id().is_none_or(|owner| owner == &user)
        });
        if clear && previously_clear {
            return true;
        }
        previously_clear = clear;
        thread::sleep(Duration::from_millis(100));
    }
    false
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
    let Ok(_parents) = filesystem::lock_directory_path(parent) else {
        return false;
    };
    filesystem::is_plain_dir(path) && sysutil::move_to_recycle_bin(path)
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