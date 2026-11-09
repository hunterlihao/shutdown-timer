//! 电源动作执行 + 可用性探测 + dry-run。
//!
//! 全部走 Windows 自带能力：关机/重启/注销/休眠用 `shutdown.exe`，睡眠用
//! `SetSuspendState`，锁屏用 `LockWorkStation`（与 Win+L 一致）。标准用户即可完成，
//! 因此不强制提权。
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
        "lock" => ("user32.dll", v(&["LockWorkStation"])),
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
    if is_dry_run() {
        let (prog, args) = build_command(action, force_close)?;
        crate::log::write(
            "power",
            format!("DRY-RUN 不执行：{} {}", prog, args.join(" ")),
        );
        return Ok(());
    }

    if action == "lock" {
        return lock_workstation();
    }

    // 睡眠直接调用 powrprof 的 SetSuspendState，而不是 rundll32。
    // rundll32 传参不可靠（BOOLEAN 参数被当字符串解析），而且开启休眠的机器上
    // 常被解释成「休眠」甚至完全没反应 —— 这是之前「睡眠没用」的主要原因。
    if action == "sleep" {
        return suspend();
    }

    let (prog, args) = build_command(action, force_close)?;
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

/// 锁定当前交互式桌面，行为与 Win+L 一致，不需要关机或管理员权限。
fn lock_workstation() -> AppResult<()> {
    crate::log::write("power", "调用 LockWorkStation()");
    let ok = unsafe { windows_sys::Win32::System::Shutdown::LockWorkStation() };
    if ok != 0 {
        crate::log::write("power", "锁屏请求已执行");
        Ok(())
    } else {
        let err = unsafe { windows_sys::Win32::Foundation::GetLastError() };
        let msg = format!("锁屏失败：LockWorkStation 返回错误码 {err}");
        crate::log::write("power", &msg);
        Err(AppError::msg(msg))
    }
}

/// 进入睡眠（非休眠）。直接调 Win32 API，返回值与错误码都会写日志。
fn suspend() -> AppResult<()> {
    // SetSuspendState 要求进程令牌里启用 SeShutdownPrivilege；不显式启用时
    // 常见结果是返回 false。先尝试启用（失败也继续，让 API 的真实错误暴露出来）。
    let priv_ok = enable_shutdown_privilege();
    if !priv_ok {
        let msg = "无法启用关机权限。请确认程序从普通目录（如桌面）运行，而不是带低完整性标记的工作区。";
        crate::log::write("power", msg);
        return Err(AppError::msg(msg));
    }
    // 当前电源计划若允许 Away Mode，调用会只关屏幕并保持 S0 运行，事件日志显示
    // “系统正在进入离开模式”，而不是 S3 睡眠。先对当前计划同时关闭 AC/DC 的
    // Away Mode；该设置已实测可由标准用户修改，无需管理员权限。
    disable_away_mode()?;
    crate::log::write(
        "power",
        "已关闭当前电源计划的离开模式，调用 SetSuspendState(hibernate=false)",
    );
    let ok = unsafe {
        windows_sys::Win32::System::Power::SetSuspendState(false, false, false)
    };
    if ok {
        crate::log::write("power", "SetSuspendState 返回成功，系统应已进入睡眠");
        Ok(())
    } else {
        let err = unsafe { windows_sys::Win32::Foundation::GetLastError() };
        let msg = if err == 0 {
            "睡眠失败：系统拒绝 SetSuspendState（可能不支持 S3 睡眠，或现代待机被策略禁用）".to_string()
        } else {
            format!("睡眠失败：SetSuspendState 返回 false，错误码 {err}")
        };
        crate::log::write("power", &msg);
        Err(AppError::msg(msg))
    }
}

