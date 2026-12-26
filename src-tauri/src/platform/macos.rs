use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, AtomicI64};
use std::sync::{Arc, Mutex};

/// 对端必须是 Cipher 自带的外部助手 nm-host（同 uid + 可执行文件位于应用可执行目录下）。
/// 使用 LOCAL_PEERCRED（xucred）+ LOCAL_PEERPID + proc_pidpath 获取对端进程路径。
pub(crate) fn peer_is_trusted(stream: &UnixStream) -> bool {
    let Ok(exe) = std::env::current_exe() else { return false; };
    let Some(app_dir) = exe.parent() else { return false; };
    use std::os::unix::io::AsRawFd;
    let fd = stream.as_raw_fd();
    let mut cred: libc::xucred = unsafe { std::mem::zeroed() };
    let mut len = std::mem::size_of::<libc::xucred>() as libc::socklen_t;
    if unsafe {
        libc::getsockopt(
            fd,
            libc::SOL_LOCAL,
            libc::LOCAL_PEERCRED,
            &mut cred as *mut _ as *mut libc::c_void,
            &mut len,
        )
    } != 0
        || cred.cr_uid != unsafe { libc::geteuid() }
    {
        return false;
    }
    let mut pid: libc::pid_t = 0;
    let mut pid_len = std::mem::size_of::<libc::pid_t>() as libc::socklen_t;
    if unsafe {
        libc::getsockopt(
            fd,
            libc::SOL_LOCAL,
            libc::LOCAL_PEERPID,
            &mut pid as *mut _ as *mut libc::c_void,
            &mut pid_len,
        )
    } != 0
    {
        return false;
    }
    let mut buf = [0u8; 4096];
    let n = unsafe {
        libc::proc_pidpath(pid, buf.as_mut_ptr() as *mut libc::c_void, buf.len() as u32)
    };
    if n <= 0 {
        return false;
    }
    let p = std::path::PathBuf::from(String::from_utf8_lossy(&buf[..n as usize]).into_owned());
    crate::nm::is_nm_host_path(&p, app_dir)
}

/// 启动 macOS Unix socket 服务。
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