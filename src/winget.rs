use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;

use eframe::egui;
use windows_sys::Win32::System::Threading::{CREATE_NEW_CONSOLE, CREATE_NO_WINDOW};

const NO_APPLICATIONS_FOUND: i32 = 0x8A15_0014u32 as i32;

#[derive(Clone, Debug, Default)]
pub struct Package {
    pub name: String,
    pub id: String,
    pub version: String,
    pub available: String,
    pub source: String,
}

impl Package {
    pub fn selection_key(&self) -> (String, String) {
        (self.id.to_lowercase(), self.source.to_lowercase())
    }

    pub fn updatable(&self) -> bool {
        !self.available.is_empty()
    }
}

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
    pub checked: bool,
    pub current: String,
    pub report: Option<UpgradeReport>,
}

pub type WingetHandle = Arc<Mutex<WingetState>>;

fn lock(h: &WingetHandle) -> std::sync::MutexGuard<'_, WingetState> {
    h.lock().unwrap_or_else(|e| e.into_inner())
}

fn column_starts(header: &[char]) -> Vec<usize> {
    (0..header.len())
        .filter(|&i| header[i] != ' ' && (i == 0 || header[i - 1] == ' '))
        .collect()
}

fn field(row: &[char], start: usize, end: Option<usize>) -> String {
    if start >= row.len() {
        return String::new();
    }
    let end = end.unwrap_or(row.len()).min(row.len());
    row[start..end]
        .iter()
        .collect::<String>()
        .trim()
        .to_string()
}

fn parse_inventory(text: &str) -> Result<Vec<Package>, String> {
    let unexpected = || "O WinGet retornou uma lista em formato inesperado.".to_string();
    let lines: Vec<&str> = text
        .lines()
        .map(|l| l.rsplit('\r').next().unwrap_or(""))
        .collect();

    let Some(sep) = lines
        .iter()
        .position(|l| l.trim().len() >= 10 && l.trim().chars().all(|c| c == '-'))
    else {
        return Err(unexpected());
    };
    if sep == 0 {
        return Err(unexpected());
    }

    let header: Vec<char> = lines[sep - 1].chars().collect();
    let starts = column_starts(&header);
    let (available, source) = match starts.len() {
        3 => (None, None),
        4 => match header[starts[3]..].iter().collect::<String>().trim() {
            "Origem" | "Source" => (None, Some(3)),
            "Disponível" | "Available" => (Some(3), None),
            _ => return Err(unexpected()),
        },
        5 => (Some(3), Some(4)),
        _ => return Err(unexpected()),
    };

    let mut out = Vec::new();
    for line in &lines[sep + 1..] {
        if line.trim().is_empty() {
            continue;
        }
        let row: Vec<char> = line.chars().collect();
        let id_start = starts[1];
        if row.len() <= id_start || row[id_start - 1] != ' ' || row[id_start] == ' ' {
            if line
                .trim_start()
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_digit())
                && (line.contains("upgrades available")
                    || line.contains("atualizações disponíveis"))
            {
                continue;
            }
            return Err(unexpected());
        }
        let col = |i: usize| field(&row, starts[i], starts.get(i + 1).copied());
        out.push(Package {
            name: col(0),
            id: col(1),
            version: col(2),
            available: available.map_or_else(String::new, col),
            source: source.map_or_else(String::new, col),
        });
    }
    Ok(out)
}

fn fetch_packages() -> Result<Vec<Package>, String> {
    let out = crate::sysutil::winget_path().and_then(|winget| Command::new(winget)
        .args(["list", "--accept-source-agreements", "--disable-interactivity"])
        .stdin(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output())
        .map_err(|_| "Não foi possível abrir o WinGet. Verifique se o Instalador de Aplicativo está instalado.".to_string())?;

    if out.status.code() == Some(NO_APPLICATIONS_FOUND) {
        return Ok(Vec::new());
    }
    if !out.status.success() {
        return Err(format!(
            "O WinGet não conseguiu listar os aplicativos ({}). Tente recarregar a lista.",
            out.status
        ));
    }
    let text = std::str::from_utf8(&out.stdout)
        .map_err(|_| "O WinGet retornou uma lista com codificação inválida.")?;
    parse_inventory(text)
}

fn finish_check(s: &mut WingetState, packages: Result<Vec<Package>, String>) {
    s.status = Status::Idle;
    s.checked = true;
    match packages {
        Ok(packages) => s.packages = packages,
        Err(error) => {
            s.packages.clear();
            s.error = Some(error);
        }
    }
}

fn safe_token(t: &str) -> bool {
    t.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && t.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'))
}

fn usable_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('-')
        && !id.ends_with("...")
        && !id.contains(['…', '"', '\u{fffd}'])
        && !id.chars().any(char::is_control)
}

pub fn can_upgrade(pkg: &Package) -> bool {
    pkg.updatable() && safe_token(&pkg.id)
}

pub fn uninstallable(packages: &[Package]) -> HashMap<(String, String), bool> {
    let mut ids = HashMap::<String, usize>::new();
    let mut keys = HashMap::<(String, String), usize>::new();
    for package in packages {
        let key = package.selection_key();
        *ids.entry(key.0.clone()).or_default() += 1;
        *keys.entry(key).or_default() += 1;
    }
    keys.into_iter()
        .map(|(key, count)| {
            let unique = count == 1 && (ids[&key.0] == 1 || usable_id(&key.1));
            let allowed = unique && usable_id(&key.0);
            (key, allowed)
        })
        .collect()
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

fn uninstall_one(path: &std::path::Path, package: &Package) -> Result<(), String> {
    let mut command = Command::new(path);
    command.args(["uninstall", "--id", &package.id, "--exact", "--disable-interactivity"]);
    if usable_id(&package.source) {
        command.args(["--source", &package.source]);
    }
    let status = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|error| format!("Falha ao iniciar o WinGet ({error})."))?;
    match status.code().map(|code| code as u32) {
        Some(0) => Ok(()),
        Some(code) if code == NO_APPLICATIONS_FOUND as u32 => Err("O WinGet não encontrou o aplicativo solicitado.".into()),
        Some(5 | 0x8007_0005) => Err("O Windows negou a permissão para desinstalar.".into()),
        Some(1223 | 1602 | 0x8007_04C7) => Err("A desinstalação foi cancelada.".into()),
        Some(code) => Err(format!("O desinstalador retornou o código 0x{code:08X}.")),
        None => Err("O processo terminou sem informar o resultado.".into()),
    }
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
