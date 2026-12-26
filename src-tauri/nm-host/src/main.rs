use std::io::{self, Read, Write};
#[cfg(unix)]
use std::env;
#[cfg(unix)]
use std::os::unix::net::UnixStream;

/// 把错误串安全嵌入 JSON：转义引号/反斜杠/控制字符，保证 nm-host 输出的错误帧始终是合法 JSON。
/// （管道名含 `\\.\pipe\...` 反斜杠，直接 format 会产生非法 JSON，Chrome 会报 "invalid JSON message" 并丢弃）
fn json_err(e: impl std::fmt::Display) -> String {
    let s = e.to_string();
    let mut out = String::with_capacity(s.len() + 16);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    format!("{{\"ok\":false,\"error\":\"{out}\"}}")
}

/// 从 stdin 读取一条 Native Messaging 消息（4 字节小端序长度 + JSON）
fn read_nm_message() -> Result<Vec<u8>, String> {
    let mut len_buf = [0u8; 4];
    io::stdin().read_exact(&mut len_buf).map_err(|e| format!("读取长度失败: {e}"))?;
    let len = u32::from_le_bytes(len_buf) as usize;
    if len == 0 || len > 1024 * 1024 {
        return Err(format!("消息长度非法: {len}"));
    }
    let mut buf = vec![0u8; len];
    io::stdin().read_exact(&mut buf).map_err(|e| format!("读取消息失败: {e}"))?;
    Ok(buf)
}

/// 写入一条 Native Messaging 消息到 stdout
fn write_nm_message(data: &[u8]) -> Result<(), String> {
    let len = data.len() as u32;
    let len_buf = len.to_le_bytes();
    let mut stdout = io::stdout();
    stdout.write_all(&len_buf).map_err(|e| format!("写入长度失败: {e}"))?;
    stdout.write_all(data).map_err(|e| format!("写入消息失败: {e}"))?;
    stdout.flush().map_err(|e| format!("flush 失败: {e}"))
}

fn main() {
    #[cfg(not(unix))]
    {
        let pipe_name = std::env::var("CIPHER_PIPE").unwrap_or_else(|_| default_pipe_name());
        if let Err(e) = win::run(&pipe_name) {
            let err = json_err(e);
            let _ = write_nm_message(err.as_bytes());
        }
        return;
    }

    #[cfg(unix)]
    {
    let socket_path = env::var("CIPHER_SOCKET_PATH")
        .unwrap_or_else(|_| {
            // 默认路径：与 Cipher app data 目录一致（tauri.conf.json identifier = com.local.passwordvault）
            let home = env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
            format!("{home}/Library/Application Support/com.local.passwordvault/cipher.sock")
        });

    // 连接 Unix socket（带指数退避，覆盖冷启动 socket 未就绪窗口）
    #[cfg(unix)]
    const RETRY_MS: &[u64] = &[100, 200, 400, 500, 500, 500, 500];
    let mut retries = RETRY_MS;
    let mut last_err;
    let mut stream = loop {
        match UnixStream::connect(&socket_path) {
            Ok(s) => break s,
            Err(e) => {
                last_err = e.to_string();
                if let Some((&delay, rest)) = retries.split_first() {
                    retries = rest;
                    std::thread::sleep(std::time::Duration::from_millis(delay));
                } else {
                    let err = format!("{{\"ok\":false,\"error\":\"无法连接 Cipher（重试耗尽）: {last_err}\"}}");
                    let _ = write_nm_message(err.as_bytes());
                    return;
                }
            }
        }
    };

    loop {
        match read_nm_message() {
            Ok(req) => {
                // 转发到 Unix socket（4 字节小端长度前缀 + payload）
                if let Err(e) = stream.write_all(&(req.len() as u32).to_le_bytes()) {
                    let err = format!("{{\"ok\":false,\"error\":\"socket 写入失败：{e}\"}}");
                    let _ = write_nm_message(err.as_bytes());
                    break;
                }
                if let Err(e) = stream.write_all(&req) {
                    let err = format!("{{\"ok\":false,\"error\":\"socket 写入失败：{e}\"}}");
                    let _ = write_nm_message(err.as_bytes());
                    break;
                }
                // 读取响应（4 字节长度前缀 + payload）
                let mut len_buf = [0u8; 4];
                let mut read_exact = |buf: &mut [u8]| -> Result<(), String> {
                    let mut n = 0;
                    while n < buf.len() {
                        match stream.read(&mut buf[n..]) {
                            Ok(0) => return Err("socket 连接关闭".into()),
                            Ok(m) => n += m,
                            Err(e) => return Err(format!("socket 读取失败：{e}")),
                        }
                    }
                    Ok(())
                };
                let resp = (|| -> Result<Vec<u8>, String> {
                    read_exact(&mut len_buf)?;
                    let len = u32::from_le_bytes(len_buf) as usize;
                    if len == 0 || len > 1024 * 1024 {
                        return Err(format!("响应长度非法: {len}"));
                    }
                    let mut resp_buf = vec![0u8; len];
                    read_exact(&mut resp_buf)?;
                    Ok(resp_buf)
                })();
                match resp {
                    Ok(b) => {
                        if let Err(e) = write_nm_message(&b) {
                            eprintln!("写入 stdout 失败：{e}");
                            break;
                        }
                    }
                    Err(e) => {
                        let err = json_err(e);
                        let _ = write_nm_message(err.as_bytes());
                        break;
                    }
                }
            }
            Err(e) => {
                let err = json_err(e);
                let _ = write_nm_message(err.as_bytes());
                break;
            }
        }
    }
    }
}

