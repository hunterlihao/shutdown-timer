//! 主窗口生命周期。低内存策略的核心：
//!
//! 托盘态**销毁** WebView（不是 hide），只留 Rust 进程跑调度；用户再次打开时按需
//! 重建。Element Plus / WebView2 只在窗口存在时才占内存。
//!
//! 若用户勾选「保持窗口常驻」（keep_webview），关闭时改为 hide，换取秒开。

use tauri::{AppHandle, Manager, WebviewWindowBuilder};

use crate::log;

pub const MAIN_LABEL: &str = "main";

/// 把主窗口拉到前台（必要时重建）。
pub fn show_main(app: &AppHandle) {
    let app = app.clone();
    let _ = app.clone().run_on_main_thread(move || show_main_now(&app));
}

fn show_main_now(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN_LABEL) {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        return;
    }
    if let Err(e) = build_main(app, true) {
        log::write("ui", format!("重建主窗口失败：{e}"));
    }
}

/// 按 tauri.conf.json 的配置构建主窗口。`visible` 决定建好后是否立即显示。
pub fn build_main(app: &AppHandle, visible: bool) -> tauri::Result<()> {
    let Some(cfg) = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == MAIN_LABEL)
        .cloned()
    else {
        log::write("ui", "tauri.conf.json 缺少 label=main 的窗口配置");
        return Ok(());
    };

    let cache = app
        .try_state::<crate::state::AppState>()
        .map(|s| s.webview_cache_dir())
        .unwrap_or_else(|| std::env::temp_dir().join("shutdown-timer-webview"));
    let _ = std::fs::create_dir_all(&cache);

    // 建窗口前先判断是否已经存在，避免重复创建同一 label 报错。
    if app.get_webview_window(MAIN_LABEL).is_some() {
        if visible {
            if let Some(w) = app.get_webview_window(MAIN_LABEL) {
                let _ = w.show();
                let _ = w.set_focus();
            }
        }
        return Ok(());
    }

    let w = WebviewWindowBuilder::from_config(app, &cfg)?
        .data_directory(cache)
        .visible(visible)
        .build()?;
    if visible {
        let _ = w.set_focus();
    }
    log::write("ui", format!("主窗口已构建 visible={visible}"));
    Ok(())
}

/// 关闭请求：按设置「销毁」或「隐藏」主窗口。
pub fn handle_close(app: &AppHandle) {
    let keep = app
        .try_state::<crate::state::AppState>()
        .map(|s| s.db.load_settings().keep_webview)
        .unwrap_or(false);

    let Some(w) = app.get_webview_window(MAIN_LABEL) else {
        return;
    };
    if keep {
        let _ = w.hide();
        log::write("ui", "窗口收进托盘（保持 WebView 常驻）");
    } else {
        let _ = w.destroy();
        log::write("ui", "窗口已销毁，WebView 内存释放（托盘态低内存）");
    }
}
