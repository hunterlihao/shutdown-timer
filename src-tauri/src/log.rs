//! 极简日志。
//!
//! 发布版是 GUI 子系统程序，没有控制台，`println!` 与 panic 信息都无处可去 ——
//! 出问题时排查只能是盲猜。所以把关键事件追加写进 `data\shutdown-timer.log`。
//!
//! 设计刻意保持最小：同步追加、不缓冲、不引入任何依赖。写入失败一律忽略 ——
//! 日志永远不该成为程序失败的原因。只在「发生了值得记录的事」时写。

use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Instant;

static LOG_PATH: OnceLock<PathBuf> = OnceLock::new();
static START: OnceLock<Instant> = OnceLock::new();

const MAX_BYTES: u64 = 2 * 1024 * 1024;

/// 指定日志落点。必须在任何 `write` 之前调用。
pub fn init(data_dir: &std::path::Path) {
    let path = data_dir.join("shutdown-timer.log");
    trim_if_oversized(&path);
    let _ = LOG_PATH.set(path);
    let _ = START.set(Instant::now());
}

fn trim_if_oversized(path: &std::path::Path) {
    let Ok(meta) = std::fs::metadata(path) else {
        return;
    };
    if meta.len() <= MAX_BYTES {
        return;
    }
    let Ok(bytes) = std::fs::read(path) else {
        return;
    };
    let mut tail = &bytes[bytes.len() / 2..];
    if let Some(pos) = tail.iter().position(|b| *b == b'\n') {
        tail = &tail[pos + 1..];
    }
    let mut out = Vec::with_capacity(tail.len() + 96);
    out.extend_from_slice(
        format!(
            "[  log  ] 日志超过 {} KB，已截断，仅保留最近部分\n",
            MAX_BYTES / 1024
        )
        .as_bytes(),
    );
    out.extend_from_slice(tail);
    let _ = std::fs::write(path, out);
}

fn since_ms() -> u128 {
    START.get_or_init(Instant::now).elapsed().as_millis()
}

/// 写一行日志。`tag` 用来快速过滤，例如 `sched` / `power` / `tray`。
pub fn write(tag: &str, msg: impl AsRef<str>) {
    let Some(path) = LOG_PATH.get() else {
        return;
    };
    // 先拼成完整一行再一次性写出，避免多线程/多进程片段交错产生半行。
    let line = format!("[{:>8}ms] {:<7} {}\n", since_ms(), tag, msg.as_ref());
    let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) else {
        return;
    };
    let _ = f.write_all(line.as_bytes());
}

pub fn path() -> Option<&'static PathBuf> {
    LOG_PATH.get()
}
