#[path = "../../../src-tauri/src/inventory.rs"]
mod inventory;

pub use inventory::{can_upgrade, uninstallable, Package};
use inventory::{fetch_packages, safe_token, uninstall_one, usable_id};
#[cfg(test)]
use inventory::parse_inventory;
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;

use eframe::egui;
use windows_sys::Win32::System::Threading::CREATE_NEW_CONSOLE;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Status {
    #[default]
    Idle,
    Checking,
    Upgrading,
    Uninstalling,
    Verifying,
}

#[derive(Clone, Debug, Default)]
pub struct UpgradeReport {
    pub uninstall: bool,
    pub completed: Vec<String>,
    pub pending: Vec<String>,
    pub unconfirmed: Vec<String>,
    pub warning: Option<String>,
}

impl UpgradeReport {
    fn reconcile(targets: &[Package], fresh: Option<&[Package]>, command_ok: bool) -> Self {
        let mut report = Self::default();
        for target in targets {
            let name = target.name.clone();
            match fresh {
                Some(packages)
                    if packages.iter().any(|pkg| {
                        pkg.updatable() && pkg.selection_key() == target.selection_key()
                    }) =>
                {
                    report.pending.push(name)
                }
                Some(_) if command_ok && safe_token(&target.id) => report.completed.push(name),
                _ => report.unconfirmed.push(name),
            }
        }
        report
    }
}

#[derive(Default)]
pub struct WingetState {
    pub status: Status,
    pub packages: Vec<Package>,
    pub error: Option<String>,
    pub inventory: InventoryStatus,
    pub current: String,
    pub report: Option<UpgradeReport>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InventoryStatus {
    #[default]
    NotRequested,
    Available,
    Unavailable,
}

pub type WingetHandle = Arc<Mutex<WingetState>>;

fn lock(h: &WingetHandle) -> std::sync::MutexGuard<'_, WingetState> {
    h.lock().unwrap_or_else(|e| e.into_inner())
}

fn finish_check(s: &mut WingetState, packages: Result<Vec<Package>, String>) {
    s.status = Status::Idle;
    match packages {
        Ok(packages) => {
            s.inventory = InventoryStatus::Available;
            s.error = None;
            s.packages = packages;
        }
        Err(error) => {
            s.inventory = InventoryStatus::Unavailable;
            s.packages.clear();
            s.error = Some(error);
        }
    }
}

fn uninstall_report(outcomes: &[(Package, Result<(), String>)], fresh: Option<&[Package]>) -> UpgradeReport {
    let mut report = UpgradeReport {
        uninstall: true,
        ..Default::default()
    };
    for (target, outcome) in outcomes {
        let target_id = target.id.to_lowercase();
        let present =
            fresh.is_some_and(|list| list.iter().any(|p| p.id.to_lowercase() == target_id));
        let incomplete = fresh.is_none_or(|list| {
            list.iter().any(|p| {
                !usable_id(&p.id)
                    && target_id.starts_with(&p.id.trim_end_matches(['.', '…']).to_lowercase())
            })
        });
        let name = format!("{} ({})", target.name, target.id);
        let list_note = if present {
            "O aplicativo permanece na lista do WinGet."
        } else if fresh.is_none() {
            "A consulta ao inventário falhou."
        } else if incomplete {
            "O identificador retornado pelo WinGet está incompleto."
        } else {
            "O aplicativo não aparece mais no inventário."
        };
        if !present && !incomplete && outcome.is_ok() {
            report.completed.push(name);
        } else {
            let detail = match outcome {
                Ok(()) => list_note.to_owned(),
                Err(reason) => format!("{reason} {list_note}"),
            };
            let group = if present { &mut report.pending } else { &mut report.unconfirmed };
            group.push(format!("{name} · {detail}"));
        }
    }
    report
}

