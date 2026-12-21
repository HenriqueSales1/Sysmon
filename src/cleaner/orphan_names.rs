use super::filesystem;
use std::path::Path;
use winreg::{
    enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE},
    RegKey,
};

pub(super) fn installed_names() -> std::io::Result<Vec<String>> {
    let mut out = Vec::new();
    let uninstall = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
    let uninstall32 = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";
    for (hive, path) in [
        (HKEY_LOCAL_MACHINE, uninstall),
        (HKEY_LOCAL_MACHINE, uninstall32),
        (HKEY_CURRENT_USER, uninstall),
    ] {
        let key = match RegKey::predef(hive).open_subkey(path) {
            Ok(key) => key,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        for sub in key.enum_keys() {
            let k = key.open_subkey(sub?)?;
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
    Ok(out)
}

const NEVER_SUGGEST: &[&str] = &[
    "microsoft",
    "packages",
    "programs",
    "temp",
    "windowsapps",
    "virtualstore",
    "connecteddevicesplatform",
    "publishers",
    "comms",
    "d3dscache",
    "crashdumps",
    "tempstate",
    "placeholdertilelogofolder",
    "diagnostics",
    "peernetworking",
    "elevateddiagnostics",
    "apps",
    "history",
];

pub(super) fn is_protected_orphan_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    name.starts_with('.') || NEVER_SUGGEST.contains(&lower.as_str())
}
