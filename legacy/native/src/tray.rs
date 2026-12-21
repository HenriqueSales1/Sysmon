use std::cell::RefCell;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::process::{Child, Command};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon,
    AllowSetForegroundWindow, DestroyMenu, DestroyWindow, DispatchMessageW, FindWindowW, GetCursorPos, GetMessageW,
    GetWindowThreadProcessId,
    GetWindowLongPtrW, KillTimer, LoadIconW, PostMessageW, PostQuitMessage, RegisterClassW,
    RegisterWindowMessageW, SetForegroundWindow, SetTimer, SetWindowLongPtrW, TrackPopupMenu,
    TranslateMessage, CW_USEDEFAULT, GWLP_USERDATA, HICON, ICONINFO, IDI_APPLICATION,
    MF_SEPARATOR, MF_STRING, MSG, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    WM_APP, WM_CONTEXTMENU, WM_DESTROY, WM_LBUTTONDBLCLK, WM_NULL,
    WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_EX_TOOLWINDOW, WS_OVERLAPPED,
};

use crate::collector::{self, Snapshot};
use crate::shared::{Shared, SharedState};

const SIZE: usize = 32;
const MAX_TIP: usize = 127;

const TRAY_ICON_ID: u32 = 1;
const WM_TRAY_ICON: u32 = WM_APP + 1;
const WM_OPEN_PANEL: u32 = WM_APP + 2;
const TRAY_CLASS: &str = "SysmonTrayWindowClass";
const TIMER_TOOLTIP: usize = 2;
const TOOLTIP_INTERVAL_MS: u32 = 2000;
const TIMER_RETRY_ADD: usize = 1;
const RETRY_INTERVAL_MS: u32 = 1000;

const IDM_OPEN: u32 = 1;
const IDM_QUIT: u32 = 2;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn icon_rgba() -> Vec<u8> {
    eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/icons/tray.png"))
        .expect("ícone Sysmon incorporado")
        .rgba
}

fn rgba_to_bgra_and_mask(rgba: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let pixels = SIZE * SIZE;
    let mut bgra = Vec::with_capacity(pixels * 4);
    let mut mask = vec![0u8; pixels / 8];
    for (idx, px) in rgba.as_chunks::<4>().0.iter().enumerate() {
        bgra.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        if px[3] == 0 {
            mask[idx / 8] |= 0x80 >> (idx % 8);
        }
    }
    (bgra, mask)
}

fn get_instance_handle() -> windows_sys::Win32::Foundation::HMODULE {
    extern "C" {
        static __ImageBase: u8;
    }
    (&raw const __ImageBase) as _
}

