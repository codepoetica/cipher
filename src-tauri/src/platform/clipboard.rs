//! 剪贴板历史/云剪贴板防护：关闭系统级剪贴板历史，
//! 防止复制的密码被系统记进剪贴板历史或同步到其他设备。
//!
//! - Windows: 写注册表关闭剪贴板历史与云剪贴板
//! - macOS: `defaults write NSPasteboardHistoryLimit 0`
//! - 其他平台: 不支持

/// Windows 剪贴板历史/云剪贴板防护：写注册表关闭系统级剪贴板历史，
/// 防止复制的密码被系统记进剪贴板历史或同步到其他设备。
#[cfg(windows)]
pub(crate) fn set_history_protect(on: bool) -> Result<(), String> {
    use std::ptr;
    const HKCU: isize = 0x8000_0001;
    const REG_DWORD: u32 = 4;
    const KEY_SET_VALUE: u32 = 0x0002;
    const ERROR_SUCCESS: i32 = 0;

    #[link(name = "advapi32")]
    extern "system" {
        fn RegCreateKeyExW(
            hKey: isize,
            lpSubKey: *const u16,
            reserved: u32,
            lpClass: *const u16,
            dwOptions: u32,
            samDesired: u32,
            lpSecurityAttributes: *const core::ffi::c_void,
            phkResult: *mut isize,
            lpdwDisposition: *mut u32,
        ) -> i32;
        fn RegSetValueExW(
            hKey: isize,
            lpValueName: *const u16,
            reserved: u32,
            dwType: u32,
            lpData: *const u8,
            cbData: u32,
        ) -> i32;
        fn RegCloseKey(hKey: isize) -> i32;
    }

    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let subkey = wide(r"Software\Microsoft\Clipboard");
    let mut key: isize = 0;
    let mut _disp: u32 = 0;
    let rc = unsafe {
        RegCreateKeyExW(
            HKCU,
            subkey.as_ptr(),
            0,
            ptr::null(),
            0,
            KEY_SET_VALUE,
            ptr::null(),
            &mut key,
            &mut _disp,
        )
    };
    if rc != ERROR_SUCCESS {
        return Err(format!("打开剪贴板注册表项失败（{rc}）"));
    }
    // 开启防护 = 禁用剪贴板历史与云剪贴板（0 关 / 1 开）
    let value: u32 = if on { 0 } else { 1 };
    let data = value.to_le_bytes();
    let name1 = wide("EnableClipboardHistory");
    let name2 = wide("CloudClipboard");
    let r1 = unsafe { RegSetValueExW(key, name1.as_ptr(), 0, REG_DWORD, data.as_ptr(), 4) };
    let r2 = unsafe { RegSetValueExW(key, name2.as_ptr(), 0, REG_DWORD, data.as_ptr(), 4) };
    unsafe { RegCloseKey(key) };
    if r1 != ERROR_SUCCESS || r2 != ERROR_SUCCESS {
        return Err("写入剪贴板注册表项失败".into());
    }
    Ok(())
}

/// macOS 剪贴板历史防护：通过 `defaults` 命令设置 NSPasteboardHistoryLimit 为 0，
/// 关闭系统剪贴板历史记录功能。
#[cfg(target_os = "macos")]
pub(crate) fn set_history_protect(on: bool) -> Result<(), String> {
    let out = if on {
        std::process::Command::new("defaults")
            .args(["write", "NSGlobalDomain", "NSPasteboardHistoryLimit", "-int", "0"])
            .output()
            .map_err(|e| format!("执行 defaults 命令失败: {e}"))?
    } else {
        // 恢复：删除该 key 即可恢复系统默认行为
        std::process::Command::new("defaults")
            .args(["delete", "NSGlobalDomain", "NSPasteboardHistoryLimit"])
            .output()
            .map_err(|e| format!("执行 defaults 命令失败: {e}"))?
    };
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        // macOS 上删除不存在的 key 会报错，忽略
        if !on && stderr.contains("Does Not Exist") {
            return Ok(());
        }
        return Err(format!("defaults 命令失败: {stderr}"));
    }
    Ok(())
}

#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) fn set_history_protect(_on: bool) -> Result<(), String> {
    Err("防剪贴板历史目前仅支持 Windows 和 macOS".into())
}