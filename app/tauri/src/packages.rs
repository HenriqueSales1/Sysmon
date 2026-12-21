use crate::{inventory, sysutil};
use inventory::Package;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    sync::{Mutex, MutexGuard},
};
use tauri::{AppHandle, Manager, State};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

#[derive(Default)]
pub struct Jobs(Mutex<Session>);

#[derive(Default)]
struct Session {
    packages: Option<Vec<Package>>,
    revision: u64,
    progress: Option<String>,
    error: Option<String>,
    report: Vec<String>,
    exiting: bool,
}

impl Jobs {
    fn lock(&self) -> MutexGuard<'_, Session> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Upgrade,
    Uninstall,
}

#[derive(Serialize)]
pub struct Snapshot {
    revision: u64,
    loaded: bool,
    rows: Option<Vec<Row>>,
    progress: Option<String>,
    error: Option<String>,
    report: Vec<String>,
}

#[derive(Serialize)]
struct Row {
    name: String,
    id: String,
    source: String,
    version: String,
    available: String,
    upgrade: bool,
    uninstall: bool,
}

#[tauri::command]
pub fn packages_snapshot(state: State<'_, Jobs>, known: Option<u64>) -> Snapshot {
    let s = state.lock();
    let rows = s
        .packages
        .as_ref()
        .filter(|_| known != Some(s.revision))
        .map(|list| {
            let allowed = inventory::uninstallable(list);
            list.iter()
                .map(|p| {
                    let uninstall = actionable(p, &allowed);
                    Row {
                        name: p.name.clone(),
                        id: p.id.clone(),
                        source: p.source.clone(),
                        version: p.version.clone(),
                        available: p.available.clone(),
                        upgrade: uninstall && inventory::can_upgrade(p),
                        uninstall,
                    }
                })
                .collect()
        });
    Snapshot {
        revision: s.revision,
        loaded: s.packages.is_some(),
        rows,
        progress: s.progress.clone(),
        error: s.error.clone(),
        report: s.report.clone(),
    }
}

type Key = (String, String);
fn actionable(p: &Package, allowed: &std::collections::HashMap<Key, bool>) -> bool {
    allowed.get(&p.selection_key()) == Some(&true)
        && (p.source.is_empty() || inventory::usable_id(&p.source))
}

fn resolve(list: &[Package], keys: &[Key], action: Action) -> Result<Vec<Package>, String> {
    let allowed = inventory::uninstallable(list);
    let mut seen = HashSet::new();
    if keys.is_empty() || keys.len() > list.len() {
        return Err("Seleção inválida. Selecione os aplicativos novamente.".into());
    }
    keys.iter()
        .map(|(id, src)| {
            let key = (id.to_lowercase(), src.to_lowercase());
            list.iter()
                .find(|p| p.selection_key() == key)
                .filter(|p| {
                    seen.insert(key)
                        && actionable(p, &allowed)
                        && (!matches!(action, Action::Upgrade) || inventory::can_upgrade(p))
                })
                .cloned()
                .ok_or_else(|| {
                    "A seleção mudou ou o identificador é ambíguo. Revise a lista.".into()
                })
        })
        .collect()
}

fn ready(s: &Session) -> Result<(), String> {
    if s.exiting {
        Err("O laboratório está encerrando.".into())
    } else if s.progress.is_some() {
        Err("Já há uma operação em andamento.".into())
    } else {
        Ok(())
    }
}

fn finish(app: &AppHandle, fresh: Result<Vec<Package>, String>, report: Vec<String>) {
    let state = app.state::<Jobs>();
    let mut s = state.lock();
    s.revision += 1;
    s.progress = None;
    s.report = report;
    match fresh {
        Ok(list) => {
            s.packages = Some(list);
            s.error = None;
        }
        Err(e) => {
            s.packages = None;
            s.error = Some(e);
        }
    }
    let exiting = s.exiting;
    drop(s);
    if exiting {
        quit(app);
    }
}

pub fn quit(app: &AppHandle) {
    let state = app.state::<Jobs>();
    let mut s = state.lock();
    s.exiting = true;
    let cleaning = app.state::<crate::cleanup::Scan>().request_exit();
    if s.progress.is_none() && !cleaning {
        drop(s);
        app.exit(0);
    }
}

#[tauri::command]
pub fn packages_refresh(app: AppHandle, state: State<'_, Jobs>) -> Result<(), String> {
    let mut s = state.lock();
    ready(&s)?;
    s.progress = Some("Consultando o WinGet…".into());
    s.error = None;
    drop(s);
    std::thread::spawn(move || finish(&app, inventory::fetch_packages(), vec![]));
    Ok(())
}

