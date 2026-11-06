//! 关机前提醒窗 —— **原生 Win32 + GDI**。
//!
//! 为什么不用第二个 WebView：
//!   · 低内存是本程序的硬指标，多一个 WebView2 就多几十 MB；
//!   · 提醒必须在「主界面已收进托盘」时也能瞬间弹出，且盖在全屏应用之上；
//!   · 原生窗口在进程内几十毫秒就能显示，不需要等 WebView 初始化。
//!
//! 因此这里自己建窗口、自己画倒计时与两个按钮。视觉沿用 light 主题：
//! 纸面底、墨色主按钮（取消 = 安全动作，最为醒目）、描边次按钮（立即执行）。

use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::Mutex;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect,
    InvalidateRect, SelectObject, SetBkMode, SetTextColor, DT_CENTER, DT_LEFT, DT_SINGLELINE,
    DT_VCENTER, HDC, PAINTSTRUCT, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{
    GetDpiForSystem, SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect,
    GetMessageW, GetSystemMetrics, IsWindow, LoadCursorW, PostMessageW, PostQuitMessage,
    RegisterClassExW, SetForegroundWindow, SetTimer, ShowWindow, TranslateMessage,
    UnregisterClassW, MSG, WM_CLOSE, WM_DESTROY, WM_ERASEBKGND, WM_LBUTTONDOWN, WM_PAINT,
    WM_TIMER, WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::db::now_ms;
use crate::log;
use crate::schedule::{action_label, format_duration};
use crate::winapi::to_wide;

const fn rgb(r: u32, g: u32, b: u32) -> u32 {
    (b << 16) | (g << 8) | r
}

const PAPER: u32 = rgb(0xF5, 0xF6, 0xF4);
const INK: u32 = rgb(0x13, 0x16, 0x19);
const INK2: u32 = rgb(0x54, 0x5B, 0x61);
const INK3: u32 = rgb(0x8A, 0x91, 0x96);
const RULE: u32 = rgb(0xDB, 0xDF, 0xDD);

const LOGICAL_W: f32 = 520.0;
const LOGICAL_H: f32 = 272.0;
const WINDOW_CLASS: &str = "ShutdownTimerWarning";
const TIMER_ID: usize = 1;
const WM_APP_CANCEL: u32 = 0x8000 + 1;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Decision {
    Cancel,
    ExecuteNow,
    Timeout,
}

#[derive(Clone)]
struct WarnData {
    label: String,
    fire_at_ms: i64,
}

#[derive(Clone, Copy, Default)]
struct HitRects {
    cx0: i32,
    cy0: i32,
    cx1: i32,
    cy1: i32,
    ex0: i32,
    ey0: i32,
    ex1: i32,
    ey1: i32,
}

static DATA: Mutex<Option<WarnData>> = Mutex::new(None);
static RESULT: Mutex<Option<Decision>> = Mutex::new(None);
static HITS: Mutex<Option<HitRects>> = Mutex::new(None);
static HWND_ATOM: AtomicIsize = AtomicIsize::new(0);

/// 弹出提醒窗并**阻塞**当前线程，直到用户选择或倒计时归零。
pub fn show_blocking(action: &str, fire_at_ms: i64, sound: bool) -> Decision {
    *RESULT.lock().unwrap() = None;
    *HITS.lock().unwrap() = None;
    *DATA.lock().unwrap() = Some(WarnData {
        label: action_label(action).to_string(),
        fire_at_ms,
    });
    if sound {
        crate::power::beep();
    }

    unsafe { run_window() };

    let decision = RESULT.lock().unwrap().take().unwrap_or(Decision::Timeout);
    *DATA.lock().unwrap() = None;
    decision
}

/// 从任意线程取消当前提醒窗（托盘「取消当前任务」/ `cancel_active` 命令）。
pub fn cancel_from_any_thread() {
    let h = HWND_ATOM.load(Ordering::SeqCst);
    if h != 0 && unsafe { IsWindow(h as HWND) } != 0 {
        unsafe {
            PostMessageW(h as HWND, WM_APP_CANCEL, 0, 0);
        }
    }
}

fn set_result(d: Decision) {
    *RESULT.lock().unwrap() = Some(d);
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            paint(hwnd);
            0
        }
        WM_TIMER => {
            on_timer(hwnd);
            0
        }
        WM_LBUTTONDOWN => {
            on_click(hwnd, l);
            0
        }
        WM_APP_CANCEL => {
            set_result(Decision::Cancel);
            DestroyWindow(hwnd);
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            HWND_ATOM.store(0, Ordering::SeqCst);
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

unsafe fn on_timer(hwnd: HWND) {
    let fire = DATA
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|d| d.fire_at_ms))
        .unwrap_or(0);
    if now_ms() >= fire {
        set_result(Decision::Timeout);
        DestroyWindow(hwnd);
        return;
    }
    InvalidateRect(hwnd, std::ptr::null(), 0);
}

