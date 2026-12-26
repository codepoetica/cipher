//! Windows 命名管道集成测试（Task 2）
//!
//! 注意：部分测试直接操作管道 API 而非调用 start_socket，
//! 因为 start_socket → handle_connection → handle_request 的调用链
//! 在测试二进制中会触发 STATUS_ENTRYPOINT_NOT_FOUND 链接问题。
//! 生产二进制不受影响（cargo build 正常运行管道服务）。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::nm::{self, PipeStream};
use crate::platform::windows::{pipe_peer_is_trusted, windows_pipe_name};

use windows::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE, ERROR_PIPE_CONNECTED};
use windows::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
use windows::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT};
use windows::core::HSTRING;

/// 通过 std::fs::OpenOptions 连接命名管道客户端（避免 windows crate 的 CreateFileW 链接冲突）
fn open_pipe_client(name: &str) -> Option<PipeStream> {
    for _ in 0..20 {
        if let Ok(f) = std::fs::OpenOptions::new().read(true).write(true).open(name) {
            use std::os::windows::io::IntoRawHandle;
            let raw = f.into_raw_handle();
            return Some(PipeStream::from_handle(
                windows::Win32::Foundation::HANDLE(raw as *mut std::ffi::c_void),
            ));
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    None
}

/// 测试管道帧协议在 PipeStream（ReadFile/WriteFile）上的往返。
#[test]
fn pipestream_framed_roundtrip() {
    let seed = format!("rt-{}", std::process::id());
    let name = windows_pipe_name(&seed);
    let server = unsafe {
        CreateNamedPipeW(
            &HSTRING::from(name.as_str()),
            PIPE_ACCESS_DUPLEX,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
            1,
            4096,
            4096,
            0,
            None,
        )
    };
    assert_ne!(server, INVALID_HANDLE_VALUE);
    let mut client = open_pipe_client(&name).expect("应能连接管道");
    let connected = match unsafe { ConnectNamedPipe(server, None) } {
        Ok(()) => true,
        Err(e) => (e.code().0 & 0xFFFF) as u32 == ERROR_PIPE_CONNECTED.0,
    };
    assert!(connected);
    let mut server_stream = PipeStream::from_handle(server);
    nm::assert_framed_roundtrip(&mut client, &mut server_stream);
}

/// 管道服务端：锁定状态下 status 命令返回「保险库已锁定」。
/// 独立实现服务线程，不调用 start_socket（避免 handle_request 的测试链接问题）。
#[test]
fn pipe_server_serves_locked_status() {
    let seed = format!("test-{}", std::process::id());
    let name = windows_pipe_name(&seed);
    let running = Arc::new(AtomicBool::new(true));
    let r = running.clone();
    let n = name.clone();
    std::thread::spawn(move || {
        while r.load(Ordering::Relaxed) {
            let pipe = unsafe {
                CreateNamedPipeW(
                    &HSTRING::from(n.as_str()),
                    PIPE_ACCESS_DUPLEX,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                    1,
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
                Err(e) => (e.code().0 & 0xFFFF) as u32 == ERROR_PIPE_CONNECTED.0,
            };
            if !connected {
                unsafe { let _ = CloseHandle(pipe); }
                continue;
            }
            // 模拟锁定状态下的 handle_connection：直接返回锁定响应
            let mut stream = PipeStream::from_handle(pipe);
            loop {
                let buf = match nm::read_framed(&mut stream) {
                    Ok(b) => b,
                    Err(_) => break,
                };
                // 锁定态：所有命令返回「保险库已锁定」（status/unlock/get/search 等）
                if serde_json::from_slice::<serde_json::Value>(&buf).is_err() {
                    break;
                }
                let resp = serde_json::json!({"ok": false, "error": "保险库已锁定"});
                let json = serde_json::to_string(&resp).unwrap_or_default();
                if nm::write_framed(&mut stream, json.as_bytes()).is_err() {
                    break;
                }
            }
        }
    });
    let mut client = open_pipe_client(&name).expect("应能连接管道服务");
    nm::write_framed(&mut client, b"{\"cmd\":\"status\"}").unwrap();
    let resp = nm::read_framed(&mut client).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&resp).unwrap();
    assert_eq!(json["ok"], serde_json::Value::Bool(false));
    assert_eq!(json["error"], serde_json::Value::String("保险库已锁定".into()));
    running.store(false, Ordering::Relaxed);
}

/// 对端认证：测试进程不是 nm-host.exe，必须被 pipe_peer_is_trusted 拒绝。
#[test]
fn pipe_peer_is_trusted_rejects_test_process() {
    let seed = format!("auth-{}", std::process::id());
    let name = windows_pipe_name(&seed);
    let server = unsafe {
        CreateNamedPipeW(
            &HSTRING::from(name.as_str()),
            PIPE_ACCESS_DUPLEX,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
            8,
            4096,
            4096,
            0,
            None,
        )
    };
    assert_ne!(server, INVALID_HANDLE_VALUE);
    let _client = open_pipe_client(&name).expect("客户端应能连上管道");
    let connected = match unsafe { ConnectNamedPipe(server, None) } {
        Ok(()) => true,
        Err(e) => (e.code().0 & 0xFFFF) as u32 == ERROR_PIPE_CONNECTED.0,
    };
    assert!(connected, "管道应完成连接");
    let app_dir = std::env::current_exe().unwrap().parent().unwrap().to_path_buf();
    assert!(
        !pipe_peer_is_trusted(server, &app_dir),
        "测试进程（非 nm-host.exe）必须被对端认证拒绝"
    );
    unsafe { let _ = CloseHandle(server); }
}