#[cfg(windows)]
mod win {
    use std::io::{Read, Write};
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, ERROR_PIPE_BUSY, GENERIC_READ, GENERIC_WRITE};
    use windows::Win32::Storage::FileSystem::{CreateFileW, ReadFile, WriteFile, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_MODE, OPEN_EXISTING};
    use windows::Win32::System::Pipes::WaitNamedPipeW;

    /// 客户端管道流：封装 HANDLE，供帧收发复用（与服务端 PipeStream 同构）
    pub struct PipeClient {
        handle: HANDLE,
    }

    impl PipeClient {
        pub fn connect(name: &str) -> Result<Self, String> {
            for _ in 0..10 {
                let mut busy = false;
                let h = match unsafe {
                    CreateFileW(&HSTRING::from(name), (GENERIC_READ | GENERIC_WRITE).0, FILE_SHARE_MODE(0), None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None)
                } {
                    Ok(h) => h,
                    Err(e) => {
                        // 从 Err 值取错误码：GetLastError 在 windows crate 返回 Err 后已被清空，不可靠
                        busy = (e.code().0 & 0xFFFF) as u32 == ERROR_PIPE_BUSY.0;
                        INVALID_HANDLE_VALUE
                    },
                };
                if h != INVALID_HANDLE_VALUE {
                    return Ok(Self { handle: h });
                }
                if busy {
                    // 服务端实例忙：等待其就绪后重试
                    if unsafe { WaitNamedPipeW(&HSTRING::from(name), 5000) }.as_bool() {
                        continue;
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(format!("连接管道失败: {name}"))
        }
    }

    impl Drop for PipeClient {
        fn drop(&mut self) {
            let _ = unsafe { CloseHandle(self.handle) };
        }
    }

    impl Read for PipeClient {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let mut n: u32 = 0;
            match unsafe { ReadFile(self.handle, Some(buf), Some(&mut n), None) } {
                Ok(()) => Ok(n as usize),
                Err(e) => {
                    let code = (e.code().0 & 0xFFFF) as u32;
                    if code == 109 || code == 233 {
                        return Ok(0); // broken pipe → EOF
                    }
                    Err(std::io::Error::other(e))
                }
            }
        }
    }

    impl Write for PipeClient {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            let mut n: u32 = 0;
            match unsafe { WriteFile(self.handle, Some(buf), Some(&mut n), None) } {
                Ok(()) => Ok(n as usize),
                Err(e) => Err(std::io::Error::other(e)),
            }
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// 主循环：stdin 帧 → 管道转发 → stdout 帧（与服务端同帧协议）
    pub fn run(pipe_name: &str) -> Result<(), String> {
        let mut stream = PipeClient::connect(pipe_name)?;
        loop {
            let req = super::read_nm_message()?;
            stream.write_all(&(req.len() as u32).to_le_bytes()).map_err(|e| format!("pipe 写入失败: {e}"))?;
            stream.write_all(&req).map_err(|e| format!("pipe 写入失败: {e}"))?;
            let mut len_buf = [0u8; 4];
            let mut read_exact = |buf: &mut [u8]| -> Result<(), String> {
                let mut n = 0;
                while n < buf.len() {
                    match stream.read(&mut buf[n..]) {
                        Ok(0) => return Err("管道连接关闭".into()),
                        Ok(m) => n += m,
                        Err(e) => return Err(format!("管道读取失败：{e}")),
                    }
                }
                Ok(())
            };
            read_exact(&mut len_buf)?;
            let len = u32::from_le_bytes(len_buf);
            if len == 0 || len > 1024 * 1024 {
                return Err(format!("响应长度非法: {len}"));
            }
            let mut resp = vec![0u8; len as usize];
            read_exact(&mut resp)?;
            super::write_nm_message(&resp).map_err(|e| e)?;
        }
    }
}

/// 稳定的 64 位 FNV-1a 哈希：管道名跨二进制、跨 Rust 版本一致（不依赖 std 未指定实现）
#[cfg(windows)]
fn fnv1a64(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Windows 默认管道名（与 app 端 seed 算法一致：小写哈希 %APPDATA%\com.local.passwordvault）
#[cfg(windows)]
fn default_pipe_name() -> String {
    let appdata = std::env::var("APPDATA").unwrap_or_default();
    let seed = format!("{appdata}\\com.local.passwordvault");
    format!(r"\\.\pipe\com.local.passwordvault.cipher.{:016x}", fnv1a64(&seed.to_lowercase()))
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn connect_fails_on_missing_pipe() {
        let r = super::win::PipeClient::connect(r"\\.\pipe\com.local.passwordvault.cipher.definitely-not-a-real-pipe");
        assert!(r.is_err(), "连接不存在的管道必须失败");
    }
}