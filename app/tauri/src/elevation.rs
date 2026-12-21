use std::{
    ffi::OsString,
    io,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    ptr,
};
use windows_sys::Win32::{
    Foundation::{ERROR_CANCELLED, ERROR_INSUFFICIENT_BUFFER, WAIT_OBJECT_0},
    Storage::Packaging::Appx::{GetPackagePathByFullName, GetPackagesByPackageFamily},
    System::{
        Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED},
        Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE},
    },
    UI::{
        Shell::{
            ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS,
            SHELLEXECUTEINFOW,
        },
        WindowsAndMessaging::SW_HIDE,
    },
};

pub const DECLINED: &str = "Permissão de administrador recusada.";
const FAILED: &str = "Não foi possível iniciar a operação como administrador.";

fn launch(path: &Path, args: &str) -> Result<OwnedHandle, &'static str> {
    let path: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let args: Vec<_> = args.encode_utf16().chain(Some(0)).collect();
    let mut request = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: windows_sys::w!("runas"),
        lpFile: path.as_ptr(),
        lpParameters: args.as_ptr(),
        nShow: SW_HIDE,
        ..Default::default()
    };
    unsafe {
        let initialized = CoInitializeEx(ptr::null(), COINIT_APARTMENTTHREADED as u32) >= 0;
        let launched = ShellExecuteExW(&mut request);
        let error = io::Error::last_os_error().raw_os_error();
        if initialized {
            CoUninitialize();
        }
        if launched == 0 {
            return Err(if error == Some(ERROR_CANCELLED as i32) {
                DECLINED
            } else {
                FAILED
            });
        }
        if request.hProcess.is_null() {
            return Err(FAILED);
        }
        Ok(OwnedHandle::from_raw_handle(request.hProcess))
    }
}

pub fn cleanup() -> Result<OwnedHandle, &'static str> {
    launch(
        &std::env::current_exe().map_err(|_| FAILED)?,
        &format!("--cleanup-system {}", std::process::id()),
    )
}

fn packaged_winget() -> Option<PathBuf> {
    let family = windows_sys::w!("Microsoft.DesktopAppInstaller_8wekyb3d8bbwe");
    let (mut count, mut len) = (0, 0);
    unsafe {
        if GetPackagesByPackageFamily(
            family,
            &mut count,
            ptr::null_mut(),
            &mut len,
            ptr::null_mut(),
        ) != ERROR_INSUFFICIENT_BUFFER
        {
            return None;
        }
        let mut names = vec![ptr::null_mut(); count as usize];
        let mut buf = vec![0u16; len as usize];
        if GetPackagesByPackageFamily(
            family,
            &mut count,
            names.as_mut_ptr(),
            &mut len,
            buf.as_mut_ptr(),
        ) != 0
        {
            return None;
        }
        let mut found = None;
        for name in names.into_iter().take(count as usize) {
            let mut n = 0;
            if GetPackagePathByFullName(name, &mut n, ptr::null_mut()) != ERROR_INSUFFICIENT_BUFFER
                || n < 2
            {
                continue;
            }
            let mut path = vec![0u16; n as usize];
            if GetPackagePathByFullName(name, &mut n, path.as_mut_ptr()) != 0 {
                continue;
            }
            let exe =
                PathBuf::from(OsString::from_wide(&path[..n as usize - 1])).join("winget.exe");
            if exe.is_absolute() && exe.is_file() && found.replace(exe).is_some() {
                return None;
            }
        }
        found
    }
}

pub(crate) fn parameters(p: &crate::inventory::Package) -> Result<String, String> {
    if !matches!(p.source.as_str(), "winget" | "msstore")
        || !crate::inventory::can_upgrade(p)
        || !crate::inventory::safe_token(&p.available)
    {
        return Err(
            "Não foi possível validar origem, ID e versão para a atualização elevada.".into(),
        );
    }
    Ok(crate::packages::upgrade_args(p).join(" "))
}

pub fn upgrade(p: &crate::inventory::Package) -> Result<u32, String> {
    let args = parameters(p)?;
    let exe = packaged_winget()
        .ok_or("Não foi possível identificar o WinGet registrado pelo Windows.")?;
    let process = launch(&exe, &args)?;
    let mut code = 0;
    unsafe {
        if WaitForSingleObject(process.as_raw_handle(), INFINITE) != WAIT_OBJECT_0
            || GetExitCodeProcess(process.as_raw_handle(), &mut code) == 0
        {
            return Err("Não foi possível confirmar o resultado do WinGet elevado.".into());
        }
    }
    Ok(code)
}
