//! System tray icon (Open / Quit), hiding and showing Lumen's window, and "Start with Windows".

use std::sync::{Arc, OnceLock};

use windows::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, WAIT_TIMEOUT, WPARAM},
        System::{
            LibraryLoader::GetModuleHandleW,
            Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW},
            Threading::{CreateMutexW, GetCurrentProcessId, WaitForSingleObject},
        },
        UI::{
            Shell::{NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW},
            WindowsAndMessaging::{
                AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DispatchMessageW, EnumWindows, GetCursorPos, GetMessageW,
                GetWindowThreadProcessId, HWND_MESSAGE, IDI_APPLICATION, IsWindowVisible, LoadIconW, MF_SEPARATOR, MF_STRING, MSG, RegisterClassW, SW_HIDE,
                SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindow, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WM_APP, WM_LBUTTONUP,
                WM_RBUTTONUP, WNDCLASSW, GetWindowTextW, InternalGetWindowText, IsIconic, AllowSetForegroundWindow, FindWindowExW, PostMessageW,
            },
        },
    },
};
use windows_core::{HSTRING, PCWSTR, w};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    Open,
    Quit,
    /// A jump list task: 1-based index into `taskbar::JUMPS`.
    Go(usize),
}

const CALLBACK: u32 = WM_APP + 1;
const ID_OPEN: usize = 1;
const ID_QUIT: usize = 2;

static HANDLER: OnceLock<Arc<dyn Fn(TrayEvent) + Send + Sync>> = OnceLock::new();

/// Show the tray icon (once per process). `on_event` runs on the tray thread; forward it.
pub fn start(tooltip: &str, on_event: impl Fn(TrayEvent) + Send + Sync + 'static) {
    if HANDLER.set(Arc::new(on_event)).is_err() {
        return;
    }
    let tip = tooltip.to_owned();
    std::thread::Builder::new()
        .name("tray".into())
        .spawn(move || unsafe {
            let Ok(module) = GetModuleHandleW(None) else { return };
            let class = w!("LumenTray");
            let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: module.into(), lpszClassName: class, ..Default::default() };
            RegisterClassW(&wc);
            let Ok(hwnd) = CreateWindowExW(Default::default(), class, w!("Lumen tray"), Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(module.into()), None) else { return };
            // The exe's own icon (resource 1) if it has one, else Windows' default app icon.
            let icon = LoadIconW(Some(module.into()), PCWSTR(1 as _)).or_else(|_| LoadIconW(None, IDI_APPLICATION)).unwrap_or_default();
            let mut nid = NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: 1, uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP, uCallbackMessage: CALLBACK, hIcon: icon, ..Default::default() };
            for (i, c) in tip.encode_utf16().take(nid.szTip.len() - 1).enumerate() {
                nid.szTip[i] = c;
            }
            let _ = Shell_NotifyIconW(NIM_ADD, &nid);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        })
        .expect("spawn tray thread");
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == CALLBACK {
        let event = (lparam.0 & 0xFFFF) as u32;
        let send = |e| {
            if let Some(h) = HANDLER.get() {
                h(e);
            }
        };
        if event == WM_LBUTTONUP {
            send(TrayEvent::Open);
            // A second launch from the jump list passes its target along.
            if (1..=crate::taskbar::JUMPS.len()).contains(&wparam.0) {
                send(TrayEvent::Go(wparam.0));
            }
        } else if event == WM_RBUTTONUP {
            unsafe {
                if let Ok(menu) = CreatePopupMenu() {
                    let _ = AppendMenuW(menu, MF_STRING, ID_OPEN, w!("Open taqueria"));
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
                    let _ = AppendMenuW(menu, MF_STRING, ID_QUIT, w!("Quit"));
                    let mut p = POINT::default();
                    let _ = GetCursorPos(&mut p);
                    // Needed so the menu closes when clicking elsewhere.
                    let _ = SetForegroundWindow(hwnd);
                    let picked = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, Some(0), hwnd, None).0 as usize;
                    let _ = DestroyMenu(menu);
                    match picked {
                        ID_OPEN => send(TrayEvent::Open),
                        ID_QUIT => send(TrayEvent::Quit),
                        _ => {}
                    }
                }
            }
        }
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// The main window: this process's top-level window titled [`crate::APP_NAME`].
pub(crate) fn main_window() -> Option<HWND> {
    struct Find {
        pid: u32,
        found: Option<HWND>,
    }
    unsafe extern "system" fn each(hwnd: HWND, l: LPARAM) -> windows::core::BOOL {
        let f = unsafe { &mut *(l.0 as *mut Find) };
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if pid == f.pid {
            let mut buf = [0u16; 16];
            // Not `GetWindowTextW`: that asks the window and waits for its answer, and the hidden ones
            // of Windows' video player can take seconds, or never answer.
            let n = unsafe { InternalGetWindowText(hwnd, &mut buf) } as usize;
            if String::from_utf16_lossy(&buf[..n]) == crate::APP_NAME {
                f.found = Some(hwnd);
                return false.into();
            }
        }
        true.into()
    }
    let mut f = Find { pid: unsafe { GetCurrentProcessId() }, found: None };
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut f as *mut Find as isize));
    }
    f.found
}

