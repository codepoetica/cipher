//! 防截屏：Windows SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)
//! / macOS NSWindow.sharingType=.none。开启后截图、录屏、远程桌面采集不到窗口内容。

/// 应用防截屏保护。各平台实现不同，非桌面平台为空操作。
pub(crate) fn apply(app: &tauri::AppHandle, on: bool) {
    #[cfg(windows)]
    {
        use tauri::Manager;
        #[link(name = "user32")]
        extern "system" {
            fn SetWindowDisplayAffinity(hWnd: isize, dwAffinity: u32) -> i32;
        }
        const WDA_NONE: u32 = 0x0000_0000;
        const WDA_EXCLUDEFROMCAPTURE: u32 = 0x0000_0011;
        if let Some(w) = app.get_webview_window("main") {
            if let Ok(hwnd) = w.hwnd() {
                unsafe {
                    SetWindowDisplayAffinity(hwnd.0 as isize, if on { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE });
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        use objc2::msg_send;
        use objc2::runtime::AnyObject;
        use tauri::Manager;
        // NSWindowSharingNone = 0，NSWindowSharingReadOnly = 1
        let sharing: usize = if on { 0 } else { 1 };
        if let Some(w) = app.get_webview_window("main") {
            if let Ok(ns_window) = w.ns_window() {
                let ns_window = ns_window as *mut AnyObject;
                if !ns_window.is_null() {
                    unsafe {
                        let _: () = msg_send![ns_window, setSharingType: sharing];
                    }
                }
            }
        }
    }
}