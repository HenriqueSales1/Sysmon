use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

pub const RELEASES_URL: &str = "https://github.com/HenriqueSales1/Sysmon/releases/latest";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResultKind {
    Current,
    Available(String),
    Unpublished,
    Error,
}

pub fn fetch(current: &str) -> ResultKind {
    let script = r#"
        $ErrorActionPreference = 'Stop'
        try {
            $release = Invoke-RestMethod -Uri 'https://api.github.com/repos/HenriqueSales1/Sysmon/releases/latest' -TimeoutSec 10 -Headers @{ 'User-Agent' = 'Sysmon'; Accept = 'application/vnd.github+json' }
            [Console]::WriteLine($release.tag_name)
            [Console]::WriteLine($release.name)
        } catch {
            if ($_.Exception.Response -and [int]$_.Exception.Response.StatusCode -eq 404) { exit 44 }
            exit 1
        }
    "#;
    let Ok(powershell) = crate::sysutil::system_path(r"WindowsPowerShell\v1.0\powershell.exe")
    else {
        return ResultKind::Error;
    };
    let Ok(output) = Command::new(powershell)
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .stdin(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    else {
        return ResultKind::Error;
    };
    if output.status.code() == Some(44) {
        return ResultKind::Unpublished;
    }
    if !output.status.success() {
        return ResultKind::Error;
    }
    compare(&String::from_utf8_lossy(&output.stdout), current)
}

fn compare(release: &str, current: &str) -> ResultKind {
    match (release_version(release), version(current)) {
        (Some(latest), Some(current)) if latest > current => {
            let [major, minor, patch] = latest;
            ResultKind::Available(format!("v{major}.{minor}.{patch}"))
        }
        (Some(_), Some(_)) => ResultKind::Current,
        _ => ResultKind::Error,
    }
}

fn release_version(response: &str) -> Option<[u64; 3]> {
    let mut fields = response.lines().map(str::trim);
    version(fields.next()?).or_else(|| version(fields.next()?.strip_prefix("Sysmon ")?))
}

fn version(tag: &str) -> Option<[u64; 3]> {
    let mut parts = tag.trim_start_matches('v').split('.');
    let mut next = || {
        let part = parts.next()?;
        part.bytes()
            .all(|byte| byte.is_ascii_digit())
            .then(|| part.parse().ok())
            .flatten()
    };
    let version = [next()?, next()?, next()?];
    parts.next().is_none().then_some(version)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_release_against_installed_version() {
        assert_eq!(
            compare("v0.1.3\nSysmon 0.1.3", "0.2.0"),
            ResultKind::Current
        );
        assert_eq!(
            compare("v0.2.1\nSysmon", "0.2.0"),
            ResultKind::Available("v0.2.1".into())
        );
        assert_eq!(compare("invalid", "0.2.0"), ResultKind::Error);
    }

    #[test]
    fn compares_numeric_release_tags() {
        assert!(version("v0.10.0").unwrap() > version("0.9.20").unwrap());
        assert_eq!(version("v0.1.0"), version("0.1.0"));
        assert_eq!(version("v0.1.0-beta"), None);
        assert_eq!(version("preview"), None);
        assert_eq!(
            release_version("sysmon\r\nSysmon 0.1.0\r\n"),
            Some([0, 1, 0])
        );
        assert_eq!(release_version("v0.2.0\nTítulo livre"), Some([0, 2, 0]));
        assert_eq!(release_version("sysmon\nSysmon preview"), None);
    }
}
