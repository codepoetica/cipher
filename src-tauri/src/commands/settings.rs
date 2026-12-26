//! 密码生成 / 设置读写 / 修改主密码等命令。

use crate::{
    AppState, Settings, constant_time_eq, password, record_failed_attempt, save_settings_file,
    vault, vault_dir_inner, weak_reason,
};
use tauri::{Emitter, State};
use zeroize::Zeroize;

#[tauri::command]
pub fn generate_password(
    length: usize,
    use_lower: bool,
    use_upper: bool,
    use_digits: bool,
    use_symbols: bool,
    exclude_ambiguous: bool,
) -> String {
    // F11：服务端兜底长度上界，防止恶意调用触发超长分配
    let length = length.clamp(4, 128);
    password::generate_password(length, use_lower, use_upper, use_digits, use_symbols, exclude_ambiguous)
}

#[tauri::command]
pub fn generate_passphrase(words: usize) -> String {
    password::generate_passphrase(words)
}

/// V16：改密前验证当前主密码。锁定退避期拒绝；错误密码计失败次数（复用解锁退避）
/// 并审计，防止越权改密。命令层负责 zeroize 调用方持有的明文。
/// `reason`：审计事件前缀（记为 `{reason}_failed`），区分调用来源（改密 / 回退授权）。
pub(crate) fn verify_current_master(
    state: &AppState,
    current: &str,
    reason: &'static str,
    failed_detail: &'static str,
) -> Result<(), String> {
    {
        let lock = state.lockout.lock().unwrap();
        if lock.is_locked() {
            let remain = lock.remaining_seconds();
            return Err(format!("尝试次数过多，请 {remain} 秒后再试"));
        }
    }
    let Some(stored) = state.master.lock().unwrap().clone() else {
        return Err("保险库已锁定".into());
    };
    // F6：常量时间比较，消除主密码确认路径的时间侧信道
    if !constant_time_eq(current, stored.as_ref()) {
        record_failed_attempt(state);
        let dir = vault_dir_inner(&state.vault_path.lock().unwrap());
        crate::audit::audit(&dir, &format!("{reason}_failed"), failed_detail);
        return Err("当前主密码不正确".into());
    }
    Ok(())
}

#[tauri::command]
pub fn change_master_password(
    state: State<AppState>,
    mut current_password: String,
    mut new_password: String,
    fallback_token: Option<String>,
) -> Result<(), String> {
    // V16+：改密纳入门矩阵（此前缺登记）——hello_confirm 开启时先过系统生物验证，
    // 不可用/被取消时接受绑定 change_master_password 的一次性回退授权；关闭时行为不变。
    // 门拒绝（现实场景：用户在改密弹窗上取消验证）也不得让两个主密码明文滞留内存：
    // 与本函数其余失败路径同规——先擦除再传播错误。
    if let Err(e) = super::gate::CHANGE_MASTER_PASSWORD.require(&state, fallback_token.as_deref()) {
        current_password.zeroize();
        new_password.zeroize();
        return Err(e);
    }
    let path = state.vault_path.lock().unwrap().clone();
    // V16：先验证当前主密码（含锁定退避检查），失败计退避并审计
    if let Err(e) = verify_current_master(&state, &current_password, "change_master_password", "当前主密码验证失败") {
        current_password.zeroize();
        new_password.zeroize();
        return Err(e);
    }
    current_password.zeroize();
    // F4：改密强度门槛（与 create_vault lib.rs:300 一致）：弱密码直接拒绝
    if weak_reason(&new_password).is_some() || new_password.chars().count() < 8 {
        new_password.zeroize();
        return Err("主密码强度不足：请使用至少 8 位且包含大小写字母、数字或符号的密码".into());
    }
    let snapshot = {
        let guard = state.vault.lock().unwrap();
        match guard.as_ref() {
            Some(v) => v.clone(),
            None => {
                new_password.zeroize();
                return Err("保险库已锁定".into());
            }
        }
    };
    if let Err(e) = vault::save_vault_file(&path, &snapshot, &new_password) {
        new_password.zeroize();
        return Err(e.to_string());
    }
    *state.master.lock().unwrap() = Some(crate::memlock::MlockedString::new(new_password));
    // V23：改密后旧生物解锁凭据（wrap_key.enc）随旧主密码失效，显式清除防静默失败
    let _ = crate::hello::disable(&path);
    // V16：成功才审计并重置退避（原实现验证前就记审计，失败也留「修改主密码」痕迹）
    let dir = vault_dir_inner(&path);
    state.lockout.lock().unwrap().record_success(&dir);
    crate::audit::audit(&dir, "change_master_password", "修改主密码");
    Ok(())
}

