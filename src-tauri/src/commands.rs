//! Tauri 命令层：前端唯一能调到的入口。每个命令只做校验 / 转发 / 数据整形，
//! 业务规则在 db / schedule / power / scheduler 里。

use serde::Serialize;
use tauri::{AppHandle, State};

use crate::db::{now_ms, HistoryEntry, Schedule, ScheduleInput, Settings};
use crate::error::{AppError, AppResult};
use crate::schedule::{valid_action, valid_kind};
use crate::state::AppState;
use crate::{autostart, events, log, power, schedule, scheduler, ui, warning_win};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub schedules: Vec<Schedule>,
    pub settings: Settings,
    pub history: Vec<HistoryEntry>,
    pub next_fire_at: Option<i64>,
    pub portable: bool,
    pub data_dir: String,
    pub db_path: String,
    pub version: String,
    pub autostart: bool,
    pub can_hibernate: bool,
    pub dry_run: bool,
}

fn validate(input: &ScheduleInput) -> AppResult<()> {
    if !valid_kind(&input.kind) {
        return Err(AppError::msg(format!("未知任务类型：{}", input.kind)));
    }
    if !valid_action(&input.action) {
        return Err(AppError::msg(format!("未知动作：{}", input.action)));
    }
    match input.kind.as_str() {
        "countdown" => {
            if input.duration_secs.unwrap_or(0) <= 0 {
                return Err(AppError::msg("倒计时需要大于 0 的时长"));
            }
        }
        "at_time" => {
            if input.at_ms.is_none() {
                return Err(AppError::msg("请选择一个具体时间"));
            }
        }
        "daily" => {
            if input.daily_minute.is_none() {
                return Err(AppError::msg("请选择一个时刻"));
            }
            if input.weekdays.unwrap_or(0) & 0b111_1111 == 0 {
                return Err(AppError::msg("请至少选择一个星期"));
            }
        }
        _ => {}
    }
    Ok(())
}

fn compute_for(input: &ScheduleInput) -> Option<i64> {
    schedule::compute_next(
        &input.kind,
        input.duration_secs,
        input.at_ms,
        input.daily_minute,
        input.weekdays.unwrap_or(0),
        now_ms(),
    )
}

#[tauri::command]
pub fn get_snapshot(state: State<'_, AppState>) -> Snapshot {
    let schedules = state.db.list_schedules();
    let next_fire_at = schedules
        .iter()
        .filter(|s| s.enabled && !s.paused)
        .filter_map(|s| s.next_fire_at)
        .min();
    Snapshot {
        schedules,
        settings: state.db.load_settings(),
        history: state.db.list_history(60),
        next_fire_at,
        portable: state.paths.portable,
        data_dir: state.paths.data_dir.display().to_string(),
        db_path: state.db.path().display().to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        autostart: autostart::is_enabled(),
        can_hibernate: power::can_hibernate(),
        dry_run: power::is_dry_run(),
    }
}

#[tauri::command]
pub fn create_schedule(
    app: AppHandle,
    state: State<'_, AppState>,
    input: ScheduleInput,
) -> AppResult<Schedule> {
    validate(&input)?;
    let next = compute_for(&input);
    if next.is_none() && input.kind == "at_time" {
        return Err(AppError::msg("指定的时间已经过去了，请选择一个未来的时间"));
    }
    let s = state.db.insert_schedule(&input, next)?;
    log::write("cmd", format!("新建任务 id={} kind={}", s.id, s.kind));
    scheduler::wake();
    events::emit_changed(&app);
    Ok(s)
}

#[tauri::command]
pub fn update_schedule(
    app: AppHandle,
    state: State<'_, AppState>,
    id: i64,
    input: ScheduleInput,
) -> AppResult<Schedule> {
    validate(&input)?;
    let next = compute_for(&input);
    if next.is_none() && input.kind == "at_time" {
        return Err(AppError::msg("指定的时间已经过去了，请选择一个未来的时间"));
    }
    let s = state.db.update_schedule(id, &input, next)?;
    scheduler::wake();
    events::emit_changed(&app);
    Ok(s)
}

#[tauri::command]
pub fn set_schedule_enabled(
    app: AppHandle,
    state: State<'_, AppState>,
    id: i64,
    enabled: bool,
) -> AppResult<Schedule> {
    let Some(cur) = state.db.get_schedule(id) else {
        return Err(AppError::msg("任务不存在"));
    };
    if enabled {
        let next = schedule::compute_next(
            &cur.kind,
            cur.duration_secs,
            cur.at_ms,
            cur.daily_minute,
            cur.weekdays,
            now_ms(),
        );
        if next.is_none() && cur.kind == "at_time" {
            return Err(AppError::msg("该任务的时间已过，请重新创建"));
        }
        state.db.set_next_fire(id, next)?;
    }
    state.db.set_enabled(id, enabled)?;
    scheduler::wake();
    events::emit_changed(&app);
    state
        .db
        .get_schedule(id)
        .ok_or_else(|| AppError::msg("任务不存在"))
}