pub fn uninstall(h: &WingetHandle, ctx: &egui::Context, selected: Vec<Package>) {
    if selected.is_empty() {
        return;
    }
    let allowed = uninstallable(&lock(h).packages);
    if selected
        .iter()
        .any(|p| allowed.get(&p.selection_key()) != Some(&true))
    {
        lock(h).error = Some(
            "A seleção mudou. Recarregue a lista e selecione os aplicativos novamente.".into(),
        );
        ctx.request_repaint();
        return;
    }
    let context = ctx.clone();
    start(
        h,
        ctx,
        Status::Uninstalling,
        "Desinstalação".into(),
        move |h| {
            let path = crate::sysutil::winget_path();
            let mut outcomes = Vec::with_capacity(selected.len());
            for package in selected {
                lock(h).current = package.name.clone();
                context.request_repaint();
                let outcome = path.as_ref()
                    .map_err(|_| "O executável do WinGet está indisponível.".to_string())
                    .and_then(|path| uninstall_one(path, &package));
                outcomes.push((package, outcome));
            }
            lock(h).status = Status::Verifying;
            context.request_repaint();
            let fresh = fetch_packages();
            let report = uninstall_report(&outcomes, fresh.as_deref().ok());
            let mut state = lock(h);
            state.current = "Desinstalação".into();
            state.report = Some(report);
            finish_check(&mut state, fresh);
        },
    );
}

fn encode_utf16le_base64(s: &str) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut bytes = Vec::with_capacity(s.len() * 2);
    for u in s.encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn run_in_terminal(h: &WingetHandle, targets: Vec<Package>, winget_args: Vec<String>) {
    let joined = winget_args.join(" ");
    let script = format!(
        "& $env:SYSMON_WINGET_PATH {joined}; $result = $LASTEXITCODE; if ($null -eq $result) {{ $result = 1 }}; if ($result -ne 0) {{ Write-Host ''; $null = Read-Host 'Pressione Enter para voltar ao Sysmon' }}; exit $result"
    );
    let encoded = encode_utf16le_base64(&script);
    let result = crate::sysutil::system_path(r"WindowsPowerShell\v1.0\powershell.exe").and_then(
        |powershell| {
            Command::new(powershell)
                .env("SYSMON_WINGET_PATH", crate::sysutil::winget_path()?)
                .args(["-NoProfile", "-EncodedCommand", &encoded])
                .creation_flags(CREATE_NEW_CONSOLE)
                .status()
        },
    );
    let warning = match result {
        Ok(status) if status.success() => None,
        Ok(status) => Some(format!("O WinGet informou falha ou interrupção ({status}). Revise os aplicativos pendentes antes de tentar de novo.")),
        Err(_) => Some("Não foi possível abrir o terminal da atualização.".into()),
    };
    lock(h).status = Status::Verifying;
    let fresh = fetch_packages();
    let mut report = UpgradeReport::reconcile(&targets, fresh.as_deref().ok(), warning.is_none());
    report.warning = warning;
    let mut state = lock(h);
    state.report = Some(report);
    finish_check(&mut state, fresh);
}

fn start(
    h: &WingetHandle,
    ctx: &egui::Context,
    status: Status,
    label: String,
    job: impl FnOnce(&WingetHandle) + Send + 'static,
) {
    {
        let mut state = lock(h);
        if state.status != Status::Idle {
            return;
        }
        state.status = status;
        state.current = label;
        state.error = None;
        state.report = None;
    }
    let (handle, context) = (h.clone(), ctx.clone());
    thread::spawn(move || {
        job(&handle);
        context.request_repaint();
    });
    ctx.request_repaint();
}

pub fn check(h: &WingetHandle, ctx: &egui::Context) {
    start(h, ctx, Status::Checking, String::new(), |handle| {
        let packages = fetch_packages();
        finish_check(&mut lock(handle), packages);
    });
}

