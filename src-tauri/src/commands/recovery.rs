//! 紧急恢复码命令。

use crate::{
    AppState, hello, last_unlock, lockout_remaining, record_failed_attempt, recovery, vault,
    vault_dir_inner,
};
use tauri::State;
use zeroize::Zeroize;

/// 生成紧急恢复码，返回明文（仅此一次展示）
#[tauri::command]
pub fn generate_recovery_codes(state: State<AppState>) -> Result<Vec<String>, String> {
    if state.vault.lock().unwrap().is_none() {
        return Err("保险库已锁定".into());
    }
    let path = state.vault_path.lock().unwrap().clone();
    recovery::generate_and_save(&path)
}

#[tauri::command]
pub fn recovery_remaining(state: State<AppState>) -> Result<usize, String> {
    if state.vault.lock().unwrap().is_none() {
        return Err("保险库已锁定".into());
    }
    let path = state.vault_path.lock().unwrap().clone();
    recovery::remaining(&path)
}

#[tauri::command]
pub fn recovery_clear(state: State<AppState>) -> Result<(), String> {
    if state.vault.lock().unwrap().is_none() {
        return Err("保险库已锁定".into());
    }
    let path = state.vault_path.lock().unwrap().clone();
    recovery::clear(&path)
}

/// 恢复码重置主密码：校验恢复码 → 新密码重加密保险库（用于主密码遗忘）
#[tauri::command]
pub fn recover_vault(
    state: State<AppState>,
    app: tauri::AppHandle,
    mut recovery_code: String,
    mut new_password: String,
) -> Result<(), String> {
    // F9：与 unlock 一致的锁退避，防止对恢复码做暴力枚举（防御性，码空间 2^80）
    if let Some(remain) = lockout_remaining(&state) {
        recovery_code.zeroize();
        new_password.zeroize();
        return Err(format!("尝试次数过多，请 {remain} 秒后再试"));
    }
    if new_password.len() < 8 {
        recovery_code.zeroize();
        new_password.zeroize();
        return Err("新主密码至少 8 位".into());
    }
    let path = state.vault_path.lock().unwrap().clone();
    // F36：先校验（不消费）→ 新密码落盘成功 → 再烧码。避免「先烧码后落盘」在落盘失败时
    // 永久丢失访问权。verify 通过但 save 失败时码仍可用，可重试。
    // F5（承继）：verify 的 I/O/解析错误路径同样清零两个秘密（与 Task 5 consume 的 map_err 一致）
    if !recovery::verify(&path, &recovery_code).map_err(|e| {
        recovery_code.zeroize();
        new_password.zeroize();
        e
    })? {
        record_failed_attempt(&state);
        recovery_code.zeroize();
        new_password.zeroize();
        return Err("恢复码无效或已使用".into());
    }
    let dir = vault_dir_inner(&state.vault_path.lock().unwrap());
    state.lockout.lock().unwrap().record_success(&dir);
    last_unlock::record(&dir, "recovery", &last_unlock::hostname());
    let v = {
        let guard = state.vault.lock().unwrap();
        guard.clone().unwrap_or_default()
    };
    if let Err(e) = vault::save_vault_file(&path, &v, &new_password) {
        recovery_code.zeroize();
        new_password.zeroize();
        return Err(e.to_string());
    }
    // 落盘成功后才消费码（一次性）。消费失败属竞态（码已被别处消费），
    // 此时保险库已用新密码落盘，不影响访问，仅记录。
    if let Err(e) = recovery::consume(&path, &recovery_code) {
        eprintln!("[recovery] 消费恢复码失败（保险库已重加密，不影响访问）: {e}");
    }
    recovery_code.zeroize();
    *state.vault.lock().unwrap() = Some(v);
    *state.master.lock().unwrap() = Some(crate::memlock::MlockedString::new(new_password));
    let _ = hello::disable(&path);
    // 重置解锁成功 → 后台拉取远端改动（同 unlock 密码路径；静默）。远端仍是旧主密码加密时
    // 会按设计进入 PausedKeyMismatch，由设置页「重新验证同步」解除
    crate::sync::spawn_unlock_pull(&app);
    Ok(())
}
