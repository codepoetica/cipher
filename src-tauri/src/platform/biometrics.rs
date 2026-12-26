//! 生物识别门面。
//!
//! V36 后语义统一为 fail-closed：
//! - `verify`：严格验证（解锁保险库 / 应用内敏感命令门）；无生物设备 / 未配置时必须报错。
//! - `confirm`：放行式确认（扩展填充等）；无设备 / 未配置同样报错——
//!   用户开启了确认语义，系统给不出验证就拒绝操作，绝不静默放行。
//! - `confirm_supported`：设备可用性探测（设置页 hello_confirm 开关可用性）。
//!
//! macOS 实现通过 objc2 调用 LocalAuthentication 框架。
//! Windows 实现通过 windows crate 调用 UserConsentVerifier。
//! Linux 无实现：verify / confirm 均报错，confirm_supported = false。
//! iOS 实现经 tauri-plugin-biometric 的 Rust 侧 API 调 LocalAuthentication
//! （与桌面 LAContext 同构，验证在原生层完成，不经 webview 转述）。

/// 严格生物验证：解锁保险库。无设备/未配置必须报错。
#[cfg(target_os = "macos")]
pub(crate) fn verify(message: &str) -> Result<(), String> {
    // LAPolicyDeviceOwnerAuthenticationWithBiometrics = 1
    evaluate_policy(message, 1)
}

/// 放行式生物确认：填充密码。无设备/未配置 → Ok(())。
#[cfg(target_os = "macos")]
pub(crate) fn confirm(message: &str) -> Result<(), String> {
    // LAPolicyDeviceOwnerAuthentication = 2（Touch ID 或密码兜底）
    evaluate_policy(message, 2)
}

/// macOS 生物验证公共实现（policy 可指定），用 channel 同步回调用线程。
/// 通过 objc2 直接调用 LocalAuthentication 框架的 async API evaluatePolicy:localizedReason:reply: + block2。
#[cfg(target_os = "macos")]
fn evaluate_policy(message: &str, policy: isize) -> Result<(), String> {
    use std::sync::mpsc;
    use std::time::Duration;

    use block2::RcBlock;
    use objc2::runtime::{AnyClass, Bool, AnyObject};
    use objc2::msg_send;
    use objc2_foundation::NSString;

    let cls = AnyClass::get(c"LAContext")
        .ok_or_else(|| "系统不支持生物识别解锁".to_string())?;

    let ctx: *mut AnyObject = unsafe { msg_send![cls, new] };
    if ctx.is_null() {
        return Err("创建 LAContext 失败".to_string());
    }
    // ponytail: leak ctx, process cleanup is fine

    let reason = NSString::from_str(message);
    let (tx, rx) = mpsc::channel();

    // reply block 在后台队列调用，用 channel 同步回当前线程
    let block = RcBlock::new(move |success: Bool, _error: *mut AnyObject| {
        let _ = tx.send(success.as_bool());
    });

    // 必须异步调用（同步版 evaluatePolicy:localizedReason:error: 已在 macOS 15+ 移除）
    unsafe {
        let _: () = msg_send![ctx, evaluatePolicy: policy, localizedReason: &*reason, reply: &*block];
    }

    rx.recv_timeout(Duration::from_secs(60))
        .map_err(|_| "生物验证超时，请重试".to_string())
        .and_then(|ok| {
            if ok { Ok(()) } else { Err("身份验证未通过".to_string()) }
        })
}

/// Windows 严格验证：所有错误（包括无设备/未配置）向上传播。
#[cfg(windows)]
pub(crate) fn verify(message: &str) -> Result<(), String> {
    verify_user_strict(message)
}

/// Windows 放行式确认：V36 fail-closed——无设备/未配置/策略禁用一律报错，
/// 与 verify 同语义（UserConsentVerifier 本身覆盖生物识别与 PIN）。
#[cfg(windows)]
pub(crate) fn confirm(message: &str) -> Result<(), String> {
    verify_user_strict(message)
}

