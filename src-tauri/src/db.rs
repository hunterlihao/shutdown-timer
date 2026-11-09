//! SQLite 数据层。数据文件落在便携目录下的 `data.db`。
//!
//! 用 SQLite 而不是 JSON：任务与历史是「追加 + 按时间倒查」的形态，用 JSON 每次全量
//! 读写、写一半崩溃还会损坏。SQLite 单文件、事务安全，`bundled` 把 sqlite3 一起编进来，
//! 不依赖系统库，与「便携、零外部依赖」一致。
//!
//! 并发：rusqlite 的 `Connection` 不是 `Sync`，这里用 `Mutex` 包一层。访问都是毫秒级
//! 小操作，串行足够；并设 busy_timeout 防止写—写相撞时静默丢写。

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

pub const DB_FILE_NAME: &str = "data.db";

/// 设置项键名，集中在这里避免字符串散落拼错。
pub mod keys {
    pub const WARN_SECS: &str = "warn_secs";
    pub const DEFAULT_ACTION: &str = "default_action";
    pub const START_MINIMIZED: &str = "start_minimized";
    pub const MINIMIZE_ON_CLOSE: &str = "minimize_on_close";
    pub const KEEP_WEBVIEW: &str = "keep_webview";
    pub const SOUND: &str = "sound";
    pub const FORCE_CLOSE: &str = "force_close";
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn map_err(e: rusqlite::Error) -> AppError {
    AppError::msg(format!("数据库错误：{e}"))
}

/// 一条定时任务。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Schedule {
    pub id: i64,
    /// countdown / at_time / daily
    pub kind: String,
    /// shutdown / restart / sleep / hibernate / logoff
    pub action: String,
    pub duration_secs: Option<i64>,
    pub at_ms: Option<i64>,
    pub daily_minute: Option<i64>,
    /// Sun..Sat 位掩码（bit0 = 周日）
    pub weekdays: i64,
    pub enabled: bool,
    pub paused: bool,
    pub remaining_secs: Option<i64>,
    pub next_fire_at: Option<i64>,
    pub last_fired_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// 新建/修改任务时前端传来的字段。
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleInput {
    pub kind: String,
    pub action: String,
    pub duration_secs: Option<i64>,
    pub at_ms: Option<i64>,
    pub daily_minute: Option<i64>,
    pub weekdays: Option<i64>,
    pub enabled: Option<bool>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub id: i64,
    pub schedule_id: Option<i64>,
    pub action: String,
    pub scheduled_at: Option<i64>,
    pub fired_at: Option<i64>,
    pub outcome: String,
    pub message: String,
    pub at: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// 提前多少秒弹提醒窗；0 = 不弹
    pub warn_secs: i64,
    pub default_action: String,
    pub start_minimized: bool,
    pub minimize_on_close: bool,
    /// 托盘态是否保留 WebView（true = 秒开但多占约 80MB）
    pub keep_webview: bool,
    pub sound: bool,
    /// 关机时是否加 /f 强制关闭未响应程序
    pub force_close: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            warn_secs: 60,
            default_action: "shutdown".to_string(),
            start_minimized: false,
            minimize_on_close: true,
            keep_webview: false,
            sound: true,
            force_close: false,
        }
    }
}

const SCHED_COLS: &str = "id, kind, action, duration_secs, at_ms, daily_minute, weekdays, \
     enabled, paused, remaining_secs, next_fire_at, last_fired_at, created_at, updated_at";

fn row_to_schedule(r: &rusqlite::Row) -> rusqlite::Result<Schedule> {
    Ok(Schedule {
        id: r.get(0)?,
        kind: r.get(1)?,
        action: r.get(2)?,
        duration_secs: r.get(3)?,
        at_ms: r.get(4)?,
        daily_minute: r.get(5)?,
        weekdays: r.get(6)?,
        enabled: r.get::<_, i64>(7)? != 0,
        paused: r.get::<_, i64>(8)? != 0,
        remaining_secs: r.get(9)?,
        next_fire_at: r.get(10)?,
        last_fired_at: r.get(11)?,
        created_at: r.get(12)?,
        updated_at: r.get(13)?,
    })
}

pub struct Db {
    conn: Mutex<Connection>,
    path: PathBuf,
}