fn create_hicon() -> HICON {
    let (bgra, mask) = rgba_to_bgra_and_mask(&icon_rgba());
    let hicon = unsafe {
        let hbm_color = CreateBitmap(SIZE as i32, SIZE as i32, 1, 32, bgra.as_ptr() as *const _);
        let hbm_mask = CreateBitmap(SIZE as i32, SIZE as i32, 1, 1, mask.as_ptr() as *const _);
        if hbm_color.is_null() || hbm_mask.is_null() {
            if !hbm_color.is_null() {
                DeleteObject(hbm_color);
            }
            if !hbm_mask.is_null() {
                DeleteObject(hbm_mask);
            }
            std::ptr::null_mut()
        } else {
            let info = ICONINFO {
                fIcon: 1,
                xHotspot: 0,
                yHotspot: 0,
                hbmMask: hbm_mask,
                hbmColor: hbm_color,
            };
            let icon = CreateIconIndirect(&info);
            DeleteObject(hbm_color);
            DeleteObject(hbm_mask);
            icon
        }
    };
    #[cfg(debug_assertions)]
    if hicon.is_null() {
        eprintln!("[tray] CreateIconIndirect falhou: {}", std::io::Error::last_os_error());
    }
    hicon
}

     fn tooltip(s: &Snapshot) -> String {
    let mut lines = vec![format!("CPU {:.0}%", s.cpu)];

    if let Some((gpu, usage)) = s.gpus.iter().filter_map(|gpu| Some((gpu, gpu.usage?)))
        .max_by(|(_, a), (_, b)| a.total_cmp(b))
    {
        let mut line = format!("GPU {usage:.0}%");
        if let Some(temperature) = gpu.temperature {
            line += &format!(" {temperature}°C");
        }
        if let Some(used) = gpu.dedicated_used.filter(|_| gpu.dedicated_total > 0.0) {
            line += &format!(" {:.1}/{:.0}G", used, gpu.dedicated_total);
        }
        lines.push(line);
    }

    lines.push(format!("RAM {:.1}/{:.0}G", s.ram_used_gb, s.ram_total_gb));

    let mut disks: Vec<String> = s
        .disks
        .iter()
        .map(|d| format!("{} {:.0}%", d.name, d.used_pct))
        .collect();
    loop {
        let mut all = lines.clone();
        if !disks.is_empty() {
            all.push(disks.join(" "));
        }
        let text = all.join("\n");
        if text.chars().count() <= MAX_TIP || disks.is_empty() {
            return text.chars().take(MAX_TIP).collect();
        }
        disks.pop();
    }
}


 fn focus_window() -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
        ShowWindow, SW_RESTORE, SW_SHOW,
    };

    struct Search {
        exe: String,
        found: HWND,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> i32 {
        if IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        let mut title = [0u16; 64];
        let len = GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32);
        if len <= 0 || String::from_utf16_lossy(&title[..len as usize]) != crate::WINDOW_TITLE {
            return 1;
        }

        let search = &mut *(lparam as *mut Search);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 {
            return 1;
        }
        let proc_handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if proc_handle.is_null() {
            return 1;
        }
        let mut buf = [0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(proc_handle, 0, buf.as_mut_ptr(), &mut size);
        CloseHandle(proc_handle);
        if ok != 0 {
            let path = String::from_utf16_lossy(&buf[..size as usize]);
            if path.eq_ignore_ascii_case(&search.exe) {
                search.found = hwnd;
                return 0;
            }
        }
        1
    }

    let Ok(exe) = std::env::current_exe() else { return false };
    let exe_str = exe.to_string_lossy();
    let exe_clean = exe_str.strip_prefix(r"\\?\").unwrap_or(&exe_str).to_string();
    let mut search = Search { exe: exe_clean, found: std::ptr::null_mut() };

    unsafe {
        EnumWindows(Some(enum_proc), &mut search as *mut Search as LPARAM);
        if search.found.is_null() {
            return false;
        }
        ShowWindow(search.found, if IsIconic(search.found) != 0 { SW_RESTORE } else { SW_SHOW });
        SetForegroundWindow(search.found);
        true
    }
}

fn open_window(window: &mut Option<Child>, options: usize) {
    use crate::diagnostics::startup;
    startup("bandeja", "pedido de abertura recebido");
    if focus_window() {
        startup("bandeja", "janela existente localizada e acionada");
        return;
    }
    if let Some(child) = window.as_mut() {
        match child.try_wait() {
            Ok(None) => {
                startup("bandeja", format_args!("painel {} ativo sem janela localizada", child.id()));
                return;
            }
            Ok(Some(status)) => startup("bandeja", format_args!("painel {} encerrou: {status}", child.id())),
            Err(err) => startup("bandeja", format_args!("falha ao consultar painel {}: {err}", child.id())),
        }
    }
    match std::env::current_exe().and_then(|exe| {
        Command::new(exe).arg("--panel").args(crate::ui::panel_args(options)).spawn()
    }) {
        Ok(child) => {
            startup("bandeja", format_args!("painel criado pid={}", child.id()));
            unsafe { AllowSetForegroundWindow(child.id()) };
            *window = Some(child);
        }
        Err(err) => startup("bandeja", format_args!("falha ao criar painel: {err}")),
    }
}

pub fn request_open(options: usize) -> bool {
    let class = wide(TRAY_CLASS);
    unsafe {
        let hwnd = FindWindowW(class.as_ptr(), std::ptr::null());
        if hwnd.is_null() {
            return false;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != 0 {
            AllowSetForegroundWindow(pid);
        }
        PostMessageW(hwnd, WM_OPEN_PANEL, options, 0) != 0
    }
}

pub fn named_lock(name: &str) -> std::io::Result<(OwnedHandle, bool)> {
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;

    let name = wide(name);
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    let status = unsafe { GetLastError() };
    if handle.is_null() {
        return Err(std::io::Error::from_raw_os_error(status as i32));
    }
    let lock = unsafe { OwnedHandle::from_raw_handle(handle) };
    Ok((lock, status == ERROR_ALREADY_EXISTS))
}

struct TrayState {
    hwnd: HWND,
    hicon: HICON,
    owns_icon: bool,
    tooltip: String,
    added: bool,
    taskbar_created_msg: u32,
    window: Option<Child>,
    shared: SharedState,
}

impl Drop for TrayState {
    fn drop(&mut self) {
        if self.owns_icon && !self.hicon.is_null() {
            unsafe { DestroyIcon(self.hicon) };
        }
    }
}

fn fill_tip(buf: &mut [u16; 128], tip: &str) {
    buf.fill(0);
    for (dst, src) in buf.iter_mut().take(127).zip(tip.encode_utf16()) {
        *dst = src;
    }
}

fn base_nid(hwnd: HWND, hicon: HICON, flags: u32) -> NOTIFYICONDATAW {
    let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_ICON_ID;
    nid.uFlags = flags;
    nid.uCallbackMessage = WM_TRAY_ICON;
    nid.hIcon = hicon;
    nid
}

fn try_nim_add(hwnd: HWND, hicon: HICON, tip: &str, with_icon: bool) -> bool {
    let mut flags = NIF_MESSAGE | NIF_TIP;
    if with_icon && !hicon.is_null() {
        flags |= NIF_ICON;
    }
    let mut nid = base_nid(hwnd, if with_icon { hicon } else { std::ptr::null_mut() }, flags);
    fill_tip(&mut nid.szTip, tip);
    unsafe { Shell_NotifyIconW(NIM_ADD, &nid) != 0 }
}

fn add_tray_icon(state: &mut TrayState) -> bool {
    let mut ok = try_nim_add(state.hwnd, state.hicon, &state.tooltip, true);
    if !ok {
        #[cfg(debug_assertions)]
        let err1 = std::io::Error::last_os_error();
        let sys_icon = unsafe { LoadIconW(std::ptr::null_mut(), IDI_APPLICATION) };
        if !sys_icon.is_null() && try_nim_add(state.hwnd, sys_icon, &state.tooltip, true) {
            if state.owns_icon && !state.hicon.is_null() {
                unsafe { DestroyIcon(state.hicon) };
            }
            state.hicon = sys_icon;
            state.owns_icon = false;
            ok = true;
            #[cfg(debug_assertions)]
            eprintln!("[tray] ícone customizado falhou ({err1}); usando IDI_APPLICATION");
        } else {
            #[cfg(debug_assertions)]
            {
                let tray_class = wide("Shell_TrayWnd");
                let tray_hwnd = unsafe { FindWindowW(tray_class.as_ptr(), std::ptr::null()) };
                eprintln!(
                    "[tray] Shell_NotifyIconW(NIM_ADD) falhou: {err1} | Shell_TrayWnd={:?}",
                    tray_hwnd
                );
            }
        }
    }

    if ok {
        state.added = true;
        unsafe { KillTimer(state.hwnd, TIMER_RETRY_ADD) };
        #[cfg(debug_assertions)]
        eprintln!("[tray] ícone registrado na bandeja");
    } else {
        state.added = false;
        unsafe { SetTimer(state.hwnd, TIMER_RETRY_ADD, RETRY_INTERVAL_MS, None) };
    }
    ok
}

fn remove_tray_icon(state: &mut TrayState) {
    if !state.added {
        return;
    }
    let nid = base_nid(state.hwnd, std::ptr::null_mut(), 0);
    unsafe {
        Shell_NotifyIconW(NIM_DELETE, &nid);
    }
    state.added = false;
}

fn update_tooltip(state: &mut TrayState, tip: String) {
    if state.tooltip == tip {
        return;
    }
    state.tooltip = tip;
    if !state.added {
        return;
    }
    let mut nid = base_nid(state.hwnd, state.hicon, NIF_TIP);
    fill_tip(&mut nid.szTip, &state.tooltip);
    if unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) == 0 } {
        state.added = false;
        add_tray_icon(state);
    }
}

