use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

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

fn upgrade_summary(line: &str) -> bool {
    let Some((count, label)) = line.trim().trim_end_matches('.').split_once(' ') else {
        return false;
    };
    !count.is_empty()
        && count.bytes().all(|c| c.is_ascii_digit())
        && matches!(
            label,
            "upgrade available"
                | "upgrades available"
                | "atualização disponível"
                | "atualizações disponíveis"
        )
}

pub(crate) fn parse_inventory(text: &str) -> Result<Vec<Package>, String> {
    let invalid_header =
        |line: usize| format!("Cabeçalho de colunas do WinGet não reconhecido na linha {line}.");
    let lines: Vec<&str> = text
        .lines()
        .map(|l| l.rsplit('\r').next().unwrap_or(""))
        .collect();

    let Some(sep) = lines
        .iter()
        .position(|l| l.trim().len() >= 10 && l.trim().chars().all(|c| c == '-'))
    else {
        return Err("Separador da tabela ausente na saída do WinGet.".into());
    };
    if sep == 0 {
        return Err("Cabeçalho ausente antes da tabela do WinGet.".into());
    }

    let header: Vec<char> = lines[sep - 1].chars().collect();
    let starts = column_starts(&header);
    let (available, source) = match starts.len() {
        3 => (None, None),
        4 => match header[starts[3]..].iter().collect::<String>().trim() {
            "Origem" | "Source" => (None, Some(3)),
            "Disponível" | "Available" => (Some(3), None),
            _ => return Err(invalid_header(sep)),
        },
        5 => (Some(3), Some(4)),
        _ => return Err(invalid_header(sep)),
    };

    let mut out = Vec::new();
    for (index, line) in lines.iter().enumerate().skip(sep + 1) {
        if line.trim().is_empty() || upgrade_summary(line) {
            continue;
        }
        let row: Vec<char> = line.chars().collect();
        let id_start = starts[1];
        if row.len() <= id_start
            || row[id_start - 1] != ' '
            || row[id_start] == ' '
            || row.get(starts[2] - 1).is_some_and(|c| *c != ' ')
        {
            return Err(format!(
                "Colunas desalinhadas ou incompletas na linha {} da saída do WinGet.",
                index + 1
            ));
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

pub(crate) fn fetch_packages() -> Result<Vec<Package>, String> {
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

pub(crate) fn safe_token(t: &str) -> bool {
    t.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && t.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'))
}

pub(crate) fn usable_id(id: &str) -> bool {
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

pub(crate) fn uninstall_one(path: &std::path::Path, package: &Package) -> Result<(), String> {
    let mut command = Command::new(path);
    command.args([
        "uninstall",
        "--id",
        &package.id,
        "--exact",
        "--disable-interactivity",
    ]);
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
        Some(code) if code == NO_APPLICATIONS_FOUND as u32 => {
            Err("O WinGet não encontrou o aplicativo solicitado.".into())
        }
        Some(5 | 0x8007_0005) => Err("O Windows negou a permissão para desinstalar.".into()),
        Some(1223 | 1602 | 0x8007_04C7) => Err("A desinstalação foi cancelada.".into()),
        Some(code) => Err(format!("O desinstalador retornou o código 0x{code:08X}.")),
        None => Err("O processo terminou sem informar o resultado.".into()),
    }
}