#[tauri::command]
pub fn pause_schedule(
    app: AppHandle,
    state: State<'_, AppState>,
    id: i64,
) -> AppResult<Schedule> {
    let Some(s) = state.db.get_schedule(id) else {
        return Err(AppError::msg("任务不存在"));
    };
    if s.kind == "countdown" {
        let remain = s
            .next_fire_at
            .map(|f| ((f - now_ms()) / 1000).max(0))
            .or(s.remaining_secs)
            .unwrap_or(0);
        state.db.set_paused(id, true, Some(remain), None)?;
    } else {
        state.db.set_paused(id, true, None, None)?;
    }
    scheduler::wake();
    events::emit_changed(&app);
    state
        .db
        .get_schedule(id)
        .ok_or_else(|| AppError::msg("任务不存在"))
}

#[tauri::command]
pub fn resume_schedule(
    app: AppHandle,
    state: State<'_, AppState>,
    id: i64,
) -> AppResult<Schedule> {
    let Some(s) = state.db.get_schedule(id) else {
        return Err(AppError::msg("任务不存在"));
    };
    if s.kind == "countdown" {
        let remain = s.remaining_secs.unwrap_or(0).max(1);
        state
            .db
            .set_paused(id, false, None, Some(now_ms() + remain * 1000))?;
    } else {
        let next = schedule::compute_next(
            &s.kind,
            s.duration_secs,
            s.at_ms,
            s.daily_minute,
            s.weekdays,
            now_ms(),
        );
        if next.is_none() && s.kind == "at_time" {
            return Err(AppError::msg("该任务的时间已过，请重新创建"));
        }
        state.db.set_paused(id, false, None, next)?;
    }
    scheduler::wake();
    events::emit_changed(&app);
    state
        .db
        .get_schedule(id)
        .ok_or_else(|| AppError::msg("任务不存在"))
}

#[tauri::command]
pub fn delete_schedule(app: AppHandle, state: State<'_, AppState>, id: i64) -> AppResult<()> {
    state.db.delete_schedule(id)?;
    scheduler::wake();
    events::emit_changed(&app);
    Ok(())
}

/// 取消当前提醒窗（等价于在提醒窗点「取消」）
#[tauri::command]
pub fn cancel_active(app: AppHandle) -> AppResult<()> {
    warning_win::cancel_from_any_thread();
    events::emit_changed(&app);
    Ok(())
}

/// 立即执行一次动作（前端已二次确认）。不经过提醒窗。
#[tauri::command]
pub fn execute_now(
    app: AppHandle,
    state: State<'_, AppState>,
    action: String,
    force: Option<bool>,
) -> AppResult<()> {
    if !valid_action(&action) {
        return Err(AppError::msg(format!("未知动作：{action}")));
    }
    let settings = state.db.load_settings();
    power::execute(&action, force.unwrap_or(false) || settings.force_close)?;
    state.db.add_history(
        None,
        &action,
        None,
        Some(now_ms()),
        "fired",
        "用户手动执行",
    );
    events::emit_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Settings {
    state.db.load_settings()
}

#[tauri::command]
pub fn update_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: Settings,
) -> AppResult<Settings> {
    state.db.save_settings(&settings)?;
    scheduler::wake();
    events::emit_changed(&app);
    Ok(state.db.load_settings())
}

#[tauri::command]
pub fn set_autostart(enabled: bool) -> AppResult<bool> {
    autostart::set(enabled)?;
    Ok(autostart::is_enabled())
}

/// 弹一次「测试提醒」：完整走提醒窗链路，但**不执行任何电源动作**。
#[tauri::command]
pub fn test_warning(state: State<'_, AppState>) -> AppResult<()> {
    let settings = state.db.load_settings();
    let action = settings.default_action.clone();
    let sound = settings.sound;
    std::thread::Builder::new()
        .name("test-warning".to_string())
        .spawn(move || {
            let fire = now_ms() + 8_000;
            let d = warning_win::show_blocking(&action, fire, sound);
            log::write("warn", format!("测试提醒结束：{d:?}（未执行电源动作）"));
        })
        .ok();
    Ok(())
}

#[tauri::command]
pub fn get_history(state: State<'_, AppState>, limit: Option<i64>) -> Vec<HistoryEntry> {
    state.db.list_history(limit.unwrap_or(100).clamp(1, 500))
}

/// 前端画好第一帧后调用：显示主窗口。幂等。
#[tauri::command]
pub fn main_ready(app: AppHandle) {
    ui::show_main(&app);
}

/// 关闭窗口 = 收进托盘（按 keep_webview 决定隐藏或销毁）
#[tauri::command]
pub fn hide_to_tray(app: AppHandle) -> AppResult<()> {
    ui::handle_close(&app);
    Ok(())
}

#[tauri::command]
pub fn open_data_dir(state: State<'_, AppState>) -> AppResult<()> {
    let dir = state.paths.data_dir.clone();
    if !dir.exists() {
        std::fs::create_dir_all(&dir)?;
    }
    std::process::Command::new("explorer.exe")
        .arg(&dir)
        .spawn()
        .map_err(|e| AppError::msg(format!("无法打开资源管理器：{e}")))?;
    Ok(())
}

#[tauri::command]
pub fn quit_app(app: AppHandle) {
    crate::request_quit(&app);
}
