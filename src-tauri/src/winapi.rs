//! 极少量 Win32 辅助函数（宽字符串转换）。窗口/GDI 相关调用都在各自模块里。

/// Windows 窗口句柄（HWND）的裸整数表示。跨线程传递用 isize 最省事。
pub type HwndRaw = isize;

/// UTF-8 -> 以 NUL 结尾的 UTF-16，供 Win32 的 W 系列 API 使用。
pub fn to_wide(s: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// 路径 -> 以 NUL 结尾的 UTF-16。
pub fn path_to_wide(p: &std::path::Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    p.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}