/// Windows 设备可用性探测（设置页 hello_confirm 开关）。
#[cfg(windows)]
pub(crate) fn confirm_supported() -> bool {
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    use windows::Security::Credentials::UI::{UserConsentVerifier, UserConsentVerifierAvailability};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    matches!(
        UserConsentVerifier::CheckAvailabilityAsync().and_then(|o| o.get()),
        Ok(UserConsentVerifierAvailability::Available)
    )
}

/// Windows 原生验证器（生物识别 / PIN），所有错误向上传播。
#[cfg(windows)]
fn verify_user_strict(message: &str) -> Result<(), String> {
    use windows::core::HSTRING;
    use windows::Security::Credentials::UI::{
        UserConsentVerificationResult, UserConsentVerifier,
    };
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

    // 命令线程默认无 COM apartment，先初始化多线程单元（已初始化则返回 RPC_E_CHANGED_MODE，可忽略）
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let msg = HSTRING::from(message);
    let result = UserConsentVerifier::RequestVerificationAsync(&msg)
        .map_err(|e| format!("Windows Hello 调用失败: {e}"))?
        .get()
        .map_err(|e| format!("Windows Hello 验证失败: {e}"))?;
    match result {
        UserConsentVerificationResult::Verified => Ok(()),
        UserConsentVerificationResult::DeviceNotPresent => {
            Err("未检测到可用的 Windows Hello 设备（生物识别或 PIN）".into())
        }
        UserConsentVerificationResult::NotConfiguredForUser => {
            Err("Windows Hello 尚未配置，请先在系统 设置 → 账户 → 登录选项 中开启".into())
        }
        UserConsentVerificationResult::DisabledByPolicy => {
            Err("Windows Hello 已被系统策略禁用".into())
        }
        UserConsentVerificationResult::DeviceBusy => Err("验证设备忙，请稍后重试".into()),
        UserConsentVerificationResult::RetriesExhausted => Err("验证尝试次数过多".into()),
        UserConsentVerificationResult::Canceled => Err("已取消验证".into()),
        _ => Err("身份验证未通过".into()),
    }
}

/// Linux 严格验证：不支持。
#[cfg(target_os = "linux")]
pub(crate) fn verify(_message: &str) -> Result<(), String> {
    Err("当前系统不支持生物识别解锁".into())
}

/// Linux 放行式确认：V36 fail-closed——无生物验证能力时拒绝而非静默放行，
/// 扩展端会收到该错误并提示用户在应用内操作。
#[cfg(target_os = "linux")]
pub(crate) fn confirm(_message: &str) -> Result<(), String> {
    Err("此设备不支持生物验证，请在应用内操作".into())
}

/// Linux 无生物验证能力。
#[cfg(target_os = "linux")]
pub(crate) fn confirm_supported() -> bool {
    false
}

/// iOS Face ID 门控（tauri-plugin-biometric，iOS-3 2026-08-29）。
/// 失败文案固定中文：取消/失败/不可用一律同一文案（2026-08-27 裁决不分子类），
/// 绝不透传插件/系统错误细节；上游 `[biometric] ` 前缀由 gate 统一加，此处不加。
/// 运行时仅 iOS 使用；桌面侧 allow(dead_code) 保住跨平台文案契约单测。
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
pub(crate) const IOS_FACE_ID_FAIL: &str = "Face ID 验证未通过";

#[cfg(target_os = "ios")]
pub(crate) fn verify(message: &str) -> Result<(), String> {
    authenticate_ios(message)
}

/// 放行式确认：iOS 上与 verify 同语义（fail-closed，allowDeviceCredential 兜底口令）。
#[cfg(target_os = "ios")]
pub(crate) fn confirm(message: &str) -> Result<(), String> {
    authenticate_ios(message)
}

/// 设备 biometric 可用性探测（模拟器 / Face ID 未注册 / 缺 NSFaceIDUsageDescription
/// → false，前端据此降级主密码回退，不弹框）。
#[cfg(target_os = "ios")]
pub(crate) fn confirm_supported() -> bool {
    status_available()
}

