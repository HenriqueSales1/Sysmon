  use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;

use eframe::egui;
use windows_sys::Win32::System::Threading::{CREATE_NEW_CONSOLE, CREATE_NO_WINDOW};

const NO_APPLICATIONS_FOUND: i32 = 0x8A15_0014u32 as i32;
const UPDATE_NOT_APPLICABLE: i32 = 0x8A15_002Bu32 as i32;

#[derive(Clone, Debug, Default)]
pub struct Package {
    pub name: String,
    pub id: String,
    pub version: String,
    pub available: String,
    pub source: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Status {
    #[default]
    Idle,
    Checking,
         Upgrading,
    VerifyingUpgrade,
}

#[derive(Clone, Debug, Default)]
pub struct UpgradeReport {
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
                Some(packages) if packages.iter().any(|pkg| {
                    pkg.id.eq_ignore_ascii_case(&target.id) && pkg.source.eq_ignore_ascii_case(&target.source)
                }) => report.pending.push(name),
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
    row[start..end].iter().collect::<String>().trim().to_string()
}

  pub fn parse_upgrade_table(text: &str) -> Result<Vec<Package>, String> {
    let lines: Vec<&str> = text
        .lines()
        .map(|l| l.rsplit('\r').next().unwrap_or(""))
        .collect();

    let Some(sep) = lines
        .iter()
        .position(|l| l.trim().len() >= 10 && l.trim().chars().all(|c| c == '-'))
    else {
        return Ok(vec![]);
    };
    if sep == 0 {
        return Ok(vec![]);
    }

    let header: Vec<char> = lines[sep - 1].chars().collect();
    let starts = column_starts(&header);
    if starts.len() < 4 {
        return Err("Formato inesperado na saída do winget.".into());
    }

    let mut out = Vec::new();
    for line in &lines[sep + 1..] {
        if line.trim().is_empty() {
            break;
        }
        let row: Vec<char> = line.chars().collect();
        let id_start = starts[1];
        if row.len() <= id_start || row[id_start - 1] != ' ' || row[id_start] == ' ' {
            break;
        }
        let col = |i: usize| field(&row, starts[i], starts.get(i + 1).copied());
        out.push(Package {
            name: col(0),
            id: col(1),
            version: col(2),
            available: col(3),
            source: if starts.len() > 4 { col(4) } else { String::new() },
        });
    }
    Ok(out)
}


fn fetch_packages() -> Result<Vec<Package>, String> {
    let out = crate::sysutil::winget_path().and_then(|winget| Command::new(winget)
        .args(["upgrade", "--accept-source-agreements", "--disable-interactivity"])
        .stdin(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output())
        .map_err(|_| "Não foi possível abrir o WinGet. Verifique se o Instalador de Aplicativo está instalado.".to_string())?;

    if matches!(out.status.code(), Some(NO_APPLICATIONS_FOUND | UPDATE_NOT_APPLICABLE)) {
        return Ok(Vec::new());
    }
    if !out.status.success() {
        return Err(format!("O WinGet não conseguiu verificar as atualizações ({}). Tente verificar novamente.", out.status));
    }
    parse_upgrade_table(&String::from_utf8_lossy(&out.stdout))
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
        out.push(if chunk.len() > 1 { TABLE[((n >> 6) & 0x3F) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(n & 0x3F) as usize] as char } else { '=' });
    }
    out
}

 fn run_in_terminal(h: &WingetHandle, targets: Vec<Package>, winget_args: Vec<String>) {
    let joined = winget_args.join(" ");
    let script = format!(
        "& $env:SYSMON_WINGET_PATH {joined}; $result = $LASTEXITCODE; if ($null -eq $result) {{ $result = 1 }}; if ($result -ne 0) {{ Write-Host ''; $null = Read-Host 'Pressione Enter para voltar ao Sysmon' }}; exit $result"
    );
    let encoded = encode_utf16le_base64(&script);
    let result = crate::sysutil::system_path(r"WindowsPowerShell\v1.0\powershell.exe")
        .and_then(|powershell| {
            Command::new(powershell)
                .env("SYSMON_WINGET_PATH", crate::sysutil::winget_path()?)
                .args(["-NoProfile", "-EncodedCommand", &encoded])
                .creation_flags(CREATE_NEW_CONSOLE)
                .status()
        });
    let warning = match result {
        Ok(status) if status.success() => None,
        Ok(status) => Some(format!("O WinGet informou falha ou interrupção ({status}). Revise os aplicativos pendentes antes de tentar de novo.")),
        Err(_) => Some("Não foi possível abrir o terminal da atualização.".into()),
    };
    lock(h).status = Status::VerifyingUpgrade;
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
    if !safe_token(&pkg.id) {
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
    start(h, ctx, Status::Upgrading, pkg.name.clone(), move |h| run_in_terminal(h, vec![pkg], args));
}

pub fn upgrade_all(h: &WingetHandle, ctx: &egui::Context) {
    let args = vec![
        "upgrade".into(),
        "--all".into(),
        "--silent".into(),
        "--accept-package-agreements".into(),
        "--accept-source-agreements".into(),
    ];
    let targets = lock(h).packages.clone();
    if !targets.is_empty() {
        start(h, ctx, Status::Upgrading, "Todos os aplicativos".into(), move |h| run_in_terminal(h, targets, args));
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
        let p = parse_upgrade_table(text).unwrap();
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].name, "Mozilla Firefox");
        assert_eq!(p[0].id, "Mozilla.Firefox");
        assert_eq!(p[0].version, "130.0");
        assert_eq!(p[0].available, "131.0");
        assert_eq!(p[1].id, "Git.Git");
    }

    #[test]
    fn no_table_means_no_updates() {
        assert!(parse_upgrade_table("Nenhuma atualização disponível.\n").unwrap().is_empty());
    }

    #[test]
    fn reconcile_requires_success_and_a_verified_list() {
        let pkg = |id: &str, source: &str| Package { name: id.into(), id: id.into(), source: source.into(), ..Default::default() };
        let targets = [pkg("App.Done", "winget"), pkg("App.Pending", "msstore"), pkg("Truncated…", "winget")];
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