//! 解锁 / 创建保险库 / 生物识别 / Windows Hello / 自启 / 复制提示等命令。
//! 纯 `pub fn` 集合：命令所需共享基础设施（AppState、锁退避、审计等）经 `crate::` 引用，本文件不承载业务逻辑。

use crate::{
    AppState, audit_dir, constant_time_eq, do_lock, last_unlock, mfa_gate_ok,
    notify_expired_entries, record_failed_attempt, touch_activity, vault, vault_dir_inner,
    weak_reason,
};
// iOS 防御路径不触达生物解锁实现（hello / hello_unlock_state），iOS 下仅此二者 import
#[cfg(not(target_os = "ios"))]
use crate::{hello, hello_unlock_state};
use serde::Serialize;
use std::path::Path;
use tauri::{Manager, State};
use zeroize::Zeroize;

#[tauri::command]
pub fn has_vault(state: State<AppState>) -> bool {
    state.vault_path.lock().unwrap().exists()
}

#[tauri::command]
pub fn create_vault(state: State<AppState>, mut master_password: String) -> Result<(), String> {
    let path = state.vault_path.lock().unwrap().clone();
    if path.exists() {
        master_password.zeroize();
        return Err("保险库已存在".into());
    }
    // 主密码强度门槛（与前端一致）：弱密码直接拒绝
    if weak_reason(&master_password).is_some() || master_password.chars().count() < 8 {
        master_password.zeroize();
        return Err("主密码强度不足：请使用至少 8 位且包含大小写字母、数字或符号的密码".into());
    }
    let v = vault::Vault::new();
    if let Err(e) = vault::save_vault_file(&path, &v, &master_password) {
        master_password.zeroize();
        return Err(e.to_string());
    }
    *state.vault.lock().unwrap() = Some(v);
    *state.master.lock().unwrap() = Some(crate::memlock::MlockedString::new(master_password));
    let dir = vault_dir_inner(&state.vault_path.lock().unwrap());
    state.lockout.lock().unwrap().record_success(&dir);
    crate::audit::audit(&dir, "create_vault", "创建保险库");
    Ok(())
}

#[tauri::command]
pub fn unlock(
    state: State<AppState>,
    app: tauri::AppHandle,
    mut master_password: String,
) -> Result<(), String> {
    {
        let lock = state.lockout.lock().unwrap();
        if lock.is_locked() {
            let remain = lock.remaining_seconds();
            master_password.zeroize();
            return Err(format!("尝试次数过多，请 {remain} 秒后再试"));
        }
    }
    // MFA 开启时禁止纯密码解锁，须走 unlock_mfa 双重验证
    if let Err(msg) = mfa_gate_ok(&state.settings.lock().unwrap()) {
        master_password.zeroize();
        return Err(msg.into());
    }
    let path = state.vault_path.lock().unwrap().clone();
    match vault::load_vault_file(&path, &master_password) {
        Ok(v) => {
            *state.vault.lock().unwrap() = Some(v);
            *state.master.lock().unwrap() = Some(crate::memlock::MlockedString::new(master_password));
            let dir = vault_dir_inner(&state.vault_path.lock().unwrap());
            state.lockout.lock().unwrap().record_success(&dir);
            last_unlock::record(&dir, "password", &last_unlock::hostname());
            touch_activity(&state);
            crate::audit::audit(&audit_dir(&state), "unlock", "解锁成功");
            // socket 在 setup 时已启动并共享同一 vault，解锁只需置入保险库
            notify_expired_entries(&app, &state);
            // 解锁成功 → 后台拉取远端改动（静默；pulled 时经 vault-changed 刷新前端）
            crate::sync::spawn_unlock_pull(&app);
            Ok(())
        }
        Err(e) => {
            record_failed_attempt(&state);
            crate::audit::audit(&audit_dir(&state), "unlock_failed", "解锁失败");
            master_password.zeroize();
            Err(e.to_string())
        }
    }
}

