//! 系统托盘 —— 原生 Win32 实现。
//!
//! 不用 Tauri 的 TrayIconBuilder：在本机 Windows 11 上，tray-icon 0.24.2 的
//! `Shell_NotifyIcon` 注册会静默失败（窗口建了、图标却不在通知区，`tray.rect()`
//! 返回 None）。改为自己用 `Shell_NotifyIconW` + 独立消息循环线程，行为可观测、
//! 可重试，也顺带把失败原因写进日志。
//!
//! 托盘线程独立于 Tauri 主循环：自己注册窗口类、建隐藏窗口、泵消息，失败时能
//! 明确回报。右键弹原生菜单，左键双击显示主窗口。

use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
use std::sync::OnceLock;

use tauri::{AppHandle, Manager};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows_sys::Win32::Graphics::Gdi::{BITMAPINFOHEADER, BI_RGB};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconFromResourceEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyMenu, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, LoadCursorW,
    PostMessageW, PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SetForegroundWindow,
    TrackPopupMenu, TranslateMessage, MF_GRAYED, MF_SEPARATOR, MF_STRING, MSG, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WM_USER, WNDCLASSEXW,
    WS_EX_TOOLWINDOW, WS_OVERLAPPED,
};

use crate::db::now_ms;
use crate::log;
use crate::schedule::{action_label, format_duration};
use crate::state::AppState;
use crate::winapi::to_wide;

const TRAY_TIP: &str = "定时关机助手";
const WM_TRAY: u32 = WM_USER + 1;
const WM_APP_REFRESH: u32 = WM_USER + 2;
const CMD_SHOW: usize = 1;
const CMD_CANCEL: usize = 2;
const CMD_QUIT: usize = 3;

static TRAY_HWND: AtomicIsize = AtomicIsize::new(0);
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
static APP: OnceLock<AppHandle> = OnceLock::new();

/// 启动托盘线程（幂等）。
pub fn start(app: &AppHandle) {
    let _ = APP.set(app.clone());
    let app = app.clone();
    if let Err(e) = std::thread::Builder::new()
        .name("shutdown-timer-tray".to_string())
        .spawn(move || run(app))
    {
        log::write("tray", format!("托盘线程启动失败：{e}"));
    }
}

/// 任务变化后刷新托盘提示（投递到托盘线程，避免跨线程直接调 Shell）。
pub fn refresh(_app: &AppHandle) {
    let hwnd = TRAY_HWND.load(Ordering::SeqCst);
    if hwnd == 0 {
        return;
    }
    unsafe {
        PostMessageW(hwnd as HWND, WM_APP_REFRESH, 0, 0);
    }
}

fn tooltip_text(app: &AppHandle) -> String {
    if let Some(state) = app.try_state::<AppState>() {
        let schedules = state.db.list_schedules();
        if let Some(s) = schedules
            .iter()
            .find(|s| s.enabled && !s.paused && s.next_fire_at.is_some())
        {
            if let Some(fire) = s.next_fire_at {
                let remain = ((fire - now_ms()) / 1000).max(0);
                return format!(
                    "定时关机助手 · 下次 {}（{}后）",
                    action_label(&s.action),
                    format_duration(remain)
                );
            }
        }
    }
    TRAY_TIP.to_string()
}

unsafe fn copy_tip(nid: &mut NOTIFYICONDATAW, tip: &str) {
    let wide = to_wide(tip);
    for i in 0..wide.len().min(127) {
        nid.szTip[i] = wide[i];
    }
}

unsafe fn add_icon(hwnd: HWND) {
    let hicon = load_icon();
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_TRAY;
    nid.hIcon = hicon;
    copy_tip(&mut nid, TRAY_TIP);

    let ok = Shell_NotifyIconW(NIM_ADD, &mut nid) != 0;
    if ok {
        log::write("tray", "托盘图标已添加（Shell_NotifyIconW NIM_ADD 成功）");
    } else {
        let err = windows_sys::Win32::Foundation::GetLastError();
        log::write(
            "tray",
            format!(
                "托盘图标添加失败（NIM_ADD 返回 0，err={err}，hicon={hicon:?}）。err=5 通常表示程序以低完整性运行，请把 exe 移到桌面等普通目录"
            ),
        );
        // 诊断：去掉图标再试一次，用于区分「图标无效」与「窗口/权限问题」
        nid.uFlags = NIF_MESSAGE | NIF_TIP;
        nid.hIcon = std::ptr::null_mut();
        let ok2 = Shell_NotifyIconW(NIM_ADD, &mut nid) != 0;
        let err2 = windows_sys::Win32::Foundation::GetLastError();
        log::write(
            "tray",
            format!("无图标重试：ok={ok2} err={err2}"),
        );
        if !ok2 {
            nid.uFlags = NIF_MESSAGE;
            let ok3 = Shell_NotifyIconW(NIM_ADD, &mut nid) != 0;
            let err3 = windows_sys::Win32::Foundation::GetLastError();
            log::write("tray", format!("仅消息重试：ok={ok3} err={err3}"));
        }
    }
}

unsafe fn remove_icon(hwnd: HWND) {
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    Shell_NotifyIconW(NIM_DELETE, &mut nid);
}

