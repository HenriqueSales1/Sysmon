#[cfg(feature = "distribution")]
#[path = "../../../src/settings.rs"]
#[allow(dead_code)]
mod settings;

#[cfg(feature = "distribution")]
use std::sync::Mutex;

#[cfg(feature = "distribution")]
static WRITING: Mutex<()> = Mutex::new(());

fn legacy_tab(tab: &str) -> Option<&'static str> {
    match tab {
        "performance" | "desempenho" => Some("desempenho"),
        "processes" | "processos" => Some("processos"),
        "packages" | "atualizacoes" | "aplicativos" => Some("atualizacoes"),
        "cleanup" | "limpeza" => Some("limpeza"),
        _ => None,
    }
}

#[cfg(feature = "distribution")]
fn frontend_tab(tab: &str) -> &'static str {
    match legacy_tab(tab) {
        Some("processos") => "processes",
        Some("atualizacoes") => "packages",
        Some("limpeza") => "cleanup",
        _ => "performance",
    }
}

fn legacy_theme(theme: &str) -> Option<&'static str> {
    match theme {
        "system" | "sistema" | "auto" => Some("sistema"),
        "dark" | "escuro" => Some("escuro"),
        "light" | "claro" => Some("claro"),
        _ => None,
    }
}

#[cfg(feature = "distribution")]
pub fn initialization(first_open: bool) -> Option<String> {
    let theme = match settings::load_theme().as_deref().and_then(legacy_theme) {
        Some("escuro") => "dark",
        Some("claro") => "light",
        _ => "system",
    };
    let tab = if first_open {
        frontend_tab(&settings::load("tab").unwrap_or_default())
    } else {
        "performance"
    };
    let preferences = serde_json::json!({
        "theme": theme,
        "tab": tab,
        "collapsed": settings::load("sidebar_collapsed").as_deref() == Some("1"),
        "cores": settings::load("cores").as_deref() == Some("1")
    });
    Some(format!("window.__SYSMON_PREFERENCES__ = {preferences};"))
}

#[cfg(not(feature = "distribution"))]
pub fn initialization(_: bool) -> Option<String> {
    None
}

fn validated<'a>(key: &str, value: &'a str) -> Option<&'a str> {
    match key {
        "tab" => legacy_tab(value),
        "theme" => legacy_theme(value),
        "sidebar_collapsed" | "cores" if matches!(value, "0" | "1") => Some(value),
        _ => None,
    }
}

#[tauri::command]
pub fn save_preference(key: &str, value: &str) -> Result<(), &'static str> {
    let value = validated(key, value).ok_or("Preferência inválida.")?;
    #[cfg(feature = "distribution")]
    {
        let _guard = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        settings::save(key, value);
    }
    #[cfg(not(feature = "distribution"))]
    let _ = value;
    Ok(())
}

pub fn window_size() -> (f64, f64) {
    #[cfg(feature = "distribution")]
    if let Some((w, h)) = settings::load_window_size() {
        return (f64::from(w).max(900.0), f64::from(h).max(620.0));
    }
    (1060.0, 700.0)
}

pub fn remember_size(size: tauri::PhysicalSize<u32>, scale: f64) {
    #[cfg(feature = "distribution")]
    if size.width > 0 && size.height > 0 && scale.is_finite() && scale > 0.0 {
        let logical = size.to_logical::<f32>(scale);
        let _guard = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        settings::save_window_size(logical.width, logical.height);
    }
    #[cfg(not(feature = "distribution"))]
    let _ = (size, scale);
}

#[cfg(feature = "distribution")]
pub fn installer_mutex() -> std::io::Result<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    let handle = unsafe {
        CreateMutexW(
            std::ptr::null(),
            0,
            windows_sys::w!(r"Local\Sysmon.Tray.SingleInstance"),
        )
    };
    if handle.is_null() {
        return Err(std::io::Error::last_os_error());
    }
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_legacy_and_current_preference_values() {
        assert_eq!(validated("tab", "packages"), Some("atualizacoes"));
        assert_eq!(validated("tab", "atualizacoes"), Some("atualizacoes"));
        assert_eq!(validated("theme", "dark"), Some("escuro"));
        assert_eq!(validated("theme", "sistema"), Some("sistema"));
        assert_eq!(validated("cores", "1"), Some("1"));
        assert_eq!(validated("sidebar_collapsed", "0"), Some("0"));
        assert_eq!(validated("cores", "2"), None);
        assert_eq!(validated("tab", "invalid"), None);
        assert_eq!(validated("window", "1,1"), None);
    }

    #[cfg(feature = "distribution")]
    #[test]
    fn maps_old_tab_keys_to_web_pages() {
        assert_eq!(frontend_tab("atualizacoes"), "packages");
        assert_eq!(frontend_tab("processos"), "processes");
        assert_eq!(frontend_tab("limpeza"), "cleanup");
        assert_eq!(frontend_tab("desempenho"), "performance");
        assert_eq!(frontend_tab("unknown"), "performance");
    }
}
