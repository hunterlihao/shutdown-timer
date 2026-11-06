//! 电源动作执行 + 可用性探测 + dry-run。
//!
//! 全部走 Windows 自带能力：关机/重启/注销/休眠用 `shutdown.exe`，睡眠用
//! `rundll32 powrprof.dll,SetSuspendState`。都不需要管理员权限（标准用户默认拥有
//! SeShutdownPrivilege），因此不强制提权。
//!
//! ★ dry-run：`--dry-run` / 「测试提醒」时置位，execute 只写日志不真正执行。
//!   自动验收与 CI 永远走 dry-run，绝不真实关机。

use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
use windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONEXCLAMATION;

use crate::error::{AppError, AppResult};
use crate::schedule::action_label;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

static DRY_RUN: AtomicBool = AtomicBool::new(false);

pub fn set_dry_run(v: bool) {
    DRY_RUN.store(v, Ordering::SeqCst);
}

pub fn is_dry_run() -> bool {
    DRY_RUN.load(Ordering::SeqCst)
}

/// 播放一声系统提示音（提醒窗出现时）。
pub fn beep() {
    unsafe {
        MessageBeep(MB_ICONEXCLAMATION);
    }
}

/// 系统是否启用了休眠（读注册表 `HibernateEnabled`）。
pub fn can_hibernate() -> bool {
    use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ};
    let Ok(key) = winreg::RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(r"SYSTEM\CurrentControlSet\Control\Power", KEY_READ)
    else {
        return false;
    };
    match key.get_value::<u32, _>("HibernateEnabled") {
        Ok(v) => v != 0,
        Err(_) => false,
    }
}

/// 构造要执行的命令（程序 + 参数）。抽出来便于单测，不真正执行。
pub fn build_command(action: &str, force_close: bool) -> AppResult<(String, Vec<String>)> {
    let v = |xs: &[&str]| xs.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let (prog, args) = match action {
        "shutdown" => {
            let mut a = vec!["/s", "/t", "0"];
            if force_close {
                a.push("/f");
            }
            ("shutdown.exe", v(&a))
        }
        "restart" => {
            let mut a = vec!["/r", "/t", "0"];
            if force_close {
                a.push("/f");
            }
            ("shutdown.exe", v(&a))
        }
        "logoff" => ("shutdown.exe", v(&["/l"])),
        "hibernate" => ("shutdown.exe", v(&["/h"])),
        "sleep" => (
            "rundll32.exe",
            v(&["powrprof.dll,SetSuspendState", "0,1,0"]),
        ),
        other => {
            return Err(AppError::msg(format!("未知动作：{other}")));
        }
    };
    Ok((prog.to_string(), args))
}

/// 执行一个电源动作。dry-run 下只写日志并返回成功。
pub fn execute(action: &str, force_close: bool) -> AppResult<()> {
    let (prog, args) = build_command(action, force_close)?;

    if is_dry_run() {
        crate::log::write(
            "power",
            format!(
                "DRY-RUN 不执行：{} {}",
                prog,
                args.join(" ")
            ),
        );
        return Ok(());
    }

    crate::log::write("power", format!("执行电源动作：{} {}", prog, args.join(" ")));
    let mut cmd = Command::new(&prog);
    cmd.args(&args)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    let status = cmd
        .status()
        .map_err(|e| AppError::msg(format!("无法启动 {prog}：{e}")))?;

    if status.success() {
        crate::log::write("power", format!("{} 执行成功", action_label(action)));
        Ok(())
    } else {
        let code = status.code().map(|c| c.to_string()).unwrap_or_else(|| "?".into());
        let hint = match action {
            "hibernate" => "（若系统未启用休眠，请以管理员运行 powercfg /hibernate on）",
            _ => "",
        };
        let msg = format!("{}失败，{prog} 退出码 {code}{hint}", action_label(action));
        crate::log::write("power", &msg);
        Err(AppError::msg(msg))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shutdown_command_shape() {
        let (p, a) = build_command("shutdown", false).unwrap();
        assert_eq!(p, "shutdown.exe");
        assert_eq!(a, vec!["/s", "/t", "0"]);
    }

    #[test]
    fn force_close_appends_f() {
        let (_, a) = build_command("shutdown", true).unwrap();
        assert!(a.contains(&"/f".to_string()));
    }

    #[test]
    fn restart_and_logoff_and_hibernate() {
        assert_eq!(build_command("restart", false).unwrap().1, vec!["/r", "/t", "0"]);
        assert_eq!(build_command("logoff", false).unwrap().1, vec!["/l"]);
        assert_eq!(build_command("hibernate", false).unwrap().1, vec!["/h"]);
    }

    #[test]
    fn sleep_uses_rundll32() {
        let (p, a) = build_command("sleep", false).unwrap();
        assert_eq!(p, "rundll32.exe");
        assert_eq!(a[0], "powrprof.dll,SetSuspendState");
    }

    #[test]
    fn unknown_action_rejected() {
        assert!(build_command("reboot", false).is_err());
    }

    #[test]
    fn dry_run_is_ok_without_executing() {
        set_dry_run(true);
        assert!(execute("shutdown", false).is_ok());
        set_dry_run(false);
    }
}