pub(crate) fn upgrade_args(p: &Package) -> Vec<&str> {
    let mut args = vec![
        "upgrade",
        "--id",
        &p.id,
        "--exact",
        "--silent",
        "--disable-interactivity",
        "--accept-package-agreements",
        "--accept-source-agreements",
    ];
    if !p.source.is_empty() {
        args.extend(["--source", &p.source]);
    }
    if inventory::safe_token(&p.available) {
        args.extend(["--version", &p.available]);
    }
    args
}

fn upgrade_result(
    code: u32,
    already_admin: bool,
    retry: impl FnOnce() -> Result<u32, String>,
) -> Result<(), String> {
    let code = match code {
        740 | 0x800702E4 | 0x8A150019 if !already_admin => retry()?,
        _ => code,
    };
    match code {
        0 => Ok(()),
        1223 | 0x800704C7 | 1602 | 0x80070642 | 0x8A15010C => {
            Err("Atualização cancelada pelo usuário.".into())
        }
        740 | 0x800702E4 | 0x8A150019 => {
            Err("O WinGet ainda exige permissão de administrador.".into())
        }
        _ => Err(format!("WinGet retornou 0x{code:08X}.")),
    }
}

fn upgrade(path: &std::path::Path, p: &Package, jobs: &Jobs) -> Result<(), String> {
    let status = Command::new(path)
        .args(upgrade_args(p))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status();
    let code = match status {
        Ok(status) => status.code().ok_or("WinGet encerrou sem código.")? as u32,
        Err(e) if e.raw_os_error() == Some(740) => 740,
        Err(e) => return Err(e.to_string()),
    };
    upgrade_result(code, sysutil::is_elevated(), || {
        jobs.lock().progress = Some(format!(
            "Aguardando permissão de administrador para {}…",
            p.name
        ));
        crate::elevation::upgrade(p)
    })
}

fn result_text(
    action: Action,
    target: &Package,
    outcome: Result<(), String>,
    fresh: Option<&[Package]>,
) -> String {
    let label = format!("{} ({})", target.name, target.id);
    if let Err(e) = outcome {
        if e == crate::elevation::DECLINED || e == "Atualização cancelada pelo usuário." {
            return format!("{label} · {e}");
        }
        return format!("{label} · Falhou: {e}");
    }
    let Some(list) = fresh else {
        return format!("{label} · Sem confirmação do inventário.");
    };
    let result = match action {
        Action::Upgrade => {
            let mut matching = list
                .iter()
                .filter(|p| p.selection_key() == target.selection_key());
            match (matching.next(), matching.next()) {
                (Some(p), None)
                    if !p.version.is_empty()
                        && p.version != target.version
                        && (p.version == target.available || !p.updatable()) =>
                {
                    format!("Atualizado de {} para {}.", target.version, p.version)
                }
                (Some(_), None) => "A atualização continua pendente de confirmação.".into(),
                _ => "O WinGet não confirmou a identidade após a atualização.".into(),
            }
        }
        Action::Uninstall => {
            if list.iter().any(|p| p.id.eq_ignore_ascii_case(&target.id)) {
                "O aplicativo permanece no inventário.".into()
            } else if list.iter().any(|p| {
                !inventory::usable_id(&p.id)
                    && target
                        .id
                        .to_lowercase()
                        .starts_with(&p.id.trim_end_matches(['.', '…']).to_lowercase())
            }) {
                "Há um identificador incompleto na nova lista. Remoção sem confirmação.".into()
            } else {
                "Desinstalado.".into()
            }
        }
    };
    format!("{label} · {result}")
}

fn execute(app: AppHandle, action: Action, targets: Vec<Package>) {
    let fresh = match inventory::fetch_packages() {
        Ok(list) => list,
        Err(e) => {
            finish(
                &app,
                Err(e),
                vec!["Operação cancelada antes de alterar aplicativos.".into()],
            );
            return;
        }
    };
    let keys = targets
        .iter()
        .map(Package::selection_key)
        .collect::<Vec<_>>();
    let verified = resolve(&fresh, &keys, action);
    if !verified.is_ok_and(|list| {
        list.iter()
            .zip(&targets)
            .all(|(p, t)| p.version == t.version && p.available == t.available)
    }) {
        finish(
            &app,
            Ok(fresh),
            vec!["O inventário mudou. Selecione os aplicativos novamente.".into()],
        );
        return;
    }
    let path = sysutil::winget_path();
    let jobs = app.state::<Jobs>();
    let mut outcomes = Vec::new();
    for (i, p) in targets.iter().enumerate() {
        let verb = match action {
            Action::Upgrade => "Atualizando",
            Action::Uninstall => "Desinstalando",
        };
        jobs.lock().progress = Some(format!(
            "{verb} {} ({} de {})…",
            p.name,
            i + 1,
            targets.len()
        ));
        let outcome = path
            .as_ref()
            .map_err(|e| e.to_string())
            .and_then(|path| match action {
                Action::Upgrade => upgrade(path, p, &jobs),
                Action::Uninstall => inventory::uninstall_one(path, p),
            });
        outcomes.push(outcome);
    }
    jobs.lock().progress = Some("Conferindo o inventário…".into());
    let fresh = inventory::fetch_packages();
    let report = targets
        .iter()
        .zip(outcomes)
        .map(|(p, o)| result_text(action, p, o, fresh.as_deref().ok()))
        .collect();
    finish(&app, fresh, report);
}