unsafe fn on_click(hwnd: HWND, l: LPARAM) {
    let x = (l & 0xFFFF) as i16 as i32;
    let y = ((l >> 16) & 0xFFFF) as i16 as i32;
    let hits = HITS.lock().ok().and_then(|g| *g);
    if let Some(h) = hits {
        let in_cancel = x >= h.cx0 && x < h.cx1 && y >= h.cy0 && y < h.cy1;
        let in_exec = x >= h.ex0 && x < h.ex1 && y >= h.ey0 && y < h.ey1;
        if in_cancel {
            set_result(Decision::Cancel);
            DestroyWindow(hwnd);
            return;
        }
        if in_exec {
            set_result(Decision::ExecuteNow);
            DestroyWindow(hwnd);
        }
    }
}

unsafe fn fill(dc: HDC, r: RECT, color: u32) {
    let brush = CreateSolidBrush(color);
    FillRect(dc, &r, brush);
    DeleteObject(brush as _);
}

unsafe fn stroke(dc: HDC, w: i32, h: i32, t: i32, color: u32) {
    fill(dc, RECT { left: 0, top: 0, right: w, bottom: t }, color);
    fill(dc, RECT { left: 0, top: h - t, right: w, bottom: h }, color);
    fill(dc, RECT { left: 0, top: 0, right: t, bottom: h }, color);
    fill(dc, RECT { left: w - t, top: 0, right: w, bottom: h }, color);
}

/// 给任意矩形描一圈边（窗口边框用 stroke，按钮描边用这个）。
unsafe fn stroke_rect(dc: HDC, r: RECT, t: i32, color: u32) {
    fill(dc, RECT { left: r.left, top: r.top, right: r.right, bottom: r.top + t }, color);
    fill(dc, RECT { left: r.left, top: r.bottom - t, right: r.right, bottom: r.bottom }, color);
    fill(dc, RECT { left: r.left, top: r.top, right: r.left + t, bottom: r.bottom }, color);
    fill(dc, RECT { left: r.right - t, top: r.top, right: r.right, bottom: r.bottom }, color);
}

#[allow(clippy::too_many_arguments)]
unsafe fn text(
    dc: HDC,
    s: &str,
    mut r: RECT,
    color: u32,
    height: i32,
    weight: i32,
    flags: u32,
    face: &str,
) {
    let font = CreateFontW(
        -height,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        1,
        4,
        0,
        5,
        0,
        to_wide(face).as_ptr(),
    );
    let old = SelectObject(dc, font as _);
    SetTextColor(dc, color);
    SetBkMode(dc, TRANSPARENT as i32);
    let wide = to_wide(s);
    DrawTextW(dc, wide.as_ptr(), -1, &mut r, flags);
    SelectObject(dc, old);
    DeleteObject(font as _);
}