#[tauri::command]
pub fn get_settings(state: State<AppState>) -> Settings {
    state.settings.lock().unwrap().clone()
}

/// V17：设置字段范围校验，超限直接拒绝（防恶意调用用极大值架空自动锁定/清除）。
pub(crate) fn validate_settings_ranges(s: &Settings) -> Result<(), String> {
    if s.auto_lock_minutes > 1440 {
        return Err(format!("自动锁定分钟数超上限（{} > 1440）", s.auto_lock_minutes));
    }
    if s.clipboard_clear_seconds > 3600 {
        return Err(format!("剪贴板清除秒数超上限（{} > 3600）", s.clipboard_clear_seconds));
    }
    if s.blur_lock_seconds > 3600 {
        return Err(format!("失焦锁定秒数超上限（{} > 3600）", s.blur_lock_seconds));
    }
    Ok(())
}

/// V17：检测「关闭防护方向」的字段降级，返回降级名称列表（空 = 无降级）。
/// 单纯调大数值（如锁定 5→10 分钟）不算降级；关闭开关或把清除/锁定秒数清零才算。
pub(crate) fn security_downgrades(old: &Settings, new: &Settings) -> Vec<&'static str> {
    let mut out = Vec::new();
    if old.hello_confirm && !new.hello_confirm {
        out.push("显示密码生物验证");
    }
    if old.mfa_enabled && !new.mfa_enabled {
        out.push("双重验证解锁");
    }
    if old.privacy_blur && !new.privacy_blur {
        out.push("防窥模式");
    }
    if old.capture_protect && !new.capture_protect {
        out.push("防截屏");
    }
    if old.clipboard_clear_seconds > 0 && new.clipboard_clear_seconds == 0 {
        out.push("剪贴板自动清除");
    }
    if old.auto_lock_minutes > 0 && new.auto_lock_minutes == 0 {
        out.push("空闲自动锁定");
    }
    if old.blur_lock_seconds > 0 && new.blur_lock_seconds == 0 {
        out.push("失焦自动锁定");
    }
    out
}

/// V17：set_settings 前置守卫——锁定态拒绝、范围校验、降级需生物验证
/// （hello_confirm 开启时强制逐次验证；未开启时无验证手段，放行交由前端确认流程；
/// 生物验证不可用/被取消时接受绑定 settings_security 的一次性回退授权）。
/// 返回降级名称列表供审计。
pub(crate) fn guard_settings_change(state: &AppState, settings: &Settings, fallback_token: Option<&str>) -> Result<Vec<&'static str>, String> {
    if state.vault.lock().unwrap().is_none() {
        return Err("保险库已锁定".into());
    }
    validate_settings_ranges(settings)?;
    let downgrades = security_downgrades(&state.settings.lock().unwrap(), settings);
    if !downgrades.is_empty() {
        super::gate::SETTINGS_SECURITY.require(state, fallback_token)?;
    }
    Ok(downgrades)
}

#[tauri::command]
pub fn set_settings(
    app: tauri::AppHandle,
    state: State<AppState>,
    settings: Settings,
    fallback_token: Option<String>,
) -> Result<(), String> {
    let downgrades = guard_settings_change(&state, &settings, fallback_token.as_deref())?;
    if !downgrades.is_empty() {
        let dir = vault_dir_inner(&state.vault_path.lock().unwrap());
        crate::audit::audit(&dir, "settings_security_downgrade", &format!("关闭：{}", downgrades.join("、")));
    }
    let path = state.settings_path.lock().unwrap().clone();
    crate::platform::capture::apply(&app, settings.capture_protect);
    *state.settings.lock().unwrap() = settings.clone();
    save_settings_file(&path, &settings)?;
    let _ = app.emit("vault-changed", ());
    Ok(())
}

/// V18：防剪贴板历史开关守卫。锁定态拒绝；Ok(true) 表示关闭方向（需生物验证 + 审计）。
pub(crate) fn guard_clipboard_protect(state: &AppState, on: bool) -> Result<bool, String> {
    if state.vault.lock().unwrap().is_none() {
        return Err("保险库已锁定".into());
    }
    let current = state.settings.lock().unwrap().clipboard_protect;
    Ok(current && !on)
}