#[tauri::command]
pub fn packages_apply(
    app: AppHandle,
    state: State<'_, Jobs>,
    action: Action,
    keys: Vec<Key>,
    revision: u64,
) -> Result<(), String> {
    let mut s = state.lock();
    ready(&s)?;
    if s.revision != revision {
        return Err("O inventário mudou. Revise a seleção.".into());
    }
    let targets = resolve(s.packages.as_deref().unwrap_or_default(), &keys, action)?;
    s.progress = Some("Validando a seleção no WinGet…".into());
    s.report.clear();
    drop(s);
    std::thread::spawn(move || execute(app, action, targets));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn target() -> Package {
        Package {
            name: "Teste".into(),
            id: "A.Teste".into(),
            source: "winget".into(),
            version: "1".into(),
            available: "2".into(),
        }
    }
    #[test]
    fn rejects_duplicates_wrong_source_and_ineligible_updates() {
        let p = target();
        let key = p.selection_key();
        let list = [p.clone(), p.clone()];
        for action in [Action::Uninstall, Action::Upgrade] {
            assert!(resolve(&list, std::slice::from_ref(&key), action).is_err());
            assert!(resolve(&list[..1], &[(key.0.clone(), "msstore".into())], action).is_err());
            assert!(resolve(&list[..1], &[key.clone(), key.clone()], action).is_err());
            assert_eq!(
                resolve(&list[..1], std::slice::from_ref(&key), action)
                    .unwrap()
                    .len(),
                1
            );
        }
        let current = Package {
            available: String::new(),
            ..p
        };
        assert!(resolve(&[current], &[key], Action::Upgrade).is_err());
    }
    #[test]
    fn requires_command_and_inventory_evidence_per_target() {
        let p = target();
        let updated = Package {
            version: "2".into(),
            available: String::new(),
            ..p.clone()
        };
        assert!(result_text(Action::Upgrade, &p, Ok(()), Some(&[updated]))
            .contains("Atualizado de 1 para 2"));
        assert!(result_text(Action::Upgrade, &p, Ok(()), Some(&[])).contains("não confirmou"));
        assert!(
            result_text(Action::Upgrade, &p, Ok(()), Some(std::slice::from_ref(&p)))
                .contains("pendente")
        );
        assert!(result_text(Action::Uninstall, &p, Ok(()), Some(&[])).contains("Desinstalado"));
        assert!(result_text(Action::Uninstall, &p, Ok(()), None).contains("Sem confirmação"));
        assert!(
            result_text(Action::Uninstall, &p, Err("cancelada".into()), Some(&[]))
                .contains("Falhou")
        );
        assert!(result_text(
            Action::Uninstall,
            &p,
            Ok(()),
            Some(std::slice::from_ref(&p))
        )
        .contains("permanece"));
    }

    #[test]
    fn elevation_only_once_on_explicit_requirement() {
        for code in [740, 0x800702E4, 0x8A150019] {
            assert!(upgrade_result(code, false, || Ok(0)).is_ok());
            assert!(upgrade_result(code, true, || panic!()).is_err());
            assert!(upgrade_result(code, false, || Ok(code)).is_err());
            assert_eq!(
                upgrade_result(code, false, || Err(crate::elevation::DECLINED.into())).unwrap_err(),
                crate::elevation::DECLINED
            );
        }
        for code in [
            0, 5, 0x80070005, 0x8A150056, 0x8A15010C, 1223, 0x800704C7, 1602,
        ] {
            assert_eq!(upgrade_result(code, false, || panic!()).is_ok(), code == 0);
        }
    }

    #[test]
    fn elevated_upgrades_are_exact_and_pinned() {
        let mut p = target();
        assert_eq!(crate::elevation::parameters(&p).unwrap(),"upgrade --id A.Teste --exact --silent --disable-interactivity --accept-package-agreements --accept-source-agreements --source winget --version 2");
        for source in ["", "other", "winget --all"] {
            p.source = source.to_owned();
            assert!(crate::elevation::parameters(&p).is_err());
        }
        p.source = "winget".to_owned();
        p.available = "2 --all".to_owned();
        assert!(crate::elevation::parameters(&p).is_err());
        p.available = "2".to_owned();
        p.id = "--all".to_owned();
        assert!(crate::elevation::parameters(&p).is_err());
    }
}
