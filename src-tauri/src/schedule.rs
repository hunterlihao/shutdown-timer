//! 任务模型与「下次触发时刻」计算 —— 全部是**纯函数**，方便单测。
//!
//! 时刻统一用 UTC 毫秒（与 `db` 存的一致）；本地墙钟/星期/DST 换算用 chrono::Local。

use chrono::{Datelike, Duration as ChronoDuration, Local, TimeZone};

pub const ACTIONS: &[&str] = &["shutdown", "restart", "sleep", "hibernate", "logoff", "lock"];
pub const KINDS: &[&str] = &["countdown", "at_time", "daily"];

pub fn valid_action(a: &str) -> bool {
    ACTIONS.contains(&a)
}

pub fn valid_kind(k: &str) -> bool {
    KINDS.contains(&k)
}

/// 动作的中文名（日志 / 托盘 / 提醒窗用）
pub fn action_label(a: &str) -> &'static str {
    match a {
        "shutdown" => "关机",
        "restart" => "重启",
        "sleep" => "睡眠",
        "hibernate" => "休眠",
        "logoff" => "注销",
        "lock" => "锁屏",
        _ => "未知动作",
    }
}

/// 把剩余秒数格式化成「1天 02:03:04」这样的可读串（托盘 tooltip 用）。
pub fn format_duration(total_secs: i64) -> String {
    let s = total_secs.max(0);
    let days = s / 86_400;
    let rem = s % 86_400;
    let h = rem / 3600;
    let m = (rem % 3600) / 60;
    let sec = rem % 60;
    if days > 0 {
        format!("{days}天 {h:02}:{m:02}:{sec:02}")
    } else {
        format!("{h:02}:{m:02}:{sec:02}")
    }
}

/// 计算一次任务的「下次触发时刻」（UTC 毫秒）。返回 None 表示没有未来触发点。
pub fn compute_next(
    kind: &str,
    duration_secs: Option<i64>,
    at_ms: Option<i64>,
    daily_minute: Option<i64>,
    weekdays: i64,
    now_ms: i64,
) -> Option<i64> {
    match kind {
        "countdown" => {
            let secs = duration_secs.unwrap_or(0).max(1);
            Some(now_ms + secs * 1000)
        }
        "at_time" => {
            let at = at_ms?;
            if at > now_ms {
                Some(at)
            } else {
                None
            }
        }
        "daily" => daily_next(daily_minute?, weekdays, now_ms),
        _ => None,
    }
}

/// 每日/每周：找「严格晚于 now」的下一个「星期 + 当天分钟数」时刻。
///
/// 星期位掩码 bit0=周日 … bit6=周六。DST 由 `from_local_datetime` 处理：
/// 不存在的本地时刻跳过、重复的时刻取较早者。
pub fn daily_next(daily_minute: i64, weekdays: i64, now_ms: i64) -> Option<i64> {
    let mask = weekdays & 0b111_1111;
    if mask == 0 {
        return None;
    }
    let minute = daily_minute.clamp(0, 24 * 60 - 1);
    let hour = (minute / 60) as u32;
    let min = (minute % 60) as u32;

    let now = Local.timestamp_millis_opt(now_ms).single()?;
    let base_date = now.date_naive();

    // 最多向后找 8 天，足够覆盖「本周没有、只能等下周」的情况。
    for offset in 0..=8i64 {
        let date = base_date + ChronoDuration::days(offset);
        let wd = date.weekday().num_days_from_sunday() as i64;
        if mask & (1 << wd) == 0 {
            continue;
        }
        let Some(naive) = date.and_hms_opt(hour, min, 0) else {
            continue;
        };
        let local = Local.from_local_datetime(&naive);
        let candidate = local.earliest().or_else(|| local.latest());
        if let Some(dt) = candidate {
            let ms = dt.timestamp_millis();
            if ms > now_ms {
                return Some(ms);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local_ms(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> i64 {
        Local
            .with_ymd_and_hms(y, mo, d, h, mi, 0)
            .single()
            .expect("构造本地时间")
            .timestamp_millis()
    }

    #[test]
    fn countdown_is_now_plus_duration() {
        let now = 1_000_000;
        assert_eq!(compute_next("countdown", Some(90), None, None, 0, now), Some(1_090_000));
    }

    #[test]
    fn at_time_future_ok_past_none() {
        let now = 1_000_000;
        assert_eq!(compute_next("at_time", None, Some(2_000_000), None, 0, now), Some(2_000_000));
        assert_eq!(compute_next("at_time", None, Some(500), None, 0, now), None);
    }

    /// 周一 10:00，每日 23:30 -> 仍是当天 23:30
    #[test]
    fn daily_same_day() {
        let now = local_ms(2026, 1, 5, 10, 0); // 2026-01-05 是周一
        let got = daily_next(23 * 60 + 30, 0b111_1111, now).expect("应有一天");
        assert_eq!(got, local_ms(2026, 1, 5, 23, 30));
    }

    /// 周一 10:00，每日 09:00 -> 次日周二 09:00
    #[test]
    fn daily_rolls_to_next_day() {
        let now = local_ms(2026, 1, 5, 10, 0);
        let got = daily_next(9 * 60, 0b111_1111, now).expect("应有下一次");
        assert_eq!(got, local_ms(2026, 1, 6, 9, 0));
    }

    /// 只在周日执行：从周一算，应落到下一个周日
    #[test]
    fn daily_respects_weekday_mask() {
        let now = local_ms(2026, 1, 5, 10, 0); // 周一
        let sunday_only = 0b000_0001;
        let got = daily_next(9 * 60, sunday_only, now).expect("应有周日");
        assert_eq!(got, local_ms(2026, 1, 11, 9, 0)); // 下一个周日
    }

    #[test]
    fn daily_empty_mask_is_none() {
        let now = local_ms(2026, 1, 5, 10, 0);
        assert_eq!(daily_next(9 * 60, 0, now), None);
    }

    #[test]
    fn actions_and_kinds_validated() {
        for a in ACTIONS {
            assert!(valid_action(a));
        }
        assert!(!valid_action("reboot"));
        for k in KINDS {
            assert!(valid_kind(k));
        }
        assert!(!valid_kind("cron"));
    }

    #[test]
    fn duration_formatting() {
        assert_eq!(format_duration(0), "00:00:00");
        assert_eq!(format_duration(3661), "01:01:01");
        assert_eq!(format_duration(90_061), "1天 01:01:01");
    }
}
