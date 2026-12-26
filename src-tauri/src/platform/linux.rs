use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, AtomicI64};
use std::sync::{Arc, Mutex};

/// 对端必须是 Cipher 自带的外部助手 nm-host（同 uid + 可执行文件位于应用可执行目录下）。
/// 使用 SO_PEERCRED + /proc/pid/exe 获取对端进程路径。
pub(crate) fn peer_is_trusted(stream: &UnixStream) -> bool {
    let Ok(exe) = std::env::current_exe() else { return false; };
    let Some(app_dir) = exe.parent() else { return false; };
    use std::os::unix::io::AsRawFd;
    let fd = stream.as_raw_fd();
    let mut cred: libc::ucred = unsafe { std::mem::zeroed() };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    if unsafe {
        libc::getsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            &mut cred as *mut _ as *mut libc::c_void,
            &mut len,
        )
    } != 0
        || cred.uid != unsafe { libc::geteuid() }
    {
        return false;
    }
    let link = format!("/proc/{}/exe", cred.pid);
    match std::fs::read_link(link) {
        Ok(p) => crate::nm::is_nm_host_path(&p, app_dir),
        Err(_) => false,
    }
}

/// 启动 Linux Unix socket 服务。
pub(crate) fn start_socket(
    path: &str,
    app: Option<tauri::AppHandle>,
    vault: Arc<Mutex<Option<crate::vault::Vault>>>,
    last_active: Arc<AtomicI64>,
    fill_auth: Arc<AtomicI64>,
) -> Arc<AtomicBool> {
    let enforce_peer_auth = app.is_some();
    crate::nm::run_unix_accept_loop(
        path,
        enforce_peer_auth,
        peer_is_trusted,
        vault,
        app,
        last_active,
        fill_auth,
    )
}