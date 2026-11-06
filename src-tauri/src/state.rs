//! 全局状态。由 Tauri 托管（`app.manage`），命令、调度线程、托盘共享同一份。

use crate::db::Db;
use crate::portable::PortablePaths;

pub struct AppState {
    pub paths: PortablePaths,
    pub db: Db,
}

impl AppState {
    pub fn new(paths: PortablePaths, db: Db) -> Self {
        Self { paths, db }
    }

    /// WebView2 用户数据目录。放进 data\ 是为了便携版「零残留」。
    pub fn webview_cache_dir(&self) -> std::path::PathBuf {
        self.paths.data_dir.join("webview")
    }
}
