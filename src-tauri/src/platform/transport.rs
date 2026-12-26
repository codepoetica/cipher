use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI64};
use std::sync::{Arc, Mutex};
use tauri::AppHandle;

/// 启动传输服务（socket/pipe 常驻监听）。
/// macOS/Linux：Unix socket；Windows：命名管道。
/// iOS/Android 回退：空实现，返回 false 标志。
pub fn start(
    path: &str,
    app: Option<AppHandle>,
    vault: Arc<Mutex<Option<crate::vault::Vault>>>,
    last_active: Arc<AtomicI64>,
    fill_auth: Arc<AtomicI64>,
) -> Arc<AtomicBool> {
    #[cfg(target_os = "macos")]
    {
        super::macos::start_socket(path, app, vault, last_active, fill_auth)
    }
    #[cfg(target_os = "linux")]
    {
        super::linux::start_socket(path, app, vault, last_active, fill_auth)
    }
    #[cfg(windows)]
    {
        super::windows::start_socket(path, app, vault, last_active, fill_auth)
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        let _ = (path, app, vault, last_active, fill_auth);
        Arc::new(AtomicBool::new(false))
    }
}

/// 平台寻址路径：unix 拼 app_data_dir/cipher.sock，windows 返回管道名哈希种子。
pub fn path(app_data_dir: &Path) -> String {
    #[cfg(unix)]
    {
        app_data_dir.join("cipher.sock").to_string_lossy().to_string()
    }
    #[cfg(windows)]
    {
        app_data_dir.to_string_lossy().to_string()
    }
}