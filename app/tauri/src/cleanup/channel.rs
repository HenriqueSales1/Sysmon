use super::walk::Stats;
use std::{
    ffi::OsString,
    fs::File,
    io::{self, Read, Write},
    os::windows::{
        ffi::OsStringExt,
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    ptr, thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{INVALID_HANDLE_VALUE, WAIT_TIMEOUT},
    Storage::FileSystem::{
        FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION,
        SECURITY_SQOS_PRESENT,
    },
    System::{
        Pipes::{
            CreateNamedPipeW, GetNamedPipeClientProcessId, GetNamedPipeServerProcessId,
            PeekNamedPipe, PIPE_REJECT_REMOTE_CLIENTS,
        },
        Threading::{
            GetProcessId, OpenProcess, QueryFullProcessImageNameW, WaitForSingleObject,
            PROCESS_QUERY_LIMITED_INFORMATION,
        },
    },
};

pub(super) const TTL: Duration = Duration::from_secs(300);
const UNAVAILABLE: &str =
    "Não foi possível conectar ao auxiliar. As categorias comuns continuam disponíveis.";

fn name(pid: u32) -> String {
    format!(r"\\.\pipe\SysmonLab-cleanup-{pid}")
}

fn server() -> io::Result<File> {
    let name: Vec<_> = name(std::process::id())
        .encode_utf16()
        .chain(Some(0))
        .collect();
    unsafe {
        let handle = CreateNamedPipeW(
            name.as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_REJECT_REMOTE_CLIENTS,
            1,
            4096,
            4096,
            0,
            ptr::null(),
        );
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        Ok(File::from_raw_handle(handle))
    }
}

fn check_client(pipe: &File, pid: u32) -> bool {
    let mut actual = 0;
    unsafe { GetNamedPipeClientProcessId(pipe.as_raw_handle(), &mut actual) != 0 && actual == pid }
}

pub(super) fn launch() -> Result<File, &'static str> {
    launch_with(crate::elevation::cleanup)
}

pub(super) fn launch_with(
    start_worker: impl FnOnce() -> Result<OwnedHandle, &'static str>,
) -> Result<File, &'static str> {
    let pipe = server().map_err(|_| UNAVAILABLE)?;
    let process = start_worker()?;
    let pid = unsafe { GetProcessId(process.as_raw_handle()) };
    let start = Instant::now();
    while pid != 0 && start.elapsed() < Duration::from_secs(15) {
        if check_client(&pipe, pid) {
            return Ok(pipe);
        }
        if unsafe { WaitForSingleObject(process.as_raw_handle(), 40) } != WAIT_TIMEOUT {
            break;
        }
    }
    Err(UNAVAILABLE)
}

pub(super) fn connect(pid: u32) -> io::Result<File> {
    let pipe = File::options()
        .read(true)
        .write(true)
        .security_qos_flags(SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION)
        .open(name(pid))?;
    let mut server_pid = 0;
    unsafe {
        if GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut server_pid) == 0
            || server_pid != pid
        {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let process = OwnedHandle::from_raw_handle(handle);
        let mut buf = vec![0u16; 32768];
        let mut len = buf.len() as u32;
        if QueryFullProcessImageNameW(process.as_raw_handle(), 0, buf.as_mut_ptr(), &mut len) == 0
            || OsString::from_wide(&buf[..len as usize]) != std::env::current_exe()?.as_os_str()
        {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    }
    Ok(pipe)
}

pub(super) fn selection(pipe: &mut File, ttl: Duration) -> io::Result<u8> {
    let start = Instant::now();
    while start.elapsed() < ttl {
        let mut len = 0;
        if unsafe {
            PeekNamedPipe(
                pipe.as_raw_handle(),
                ptr::null_mut(),
                0,
                ptr::null_mut(),
                &mut len,
                ptr::null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        if len > 0 {
            let mut mask = [0];
            pipe.read_exact(&mut mask)?;
            if len != 1 || !(1..=7).contains(&mask[0]) {
                return Err(io::ErrorKind::InvalidData.into());
            }
            return Ok(mask[0]);
        }
        thread::sleep(Duration::from_millis(150));
    }
    Err(io::ErrorKind::TimedOut.into())
}

pub(super) fn send(pipe: &mut File, stats: &Stats) -> io::Result<()> {
    for value in [stats.bytes, stats.files, stats.skipped] {
        pipe.write_all(&value.to_le_bytes())?;
    }
    Ok(())
}

pub(super) fn receive(pipe: &mut File) -> io::Result<Stats> {
    let mut next = || -> io::Result<u64> {
        let mut buf = [0; 8];
        pipe.read_exact(&mut buf)?;
        Ok(u64::from_le_bytes(buf))
    };
    Ok(Stats {
        bytes: next()?,
        files: next()?,
        skipped: next()?,
    })
}

#[cfg(test)]
pub(super) fn pair() -> (File, File) {
    let a = server().unwrap();
    let b = connect(std::process::id()).unwrap();
    assert!(check_client(&a, std::process::id()));
    assert!(!check_client(&a, 0));
    (a, b)
}