#[tauri::command]
pub fn set_clipboard_protect(state: State<AppState>, on: bool, fallback_token: Option<String>) -> Result<(), String> {
    // V18：解锁守卫；关闭方向需生物验证并审计（生物不可用时接受一次性回退授权）
    if guard_clipboard_protect(&state, on)? {
        super::gate::SETTINGS_CLIPBOARD.require(&state, fallback_token.as_deref())?;
        let dir = vault_dir_inner(&state.vault_path.lock().unwrap());
        crate::audit::audit(&dir, "clipboard_protect_off", "关闭防剪贴板历史");
    }
    crate::platform::clipboard::set_history_protect(on)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memlock::MlockedString;
    use std::sync::atomic::{AtomicBool, AtomicI64};
    use std::sync::{Arc, Mutex};

    fn test_state(dir: &std::path::Path, master: Option<&str>, unlocked: bool) -> AppState {
        AppState {
            vault_path: Mutex::new(dir.join("vault.enc")),
            settings_path: Mutex::new(dir.join("settings.json")),
            vault: Arc::new(Mutex::new(unlocked.then(vault::Vault::new))),
            master: Mutex::new(master.map(|m| MlockedString::new(m.to_string()))),
            settings: Mutex::new(Settings::default()),
            lockout: Mutex::new(crate::lockout::LockoutState {
                failed_attempts: 0,
                locked_until: 0,
            }),
            pwned_ids_path: Mutex::new(dir.join("pwned.json")),
            pwned_ids: Mutex::new(Vec::new()),
            pwned_check_running: Mutex::new(false),
            import_pending: Mutex::new(None),
            last_active: Arc::new(AtomicI64::new(0)),
            fill_auth: Arc::new(AtomicI64::new(0)),
            fallback_auth: Mutex::new(None),
            last_verified_at: Mutex::new(None),
            sync_gen: Arc::new(AtomicI64::new(0)),
            sync_op: tokio::sync::Mutex::new(()),
            app_handle: None,
        }
    }

    #[test]
    fn verify_current_master_rejects_wrong_and_counts_lockout() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path(), Some("old-master-A1b2"), true);
        let err = verify_current_master(&state, "wrong", "change_master_password", "当前主密码验证失败").unwrap_err();
        assert_eq!(err, "当前主密码不正确");
        assert_eq!(state.lockout.lock().unwrap().failed_attempts, 1, "失败应计退避");
        let log = std::fs::read_to_string(dir.path().join("audit.log")).unwrap();
        assert!(log.contains("change_master_password_failed"), "失败应审计: {log}");
        assert!(!log.contains("change_master_password "), "失败不得记成功审计: {log}");
        // 正确密码通过，且不再累计失败
        assert!(verify_current_master(&state, "old-master-A1b2", "change_master_password", "当前主密码验证失败").is_ok());
        assert_eq!(state.lockout.lock().unwrap().failed_attempts, 1);
    }

    #[test]
    fn verify_current_master_rejects_when_locked() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path(), None, false);
        let err = verify_current_master(&state, "whatever", "change_master_password", "当前主密码验证失败").unwrap_err();
        assert!(err.contains("锁定"), "未解锁应提示锁定: {err}");
    }

    #[test]
    fn verify_current_master_rejects_during_lockout_backoff() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path(), Some("old-master-A1b2"), true);
        // 灌满失败次数进入退避
        for _ in 0..8 {
            let _ = verify_current_master(&state, "wrong", "change_master_password", "当前主密码验证失败");
        }
        assert!(state.lockout.lock().unwrap().is_locked(), "连续失败应进入退避");
        // 退避期内即使密码正确也拒绝
        let err = verify_current_master(&state, "old-master-A1b2", "change_master_password", "当前主密码验证失败").unwrap_err();
        assert!(err.contains("尝试次数过多"), "退避期应拒绝: {err}");
    }

    #[test]
    fn validate_settings_ranges_rejects_extremes() {
        assert!(validate_settings_ranges(&Settings::default()).is_ok());
        let mut s = Settings::default();
        s.auto_lock_minutes = 1441;
        assert!(validate_settings_ranges(&s).unwrap_err().contains("自动锁定"));
        let mut s = Settings::default();
        s.clipboard_clear_seconds = 3601;
        assert!(validate_settings_ranges(&s).unwrap_err().contains("剪贴板"));
        let mut s = Settings::default();
        s.blur_lock_seconds = 3601;
        assert!(validate_settings_ranges(&s).unwrap_err().contains("失焦"));
        // 边界值本身合法
        let mut s = Settings::default();
        s.auto_lock_minutes = 1440;
        s.clipboard_clear_seconds = 3600;
        s.blur_lock_seconds = 3600;
        assert!(validate_settings_ranges(&s).is_ok());
    }

    #[test]
    fn security_downgrades_flags_close_directions_only() {
        let mut old = Settings::default();
        old.hello_confirm = true;
        old.mfa_enabled = true;
        old.privacy_blur = true;
        old.capture_protect = true;
        old.clipboard_clear_seconds = 30;
        old.auto_lock_minutes = 5;
        old.blur_lock_seconds = 30;
        // 完全相同的设置：无降级
        assert!(security_downgrades(&old, &old).is_empty());
        // 调大数值（延长锁定/清除）不算降级
        let mut new = old.clone();
        new.auto_lock_minutes = 60;
        new.clipboard_clear_seconds = 60;
        new.blur_lock_seconds = 60;
        assert!(security_downgrades(&old, &new).is_empty());
        // 逐项关闭均命中
        for (mut new, name) in [
            ({ let mut n = old.clone(); n.hello_confirm = false; n }, "显示密码生物验证"),
            ({ let mut n = old.clone(); n.mfa_enabled = false; n }, "双重验证解锁"),
            ({ let mut n = old.clone(); n.privacy_blur = false; n }, "防窥模式"),
            ({ let mut n = old.clone(); n.capture_protect = false; n }, "防截屏"),
            ({ let mut n = old.clone(); n.clipboard_clear_seconds = 0; n }, "剪贴板自动清除"),
            ({ let mut n = old.clone(); n.auto_lock_minutes = 0; n }, "空闲自动锁定"),
            ({ let mut n = old.clone(); n.blur_lock_seconds = 0; n }, "失焦自动锁定"),
        ] {
            assert_eq!(security_downgrades(&old, &new), vec![name]);
        }
    }

    #[test]
    fn guard_settings_change_rejects_locked_vault() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path(), None, false);
        let err = guard_settings_change(&state, &Settings::default(), None).unwrap_err();
        assert!(err.contains("锁定"), "锁定态应拒绝改设置: {err}");
    }

    #[test]
    fn guard_settings_change_rejects_out_of_range_even_when_unlocked() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path(), Some("m"), true);
        let mut s = Settings::default();
        s.auto_lock_minutes = 99_999;
        assert!(guard_settings_change(&state, &s, None).unwrap_err().contains("上限"));
    }

    #[test]
    fn guard_settings_change_flags_downgrade_when_biometrics_disabled() {
        // hello_confirm 关闭（默认）时无验证手段，降级放行但返回降级清单供审计
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path(), Some("m"), true);
        let mut old = Settings::default();
        old.privacy_blur = true;
        *state.settings.lock().unwrap() = old.clone();
        let mut new = old.clone();
        new.privacy_blur = false;
        let downgrades = guard_settings_change(&state, &new, None).unwrap();
        assert_eq!(downgrades, vec!["防窥模式"]);
        // 无降级时返回空表
        assert!(guard_settings_change(&state, &old, None).unwrap().is_empty());
    }

    /// 回退授权参数接线：fallback_token 原样转发到 SETTINGS_SECURITY 门。
    /// 令牌优先语义下：关闭态（hello_confirm 默认 false）无令牌仍恒放行（B3 语义钉住）；
    /// 携带令牌则被门消费——垃圾令牌 fail-closed 失败且不带 [biometric] 前缀，
    /// 恰好证明令牌确实到达了门、且无效令牌不回退生物验证。
    #[test]
    fn guard_settings_change_forwards_fallback_token_without_changing_closed_behavior() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path(), Some("m"), true);
        let mut old = Settings::default();
        old.privacy_blur = true;
        *state.settings.lock().unwrap() = old.clone();
        let mut new = old.clone();
        new.privacy_blur = false;
        // 关闭态无令牌恒放行
        let downgrades = guard_settings_change(&state, &new, None).expect("关闭态无令牌应放行");
        assert_eq!(downgrades, vec!["防窥模式"], "降级检测不受影响");
        // 携带垃圾令牌 → 令牌优先消费失败（fail-closed），证明令牌已转发到门且不回退生物验证
        let err = guard_settings_change(&state, &new, Some("opaque-or-garbage-token")).unwrap_err();
        assert!(
            !err.starts_with(crate::commands::gate::BIOMETRIC_ERROR_PREFIX),
            "垃圾令牌应 fail-closed 且不回退生物验证(非前缀错误): {err}"
        );
    }

    #[test]
    fn guard_clipboard_protect_requires_unlock_and_flags_off_direction() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Settings::default();
        s.clipboard_protect = true;
        let locked = {
            let mut st = test_state(dir.path(), None, false);
            *st.settings.lock().unwrap() = s.clone();
            st
        };
        assert!(guard_clipboard_protect(&locked, false).unwrap_err().contains("锁定"));
        let unlocked = {
            let mut st = test_state(dir.path(), Some("m"), true);
            *st.settings.lock().unwrap() = s;
            st
        };
        assert!(guard_clipboard_protect(&unlocked, false).unwrap(), "关闭方向应标记降级");
        assert!(!guard_clipboard_protect(&unlocked, true).unwrap(), "开启方向不算降级");
    }
}
