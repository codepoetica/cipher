//! iOS 平台能力（iOS-3 原生能力对齐 2026-08-29）：
//! - `init`/`handle`：全局 AppHandle。生物验证（tauri-plugin-biometric）的 Rust API
//!   经 `Manager` 取插件句柄，而 `platform::biometrics::verify` 门面无 app 参数
//!   （`require_biometric` 等调用方只有 state），iOS 单窗口单实例，setup 时注入一次。
//! - `app_active`：前台/后台探测（生命周期锁定用）。经 objc2 读
//!   `UIApplication.applicationState`，须在主线程调用（UIKit 非线程安全）。
//! 不引入 Swift 桥：gen/apple 整体在 .gitignore 内无法入库，见 lib.rs 生命周期线程注释。

use std::sync::OnceLock;

static IOS_APP: OnceLock<tauri::AppHandle> = OnceLock::new();

/// setup 时注入全局 AppHandle（仅 iOS，应用启动最早阶段调用一次）。
pub(crate) fn init(app: tauri::AppHandle) {
    let _ = IOS_APP.set(app);
}

/// 全局 AppHandle（setup 之前调用返回 None，调用方按不可用降级，绝不 panic）。
pub(crate) fn handle() -> Option<&'static tauri::AppHandle> {
    IOS_APP.get()
}

/// 应用是否处于 active（前台可交互）。
/// UIApplication.State: background = 0, active = 1, inactive = 2 —— 非 active
/// （后台 + inactive，如通知中心/多任务切换）一律视为「切后台」，与设计
/// （applicationWillResignActive 起算计时）一致。须在主线程调用。
pub(crate) fn app_active() -> bool {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject};

    let Some(cls) = AnyClass::get(c"UIApplication") else {
        return false;
    };
    let app: *mut AnyObject = unsafe { msg_send![cls, sharedApplication] };
    if app.is_null() {
        return false;
    }
    let state: usize = unsafe { msg_send![app, applicationState] };
    state == 1
}