impl Db {
    pub fn open(path: &Path) -> AppResult<Self> {
        let conn = Connection::open(path).map_err(map_err)?;
        let _ = conn.pragma_update(None, "journal_mode", "WAL");
        let _ = conn.pragma_update(None, "synchronous", "NORMAL");
        // 必须设 busy timeout：WAL 允许多读单写，但写—写相撞没有 busy handler 会立刻
        // 返回 SQLITE_BUSY，导致设置被静默丢弃。
        conn.busy_timeout(std::time::Duration::from_secs(2))
            .map_err(map_err)?;
        Ok(Self {
            conn: Mutex::new(conn),
            path: path.to_path_buf(),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn migrate(&self) -> AppResult<()> {
        let conn = self.conn.lock();
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(map_err)?;

        if version < 1 {
            conn.execute_batch(
                r#"
                BEGIN;

                CREATE TABLE IF NOT EXISTS settings (
                    key        TEXT PRIMARY KEY,
                    value      TEXT NOT NULL,
                    updated_at INTEGER NOT NULL
                );

                CREATE TABLE IF NOT EXISTS schedules (
                    id             INTEGER PRIMARY KEY AUTOINCREMENT,
                    kind           TEXT NOT NULL CHECK (kind IN ('countdown','at_time','daily')),
                    action         TEXT NOT NULL CHECK (action IN ('shutdown','restart','sleep','hibernate','logoff','lock')),
                    duration_secs  INTEGER,
                    at_ms          INTEGER,
                    daily_minute   INTEGER,
                    weekdays       INTEGER NOT NULL DEFAULT 0,
                    enabled        INTEGER NOT NULL DEFAULT 1,
                    paused         INTEGER NOT NULL DEFAULT 0,
                    remaining_secs INTEGER,
                    next_fire_at   INTEGER,
                    last_fired_at  INTEGER,
                    created_at     INTEGER NOT NULL,
                    updated_at     INTEGER NOT NULL
                );

                CREATE TABLE IF NOT EXISTS history (
                    id           INTEGER PRIMARY KEY AUTOINCREMENT,
                    schedule_id  INTEGER,
                    action       TEXT NOT NULL,
                    scheduled_at INTEGER,
                    fired_at     INTEGER,
                    outcome      TEXT NOT NULL CHECK (outcome IN ('fired','cancelled','failed')),
                    message      TEXT NOT NULL DEFAULT '',
                    at           INTEGER NOT NULL
                );

                CREATE INDEX IF NOT EXISTS idx_history_at ON history(at DESC);

                PRAGMA user_version = 1;
                COMMIT;
                "#,
            )
            .map_err(map_err)?;
        }

        if version < 2 {
            // SQLite 不能直接修改 CHECK 约束。通过新表保留全部任务，并加入 lock 动作。
            conn.execute_batch(
                r#"
                BEGIN;

                CREATE TABLE schedules_v2 (
                    id             INTEGER PRIMARY KEY AUTOINCREMENT,
                    kind           TEXT NOT NULL CHECK (kind IN ('countdown','at_time','daily')),
                    action         TEXT NOT NULL CHECK (action IN ('shutdown','restart','sleep','hibernate','logoff','lock')),
                    duration_secs  INTEGER,
                    at_ms          INTEGER,
                    daily_minute   INTEGER,
                    weekdays       INTEGER NOT NULL DEFAULT 0,
                    enabled        INTEGER NOT NULL DEFAULT 1,
                    paused         INTEGER NOT NULL DEFAULT 0,
                    remaining_secs INTEGER,
                    next_fire_at   INTEGER,
                    last_fired_at  INTEGER,
                    created_at     INTEGER NOT NULL,
                    updated_at     INTEGER NOT NULL
                );

                INSERT INTO schedules_v2
                  (id, kind, action, duration_secs, at_ms, daily_minute, weekdays,
                   enabled, paused, remaining_secs, next_fire_at, last_fired_at, created_at, updated_at)
                SELECT id, kind, action, duration_secs, at_ms, daily_minute, weekdays,
                       enabled, paused, remaining_secs, next_fire_at, last_fired_at, created_at, updated_at
                FROM schedules;

                DROP TABLE schedules;
                ALTER TABLE schedules_v2 RENAME TO schedules;

                PRAGMA user_version = 2;
                COMMIT;
                "#,
            )
            .map_err(map_err)?;
        }
        Ok(())
    }

    /* ── 设置 ─────────────────────────────────────────── */

    pub fn get_setting(&self, key: &str) -> Option<String> {
        let conn = self.conn.lock();
        conn.query_row(
            "SELECT value FROM settings WHERE key = ?1",
            params![key],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .ok()
        .flatten()
    }

    pub fn set_setting(&self, key: &str, value: &str) -> AppResult<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![key, value, now_ms()],
        )
        .map_err(map_err)?;
        Ok(())
    }

    pub fn get_i64(&self, key: &str, default: i64) -> i64 {
        self.get_setting(key)
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(default)
    }

    pub fn set_i64(&self, key: &str, value: i64) -> AppResult<()> {
        self.set_setting(key, &value.to_string())
    }

    pub fn get_bool(&self, key: &str, default: bool) -> bool {
        self.get_setting(key)
            .and_then(|v| match v.as_str() {
                "1" | "true" => Some(true),
                "0" | "false" => Some(false),
                _ => None,
            })
            .unwrap_or(default)
    }

    pub fn set_bool(&self, key: &str, value: bool) -> AppResult<()> {
        self.set_setting(key, if value { "1" } else { "0" })
    }

    pub fn load_settings(&self) -> Settings {
        let d = Settings::default();
        Settings {
            warn_secs: self.get_i64(keys::WARN_SECS, d.warn_secs).clamp(0, 3600),
            default_action: self
                .get_setting(keys::DEFAULT_ACTION)
                .filter(|s| !s.is_empty())
                .unwrap_or(d.default_action),
            start_minimized: self.get_bool(keys::START_MINIMIZED, d.start_minimized),
            minimize_on_close: self.get_bool(keys::MINIMIZE_ON_CLOSE, d.minimize_on_close),
            keep_webview: self.get_bool(keys::KEEP_WEBVIEW, d.keep_webview),
            sound: self.get_bool(keys::SOUND, d.sound),
            force_close: self.get_bool(keys::FORCE_CLOSE, d.force_close),
        }
    }

    pub fn save_settings(&self, s: &Settings) -> AppResult<()> {
        self.set_i64(keys::WARN_SECS, s.warn_secs.clamp(0, 3600))?;
        self.set_setting(keys::DEFAULT_ACTION, &s.default_action)?;
        self.set_bool(keys::START_MINIMIZED, s.start_minimized)?;
        self.set_bool(keys::MINIMIZE_ON_CLOSE, s.minimize_on_close)?;
        self.set_bool(keys::KEEP_WEBVIEW, s.keep_webview)?;
        self.set_bool(keys::SOUND, s.sound)?;
        self.set_bool(keys::FORCE_CLOSE, s.force_close)?;
        Ok(())
    }

    /* ── 任务 ─────────────────────────────────────────── */

    pub fn list_schedules(&self) -> Vec<Schedule> {
        let conn = self.conn.lock();
        let sql = format!(
            "SELECT {SCHED_COLS} FROM schedules \
             ORDER BY enabled DESC, (next_fire_at IS NULL), next_fire_at ASC, id ASC"
        );
        let mut stmt = match conn.prepare(&sql) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = stmt.query_map([], row_to_schedule);
        match rows {
            Ok(iter) => iter.filter_map(|r| r.ok()).collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn get_schedule(&self, id: i64) -> Option<Schedule> {
        let conn = self.conn.lock();
        let sql = format!("SELECT {SCHED_COLS} FROM schedules WHERE id = ?1");
        conn.query_row(&sql, params![id], row_to_schedule)
            .optional()
            .ok()
            .flatten()
    }

    pub fn insert_schedule(
        &self,
        input: &ScheduleInput,
        next_fire_at: Option<i64>,
    ) -> AppResult<Schedule> {
        let now = now_ms();
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO schedules
              (kind, action, duration_secs, at_ms, daily_minute, weekdays, enabled, paused,
               remaining_secs, next_fire_at, last_fired_at, created_at, updated_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,0,NULL,?8,NULL,?9,?9)",
            params![
                input.kind,
                input.action,
                input.duration_secs,
                input.at_ms,
                input.daily_minute,
                input.weekdays.unwrap_or(0),
                if input.enabled.unwrap_or(true) { 1 } else { 0 },
                next_fire_at,
                now,
            ],
        )
        .map_err(map_err)?;
        let id = conn.last_insert_rowid();
        drop(conn);
        self.get_schedule(id)
            .ok_or_else(|| AppError::msg("插入任务后读取失败"))
    }

    pub fn update_schedule(
        &self,
        id: i64,
        input: &ScheduleInput,
        next_fire_at: Option<i64>,
    ) -> AppResult<Schedule> {
        let now = now_ms();
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE schedules SET
               kind=?2, action=?3, duration_secs=?4, at_ms=?5, daily_minute=?6,
               weekdays=?7, enabled=?8, paused=0, remaining_secs=NULL,
               next_fire_at=?9, updated_at=?10
             WHERE id=?1",
            params![
                id,
                input.kind,
                input.action,
                input.duration_secs,
                input.at_ms,
                input.daily_minute,
                input.weekdays.unwrap_or(0),
                if input.enabled.unwrap_or(true) { 1 } else { 0 },
                next_fire_at,
                now,
            ],
        )
        .map_err(map_err)?;
        drop(conn);
        self.get_schedule(id)
            .ok_or_else(|| AppError::msg("任务不存在"))
    }

    pub fn set_enabled(&self, id: i64, enabled: bool) -> AppResult<()> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE schedules SET enabled=?2, updated_at=?3 WHERE id=?1",
            params![id, if enabled { 1 } else { 0 }, now_ms()],
        )
        .map_err(map_err)?;
        Ok(())
    }