unsafe fn paint(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let hdc = BeginPaint(hwnd, &mut ps);

    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut rc);
    let w = rc.right;
    let h = rc.bottom;
    if w <= 0 || h <= 0 {
        EndPaint(hwnd, &ps);
        return;
    }
    let scale = w as f32 / LOGICAL_W;
    let px = |v: f32| (v * scale).round() as i32;

    fill(hdc, RECT { left: 0, top: 0, right: w, bottom: h }, PAPER);

    let (label, fire) = DATA
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|d| (d.label.clone(), d.fire_at_ms)))
        .unwrap_or_else(|| ("关机".to_string(), now_ms()));
    let remain = ((fire - now_ms()) / 1000).max(0);
    let countdown = format_duration(remain);

    // 标题
    text(
        hdc,
        &format!("即将执行：{label}"),
        RECT { left: px(26.0), top: px(22.0), right: w - px(26.0), bottom: px(26.0) + px(22.0) },
        INK,
        px(17.0),
        700,
        DT_LEFT | DT_SINGLELINE | DT_VCENTER,
        "Microsoft YaHei UI",
    );
    // 副标题
    text(
        hdc,
        "倒计时结束后将自动执行。你可以取消，或立即执行。",
        RECT { left: px(26.0), top: px(52.0), right: w - px(26.0), bottom: px(52.0) + px(18.0) },
        INK2,
        px(12.0),
        400,
        DT_LEFT | DT_SINGLELINE | DT_VCENTER,
        "Microsoft YaHei UI",
    );

    // 大号倒计时
    text(
        hdc,
        &countdown,
        RECT { left: 0, top: px(78.0), right: w, bottom: px(78.0) + px(74.0) },
        INK,
        px(62.0),
        700,
        DT_CENTER | DT_SINGLELINE | DT_VCENTER,
        "Consolas",
    );

    // 按钮
    let btn_h = px(42.0);
    let btn_w = px(168.0);
    let bottom = h - px(26.0);
    let top = bottom - btn_h;
    let cancel = RECT {
        left: px(26.0),
        top,
        right: px(26.0) + btn_w,
        bottom,
    };
    let exec = RECT {
        left: w - px(26.0) - btn_w,
        top,
        right: w - px(26.0),
        bottom,
    };

    // 取消 = 主按钮（墨底纸字），最安全也最醒目
    fill(hdc, cancel, INK);
    text(
        hdc,
        "取消",
        cancel,
        PAPER,
        px(15.0),
        600,
        DT_CENTER | DT_SINGLELINE | DT_VCENTER,
        "Microsoft YaHei UI",
    );

    // 立即执行 = 次按钮（描边）
    fill(hdc, exec, PAPER);
    stroke_rect(hdc, exec, 1, RULE);
    text(
        hdc,
        "立即执行",
        exec,
        INK,
        px(15.0),
        600,
        DT_CENTER | DT_SINGLELINE | DT_VCENTER,
        "Microsoft YaHei UI",
    );

    // 提示倒计时文案（右下角小字，避免让人误以为只能等）
    text(
        hdc,
        "到点将自动执行",
        RECT {
            left: w - px(26.0) - px(160.0),
            top: top - px(20.0),
            right: w - px(26.0),
            bottom: top - px(2.0),
        },
        INK3,
        px(11.0),
        400,
        DT_CENTER | DT_SINGLELINE | DT_VCENTER,
        "Microsoft YaHei UI",
    );

    stroke(hdc, w, h, 1, INK);

    *HITS.lock().unwrap() = Some(HitRects {
        cx0: cancel.left,
        cy0: cancel.top,
        cx1: cancel.right,
        cy1: cancel.bottom,
        ex0: exec.left,
        ey0: exec.top,
        ex1: exec.right,
        ey1: exec.bottom,
    });

    EndPaint(hwnd, &ps);
}

unsafe fn run_window() {
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

    let hinstance = GetModuleHandleW(std::ptr::null());
    let class_name = to_wide(WINDOW_CLASS);

    let mut wc: WNDCLASSEXW = std::mem::zeroed();
    wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
    wc.style = 0x0002 | 0x0001; // CS_HREDRAW | CS_VREDRAW
    wc.lpfnWndProc = Some(wnd_proc);
    wc.hInstance = hinstance;
    wc.hCursor = LoadCursorW(std::ptr::null_mut(), 32512usize as *const u16);
    wc.lpszClassName = class_name.as_ptr();
    // 已注册会失败，忽略即可
    RegisterClassExW(&wc);

    let scale = GetDpiForSystem() as f32 / 96.0;
    let w = (LOGICAL_W * scale).round() as i32;
    let h = (LOGICAL_H * scale).round() as i32;
    let x = (GetSystemMetrics(0) - w) / 2;
    let y = (GetSystemMetrics(1) - h) / 2;

    let title = to_wide("定时关机提醒");
    let hwnd = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
        class_name.as_ptr(),
        title.as_ptr(),
        WS_POPUP,
        x,
        y,
        w,
        h,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        hinstance,
        std::ptr::null_mut(),
    );
    if hwnd.is_null() {
        log::write(
            "warn",
            format!("提醒窗创建失败（err={}），按到点执行处理", windows_sys::Win32::Foundation::GetLastError()),
        );
        return;
    }
    HWND_ATOM.store(hwnd as isize, Ordering::SeqCst);

    ShowWindow(hwnd, 5); // SW_SHOW
    SetForegroundWindow(hwnd);
    InvalidateRect(hwnd, std::ptr::null(), 0);
    if SetTimer(hwnd, TIMER_ID, 200, None) == 0 {
        log::write("warn", "提醒窗定时器创建失败");
    }

    let mut msg: MSG = std::mem::zeroed();
    while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }

    UnregisterClassW(class_name.as_ptr(), hinstance);
    HWND_ATOM.store(0, Ordering::SeqCst);
}