/// MFA 双重验证解锁：先校验主密码，再弹生物识别，两者通过才解锁。
#[tauri::command]
pub fn unlock_mfa(
    state: State<AppState>,
    app: tauri::AppHandle,
    mut master_password: String,
) -> Result<(), String> {
    {
        let lock = state.lockout.lock().unwrap();
        if lock.is_locked() {
            let remain = lock.remaining_seconds();
            master_password.zeroize();
            return Err(format!("尝试次数过多，请 {remain} 秒后再试"));
        }
    }
    let path = state.vault_path.lock().unwrap().clone();
    let mut vault = match vault::load_vault_file(&path, &master_password) {
        Ok(v) => v,
        Err(e) => {
            record_failed_attempt(&state);
            crate::audit::audit(&audit_dir(&state), "unlock_failed", "双重验证密码错误");
            master_password.zeroize();
            return Err(e.to_string());
        }
    };
    // 密码正确后再弹生物识别，错误密码不触发验证框
    // V22：取消/失败路径显式清零已解密保险库与主密码内存，避免明文滞留
    if let Err(e) = biometric_verify("验证身份以解锁密语") {
        master_password.zeroize();
        vault.zeroize();
        return Err(e);
    }
    *state.vault.lock().unwrap() = Some(vault);
    *state.master.lock().unwrap() = Some(crate::memlock::MlockedString::new(master_password));
    let dir = vault_dir_inner(&state.vault_path.lock().unwrap());
    state.lockout.lock().unwrap().record_success(&dir);
    last_unlock::record(&dir, "mfa", &last_unlock::hostname());
    touch_activity(&state);
    crate::audit::audit(&audit_dir(&state), "unlock", "双重验证解锁");
    notify_expired_entries(&app, &state);
    // 解锁成功 → 后台拉取远端改动（同 unlock 密码路径；静默，pulled 时经 vault-changed 刷新）
    crate::sync::spawn_unlock_pull(&app);
    Ok(())
}

/// 复制密码/TOTP 后发送系统气泡提示（提示剪贴板会在 N 秒后自动清除）。
#[tauri::command]
pub fn notify_copied(app: tauri::AppHandle, what: String, clear_seconds: u32) {
    use tauri_plugin_notification::NotificationExt;

    let body = if clear_seconds > 0 {
        format!("已复制{what}，剪贴板将在 {clear_seconds} 秒后自动清除")
    } else {
        format!("已复制{what}")
    };
    let _ = app.notification().builder().title("密语").body(body).show();
}

/// 自动备份信息：目录与已保留份数（供设置页展示）。
#[tauri::command]
pub fn backup_info(state: State<AppState>) -> (String, usize) {
    let path = state.vault_path.lock().unwrap().clone();
    let dir = Path::new(&path).parent().unwrap_or(Path::new(".")).join("backups");
    let count = std::fs::read_dir(&dir)
        .map(|rd| {
            rd.filter_map(|r| r.ok())
                .filter(|e| {
                    e.path().extension().is_some_and(|x| x == "enc")
                        && e.file_name().to_string_lossy().starts_with("backup-")
                })
                .count()
        })
        .unwrap_or(0);
    (dir.to_string_lossy().to_string(), count)
}

/// 开机自启状态（tauri-plugin-autostart：Windows 注册表 Run / macOS LaunchAgent）。
#[cfg(desktop)]
#[tauri::command]
pub fn autostart_enabled(app: tauri::AppHandle) -> bool {
    use tauri_plugin_autostart::ManagerExt;
    app.autolaunch().is_enabled().unwrap_or(false)
}

/// 设置开机自启。开发模式（未打包安装）下拒绝：current_exe 指向 dev 二进制，
/// 开机启动会连不上前端而白屏，须用安装版。
#[cfg(desktop)]
#[tauri::command]
pub fn autostart_set(app: tauri::AppHandle, on: bool) -> Result<(), String> {
    if cfg!(debug_assertions) {
        return Err("开发模式（未打包安装）下暂不支持开机自启，请使用安装版后设置".into());
    }
    use tauri_plugin_autostart::ManagerExt;
    let mgr = app.autolaunch();
    if on {
        mgr.enable().map_err(|e| format!("开启开机自启失败: {e}"))
    } else {
        mgr.disable().map_err(|e| format!("关闭开机自启失败: {e}"))
    }
}

/// Windows Hello 是否已启用。
#[tauri::command]
pub fn hello_enabled(state: State<AppState>) -> bool {
    // iOS：设备 biometric 可用性（Face ID 未注册/模拟器/缺 NSFaceIDUsageDescription
    // → false），前端据此隐藏生物解锁入口并自动降级主密码；不触碰 keyring。
    #[cfg(target_os = "ios")]
    {
        let _ = &state;
        crate::platform::biometrics::status_available()
    }
    #[cfg(not(target_os = "ios"))]
    {
        hello::enabled(&state.vault_path.lock().unwrap())
    }
}