pub fn upgrade_one(h: &WingetHandle, ctx: &egui::Context, pkg: Package) {
    if !can_upgrade(&pkg) {
        lock(h).error = Some(format!(
            "O pacote \"{}\" não tem um ID que possa ser atualizado individualmente; use \"Atualizar tudo\".",
            pkg.name
        ));
        ctx.request_repaint();
        return;
    }
    let mut args = vec![
        "upgrade".into(),
        "--id".into(),
        pkg.id.clone(),
        "--exact".into(),
        "--silent".into(),
        "--accept-package-agreements".into(),
        "--accept-source-agreements".into(),
    ];
    if matches!(pkg.source.as_str(), "winget" | "msstore") {
        args.push("--source".into());
        args.push(pkg.source.clone());
    }
    start(h, ctx, Status::Upgrading, pkg.name.clone(), move |h| {
        run_in_terminal(h, vec![pkg], args)
    });
}

pub fn upgrade_all(h: &WingetHandle, ctx: &egui::Context) {
    let args = vec![
        "upgrade".into(),
        "--all".into(),
        "--silent".into(),
        "--accept-package-agreements".into(),
        "--accept-source-agreements".into(),
    ];
    let targets: Vec<_> = lock(h)
        .packages
        .iter()
        .filter(|pkg| pkg.updatable())
        .cloned()
        .collect();
    if !targets.is_empty() {
        start(
            h,
            ctx,
            Status::Upgrading,
            "Todos os aplicativos".into(),
            move |h| run_in_terminal(h, targets, args),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ptbr_table() {
        let text = "   -\r   \\\r\
Nome                 ID                  Versão    Disponível Origem\n\
-------------------------------------------------------------------\n\
Mozilla Firefox      Mozilla.Firefox     130.0     131.0      winget\n\
Git                  Git.Git             2.45.0    2.46.0     winget\n\
2 atualizações disponíveis.\n";
        let p = parse_inventory(text).unwrap();
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].name, "Mozilla Firefox");
        assert_eq!(p[0].id, "Mozilla.Firefox");
        assert_eq!(p[0].version, "130.0");
        assert_eq!(p[0].available, "131.0");
        assert_eq!(p[1].id, "Git.Git");
    }

    #[test]
    fn localized_summaries_do_not_invalidate_the_inventory() {
        let table = "Name      Id          Version\n----------------------------\nTest App  Vendor.App  1.0\n";
        for footer in ["1 atualização disponível.", "1 upgrade available.", "2 upgrades available."] {
            let packages = parse_inventory(&format!("{table}{footer}")).unwrap();
            assert_eq!(packages.len(), 1);
            assert_eq!(packages[0].id, "Vendor.App");
        }
        let err = parse_inventory(&format!("{table}1 upgrade available for PrivateApp")).unwrap_err();
        assert!(err.contains("linha 4"));
        assert!(!err.contains("PrivateApp"));
    }

    #[test]
    fn failure_and_empty_success_are_distinct_even_after_a_retry() {
        let mut state = WingetState::default();
        assert_eq!(state.inventory, InventoryStatus::NotRequested);
        finish_check(&mut state, Ok(vec![Package::default()]));
        finish_check(&mut state, Err("falhou".into()));
        assert_eq!(state.inventory, InventoryStatus::Unavailable);
        assert!(state.packages.is_empty());
        assert!(state.error.is_some());
        finish_check(&mut state, Ok(vec![]));
        assert_eq!(state.inventory, InventoryStatus::Available);
        assert!(state.packages.is_empty());
        assert!(state.error.is_none());
    }

    #[test]
    fn handles_optional_columns_and_rejects_incomplete_inventory() {
        let bare = "Name      Id          Version\n----------------------------\nTest App  Vendor.App  1.0\n";
        let inventory = parse_inventory(bare).unwrap();
        assert_eq!(inventory[0].id, "Vendor.App");
        assert!(!inventory[0].updatable());
        assert!(inventory[0].source.is_empty());
        let sourced = "Name      Id          Version   Source\n----------------------------------------\nTest App  Vendor.App  1.0       winget\n";
        let inventory = parse_inventory(sourced).unwrap();
        assert_eq!(inventory[0].source, "winget");
        assert!(!inventory[0].updatable());
        assert!(parse_inventory("Erro ao consultar o WinGet.\n").is_err());
        assert!(parse_inventory(&format!("{bare}linha parcial\n")).is_err());
        let no_version = parse_inventory(&format!("{bare}Other     Example.Id\n")).unwrap();
        assert_eq!(no_version[1].id, "Example.Id");
        assert!(no_version[1].version.is_empty());
    }

    #[test]
    fn uninstall_checks_identity_and_preserves_partial_results() {
        let package = |id: &str, source: &str| Package {
            name: "Mesmo nome".into(),
            id: id.into(),
            source: source.into(),
            ..Default::default()
        };
        let removed = package("Vendor.One", "");
        let retained = package("Vendor.Two", "winget");
        let truncated = package("Vendor.Three…", "");
        let external = package(r"ARP\Machine\X64\App with space", "");
        let ambiguous = package("Vendor.Duplicate", "");
        let packages = [
            removed.clone(),
            retained.clone(),
            truncated.clone(),
            external.clone(),
            ambiguous.clone(),
            ambiguous.clone(),
        ];
        let allowed = uninstallable(&packages);
        assert!(allowed[&removed.selection_key()]);
        assert!(allowed[&external.selection_key()]);
        assert!(!allowed[&truncated.selection_key()]);
        assert!(!allowed[&ambiguous.selection_key()]);
        let outcomes = [
            (removed, Ok(())),
            (retained.clone(), Err("Acesso negado.".into())),
            (package("Vendor.Three", ""), Ok(())),
        ];
        let report = uninstall_report(&outcomes, Some(&[retained, truncated]));
        assert_eq!(report.completed, ["Mesmo nome (Vendor.One)"]);
        assert_eq!(report.pending, ["Mesmo nome (Vendor.Two) · Acesso negado. O aplicativo permanece na lista do WinGet."]);
        assert_eq!(report.unconfirmed, ["Mesmo nome (Vendor.Three) · O identificador retornado pelo WinGet está incompleto."]);
        assert_eq!(uninstall_report(&outcomes, None).unconfirmed.len(), 3);
    }

    #[test]
    #[ignore = "depende do inventário local do Windows e faz apenas leitura"]
    fn reads_real_winget_inventory() {
        let packages = fetch_packages().unwrap();
        assert!(!packages.is_empty());
        assert!(packages.iter().any(|package| !package.updatable()));
    }

    #[test]
    fn reconcile_requires_success_and_a_verified_list() {
        let pkg = |id: &str, source: &str| Package {
            name: id.into(),
            id: id.into(),
            source: source.into(),
            available: "2".into(),
            ..Default::default()
        };
        let targets = [
            pkg("App.Done", "winget"),
            pkg("App.Pending", "msstore"),
            pkg("Truncated…", "winget"),
        ];
        let fresh = [pkg("app.pending", "MSSTORE"), pkg("App.Done", "msstore")];

        let report = UpgradeReport::reconcile(&targets, Some(&fresh), true);
        assert_eq!(report.completed, ["App.Done"]);
        assert_eq!(report.pending, ["App.Pending"]);
        assert_eq!(report.unconfirmed, ["Truncated…"]);

        let failed = UpgradeReport::reconcile(&targets, Some(&fresh), false);
        assert!(failed.completed.is_empty());
        assert_eq!(failed.pending, ["App.Pending"]);
        assert_eq!(failed.unconfirmed, ["App.Done", "Truncated…"]);

        let unverified = UpgradeReport::reconcile(&targets, None, true);
        assert!(unverified.completed.is_empty());
        assert_eq!(unverified.unconfirmed.len(), targets.len());
    }

    #[test]
    fn encodes_utf16le_base64_for_powershell() {
        assert_eq!(encode_utf16le_base64("abc"), "YQBiAGMA");
    }
}