/// iOS 可用性探测：插件 status.isAvailable（LAContext canEvaluatePolicy 生物识别策略）。
#[cfg(target_os = "ios")]
pub(crate) fn status_available() -> bool {
    let Some(app) = crate::platform::ios::handle() else {
        return false;
    };
    use tauri_plugin_biometric::BiometricExt;
    matches!(app.biometric().status(), Ok(s) if s.is_available)
}

/// iOS 验证公共实现：插件 authenticate（LAPolicy.deviceOwnerAuthentication，
/// Face ID / Touch ID，失败可回退设备口令）。插件 invoke 为同步阻塞调用，
/// Face ID 框期间不能冻结主线程 —— 与 Windows Hello 同款：放工作线程 + 有界等待。
#[cfg(target_os = "ios")]
fn authenticate_ios(message: &str) -> Result<(), String> {
    let Some(app) = crate::platform::ios::handle() else {
        return Err("系统不支持生物识别解锁".into());
    };
    use tauri_plugin_biometric::{AuthOptions, BiometricExt};
    let options = AuthOptions {
        // 生物识别不可用/失败时允许设备口令兜底（与桌面 LAPolicy 2 同构）
        allow_device_credential: true,
        ..Default::default()
    };
    let msg = message.to_string();
    let app = app.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        // Face ID 结果只用于 Ok/Err 判定，原文（含系统错误细节）绝不进日志
        let _ = tx.send(app.biometric().authenticate(msg, options));
    });
    match rx.recv_timeout(std::time::Duration::from_secs(70)) {
        Ok(Ok(())) => Ok(()),
        Ok(Err(_)) => Err(IOS_FACE_ID_FAIL.to_string()),
        Err(_) => Err("生物验证超时，请重试".to_string()),
    }
}

/// 其余平台回退分支：verify / confirm 均报错（无生物验证实现）。
#[cfg(not(any(windows, target_os = "macos", target_os = "linux", target_os = "ios")))]
pub(crate) fn verify(_message: &str) -> Result<(), String> {
    Err("当前系统不支持生物识别解锁".into())
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux", target_os = "ios")))]
pub(crate) fn confirm(_message: &str) -> Result<(), String> {
    Err("此设备不支持生物验证，请在应用内操作".into())
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux", target_os = "ios")))]
pub(crate) fn confirm_supported() -> bool {
    false
}

/// macOS 设备可用性探测：与 verify 同策略（仅生物识别）canEvaluatePolicy。
#[cfg(target_os = "macos")]
pub(crate) fn confirm_supported() -> bool {
    use objc2::runtime::{AnyClass, Bool, AnyObject};
    use objc2::msg_send;

    let Some(cls) = AnyClass::get(c"LAContext") else { return false };
    let ctx: *mut AnyObject = unsafe { msg_send![cls, new] };
    if ctx.is_null() {
        return false;
    }
    // LAPolicyDeviceOwnerAuthenticationWithBiometrics = 1；error 出参传 null（只关心布尔）
    let ok: Bool = unsafe { msg_send![ctx, canEvaluatePolicy: 1isize, error: std::ptr::null_mut::<*mut AnyObject>()] };
    ok.as_bool()
}

#[cfg(test)]
mod ios_gate_contract_tests {
    use super::IOS_FACE_ID_FAIL;

    /// iOS 门控文案契约（iOS-3 2026-08-29）：插件验证失败返回的必须是这一条固定中文——
    /// 不泄漏系统错误细节（LAError 描述/错误码），文案变更等于前端可见契约变更。
    /// 纯常量断言，非 iOS 平台同样可跑（cfg(ios) 用例在 mac 上不可执行，按 plan 以
    /// 契约常量跨平台锚定）。
    #[test]
    fn ios_face_id_failure_copy_is_fixed_and_leak_free() {
        assert_eq!(IOS_FACE_ID_FAIL, "Face ID 验证未通过");
        // 固定文案不含系统错误细节的特征（英文系统报错/错误码字样）
        assert!(!IOS_FACE_ID_FAIL.contains("LAError"));
        assert!(!IOS_FACE_ID_FAIL.contains("error"));
    }
}