//! 开机自启：直接写 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`。
//!
//! 刻意不用 tauri-plugin-autostart（依赖链上有平台专用 crate，离线解析会失败）。
//! 只写 HKCU，不碰 HKLM —— 不需要管理员权限，也不构成「安装」，与便携版定位一致。

use winreg::enums::HKEY_CURRENT_USER;
use winreg::RegKey;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "ShutdownTimer";

/// 当前是否已设置开机自启，**且那条记录指向的就是这个 exe**。
///
/// 只判断「值存在」不够：便携版被挪到别的文件夹后，注册表里那条仍指着旧路径，
/// 界面却会显示「已开启」而实际上登录时什么都不会启动。
pub fn is_enabled() -> bool {
    let Ok(current) = std::env::current_exe() else {
        return false;
    };
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN_KEY)
        .and_then(|k| k.get_value::<String, _>(VALUE_NAME))
        .map(|stored| points_at(&stored, &current))
        .unwrap_or(false)
}

fn points_at(stored: &str, current: &std::path::Path) -> bool {
    let raw = stored.trim().trim_matches('"').trim();
    if raw.is_empty() {
        return false;
    }
    match (std::path::Path::new(raw).canonicalize(), current.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => raw.eq_ignore_ascii_case(&current.to_string_lossy()),
    }
}

/// 设置 / 取消开机自启
pub fn set(enabled: bool) -> std::io::Result<()> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu.create_subkey(RUN_KEY)?;

    if enabled {
        let exe = std::env::current_exe()?;
        // exe 路径通常含空格，必须带引号，否则系统会按空格切分命令行
        key.set_value(VALUE_NAME, &format!("\"{}\"", exe.display()))?;
    } else {
        match key.delete_value(VALUE_NAME) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}
