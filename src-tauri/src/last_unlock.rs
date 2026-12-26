//! 防钓鱼提示：记录最近一次成功解锁的信息（时间、方式、主机名）。
//! 解锁后在前端展示，帮助用户确认是否是自己本机/本人在解锁，
//! 防止钓鱼软件远程解锁后用户不知情。
//!
//! 遵循 `lockout.rs` 模式：JSON 文件持久化 + `secfs::write_atomic()`。

use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const LAST_UNLOCK_FILE: &str = "last_unlock.json";

/// 最近一次解锁记录
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LastUnlock {
    /// 解锁时间戳（unix 秒）
    pub timestamp: i64,
    /// 解锁方式（"password" / "biometric" / "recovery"）
    pub method: String,
    /// 本机主机名
    pub hostname: String,
}

/// 记录一次成功解锁。
pub fn record(vault_dir: &Path, method: &str, hostname: &str) {
    let rec = LastUnlock {
        timestamp: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64,
        method: method.to_string(),
        hostname: hostname.to_string(),
    };
    let path = vault_dir.join(LAST_UNLOCK_FILE);
    if let Ok(data) = serde_json::to_string(&rec) {
        let _ = crate::secfs::write_atomic(&path, data.as_bytes());
    }
}

/// 读取最近一次解锁记录，文件不存在时返回 None。
pub fn load(vault_dir: &Path) -> Option<LastUnlock> {
    let path = vault_dir.join(LAST_UNLOCK_FILE);
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
}

/// 获取本机主机名。失败时返回 "unknown"。
pub fn hostname() -> String {
    #[cfg(target_os = "macos")]
    {
        // 通过 hostname 命令获取，兼容各种环境
        let out = std::process::Command::new("hostname")
            .output()
            .ok()
            .and_then(|o| {
                if o.status.success() {
                    String::from_utf8(o.stdout).ok()
                } else {
                    None
                }
            })
            .map(|s| s.trim().to_string());
        return out.unwrap_or_else(|| "unknown".into());
    }

    #[cfg(windows)]
    {
        // Windows 上通过环境变量 COMPUTERNAME 获取
        std::env::var("COMPUTERNAME").unwrap_or_else(|_| "unknown".into())
    }

    #[cfg(not(any(target_os = "macos", windows)))]
    {
        std::env::var("HOSTNAME").unwrap_or_else(|_| "unknown".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn load_nonexistent_returns_none() {
        let dir = std::env::temp_dir();
        assert!(load(&dir).is_none());
    }

    #[test]
    fn record_then_load_roundtrip() {
        let dir = std::env::temp_dir();
        let test_path = dir.join(LAST_UNLOCK_FILE);
        // 清理遗存
        let _ = fs::remove_file(&test_path);

        record(&dir, "password", "test-host");
        let loaded = load(&dir).expect("should load after record");
        assert_eq!(loaded.method, "password");
        assert_eq!(loaded.hostname, "test-host");
        assert!(loaded.timestamp > 0);
        assert!(loaded.timestamp <= SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64);

        // 清理
        let _ = fs::remove_file(&test_path);
    }

    #[test]
    fn hostname_returns_non_empty() {
        let name = hostname();
        assert!(!name.is_empty(), "hostname should not be empty");
    }
}