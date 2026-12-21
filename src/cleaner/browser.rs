use super::catalog::{CHROMIUM_PROFILES, FIREFOX_PROFILES};
use std::{ffi::OsStr, thread, time::Duration};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

fn supported_browser(name: &OsStr) -> bool {
    CHROMIUM_PROFILES
        .iter()
        .chain(FIREFOX_PROFILES)
        .any(|&(executable, _)| name.eq_ignore_ascii_case(OsStr::new(executable)))
}

pub(super) fn close_browsers() -> bool {
    let refresh = ProcessRefreshKind::nothing().with_user(UpdateKind::OnlyIfNotSet);
    let mut system = System::new();
    if system.refresh_processes_specifics(ProcessesToUpdate::All, true, refresh) == 0 {
        return false;
    }
    let current = Pid::from_u32(std::process::id());
    let Some(user) = system.process(current).and_then(|p| p.user_id()).cloned() else {
        return false;
    };
    for process in system
        .processes()
        .values()
        .filter(|p| supported_browser(p.name()))
    {
        if process.user_id() == Some(&user) {
            use windows_sys::Win32::Foundation::CloseHandle;
            use windows_sys::Win32::System::Threading::{
                OpenProcess, TerminateProcess, PROCESS_TERMINATE,
            };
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
        let clear = !system
            .processes()
            .values()
            .any(|p| supported_browser(p.name()) && p.user_id().is_none_or(|owner| owner == &user));
        if clear && previously_clear {
            return true;
        }
        previously_clear = clear;
        thread::sleep(Duration::from_millis(100));
    }
    false
}
