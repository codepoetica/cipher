//! TOTP 验证码命令。

use crate::{AppState, touch_activity, totp_code_value};
use tauri::State;

#[tauri::command]
pub fn totp_code(
    state: State<AppState>,
    secret: String,
    algorithm: Option<String>,
    digits: Option<u32>,
    period: Option<u64>,
) -> Result<String, String> {
    // V-02：TOTP 由保险库解锁态提供。锁定态直接拒绝，与 recovery 命令对齐，
    // 防止任意调用方在未解锁时驱动 TOTP 计算。
    if state.vault.lock().unwrap().is_none() {
        return Err("保险库已锁定".into());
    }
    touch_activity(&state);
    totp_code_value(&secret, algorithm.as_deref(), digits, period)
}