/// One taqueria at a time. Returns `false` if another one is running: unless `quiet`, it's asked to
/// show its window (as if its tray icon were clicked) and this one should exit. An account switch
/// (`wait`) starts while the old process is still quitting, so it waits for it instead (up to 10 s).
/// So does opening it again right after closing it: Windows can take seconds to clear the old one away.
pub fn claim_single_instance(wait: bool, quiet: bool) -> bool {
    unsafe {
        // Held (leaked) for the life of the process; Windows releases it when we exit.
        let Ok(mutex) = CreateMutexW(None, true, w!("Local\\taqueria-single-instance")) else { return true };
        if GetLastError() != ERROR_ALREADY_EXISTS {
            return true;
        }
        if wait {
            // Signalled or abandoned: either way the old process has let go.
            let _ = WaitForSingleObject(mutex, 10_000);
            return true;
        }
        for _ in 0..100 {
            if let Ok(tray) = FindWindowExW(Some(HWND_MESSAGE), None, w!("LumenTray"), None) {
                if !quiet {
                    // We were launched by the user, so we may hand them the foreground.
                    let mut pid = 0u32;
                    GetWindowThreadProcessId(tray, Some(&mut pid));
                    let _ = AllowSetForegroundWindow(pid);
                    let _ = PostMessageW(Some(tray), CALLBACK, WPARAM(crate::taskbar::go_arg()), LPARAM(WM_LBUTTONUP as isize));
                }
                return false;
            }
            // No tray icon: that one is quitting (it lets go, and we're the one) or still starting.
            if WaitForSingleObject(mutex, 100) != WAIT_TIMEOUT {
                return true;
            }
        }
        false
    }
}

/// The Downloads folder, wherever Windows has it (it can be moved to another drive).
pub fn downloads_dir() -> Option<std::path::PathBuf> {
    use windows::Win32::{System::Com::CoTaskMemFree, UI::Shell::{FOLDERID_Downloads, KF_FLAG_DEFAULT, SHGetKnownFolderPath}};
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok()?;
        let dir = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        dir.map(Into::into)
    }
}

/// Hide Lumen's window (it keeps running in the tray).
pub fn hide_main_window() {
    if let Some(h) = main_window() {
        unsafe {
            let _ = ShowWindow(h, SW_HIDE);
        }
    }
}

/// Bring Lumen's window back from the tray (or from minimized).
pub fn show_main_window() {
    if let Some(h) = main_window() {
        unsafe {
            let _ = ShowWindow(h, if IsIconic(h).as_bool() { SW_RESTORE } else { SW_SHOW });
            let _ = SetForegroundWindow(h);
        }
    }
}

pub fn main_window_visible() -> bool {
    main_window().is_some_and(|h| unsafe { IsWindowVisible(h).as_bool() })
}

/// Visible and not minimized. Cheap enough to ask on a timer: the window is looked up once.
pub fn main_window_on_screen() -> bool {
    static MAIN: std::sync::OnceLock<isize> = std::sync::OnceLock::new();
    let h = MAIN.get().copied().or_else(|| main_window().map(|h| *MAIN.get_or_init(|| h.0 as isize)));
    h.map(|h| HWND(h as *mut _)).is_some_and(|h| unsafe { IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() })
}

