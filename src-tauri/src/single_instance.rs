//! 自实现的单实例控制 + 「唤醒已有实例」。
//!
//! 不用 tauri-plugin-single-instance：它的互斥体在 Builder 阶段创建，依赖链还带着
//! 平台专用 crate。自己实现只需几十行，且能在「重启/提权」等场景下控制等待语义。
//!
//! 唤醒机制用命名事件而不是窗口消息：不需要给 Tauri 的窗口过程挂钩子，已有实例起一个
//! 后台线程等事件即可。

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HANDLE, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE,
    INFINITE,
};

use crate::winapi::to_wide;

/// `Local\` 前缀 = 当前登录会话内唯一。多用户同时登录时各自可以跑一份。
const MUTEX_NAME: &str = "Local\\ShutdownTimer.SingleInstance";
const EVENT_NAME: &str = "Local\\ShutdownTimer.Activate";

pub struct InstanceGuard {
    mutex: HANDLE,
}

// 句柄只是内核对象引用，跨线程传递是安全的
unsafe impl Send for InstanceGuard {}
unsafe impl Sync for InstanceGuard {}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        unsafe {
            if !self.mutex.is_null() {
                CloseHandle(self.mutex);
            }
        }
    }
}

pub enum Acquire {
    /// 拿到了：本进程是唯一实例
    Owned(InstanceGuard),
    /// 已经有实例在运行
    Taken,
}

/// 尝试成为唯一实例。拿不到就返回 `Taken`，调用方负责唤醒旧实例并退出。
pub fn acquire() -> Acquire {
    let name = to_wide(MUTEX_NAME);
    unsafe {
        let mutex = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        if mutex.is_null() {
            return Acquire::Taken;
        }
        // GetLastError 必须紧接着读
        if GetLastError() != ERROR_ALREADY_EXISTS {
            return Acquire::Owned(InstanceGuard { mutex });
        }
        CloseHandle(mutex);
    }
    Acquire::Taken
}

/// 唤醒已有实例（把主窗口拉到前台）。返回是否成功送达。
pub fn signal_existing() -> bool {
    let name = to_wide(EVENT_NAME);
    unsafe {
        let event = OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr());
        if event.is_null() {
            return false;
        }
        let ok = SetEvent(event) != 0;
        CloseHandle(event);
        ok
    }
}

static LISTENING: AtomicBool = AtomicBool::new(false);

/// 起一个后台线程等待「被唤醒」事件，收到就调用 `on_activate`。只允许启动一次。
pub fn listen(on_activate: impl Fn() + Send + 'static) {
    if LISTENING.swap(true, Ordering::SeqCst) {
        return;
    }
    let name = to_wide(EVENT_NAME);

    std::thread::Builder::new()
        .name("shutdown-timer-activate".to_string())
        .spawn(move || unsafe {
            // 自动重置事件：每次 SetEvent 只唤醒一个等待者，正好对应一次启动请求
            let event = CreateEventW(std::ptr::null(), 0, 0, name.as_ptr());
            if event.is_null() {
                crate::log::write("instance", "无法创建唤醒事件，重复启动将无法唤起窗口");
                return;
            }
            loop {
                if WaitForSingleObject(event, INFINITE) == 0 {
                    on_activate();
                }
            }
        })
        .ok();
}

/// 给测试 / 诊断用：等待一小段时间（避免调用方自己 sleep）
pub fn wait(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
    let _ = Instant::now();
}
