//! 跨平台接口抽象层。各 module 按 `#[cfg(target_os)]` 独立编译。
//! 门面文件（transport.rs）只有签名 + cfg 分发，零业务逻辑。
//! 消费方只 import `platform::`，不直接调 `platform::windows::*`。

pub mod transport;
pub(crate) mod biometrics;
pub(crate) mod capture;
pub(crate) mod clipboard;

#[cfg(target_os = "macos")]
pub(crate) mod macos;
#[cfg(target_os = "linux")]
pub(crate) mod linux;
#[cfg(target_os = "ios")]
pub(crate) mod ios;
#[cfg(windows)]
pub(crate) mod windows;