/// 启用 Windows Hello 解锁（需已解锁：直接取内存中的主密码）。
#[tauri::command]
pub fn hello_setup(state: State<AppState>) -> Result<(), String> {
    // iOS：插件/系统无应用侧注册概念（Face ID 在系统设置注册，首次验证由系统弹框），
    // 幂等空操作（设计 2026-08-29-ios3 §2，插件 API 语义见 task-1 报告）。
    #[cfg(target_os = "ios")]
    {
        let _ = &state;
        return Ok(());
    }
    #[cfg(not(target_os = "ios"))]
    {
        let master = state
            .master
            .lock()
            .unwrap()
            .clone()
            .ok_or("保险库未解锁，无法启用 Windows Hello")?;
        let path = state.vault_path.lock().unwrap().clone();
        hello::enable(&path, &master)
    }
}

/// 弹出 Windows 验证器（Hello/PIN），通过后解锁保险库。
#[tauri::command]
pub fn hello_unlock(_state: State<AppState>, app: tauri::AppHandle) -> Result<(), String> {
    // iOS：Face ID / 设备口令验证（allowDeviceCredential = true）。
    // v1 无 Keychain 包装模型（Keychain 迁移留 v2），此命令为验证即确认，
    // 不触达 vault 解锁状态——锁定态下验证通过也保持锁定（fail-closed）。
    #[cfg(target_os = "ios")]
    {
        let _ = &_state;
        let _ = &app;
        return crate::platform::biometrics::verify("验证身份");
    }
    // Windows：同步命令在主线程执行，RequestVerificationAsync().get() 会阻塞主线程冻结整个应用
    // （启用生物识别后启动时 Unlock 页自动触发此命令 → 必然复现）。验证放工作线程 + 有界等待。
    // macOS：LAContext 弹窗需主线程，命令本身在主线程，直接调用（evaluate_policy 内部有 60s 超时兜底）。
    #[cfg(windows)]
    {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let state = app.state::<AppState>();
            let _ = tx.send(hello_unlock_state(&state, &app));
        });
        rx.recv_timeout(std::time::Duration::from_secs(70))
            .map_err(|_| "生物验证超时，请重试".to_string())?
    }
    // iOS 属 unix，须显式排除，否则 unix 分支会把 iOS 防御吞掉
    #[cfg(all(unix, not(target_os = "ios")))]
    {
        hello_unlock_state(&_state, &app)
    }
}

/// 平台适配的生物验证：Windows 验证放工作线程防冻结主线程，macOS 直接调用（LAContext 需主线程）。
/// pub(crate)：`reveal_password` 等敏感命令复用，后端强制生物验证。
pub(crate) fn biometric_verify(message: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        let msg = message.to_string();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(crate::platform::biometrics::verify(&msg));
        });
        rx.recv_timeout(std::time::Duration::from_secs(70))
            .map_err(|_| "生物验证超时，请重试".to_string())?
    }
    #[cfg(unix)]
    {
        crate::platform::biometrics::verify(message)
    }
}

/// 测试构建专用：强制 require_biometric 立即失败的开关（不弹真实系统生物验证）。
/// 用计数而非 AtomicBool：并行测试下多个守卫可能同时存活，先结束者的 Drop 只减数不清零。
/// AtomicBool + 无条件 store(false) 会把并行存活守卫的置位一起抹掉，让另一测试真实弹 LAContext；
/// compare_exchange(true→false) 同样区分不出「这个 true 是谁置的」，救不了重叠存活场景，
/// 故选计数语义（每个守卫恰好抵消自己的一次置位，归零才恢复真实路径）。
#[cfg(test)]
pub(crate) static BIOMETRIC_TEST_FAIL: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

/// 测试构建专用守卫：作用域内生物验证一律按失败处理，离开作用域（含 panic）自动恢复。
/// 用法：`let _g = ForceBiometricFail::on();` —— 之后 require_biometric 走回退授权分支。
#[cfg(test)]
pub(crate) struct ForceBiometricFail;

#[cfg(test)]
impl ForceBiometricFail {
    pub(crate) fn on() -> Self {
        BIOMETRIC_TEST_FAIL.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        ForceBiometricFail
    }
}

#[cfg(test)]
impl Drop for ForceBiometricFail {
    fn drop(&mut self) {
        // 每个守卫只抵消自己的一次置位；debug_assert 兜底 Drop 多于 on 的下溢
        let prev = BIOMETRIC_TEST_FAIL.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
        debug_assert!(prev > 0, "ForceBiometricFail 计数下溢：Drop 多于 on()");
    }
}

