//! 调度线程：醒来、计算、提醒、执行、滚动下一次。
//!
//! 设计：一个后台线程每 500ms 醒一次（或被 `wake()` 提前叫醒），以**墙钟**为准
//! 重新读取任务。墙钟而不是累加计时器，才能在系统休眠 / 改时间后仍然正确。
//!
//! 提醒：进入「到点前 warn_secs」窗口且该 (任务, 触发时刻) 尚未提醒过时，调用
//! `warning_win::show_blocking` 弹原生提醒窗；用户取消则记录 cancelled 并滚动/停用。

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::thread;

use tauri::{AppHandle, Manager};
use windows_sys::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject};

use crate::db::{now_ms, Schedule, Settings};
use crate::events::{self, FiredPayload};
use crate::log;
use crate::power;
use crate::schedule::{self, action_label};
use crate::state::AppState;
use crate::warning_win::{self, Decision};

static RUNNING: AtomicBool = AtomicBool::new(false);
static EVENT: AtomicIsize = AtomicIsize::new(0);

/// 启动调度线程。必须在 `AppState` 已被 `app.manage` 之后调用。
pub fn start(app: AppHandle) {
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    if let Err(e) = thread::Builder::new()
        .name("shutdown-timer-scheduler".to_string())
        .spawn(move || run(app))
    {
        RUNNING.store(false, Ordering::SeqCst);
        log::write("sched", format!("调度线程启动失败：{e}"));
    }
}

/// 立即叫醒调度线程（任务有变化时调用，避免最多 500ms 的延迟）。
pub fn wake() {
    let ev = EVENT.load(Ordering::SeqCst);
    if ev != 0 {
        unsafe {
            SetEvent(ev as _);
        }
    }
}

/// 停止调度线程（进程退出前调用，避免退出瞬间又去执行动作）。
pub fn stop() {
    RUNNING.store(false, Ordering::SeqCst);
    wake();
}

fn run(app: AppHandle) {
    let event = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
    if event.is_null() {
        log::write("sched", "无法创建调度事件，调度不可用");
        RUNNING.store(false, Ordering::SeqCst);
        return;
    }
    EVENT.store(event as isize, Ordering::SeqCst);
    log::write("sched", "调度线程已启动（500ms tick）");

    let mut warned: HashSet<(i64, i64)> = HashSet::new();

    while RUNNING.load(Ordering::SeqCst) {
        tick(&app, &mut warned);
        unsafe {
            // 超时 500ms 或被 wake() 提前唤醒
            WaitForSingleObject(event as _, 500);
        }
    }

    EVENT.store(0, Ordering::SeqCst);
    log::write("sched", "调度线程已退出");
}

fn tick(app: &AppHandle, warned: &mut HashSet<(i64, i64)>) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let settings = state.db.load_settings();
    let now = now_ms();
    let warn_ms = settings.warn_secs.max(0) * 1000;
    let schedules = state.db.list_schedules();

    for s in schedules {
        if !s.enabled || s.paused {
            continue;
        }
        let Some(fire) = s.next_fire_at else {
            continue;
        };

        // 到点：执行
        if now >= fire {
            fire_now(app, &state, &s, now, &settings, "到点", false);
            continue;
        }

        // 提醒窗口
        if settings.warn_secs > 0 && now >= fire - warn_ms {
            let key = (s.id, fire);
            if warned.contains(&key) {
                continue;
            }
            warned.insert(key);
            log::write(
                "sched",
                format!(
                    "提醒窗口打开 task={} action={} fire_in={}s",
                    s.id,
                    s.action,
                    (fire - now) / 1000
                ),
            );
            let decision = warning_win::show_blocking(&s.action, fire, settings.sound);

            // 提醒期间任务可能被删除 / 改动，重新读一次
            let Some(cur) = state.db.get_schedule(s.id) else {
                continue;
            };
            if cur.next_fire_at != Some(fire) && decision != Decision::ExecuteNow {
                log::write("sched", format!("提醒期间任务 {} 已变化，本次忽略", s.id));
                continue;
            }

            match decision {
                Decision::Cancel => {
                    state.db.add_history(
                        Some(s.id),
                        &s.action,
                        Some(fire),
                        None,
                        "cancelled",
                        "用户在提醒窗取消",
                    );
                    if cur.kind == "daily" {
                        let next = schedule::compute_next(
                            &cur.kind,
                            cur.duration_secs,
                            cur.at_ms,
                            cur.daily_minute,
                            cur.weekdays,
                            now_ms(),
                        );
                        let _ = state.db.set_next_fire(s.id, next);
                    } else {
                        let _ = state.db.set_enabled(s.id, false);
                    }
                    log::write("sched", format!("用户取消 task={}", s.id));
                    events::emit_changed(app);
                }
                Decision::ExecuteNow => {
                    fire_now(app, &state, &cur, now_ms(), &settings, "提前执行", true);
                }
                Decision::Timeout => {
                    fire_now(app, &state, &cur, now_ms(), &settings, "到点", false);
                }
            }
        }
    }
}

fn fire_now(
    app: &AppHandle,
    state: &AppState,
    s: &Schedule,
    now: i64,
    settings: &Settings,
    reason: &str,
    allow_early: bool,
) {
    // 再读一次，确认仍是同一条、仍启用、确实已到点（避免与界面操作竞争）
    let Some(cur) = state.db.get_schedule(s.id) else {
        return;
    };
    if !cur.enabled || cur.paused {
        return;
    }
    if !allow_early {
        if let Some(fire) = cur.next_fire_at {
            if fire > now {
                return;
            }
        }
    }
    let scheduled_at = cur.next_fire_at;

    let (outcome, message) = match power::execute(&cur.action, settings.force_close) {
        Ok(()) => {
            let suffix = if power::is_dry_run() { "（dry-run）" } else { "" };
            ("fired".to_string(), format!("{reason}执行{}{suffix}", action_label(&cur.action)))
        }
        Err(e) => ("failed".to_string(), e.to_string()),
    };

    // 无论成功失败都要推进下一次，否则失败会每 500ms 重试、刷屏。
    let next = schedule::compute_next(
        &cur.kind,
        cur.duration_secs,
        cur.at_ms,
        cur.daily_minute,
        cur.weekdays,
        now,
    );
    let disable = cur.kind != "daily";
    if let Err(e) = state.db.mark_fired(cur.id, now, next, disable) {
        log::write("sched", format!("推进任务失败 task={}：{e}", cur.id));
    }
    state.db.add_history(
        Some(cur.id),
        &cur.action,
        scheduled_at,
        Some(now),
        &outcome,
        &message,
    );
    log::write(
        "sched",
        format!("任务 {} 结果={} {}", cur.id, outcome, message),
    );
    events::emit_fired(
        app,
        FiredPayload {
            schedule_id: cur.id,
            action: cur.action.clone(),
            outcome: outcome.clone(),
            message: message.clone(),
        },
    );
    if outcome == "failed" {
        events::emit_error(app, message);
    }
    events::emit_changed(app);
}
