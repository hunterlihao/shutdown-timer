//! 定时关机助手 —— 装配层。
//!
//! 启动顺序：
//!   1. 便携数据目录 + 日志（后面任何一步失败都要能留下线索）
//!   2. 数据库 + 迁移
//!   3. 单实例
//!   4. Tauri 装配：状态 → 调度线程 → 托盘 → 唤醒监听 → 初始窗口

pub mod autostart;
pub mod commands;
pub mod db;
pub mod error;
pub mod events;
pub mod log;
pub mod portable;
pub mod power;
pub mod schedule;
pub mod scheduler;
pub mod single_instance;
pub mod state;
pub mod tray;
pub mod ui;
pub mod warning_win;
pub mod winapi;

use tauri::Manager;

use crate::db::Db;
use crate::state::AppState;

use std::sync::atomic::{AtomicBool, Ordering};

/// 是否正在「真正退出」。托盘退出 / 设置页退出会先置位，再 app.exit(0)。
/// 其余情况下关闭窗口只表示「收进托盘」，要阻止 Tauri 因窗口全关而退出进程。
pub static QUITTING: AtomicBool = AtomicBool::new(false);

/// 真正退出程序（托盘 / 设置页用）。
pub fn request_quit(app: &tauri::AppHandle) {
    QUITTING.store(true, Ordering::SeqCst);
    app.exit(0);
}

pub fn run() {
    // ── 1) 便携数据目录 + 日志 ────────────────────────────────────────────
    let paths = match portable::resolve() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("无法定位数据目录：{e}");
            std::process::exit(1);
        }
    };
    if let Err(e) = std::fs::create_dir_all(&paths.data_dir) {
        eprintln!("无法创建数据目录：{e}");
        std::process::exit(1);
    }
    log::init(&paths.data_dir);
    log::write(
        "app",
        format!(
            "启动 v{} portable={} data_dir={}",
            env!("CARGO_PKG_VERSION"),
            paths.portable,
            paths.data_dir.display()
        ),
    );

    // ── 2) 数据库 ─────────────────────────────────────────────────────────
    let db_path = paths.data_dir.join(db::DB_FILE_NAME);
    let db = match Db::open(&db_path) {
        Ok(d) => d,
        Err(e) => {
            log::write("db", format!("打开数据库失败：{e}"));
            std::process::exit(1);
        }
    };
    if let Err(e) = db.migrate() {
        log::write("db", format!("建表失败：{e}"));
        std::process::exit(1);
    }

    // ── 3) 单实例 ─────────────────────────────────────────────────────────
    let _guard = match single_instance::acquire() {
        single_instance::Acquire::Owned(g) => g,
        single_instance::Acquire::Taken => {
            log::write("app", "已有实例在运行，唤醒它之后退出");
            single_instance::signal_existing();
            std::process::exit(0);
        }
    };

    // dry-run：自动验收 / 测试提醒用，绝不真正执行电源动作
    let dry_run = std::env::args().any(|a| a == "--dry-run");
    power::set_dry_run(dry_run);
    // 命令行要求最小化启动（开机自启常见）
    let minimized_arg = std::env::args().any(|a| a == "--minimized" || a == "--autostart");

    let state = AppState::new(paths, db);
    let settings = state.db.load_settings();
    let start_minimized = settings.start_minimized || minimized_arg;

    // ── 4) Tauri 装配 ─────────────────────────────────────────────────────
    let builder = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            commands::get_snapshot,
            commands::create_schedule,
            commands::update_schedule,
            commands::set_schedule_enabled,
            commands::pause_schedule,
            commands::resume_schedule,
            commands::delete_schedule,
            commands::cancel_active,
            commands::execute_now,
            commands::get_settings,
            commands::update_settings,
            commands::set_autostart,
            commands::test_warning,
            commands::get_history,
            commands::main_ready,
            commands::hide_to_tray,
            commands::open_data_dir,
            commands::quit_app,
        ])
        .setup(move |app| {
            app.manage(state);
            let handle = app.handle().clone();

            // 调度线程要先起来：即使主窗口没打开，任务也照跑。
            scheduler::start(handle.clone());

            // 原生托盘（独立消息循环线程，见 tray.rs）
            {
                let tray_handle = app.handle().clone();
                tray::start(&tray_handle);
            }

            // 重复启动时唤醒本实例
            {
                let h = app.handle().clone();
                single_instance::listen(move || ui::show_main(&h));
            }

            // 初始窗口：隐藏构建，等前端 main_ready 再显示（避免白屏一闪）。
            if !start_minimized {
                let h = app.handle().clone();
                if let Err(e) = ui::build_main(&h, false) {
                    log::write("app", format!("构建主窗口失败：{e}"));
                } else {
                    // 兜底：前端万一报错没调 main_ready，也要把窗口放出来，
                    // 否则用户看到的是「进程在、但没窗口」。
                    let h2 = app.handle().clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_secs(5));
                        ui::show_main(&h2);
                    });
                }
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != ui::MAIN_LABEL {
                return;
            }
            // 关闭窗口 = 收进托盘；真正退出走托盘菜单或设置页
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                ui::handle_close(window.app_handle());
            }
        });

    let app = match builder.build(tauri::generate_context!()) {
        Ok(a) => a,
        Err(e) => {
            log::write("app", format!("启动失败，退出：{e}"));
            std::process::exit(2);
        }
    };

    app.run(|_app, event| match event {
        // ★ 关闭窗口会销毁唯一的 window；Tauri 默认在「最后一个窗口关闭」时退出进程，
        //   那样托盘图标会一起消失。这里拦下退出请求，让进程继续以托盘形态常驻。
        //   真正的退出走 request_quit()：它先把 QUITTING 置真，再放行。
        tauri::RunEvent::ExitRequested { api, .. } => {
            if !QUITTING.load(Ordering::SeqCst) {
                api.prevent_exit();
                log::write("app", "最后一个窗口已关闭，转入托盘常驻");
            }
        }
        tauri::RunEvent::Exit => {
            scheduler::stop();
            log::write("app", "已退出");
        }
        _ => {}
    });
}
