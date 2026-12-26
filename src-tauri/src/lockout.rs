use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const LOCKOUT_FILE: &str = "lockout.json";
pub(crate) const MAX_FAILED_ATTEMPTS: u32 = 5;

/// 递增延迟：min(2^(n-5), 60) 秒，第 6 次起 1s，之后翻倍，封顶 60s
fn lockout_seconds(failed: u32) -> u64 {
    if failed <= MAX_FAILED_ATTEMPTS {
        return 0;
    }
    let n = failed - MAX_FAILED_ATTEMPTS;
    let secs = (2u64).pow(n.min(10)) / 2; // 1, 2, 4, 8, 16, 32, 64 capped at 60
    secs.min(60)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LockoutState {
    pub failed_attempts: u32,
    pub locked_until: u64, // unix seconds
}

impl LockoutState {
    pub fn load(vault_dir: &Path) -> Self {
        let path = vault_dir.join(LOCKOUT_FILE);
        std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or(Self {
                failed_attempts: 0,
                locked_until: 0,
            })
    }

    pub fn save(&self, vault_dir: &Path) {
        let path = vault_dir.join(LOCKOUT_FILE);
        if let Ok(data) = serde_json::to_string(self) {
            let _ = crate::secfs::write_atomic(&path, data.as_bytes());
        }
    }

    pub fn record_failure(&mut self, vault_dir: &Path) {
        self.failed_attempts += 1;
        if self.failed_attempts > MAX_FAILED_ATTEMPTS {
            let secs = lockout_seconds(self.failed_attempts);
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            self.locked_until = now + secs;
        }
        self.save(vault_dir);
    }

    pub fn record_success(&mut self, vault_dir: &Path) {
        self.failed_attempts = 0;
        self.locked_until = 0;
        self.save(vault_dir);
    }

    pub fn is_locked(&self) -> bool {
        if self.locked_until == 0 {
            return false;
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        now < self.locked_until
    }

    pub fn remaining_seconds(&self) -> u64 {
        if self.locked_until == 0 {
            return 0;
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        self.locked_until.saturating_sub(now)
    }

    pub fn remaining_attempts(&self) -> u32 {
        MAX_FAILED_ATTEMPTS.saturating_sub(self.failed_attempts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lockout_seconds_below_threshold_is_zero() {
        for i in 0..=MAX_FAILED_ATTEMPTS {
            assert_eq!(lockout_seconds(i), 0, "failed={} should be 0", i);
        }
    }

    #[test]
    fn lockout_seconds_grows_exponentially_capped_at_60() {
        assert_eq!(lockout_seconds(6), 1);
        assert_eq!(lockout_seconds(7), 2);
        assert_eq!(lockout_seconds(8), 4);
        assert_eq!(lockout_seconds(9), 8);
        assert_eq!(lockout_seconds(10), 16);
        assert_eq!(lockout_seconds(11), 32);
        // capped at 60
        assert_eq!(lockout_seconds(12), 60);
        assert_eq!(lockout_seconds(20), 60);
    }

    #[test]
    fn fresh_lockout_is_not_locked() {
        let state = LockoutState {
            failed_attempts: 0,
            locked_until: 0,
        };
        assert!(!state.is_locked());
        assert_eq!(state.remaining_seconds(), 0);
        assert_eq!(state.remaining_attempts(), 5);
    }

    #[test]
    fn after_few_failures_still_unlocked() {
        let mut state = LockoutState {
            failed_attempts: 0,
            locked_until: 0,
        };
        for _ in 0..MAX_FAILED_ATTEMPTS {
            state.record_failure(Path::new("/tmp"));
        }
        // <=5 failures: no lockout, locked_until stays 0
        assert!(!state.is_locked());
        assert_eq!(state.remaining_attempts(), 0);
    }

    #[test]
    fn after_sixth_failure_locked() {
        let mut state = LockoutState {
            failed_attempts: 0,
            locked_until: 0,
        };
        for _ in 0..=MAX_FAILED_ATTEMPTS {
            state.record_failure(Path::new("/tmp"));
        }
        assert!(state.is_locked());
        assert_eq!(state.remaining_attempts(), 0);
    }

    #[test]
    fn success_resets_lockout() {
        let mut state = LockoutState {
            failed_attempts: 0,
            locked_until: 0,
        };
        for _ in 0..=MAX_FAILED_ATTEMPTS {
            state.record_failure(Path::new("/tmp"));
        }
        assert!(state.is_locked());
        state.record_success(Path::new("/tmp"));
        assert!(!state.is_locked());
        assert_eq!(state.failed_attempts, 0);
        assert_eq!(state.remaining_attempts(), 5);
    }
}