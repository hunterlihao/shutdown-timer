//! 前端事件：状态变化与错误提示的唯一下行通道。

use serde::Serialize;
use tauri::{AppHandle, Emitter};

/** 任务集合发生变化 */
pub const SCHEDULE_CHANGED: &str = "schedule://changed";
/** 一个任务已经执行（或失败） */
pub const SCHEDULE_FIRED: &str = "schedule://fired";
/** 一次操作失败，前端弹错误条 */
pub const APP_ERROR: &str = "app://error";

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FiredPayload {
    pub schedule_id: i64,
    pub action: String,
    pub outcome: String,
    pub message: String,
}

pub fn emit_changed(app: &AppHandle) {
    let _ = app.emit(SCHEDULE_CHANGED, ());
    crate::tray::refresh(app);
}

pub fn emit_fired(app: &AppHandle, p: FiredPayload) {
    let _ = app.emit(SCHEDULE_FIRED, p);
}

pub fn emit_error(app: &AppHandle, message: impl Into<String>) {
    #[derive(Clone, Serialize)]
    struct P {
        message: String,
    }
    let _ = app.emit(APP_ERROR, P { message: message.into() });
}
