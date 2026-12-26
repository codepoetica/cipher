//! 敏感内存页锁定：mlock 阻止主密码所在页被换出到磁盘（防 swap 侧信道）。
//! `MlockedString` 构造时锁定其堆缓冲区，Drop 时先逐位清零再解锁该页。
//! 平台：macOS/Linux 用 `libc::mlock`；Windows 用 kernel32 `VirtualLock`
//! （extern 声明，避免新增 winapi 依赖）。
//!
//! ponytail: mlock 的页面粒度是整页，相邻堆数据会被一并锁住（可接受的保守面）。
//! 主密码只赋值不扩容，故 mlock 于固定 capacity 足够；若未来改为可变增长，
//! 需在 realloc 后重新锁定。

use std::ops::Deref;
use zeroize::{Zeroize, Zeroizing};

#[cfg(unix)]
fn lock(ptr: *const u8, len: usize) {
    unsafe {
        libc::mlock(ptr as *const libc::c_void, len);
    }
}

#[cfg(unix)]
fn unlock(ptr: *const u8, len: usize) {
    unsafe {
        libc::munlock(ptr as *const libc::c_void, len);
    }
}

#[cfg(windows)]
mod imp {
    extern "system" {
        pub fn VirtualLock(lpAddress: *mut std::ffi::c_void, dwSize: usize) -> i32;
        pub fn VirtualUnlock(lpAddress: *mut std::ffi::c_void, dwSize: usize) -> i32;
    }
}

#[cfg(windows)]
fn lock(ptr: *const u8, len: usize) {
    unsafe {
        imp::VirtualLock(ptr as *mut std::ffi::c_void, len);
    }
}

#[cfg(windows)]
fn unlock(ptr: *const u8, len: usize) {
    unsafe {
        imp::VirtualUnlock(ptr as *mut std::ffi::c_void, len);
    }
}

/// mlock 包裹的敏感字符串。
pub struct MlockedString(Zeroizing<String>);

impl MlockedString {
    pub fn new(s: String) -> Self {
        let inner = Zeroizing::new(s);
        // 锁定整个缓冲区；失败静默（尽力而为，非致命，零化仍由 Zeroizing Drop 兜底）
        lock(inner.as_ptr(), inner.capacity());
        MlockedString(inner)
    }
}

impl Drop for MlockedString {
    fn drop(&mut self) {
        // 先擦除明文（原地清零，容量不变），再解锁该页
        self.0.zeroize();
        unlock(self.0.as_ptr(), self.0.capacity());
    }
}

impl Deref for MlockedString {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for MlockedString {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl Clone for MlockedString {
    fn clone(&self) -> Self {
        MlockedString::new(self.0.as_str().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clone_independent_and_clear() {
        let a = MlockedString::new("hunter2".to_string());
        let b = a.clone();
        assert_eq!(&*a, "hunter2");
        assert_eq!(&*b, "hunter2");
        drop(a); // a 的 Drop 清零+解锁，不影响 b
        assert_eq!(&*b, "hunter2");
        assert_eq!(b.len(), 7);
    }

    #[test]
    fn empty_string_no_panic() {
        let a = MlockedString::new(String::new());
        assert_eq!(&*a, "");
    }
}