fn show_context_menu(hwnd: HWND) -> u32 {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return 0;
        }
        let open_txt = wide("Abrir");
        let quit_txt = wide("Sair");
        AppendMenuW(menu, MF_STRING, IDM_OPEN as usize, open_txt.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        AppendMenuW(menu, MF_STRING, IDM_QUIT as usize, quit_txt.as_ptr());

        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_BOTTOMALIGN | TPM_LEFTALIGN | TPM_RETURNCMD | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            0,
            hwnd,
            std::ptr::null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);

        cmd as u32
    }
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let command = if msg == WM_TRAY_ICON {
        match lparam as u32 {
            WM_LBUTTONDBLCLK => IDM_OPEN,
            WM_RBUTTONUP | WM_CONTEXTMENU => show_context_menu(hwnd),
            _ => 0,
        }
    } else {
        0
    };

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<TrayState>;
    let Some(slot) = ptr.as_ref() else {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    };
    let Ok(mut state) = slot.try_borrow_mut() else {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    };
    if command == IDM_QUIT {
        let child = state.window.take();
        drop(state);
        if let Some(mut child) = child {
            let _ = child.kill();
            let _ = child.wait();
        }
        DestroyWindow(hwnd);
        return 0;
    }
    if msg == state.taskbar_created_msg && state.taskbar_created_msg != 0 {
        state.added = false;
        add_tray_icon(&mut state);
        return 0;
    }

    match msg {
        WM_TIMER if wparam == TIMER_RETRY_ADD => {
            if !state.added {
                add_tray_icon(&mut state);
            } else {
                KillTimer(hwnd, TIMER_RETRY_ADD);
            }
            0
        }
        WM_TIMER if wparam == TIMER_TOOLTIP => {
            let tip = {
                let shared = state.shared.lock().unwrap_or_else(|e| e.into_inner());
                tooltip(&shared.latest)
            };
            update_tooltip(&mut state, tip);
            0
        }
        WM_TRAY_ICON => {
            if command == IDM_OPEN {
                open_window(&mut state.window, 0);
            }
            0
        }
        WM_OPEN_PANEL => {
            open_window(&mut state.window, wparam);
            0
        }
        WM_DESTROY => {
            KillTimer(hwnd, TIMER_RETRY_ADD);
            KillTimer(hwnd, TIMER_TOOLTIP);
            remove_tray_icon(&mut state);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            PostQuitMessage(0);
            0
        }
        _ => {
            drop(state);
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }
}