/// 后端强制生物验证入口：hello_confirm 开启时验证，成功后刷新 last_verified_at 标记。
/// `grace_secs` > 0：距上次成功验证小于该时长直接放行（get_entry 这类一次操作多次取
/// 全量的命令，避免批量操作连环弹窗）；0：每次强制（reveal_password / copy_password，
/// 对齐扩展通道逐次验证）。
pub(crate) fn require_biometric(state: &AppState, message: &str, grace_secs: u64) -> Result<(), String> {
    if !state.settings.lock().unwrap().hello_confirm {
        return Ok(());
    }
    // 测试构建专用短路：命令级门测试需要走「生物验证失败 → 回退授权消费」分支，
    // 但 macOS 会弹真实 Touch ID 并阻塞 60 秒，单测不可依赖真人交互——
    // 由 ForceBiometricFail 守卫置位，立即按「验证未通过」失败（Drop 恢复，panic 也不残留）。
    #[cfg(test)]
    if BIOMETRIC_TEST_FAIL.load(std::sync::atomic::Ordering::SeqCst) > 0 {
        return Err("身份验证未通过".to_string());
    }
    let now = std::time::Instant::now();
    if grace_secs > 0 {
        if let Some(last) = *state.last_verified_at.lock().unwrap() {
            if now.duration_since(last).as_secs() < grace_secs {
                return Ok(());
            }
        }
    }
    biometric_verify(message)?;
    *state.last_verified_at.lock().unwrap() = Some(now);
    Ok(())
}

/// 生物验证确认（MFA 第二因子 / 宠物面板等操作确认）。
#[tauri::command]
pub fn hello_verify(message: String) -> Result<(), String> {
    // iOS：Face ID / 设备口令验证（MFA 确认 / 宠物面板操作确认都经此命令），
    // 失败文案由平台层固定（「Face ID 验证未通过」，不泄漏系统细节）。
    #[cfg(target_os = "ios")]
    {
        return crate::platform::biometrics::verify(&message);
    }
    #[cfg(not(target_os = "ios"))]
    {
        biometric_verify(&message)
    }
}

/// V36：设备是否具备生物确认能力（设置页 hello_confirm 开关可用性探测）。
#[tauri::command]
pub fn hello_confirm_supported() -> bool {
    crate::platform::biometrics::confirm_supported()
}

/// 验证主密码是否正确（用于敏感操作确认，不触发锁定计数）。
#[tauri::command]
pub fn verify_master_password(state: State<AppState>, mut password: String) -> Result<(), String> {
    let Some(stored) = state.master.lock().unwrap().clone() else {
        password.zeroize();
        return Err("保险库未解锁".into());
    };
    // F6：常量时间比较，消除主密码确认路径的时间侧信道
    if constant_time_eq(password.as_str(), stored.as_ref()) {
        password.zeroize();
        Ok(())
    } else {
        password.zeroize();
        Err("主密码不正确".into())
    }
}

/// 关闭 Windows Hello 解锁（删除凭据与 wrap_key 文件）。
#[tauri::command]
pub fn hello_disable(state: State<AppState>) -> Result<(), String> {
    // iOS：幂等空操作（与 hello_setup 对称——应用侧无凭据可删，Face ID 注册在系统层）。
    #[cfg(target_os = "ios")]
    {
        let _ = &state;
        return Ok(());
    }
    #[cfg(not(target_os = "ios"))]
    {
        // V18：解锁守卫——锁定态不允许移除 Hello 凭据与 wrap_key
        if state.vault.lock().unwrap().is_none() {
            return Err("保险库已锁定".into());
        }
        let path = state.vault_path.lock().unwrap().clone();
        hello::disable(&path)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct UnlockStatus {
    pub failed_attempts: u32,
    pub remaining_seconds: i64,
    pub remaining_attempts: u32,
}

#[tauri::command]
pub fn unlock_status(state: State<AppState>) -> UnlockStatus {
    let lock = state.lockout.lock().unwrap();
    UnlockStatus {
        failed_attempts: lock.failed_attempts,
        remaining_seconds: lock.remaining_seconds() as i64,
        remaining_attempts: lock.remaining_attempts(),
    }
}

#[tauri::command]
pub fn lock(state: State<AppState>) {
    do_lock(state);
}

#[tauri::command]
pub fn is_unlocked(state: State<AppState>) -> bool {
    state.vault.lock().unwrap().is_some()
}

/// 获取最近一次成功解锁记录（防钓鱼提示）。
/// 返回 None 表示从未记录过（首次启动或旧版本升级）。
#[tauri::command]
pub fn get_last_unlock(state: State<AppState>) -> Option<last_unlock::LastUnlock> {
    let path = state.vault_path.lock().unwrap().clone();
    let dir = vault_dir_inner(&path);
    last_unlock::load(&dir)
}
