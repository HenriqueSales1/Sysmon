use std::fmt::Display;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::time::SystemTime;

pub fn startup(component: &str, event: impl Display) {
    if std::env::var_os("SYSMON_DIAGNOSTICO").as_deref() != Some("1".as_ref())
        || crate::sysutil::is_elevated()
    {
        return;
    }
    let Some(base) = std::env::var_os("LOCALAPPDATA") else {
        return;
    };
    let dir = PathBuf::from(base).join("Sysmon").join("diagnostico");
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let file = dir.join(format!("{component}.log"));
    let rotate = fs::metadata(&file).is_ok_and(|m| m.len() >= 65_536);
    if let Ok(mut stream) = OpenOptions::new()
        .create(true)
        .write(true)
        .append(!rotate)
        .truncate(rotate)
        .open(file)
    {
        let time = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
        let _ = writeln!(stream, "{} pid={} {event}", time.as_millis(), std::process::id());
    }
}
