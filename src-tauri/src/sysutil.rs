use std::ffi::{OsStr, OsString};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::Security::{
    GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows_sys::Win32::UI::Shell::{
    FOLDERID_LocalAppData, FOLDERID_ProgramFiles, SHEmptyRecycleBinW, SHGetKnownFolderPath,
    SHQueryRecycleBinW, ShellExecuteW, SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND,
    SHQUERYRBINFO,
};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

pub fn system_path(relative: &str) -> io::Result<PathBuf> {
    let mut buf = [0u16; 260];
    let len = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if len == 0 {
        return Err(io::Error::last_os_error());
    }
    if len >= buf.len() {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    Ok(PathBuf::from(OsString::from_wide(&buf[..len])).join(relative))
}

pub(crate) fn known_folder(id: &windows_sys::core::GUID) -> io::Result<PathBuf> {
    let mut path = std::ptr::null_mut();
    let status = unsafe { SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut path) };
    if status < 0 || path.is_null() {
        unsafe { CoTaskMemFree(path.cast()) };
        return Err(io::Error::from(io::ErrorKind::NotFound));
    }
    let folder = unsafe {
        let len = (0..).find(|&i| *path.add(i) == 0).unwrap_or(0);
        let folder = PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(path, len)));
        CoTaskMemFree(path.cast());
        folder
    };
    Ok(folder)
}

pub fn winget_path() -> io::Result<PathBuf> {
    Ok(known_folder(&FOLDERID_LocalAppData)?.join(r"Microsoft\WindowsApps\winget.exe"))
}

pub fn program_files() -> io::Result<PathBuf> {
    known_folder(&FOLDERID_ProgramFiles)
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn is_elevated() -> bool {
    unsafe {
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut returned = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            &mut elevation as *mut _ as *mut _,
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        );
        CloseHandle(token);
        ok != 0 && elevation.TokenIsElevated != 0
    }
}

fn shell_execute(verb: &str, file: &OsStr, args: &str) -> bool {
    let (verb, args) = (wide(verb), wide(args));
    let file: Vec<_> = file.encode_wide().chain(Some(0)).collect();
    unsafe {
        let r = ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            args.as_ptr(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
        (r as usize) > 32
    }
}

pub fn open_url(url: &str) -> bool {
    shell_execute("open", OsStr::new(url), "")
}

pub fn relaunch_elevated(args: &str) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    shell_execute("runas", exe.as_os_str(), args)
}

pub fn open_disk_cleanup(drive: &str, as_admin: bool) -> bool {
    let valid = drive.len() == 1 && drive.chars().all(|c| c.is_ascii_alphabetic());
    if !valid {
        return false;
    }
    let Ok(tool) = system_path("cleanmgr.exe") else {
        return false;
    };
    shell_execute(
        if as_admin { "runas" } else { "open" },
        tool.as_os_str(),
        &format!("/d {drive}"),
    )
}

pub fn recycle_bin_info() -> Option<(u64, u64)> {
    let mut info = SHQUERYRBINFO {
        cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32,
        i64Size: 0,
        i64NumItems: 0,
    };
    let hr = unsafe { SHQueryRecycleBinW(std::ptr::null(), &mut info) };
    if hr < 0 {
        None
    } else {
        Some((info.i64Size.max(0) as u64, info.i64NumItems.max(0) as u64))
    }
}

pub fn empty_recycle_bin() -> bool {
    let hr = unsafe {
        SHEmptyRecycleBinW(
            std::ptr::null_mut(),
            std::ptr::null(),
            SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND,
        )
    };
    hr >= 0
}

pub fn move_to_recycle_bin(path: &Path) -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        FileOperation, IFileOperation, IShellItem, SHCreateItemFromParsingName, FOFX_EARLYFAILURE,
        FOFX_RECYCLEONDELETE, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING,
    };

    let path: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
            return false;
        }
        let result = (|| -> windows::core::Result<bool> {
            let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(path.as_ptr()), None)?;
            let operation: IFileOperation =
                CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
            operation.SetOperationFlags(
                FOFX_RECYCLEONDELETE
                    | FOFX_EARLYFAILURE
                    | FOF_NOERRORUI
                    | FOF_SILENT
                    | FOF_WANTNUKEWARNING,
            )?;
            operation.DeleteItem(&item, None)?;
            operation.PerformOperations()?;
            Ok(!operation.GetAnyOperationsAborted()?.as_bool())
        })();
        CoUninitialize();
        result.unwrap_or(false)
    }
}
