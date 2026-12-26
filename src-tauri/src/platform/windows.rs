use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use windows::core::HSTRING;
use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, ERROR_PIPE_CONNECTED};
use windows::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId,
    PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_NAME_FORMAT,
};

/// 稳定的 64 位 FNV-1a 哈希：管道名跨二进制、跨 Rust 版本一致（不依赖 std 未指定实现）
fn fnv1a64(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// 管道名：per-user 确定性哈希（两侧 seed 统一小写，避免大小写漂移导致哈希不一致）
pub(crate) fn windows_pipe_name(seed_path: &str) -> String {
    format!(r"\\.\pipe\com.local.passwordvault.cipher.{:016x}", fnv1a64(&seed_path.to_lowercase()))
}

/// Windows 对端认证：客户端必须是应用安装目录下的 nm-host.exe（与 macOS peer_is_trusted 同语义）
pub(crate) fn pipe_peer_is_trusted(pipe: HANDLE, app_dir: &std::path::Path) -> bool {
    use std::os::windows::ffi::OsStringExt;
    let mut pid: u32 = 0;
    if unsafe { GetNamedPipeClientProcessId(pipe, &mut pid) }.is_err() || pid == 0 {
        return false;
    }
    let proc = match unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) } {
        Ok(h) => h,
        Err(_) => return false,
    };
    if proc.is_invalid() {
        return false;
    }
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(proc, PROCESS_NAME_FORMAT(0), windows::core::PWSTR(buf.as_mut_ptr()), &mut len) };
    let _ = unsafe { CloseHandle(proc) };
    if ok.is_err() {
        return false;
    }
    let path = std::path::PathBuf::from(std::ffi::OsString::from_wide(&buf[..len as usize]));
    crate::nm::is_nm_host_path(&path, app_dir)
}

/// 启动 Windows 命名管道服务。
pub(crate) fn start_socket(
    path: &str,
    app: Option<tauri::AppHandle>,
    vault: Arc<Mutex<Option<crate::vault::Vault>>>,
    last_active: Arc<AtomicI64>,
    fill_auth: Arc<AtomicI64>,
) -> Arc<AtomicBool> {
    let running = Arc::new(AtomicBool::new(true));
    let flag = running.clone();
    let enforce_peer_auth = app.is_some();
    let pipe_name = windows_pipe_name(path);
    std::thread::spawn(move || {
        let app_dir = std::env::current_exe()
            .ok()
            .and_then(|e| e.parent().map(|p| p.to_path_buf()));
        eprintln!("[nm] pipe 服务启动: {pipe_name}");
        loop {
            if !running.load(Ordering::Relaxed) {
                break;
            }
            let pipe = unsafe {
                CreateNamedPipeW(
                    &HSTRING::from(pipe_name.as_str()),
                    PIPE_ACCESS_DUPLEX,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                    crate::nm::MAX_CONNS as u32,
                    4096,
                    4096,
                    0,
                    None,
                )
            };
            if pipe == INVALID_HANDLE_VALUE {
                std::thread::sleep(std::time::Duration::from_millis(200));
                continue;
            }
            let connected = match unsafe { ConnectNamedPipe(pipe, None) } {
                Ok(()) => true,
                Err(e) => e.code().0 == (0x80070000 | ERROR_PIPE_CONNECTED.0) as i32,
            };
            if !connected {
                let _ = unsafe { CloseHandle(pipe) };
                continue;
            }
            if enforce_peer_auth {
                let trusted = app_dir.as_ref().is_some_and(|d| pipe_peer_is_trusted(pipe, d));
                if !trusted {
                    eprintln!("[nm] 拒绝未认证的对端（非 nm-host）");
                    let _ = unsafe { CloseHandle(pipe) };
                    continue;
                }
            }
            let vault = vault.clone();
            let app = app.clone();
            let last_active = last_active.clone();
            let fill_auth = fill_auth.clone();
            let mut stream = crate::nm::PipeStream::from_handle(pipe);
            if let Err(e) = std::thread::Builder::new().spawn(move || {
                crate::nm::handle_connection(&mut stream, vault, app, last_active, fill_auth);
            }) {
                eprintln!("[nm] 线程创建失败: {e}");
            }
        }
    });
    flag
}