    pub fn set_paused(
        &self,
        id: i64,
        paused: bool,
        remaining_secs: Option<i64>,
        next_fire_at: Option<i64>,
    ) -> AppResult<()> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE schedules SET paused=?2, remaining_secs=?3, next_fire_at=?4, updated_at=?5
             WHERE id=?1",
            params![
                id,
                if paused { 1 } else { 0 },
                remaining_secs,
                next_fire_at,
                now_ms()
            ],
        )
        .map_err(map_err)?;
        Ok(())
    }

    pub fn set_next_fire(&self, id: i64, next_fire_at: Option<i64>) -> AppResult<()> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE schedules SET next_fire_at=?2, updated_at=?3 WHERE id=?1",
            params![id, next_fire_at, now_ms()],
        )
        .map_err(map_err)?;
        Ok(())
    }

    /// 触发后收尾：记录触发时间，并把 next_fire_at 滚动到下一次（一次性任务传 None 并停用）。
    pub fn mark_fired(
        &self,
        id: i64,
        fired_at: i64,
        next_fire_at: Option<i64>,
        disable: bool,
    ) -> AppResult<()> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE schedules SET last_fired_at=?2, next_fire_at=?3,
               enabled = CASE WHEN ?4 THEN 0 ELSE enabled END, updated_at=?5
             WHERE id=?1",
            params![
                id,
                fired_at,
                next_fire_at,
                if disable { 1 } else { 0 },
                now_ms()
            ],
        )
        .map_err(map_err)?;
        Ok(())
    }

    pub fn delete_schedule(&self, id: i64) -> AppResult<()> {
        let conn = self.conn.lock();
        conn.execute("DELETE FROM schedules WHERE id=?1", params![id])
            .map_err(map_err)?;
        Ok(())
    }

    /* ── 历史 ─────────────────────────────────────────── */

    pub fn add_history(
        &self,
        schedule_id: Option<i64>,
        action: &str,
        scheduled_at: Option<i64>,
        fired_at: Option<i64>,
        outcome: &str,
        message: &str,
    ) {
        let conn = self.conn.lock();
        let r = conn.execute(
            "INSERT INTO history (schedule_id, action, scheduled_at, fired_at, outcome, message, at)
             VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![schedule_id, action, scheduled_at, fired_at, outcome, message, now_ms()],
        );
        if let Err(e) = r {
            crate::log::write("db", format!("写入历史失败：{e}"));
        }
    }

    pub fn list_history(&self, limit: i64) -> Vec<HistoryEntry> {
        let conn = self.conn.lock();
        let mut stmt = match conn.prepare(
            "SELECT id, schedule_id, action, scheduled_at, fired_at, outcome, message, at
             FROM history ORDER BY at DESC, id DESC LIMIT ?1",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = stmt.query_map(params![limit], |r| {
            Ok(HistoryEntry {
                id: r.get(0)?,
                schedule_id: r.get(1)?,
                action: r.get(2)?,
                scheduled_at: r.get(3)?,
                fired_at: r.get(4)?,
                outcome: r.get(5)?,
                message: r.get(6)?,
                at: r.get(7)?,
            })
        });
        match rows {
            Ok(iter) => iter.filter_map(|r| r.ok()).collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn history_count(&self) -> i64 {
        let conn = self.conn.lock();
        conn.query_row("SELECT COUNT(*) FROM history", [], |r| r.get(0))
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDb {
        db: Db,
        path: PathBuf,
    }

    impl Drop for TempDb {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
            for suffix in ["-wal", "-shm"] {
                let _ = std::fs::remove_file(format!("{}{suffix}", self.path.display()));
            }
        }
    }

    fn temp_db(tag: &str) -> TempDb {
        // 测试库放在 target/ 下，而不是 %TEMP%：沙箱允许写工作区、拒绝写 %TEMP%。
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/test-db");
        std::fs::create_dir_all(&dir).expect("创建测试临时目录");
        let path = dir.join(format!("{tag}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let db = Db::open(&path).expect("打开临时数据库");
        db.migrate().expect("建表");
        TempDb { db, path }
    }

    fn sample_input(kind: &str) -> ScheduleInput {
        ScheduleInput {
            kind: kind.to_string(),
            action: "shutdown".to_string(),
            duration_secs: if kind == "countdown" { Some(120) } else { None },
            at_ms: None,
            daily_minute: if kind == "daily" { Some(23 * 60 + 30) } else { None },
            weekdays: if kind == "daily" { Some(0b1111111) } else { None },
            enabled: Some(true),
        }
    }

    #[test]
    fn migrate_is_idempotent() {
        let t = temp_db("migrate");
        t.db.migrate().expect("第二次迁移");
        t.db.migrate().expect("第三次迁移");
    }

    #[test]
    fn settings_round_trip() {
        let t = temp_db("settings");
        let mut s = t.db.load_settings();
        assert_eq!(s.warn_secs, 60, "默认提前 60 秒");
        s.warn_secs = 15;
        s.force_close = true;
        s.default_action = "restart".to_string();
        t.db.save_settings(&s).expect("保存设置");
        let s2 = t.db.load_settings();
        assert_eq!(s2.warn_secs, 15);
        assert!(s2.force_close);
        assert_eq!(s2.default_action, "restart");
    }

    #[test]
    fn schedule_crud() {
        let t = temp_db("sched");
        let created = t
            .db
            .insert_schedule(&sample_input("countdown"), Some(now_ms() + 120_000))
            .expect("插入");
        assert!(created.enabled && !created.paused);
        assert_eq!(created.action, "shutdown");
        assert_eq!(t.db.list_schedules().len(), 1);

        t.db.set_enabled(created.id, false).expect("停用");
        assert!(!t.db.get_schedule(created.id).unwrap().enabled);

        t.db.set_paused(created.id, true, Some(60), None).expect("暂停");
        let p = t.db.get_schedule(created.id).unwrap();
        assert!(p.paused);
        assert_eq!(p.remaining_secs, Some(60));

        t.db.mark_fired(created.id, now_ms(), None, true).expect("收尾");
        let f = t.db.get_schedule(created.id).unwrap();
        assert!(f.last_fired_at.is_some());
        assert!(!f.enabled);

        t.db.delete_schedule(created.id).expect("删除");
        assert!(t.db.get_schedule(created.id).is_none());
    }

    #[test]
    fn lock_schedule_is_accepted() {
        let t = temp_db("lock");
        let mut input = sample_input("countdown");
        input.action = "lock".to_string();
        let created = t
            .db
            .insert_schedule(&input, Some(now_ms() + 5_000))
            .expect("锁屏任务应能写入");
        assert_eq!(created.action, "lock");
        t.db.migrate().expect("v2 迁移必须可重复执行");
    }

    #[test]
    fn history_is_appended() {
        let t = temp_db("hist");
        assert_eq!(t.db.history_count(), 0);
        t.db.add_history(Some(1), "shutdown", Some(1), Some(2), "fired", "");
        t.db.add_history(None, "restart", None, None, "cancelled", "用户取消");
        assert_eq!(t.db.history_count(), 2);
        let h = t.db.list_history(10);
        assert_eq!(h.len(), 2);
        assert_eq!(h[0].outcome, "cancelled", "最新的排在最前");
    }
}
