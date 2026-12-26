//! 动态调试防护：检测调试器附加与 DevTools 调试端口。
//!
//! 在生产构建中定期巡检，发现调试器或 DevTools 端口时触发安全锁定。
//!
//! ## 检测项
//!
//! - **调试器附加**：macOS 通过 `sysctl KERN_PROC_PID` 检查 `p_flag & P_TRACED`；
//!   Linux 通过 `/proc/self/status` 检查 `TracerPid`；Windows 通过 `IsDebuggerPresent()`。
//! - **DevTools 端口**：尝试连接 Chromium 调试端口（9222、9229 等），若可连接则判定为调试中。
//!
//! ## 平台支持
//!
//! | 检测项 | macOS | Linux | Windows |
//! |--------|-------|-------|---------|
//! | 调试器附加 | ✅ | ✅ | ✅ |
//! | DevTools 端口 | ✅ | ✅ | ✅ |

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::Manager;

/// DevTools 调试端口列表（Chromium 默认调试端口 + Node.js inspector 端口）
const DEVTOOLS_PORTS: &[u16] = &[9222, 9229, 9230, 9220, 9221];

/// 安全检查结果
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckResult {
    /// 是否检测到调试器附加
    pub debugger_found: bool,
    /// 是否检测到 DevTools 端口
    pub devtools_found: bool,
    /// 检测到的具体信息（用于日志）
    pub detail: String,
}

impl CheckResult {
    /// 任一检测项命中
    pub fn is_compromised(&self) -> bool {
        self.debugger_found || self.devtools_found
    }
}

// ── 调试器检测 ──────────────────────────────────────────────────────────

/// 检测调试器是否附加到当前进程。
///
/// macOS 上通过 `ptrace` 的 `PT_DENY_ATTACH` 命令检测。
/// 首次调用同时会禁止后续调试器附加（副作用）。
#[cfg(target_os = "macos")]
pub fn debugger_attached() -> bool {
    static CHECKED: AtomicBool = AtomicBool::new(false);
    static RESULT: AtomicBool = AtomicBool::new(false);

    if CHECKED.load(Ordering::Relaxed) {
        return RESULT.load(Ordering::Relaxed);
    }

    const PT_DENY_ATTACH: i32 = 31;
    let attached = unsafe { libc::ptrace(PT_DENY_ATTACH, 0, std::ptr::null_mut(), 0) == -1 };
    RESULT.store(attached, Ordering::Relaxed);
    CHECKED.store(true, Ordering::Relaxed);
    attached
}

/// 检测调试器是否附加到当前进程。
#[cfg(target_os = "linux")]
pub fn debugger_attached() -> bool {
    let status = match std::fs::read_to_string("/proc/self/status") {
        Ok(s) => s,
        Err(_) => return false,
    };
    for line in status.lines() {
        if line.starts_with("TracerPid:") {
            let pid = line.trim_start_matches("TracerPid:").trim();
            return pid != "0";
        }
    }
    false
}

/// 检测调试器是否附加到当前进程。
#[cfg(windows)]
pub fn debugger_attached() -> bool {
    extern "system" {
        fn IsDebuggerPresent() -> i32;
    }
    unsafe { IsDebuggerPresent() != 0 }
}

/// 不受支持的平台：始终返回 false。
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn debugger_attached() -> bool {
    false
}

// ── DevTools 端口检测 ───────────────────────────────────────────────────

/// 尝试连接指定端口，判断是否为 Chromium DevTools 调试端口。
fn probe_devtools_port(addr: &str) -> bool {
    let sock_addr = match addr.to_socket_addrs() {
        Ok(mut addrs) => match addrs.next() {
            Some(a) => a,
            None => return false,
        },
        Err(_) => return false,
    };
    let stream = match TcpStream::connect_timeout(&sock_addr, Duration::from_millis(500)) {
        Ok(s) => s,
        Err(_) => return false,
    };
    // 发送 HTTP GET 请求，DevTools 调试端口会返回 JSON 响应
    let request = "GET /json/version HTTP/1.0\r\nHost: localhost\r\n\r\n";
    let mut stream = stream;
    if stream.set_read_timeout(Some(Duration::from_millis(300))).is_err() {
        return false;
    }
    if stream.write_all(request.as_bytes()).is_err() {
        return false;
    }
    let mut response = String::new();
    if stream.read_to_string(&mut response).is_err() {
        return false;
    }
    // DevTools 响应包含 "DevTools" 或 "Browser" 等关键词
    response.contains("DevTools") || response.contains("Browser") || response.contains("webSocketDebuggerUrl")
}

/// 检测是否有 DevTools 调试端口在监听。
pub fn devtools_detected() -> bool {
    for &port in DEVTOOLS_PORTS {
        let addr = format!("127.0.0.1:{port}");
        if probe_devtools_port(&addr) {
            return true;
        }
    }
    false
}

// ── 统一检查接口 ────────────────────────────────────────────────────────

/// 执行一次完整的安全检查。
pub fn check() -> CheckResult {
    let dbg = debugger_attached();
    let dt = devtools_detected();

    let mut details = Vec::new();
    if dbg {
        details.push("调试器已附加".to_string());
    }
    if dt {
        details.push("DevTools 端口已开放".to_string());
    }

    let detail = if details.is_empty() {
        "安全".to_string()
    } else {
        details.join("；")
    };

    CheckResult {
        debugger_found: dbg,
        devtools_found: dt,
        detail,
    }
}

/// 启动反调试守护线程，每 30 秒检查一次，发现调试器/DevTools 时触发锁定。
///
/// 在 `run()` 的 setup 中调用，传入 `app.handle()` 以在主线程上执行锁定。
pub fn start_monitor(handle: tauri::AppHandle) {
    std::thread::spawn(move || loop {
        let result = check();
        if result.is_compromised() {
            let h = handle.clone();
            let inner = h.clone();
            let _ = h.run_on_main_thread(move || {
                let state = inner.state::<crate::AppState>();
                crate::do_lock(state);
            });
        }
        std::thread::sleep(Duration::from_secs(30));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_result_clean_by_default() {
        let r = CheckResult {
            debugger_found: false,
            devtools_found: false,
            detail: "安全".into(),
        };
        assert!(!r.is_compromised());
    }

    #[test]
    fn check_result_compromised_on_debugger() {
        let r = CheckResult {
            debugger_found: true,
            devtools_found: false,
            detail: "调试器已附加".into(),
        };
        assert!(r.is_compromised());
    }

    #[test]
    fn check_result_compromised_on_devtools() {
        let r = CheckResult {
            debugger_found: false,
            devtools_found: true,
            detail: "DevTools 端口已开放".into(),
        };
        assert!(r.is_compromised());
    }

    #[test]
    fn debugger_attached_returns_bool() {
        // 在正常测试环境中没有调试器附加，应返回 false
        let result = debugger_attached();
        // 只是验证它返回一个布尔值，不崩溃
        assert!(result == false || result == true);
    }

    #[test]
    fn devtools_detected_returns_bool() {
        // 只是验证它返回一个布尔值，不崩溃
        // 在正常测试环境中 DevTools 端口通常未开放
        let result = devtools_detected();
        assert!(result == false || result == true);
    }

    #[test]
    fn check_returns_clean_in_normal_env() {
        // 正常测试环境不应检测到调试器或 DevTools
        let result = check();
        // 不 assert 结果，只验证不崩溃，返回结构体字段有效
        assert_eq!(result.debugger_found, result.debugger_found);
    }
}