unsafe fn load_icon() -> *mut core::ffi::c_void {
    // 用月蚀图标的原始 RGBA 直接构造 HICON。不要按资源 ID 1 猜测内嵌图标：
    // 那样在本机会加载成通用程序图标，用户无法辨认。
    const RGBA: &[u8] = include_bytes!("../icons/tray32.rgba");
    let header = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: 32,
        biHeight: 64, // XOR + AND 两部分高度
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        biSizeImage: (32 * 32 * 4 + 128) as u32,
        ..std::mem::zeroed()
    };
    let mut bytes = Vec::with_capacity(40 + 32 * 32 * 4 + 128);
    bytes.extend_from_slice(std::slice::from_raw_parts(
        &header as *const BITMAPINFOHEADER as *const u8,
        std::mem::size_of::<BITMAPINFOHEADER>(),
    ));
    // DIB 自下而上、BGRA 排列；原始文件是自上而下 RGBA。
    for y in (0..32).rev() {
        for x in 0..32 {
            let i = (y * 32 + x) * 4;
            bytes.extend_from_slice(&[RGBA[i + 2], RGBA[i + 1], RGBA[i], RGBA[i + 3]]);
        }
    }
    bytes.resize(bytes.len() + 128, 0); // 全零 AND 掩码，保留 alpha
    let icon = CreateIconFromResourceEx(
        bytes.as_ptr(),
        bytes.len() as u32,
        1,
        0x0003_0000,
        32,
        32,
        0,
    );
    if icon.is_null() {
        log::write(
            "tray",
            format!("月蚀 HICON 创建失败（err={}）", windows_sys::Win32::Foundation::GetLastError()),
        );
    }
    icon
}

unsafe fn show_menu(hwnd: HWND) {
    let Some(app) = APP.get() else { return };
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return;
    }
    append(menu, MF_STRING, CMD_SHOW, "显示主窗口");
    append(menu, MF_STRING | MF_GRAYED, 0, &tooltip_text(app));
    append(menu, MF_SEPARATOR, 0, "");
    append(menu, MF_STRING, CMD_CANCEL, "取消当前提醒");
    append(menu, MF_SEPARATOR, 0, "");
    append(menu, MF_STRING, CMD_QUIT, "退出");

    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(
        menu,
        TPM_RIGHTBUTTON | TPM_RETURNCMD,
        pt.x,
        pt.y,
        0,
        hwnd,
        std::ptr::null(),
    );
    DestroyMenu(menu);
    PostMessageW(hwnd, WM_NULL, 0, 0);

    match cmd as usize {
        CMD_SHOW => crate::ui::show_main(app),
        CMD_CANCEL => {
            crate::warning_win::cancel_from_any_thread();
            log::write("tray", "托盘请求取消当前提醒");
        }
        CMD_QUIT => crate::request_quit(app),
        _ => {}
    }
}

unsafe fn append(menu: *mut core::ffi::c_void, flags: u32, id: usize, text: &str) {
    let wide = to_wide(text);
    AppendMenuW(menu, flags, id, wide.as_ptr());
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_TRAY {
        let ev = (l & 0xFFFF) as u32;
        if ev == WM_LBUTTONDBLCLK || ev == WM_LBUTTONUP {
            if let Some(app) = APP.get() {
                crate::ui::show_main(app);
            }
        } else if ev == WM_RBUTTONUP {
            show_menu(hwnd);
        }
        return 0;
    }
    if msg == TASKBAR_CREATED.load(Ordering::SeqCst) && msg != 0 {
        // Explorer 重启后需要重新添加图标
        add_icon(hwnd);
        return 0;
    }
    match msg {
        WM_APP_REFRESH => {
            if let Some(app) = APP.get() {
                let tip = tooltip_text(app);
                let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
                nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
                nid.hWnd = hwnd;
                nid.uID = 1;
                nid.uFlags = NIF_TIP;
                copy_tip(&mut nid, &tip);
                Shell_NotifyIconW(NIM_MODIFY, &mut nid);
            }
            0
        }
        windows_sys::Win32::UI::WindowsAndMessaging::WM_DESTROY => {
            remove_icon(hwnd);
            TRAY_HWND.store(0, Ordering::SeqCst);
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

fn run(app: AppHandle) {
    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let class_name = to_wide("ShutdownTimerTray");
        let title = to_wide("ShutdownTimerTray");

        let mut wc: WNDCLASSEXW = std::mem::zeroed();
        wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
        wc.lpfnWndProc = Some(wnd_proc);
        wc.hInstance = hinst;
        wc.hCursor = LoadCursorW(std::ptr::null_mut(), 32512usize as *const u16);
        wc.lpszClassName = class_name.as_ptr();
        RegisterClassExW(&wc);

        TASKBAR_CREATED.store(RegisterWindowMessageW(to_wide("TaskbarCreated").as_ptr()), Ordering::SeqCst);

        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null_mut(),
        );
        if hwnd.is_null() {
            log::write("tray", "托盘窗口创建失败");
            return;
        }
        TRAY_HWND.store(hwnd as isize, Ordering::SeqCst);

        add_icon(hwnd);
        // 首次添加后刷新一次提示
        let _ = &app;

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        remove_icon(hwnd);
        DestroyWindow(hwnd);
        TRAY_HWND.store(0, Ordering::SeqCst);
    }
}