/// Paint the window frame's own edges (border, resize area) dark or light to match the app's theme,
/// not the system's, so a dark app never sits in a white frame.
pub fn set_dark_frame(dark: bool) {
    use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
    let Some(hwnd) = main_window() else { return };
    let on = windows::core::BOOL::from(dark);
    // SAFETY: `on` is a BOOL that outlives the call and the size matches.
    let _ = unsafe { DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &on as *const _ as _, std::mem::size_of_val(&on) as u32) };
}

/// Windows' own backdrop materials (22H2 and later). `None` clears it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Material {
    None,
    Mica,
    MicaAlt,
    Acrylic,
}

/// Put `m` behind the main window. `false` where this Windows has no such materials.
pub fn set_material(m: Material) -> bool {
    use windows::Win32::Graphics::Dwm::{DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMSBT_TABBEDWINDOW, DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DwmSetWindowAttribute};
    let Some(hwnd) = main_window() else { return false };
    let kind = match m {
        Material::None => DWMSBT_NONE,
        Material::Mica => DWMSBT_MAINWINDOW,
        Material::MicaAlt => DWMSBT_TABBEDWINDOW,
        Material::Acrylic => DWMSBT_TRANSIENTWINDOW,
    };
    // SAFETY: `kind` outlives the call and the size matches.
    unsafe { DwmSetWindowAttribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &kind as *const _ as _, std::mem::size_of_val(&kind) as u32) }.is_ok()
}

/// This Windows has the backdrop materials (build 22621, Windows 11 22H2, or later).
pub fn has_materials() -> bool {
    static HAS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *HAS.get_or_init(|| {
        let mut buf = [0u16; 16];
        let mut len = std::mem::size_of_val(&buf) as u32;
        // SAFETY: `buf` / `len` outlive the call and `len` is the size of `buf` in bytes.
        let r = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"), w!("CurrentBuildNumber"), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut len)) };
        r.is_ok() && String::from_utf16_lossy(&buf).trim_end_matches('\0').parse::<u32>().is_ok_and(|b| b >= 22621)
    })
}

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// Start Lumen (hidden in the tray) when you sign in to Windows, or stop doing so.
pub fn set_start_with_windows(on: bool) -> Result<(), String> {
    let key = HSTRING::from(RUN_KEY);
    unsafe {
        if on {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let cmd = format!("\"{}\" --background", exe.display());
            let wide: Vec<u16> = cmd.encode_utf16().chain(Some(0)).collect();
            // Older builds registered it as "Lumen": drop that one so it never starts twice.
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &key, &HSTRING::from("Lumen"));
            let r = RegSetKeyValueW(HKEY_CURRENT_USER, &key, &HSTRING::from(crate::APP_NAME), REG_SZ.0, Some(wide.as_ptr().cast()), (wide.len() * 2) as u32);
            if r.is_err() { Err(format!("registry: {r:?}")) } else { Ok(()) }
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &key, &HSTRING::from("Lumen"));
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &key, &HSTRING::from(crate::APP_NAME));
            Ok(())
        }
    }
}

/// Hide WebView2's own "… is sharing your screen · Stop sharing / Hide" bar (what its Hide link
/// does). Only visible top-level windows of taqueria's own WebView2 processes. `true` once hidden.
/// The title is English on every Windows: `host::create` sets the browser's language.
pub fn hide_share_bar() -> bool {
    struct Find {
        pids: Vec<u32>,
        hidden: bool,
    }
    unsafe extern "system" fn each(hwnd: HWND, l: LPARAM) -> windows::core::BOOL {
        let f = unsafe { &mut *(l.0 as *mut Find) };
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if f.pids.contains(&pid) && unsafe { IsWindowVisible(hwnd) }.as_bool() {
            let mut buf = [0u16; 128];
            let n = unsafe { GetWindowTextW(hwnd, &mut buf) } as usize;
            if String::from_utf16_lossy(&buf[..n]).to_lowercase().contains("sharing your screen") {
                unsafe {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                f.hidden = true;
            }
        }
        true.into()
    }
    let me = unsafe { GetCurrentProcessId() };
    let mut f = Find { pids: crate::memory::ours().into_iter().filter(|p| *p != me).collect(), hidden: false };
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut f as *mut Find as isize));
    }
    f.hidden
}