/// 关闭当前电源计划的 Away Mode，确保睡眠进入真正的 S3，而非仅关闭显示器。
fn disable_away_mode() -> AppResult<()> {
    let commands: &[&[&str]] = &[
        &["/setacvalueindex", "SCHEME_CURRENT", "SUB_SLEEP", "AWAYMODE", "0"],
        &["/setdcvalueindex", "SCHEME_CURRENT", "SUB_SLEEP", "AWAYMODE", "0"],
        &["/setactive", "SCHEME_CURRENT"],
    ];
    for args in commands {
        let status = Command::new("powercfg.exe")
            .args(*args)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|e| AppError::msg(format!("无法配置睡眠模式：{e}")))?;
        if !status.success() {
            let code = status.code().unwrap_or(-1);
            let msg = format!(
                "无法关闭离开模式（powercfg {}，退出码 {code}），睡眠可能只会关闭显示器",
                args.join(" ")
            );
            crate::log::write("power", &msg);
            return Err(AppError::msg(msg));
        }
    }
    crate::log::write("power", "当前电源计划 AC/DC 的 Away Mode 均已设为 0");
    Ok(())
}

/// 在进程令牌里启用 SeShutdownPrivilege。返回是否成功启用。
fn enable_shutdown_privilege() -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_NOT_ALL_ASSIGNED};
    use windows_sys::Win32::Security::{
        AdjustTokenPrivileges, LookupPrivilegeValueW, LUID_AND_ATTRIBUTES, SE_PRIVILEGE_ENABLED,
        TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    unsafe {
        let mut token: windows_sys::Win32::Foundation::HANDLE = std::ptr::null_mut();
        if OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut token,
        ) == 0
        {
            let e = GetLastError();
            crate::log::write("power", format!("OpenProcessToken 失败（err={e}）"));
            return false;
        }

        let name = crate::winapi::to_wide("SeShutdownPrivilege");
        let mut luid: windows_sys::Win32::Foundation::LUID = std::mem::zeroed();
        if LookupPrivilegeValueW(std::ptr::null(), name.as_ptr(), &mut luid) == 0 {
            let e = GetLastError();
            crate::log::write("power", format!("LookupPrivilegeValueW 失败（err={e}）"));
            CloseHandle(token);
            return false;
        }

        let mut tp: TOKEN_PRIVILEGES = std::mem::zeroed();
        tp.PrivilegeCount = 1;
        tp.Privileges[0] = LUID_AND_ATTRIBUTES {
            Luid: luid,
            Attributes: SE_PRIVILEGE_ENABLED,
        };
        let ok = AdjustTokenPrivileges(
            token,
            0,
            &tp,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        let err = GetLastError();
        // AdjustTokenPrivileges 返回成功并不代表权限一定已启用：低完整性/受限令牌
        // 下可能静默保持禁用。必须读回 TOKEN_PRIVILEGES 验证实际状态。
        let enabled = ok != 0
            && err != ERROR_NOT_ALL_ASSIGNED
            && privilege_enabled(token, luid);
        CloseHandle(token);
        crate::log::write(
            "power",
            format!("启用 SeShutdownPrivilege：ok={ok} err={err} 实际启用={enabled}"),
        );
        enabled
    }
}

/// 读回进程令牌，确认指定权限的 Enabled 位确实已置上。
unsafe fn privilege_enabled(
    token: windows_sys::Win32::Foundation::HANDLE,
    luid: windows_sys::Win32::Foundation::LUID,
) -> bool {
    use windows_sys::Win32::Security::{
        GetTokenInformation, TokenPrivileges, SE_PRIVILEGE_ENABLED, TOKEN_PRIVILEGES,
    };

    let mut bytes = 0u32;
    GetTokenInformation(token, TokenPrivileges, std::ptr::null_mut(), 0, &mut bytes);
    if bytes == 0 {
        return false;
    }
    let mut buffer = vec![0u8; bytes as usize];
    if GetTokenInformation(
        token,
        TokenPrivileges,
        buffer.as_mut_ptr().cast(),
        bytes,
        &mut bytes,
    ) == 0
    {
        return false;
    }
    let privileges = &*(buffer.as_ptr() as *const TOKEN_PRIVILEGES);
    let entries = std::slice::from_raw_parts(
        privileges.Privileges.as_ptr(),
        privileges.PrivilegeCount as usize,
    );
    entries.iter().any(|entry| {
        entry.Luid.LowPart == luid.LowPart
            && entry.Luid.HighPart == luid.HighPart
            && entry.Attributes & SE_PRIVILEGE_ENABLED != 0
    })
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
    fn lock_uses_workstation_api() {
        let (p, a) = build_command("lock", false).unwrap();
        assert_eq!(p, "user32.dll");
        assert_eq!(a, vec!["LockWorkStation"]);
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
