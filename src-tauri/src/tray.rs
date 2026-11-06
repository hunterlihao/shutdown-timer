//! 系统托盘：图标、动态菜单、tooltip。

use tauri::menu::{MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, TrayIconBuilder, TrayIconEvent};
use tauri::{App, AppHandle, Manager, Wry};

use crate::db::now_ms;
use crate::schedule::{action_label, format_duration};
use crate::state::AppState;
use crate::{ui, warning_win};

pub const TRAY_ID: &str = "main";

fn tooltip_text(app: &AppHandle) -> String {
    if let Some(state) = app.try_state::<AppState>() {
        let schedules = state.db.list_schedules();
        if let Some(s) = schedules
            .iter()
            .find(|s| s.enabled && !s.paused && s.next_fire_at.is_some())
        {
            if let Some(fire) = s.next_fire_at {
                let remain = ((fire - now_ms()) / 1000).max(0);
                return format!(
                    "定时关机助手 · 下次 {}（{}后）",
                    action_label(&s.action),
                    format_duration(remain)
                );
            }
        }
    }
    "定时关机助手 · 无待触发任务".to_string()
}

fn next_label(app: &AppHandle) -> String {
    if let Some(state) = app.try_state::<AppState>() {
        let schedules = state.db.list_schedules();
        if let Some(s) = schedules.iter().find(|s| s.enabled && s.next_fire_at.is_some()) {
            if let Some(fire) = s.next_fire_at {
                let remain = ((fire - now_ms()) / 1000).max(0);
                return format!(
                    "下次：{} {}（{}后）",
                    action_label(&s.action),
                    "·",
                    format_duration(remain)
                );
            }
        }
    }
    "当前没有待触发任务".to_string()
}

fn build_menu(app: &AppHandle) -> tauri::Result<tauri::menu::Menu<Wry>> {
    let show = MenuItemBuilder::with_id("show", "显示主窗口").build(app)?;
    let status = MenuItemBuilder::with_id("status", next_label(app))
        .enabled(false)
        .build(app)?;
    let cancel = MenuItemBuilder::with_id("cancel", "取消当前提醒 / 任务").build(app)?;
    let quit = MenuItemBuilder::with_id("quit", "退出").build(app)?;

    MenuBuilder::new(app)
        .item(&show)
        .item(&status)
        .separator()
        .item(&cancel)
        .separator()
        .item(&quit)
        .build()
}

pub fn setup(app: &App) -> tauri::Result<()> {
    let handle = app.handle();
    let menu = build_menu(handle)?;

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .menu(&menu)
        .tooltip(tooltip_text(handle))
        .show_menu_on_left_click(false);

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    builder
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => ui::show_main(app),
            "cancel" => {
                warning_win::cancel_from_any_thread();
                crate::log::write("tray", "托盘请求取消当前提醒");
            }
            "quit" => crate::request_quit(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } = event
            {
                ui::show_main(tray.app_handle());
            }
        })
        .build(app)?;

    Ok(())
}