pub fn run(open: Option<usize>) -> std::io::Result<()> {
    let class_name = wide(TRAY_CLASS);
    let taskbar_msg_name = wide("TaskbarCreated");

    let shared: SharedState = Arc::new(Mutex::new(Shared::default()));
    let state = Box::new(RefCell::new(TrayState {
        hwnd: std::ptr::null_mut(),
        hicon: create_hicon(),
        owns_icon: true,
        tooltip: "Coletando dados...".to_string(),
        added: false,
        taskbar_created_msg: unsafe { RegisterWindowMessageW(taskbar_msg_name.as_ptr()) },
        window: None,
        shared: Arc::clone(&shared),
    }));

    let hwnd = unsafe {
        let hinstance = get_instance_handle();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(tray_wnd_proc),
            hInstance: hinstance,
            lpszClassName: class_name.as_ptr(),
            ..std::mem::zeroed()
        };
        if RegisterClassW(&wc) == 0 {
            return Err(std::io::Error::last_os_error());
        }

        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            std::ptr::null(),
            WS_OVERLAPPED,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        use windows_sys::Win32::Foundation::SetLastError;
        SetLastError(0);
        if SetWindowLongPtrW(hwnd, GWLP_USERDATA, (&raw const *state) as isize) == 0 {
            let error = std::io::Error::last_os_error();
            if error.raw_os_error() != Some(0) {
                DestroyWindow(hwnd);
                return Err(error);
            }
        }
        let mut setup = state.borrow_mut();
        setup.hwnd = hwnd;
        add_tray_icon(&mut setup);
        drop(setup);
        if SetTimer(hwnd, TIMER_TOOLTIP, TOOLTIP_INTERVAL_MS, None) == 0 {
            let error = std::io::Error::last_os_error();
            DestroyWindow(hwnd);
            return Err(error);
        }
        hwnd
    };

    collector::spawn(shared, Duration::from_millis(TOOLTIP_INTERVAL_MS.into()), false, |_| {});
    if let Some(options) = open {
        open_window(&mut state.borrow_mut().window, options);
    }

    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        loop {
            match GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) {
                -1 => {
                    let error = std::io::Error::last_os_error();
                    DestroyWindow(hwnd);
                    return Err(error);
                }
                0 => return Ok(()),
                _ => {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collector::DiskInfo;

    #[test]
    fn builds_bgra_and_alpha_mask() {
        let rgba = icon_rgba();
        assert_eq!(rgba.len(), SIZE * SIZE * 4);
        let (bgra, mask) = rgba_to_bgra_and_mask(&rgba);
        assert_eq!(bgra.len(), SIZE * SIZE * 4);
        assert_eq!(mask.len(), (SIZE * SIZE) / 8);
        assert_eq!(&rgba[..4], &[34, 34, 34, 255]);
        assert!(rgba.as_chunks::<4>().0.contains(&[255, 255, 255, 255]));
        assert!(mask.iter().all(|&bits| bits == 0));
    }

    #[test]
    fn creates_valid_hicon() {
        let hicon = create_hicon();
        assert!(!hicon.is_null());
        unsafe {
            assert_ne!(DestroyIcon(hicon), 0);
        }
    }

    #[test]
    fn formats_compact_tooltip() {
        let snap = Snapshot {
            cpu: 32.0,
            gpus: vec![
                crate::gpu::GpuInfo { usage: Some(12.0), ..Default::default() },
                crate::gpu::GpuInfo {
                    usage: Some(21.0),
                    temperature: Some(49),
                    dedicated_used: Some(3.4),
                    dedicated_total: 6.0,
                    ..Default::default()
                },
            ],
            ram_used_gb: 11.8,
            ram_total_gb: 16.0,
            disks: vec![
                DiskInfo { name: "C".into(), used_pct: 83.0, ..Default::default() },
                DiskInfo { name: "D".into(), used_pct: 72.0, ..Default::default() },
            ],
            ..Default::default()
        };
        let tip = tooltip(&snap);
        assert!(tip.contains("CPU 32%"));
        assert!(tip.contains("GPU 21% 49°C 3.4/6G"));
        assert!(tip.contains("C 83% D 72%"));
        assert!(tip.chars().count() <= MAX_TIP);
    }
}
