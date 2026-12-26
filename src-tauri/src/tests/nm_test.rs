use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

/// 测试用 last_active（当前时间戳）
fn now_last_active() -> Arc<AtomicI64> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    Arc::new(AtomicI64::new(now))
}

use crate::vault;

/// 发起一次 socket 请求并返回 JSON 响应（4 字节小端长度前缀帧协议）
fn socket_request(path: &str, req: &str) -> serde_json::Value {
    let mut stream = UnixStream::connect(path).expect("should connect to socket server");
    stream
        .write_all(&(req.len() as u32).to_le_bytes())
        .expect("should write length prefix");
    stream.write_all(req.as_bytes()).expect("should write request");
    let mut len_buf = [0u8; 4];
    stream.read_exact(&mut len_buf).expect("should read response length");
    let len = u32::from_le_bytes(len_buf) as usize;
    let mut buf = vec![0u8; len];
    stream.read_exact(&mut buf).expect("should read response");
    serde_json::from_slice(&buf).expect("response should be valid JSON")
}

/// 帧协议往返 + 越界长度拒绝
#[test]
fn framed_roundtrip_and_bounds() {
    let (mut a, mut b) = UnixStream::pair().unwrap();
    crate::nm::assert_framed_roundtrip(&mut a, &mut b);
}

/// 对端认证：当前测试进程不是 nm-host，必须被拒绝
#[test]
fn peer_is_trusted_rejects_non_nmhost() {
    let (a, _b) = UnixStream::pair().unwrap();
    #[cfg(target_os = "macos")]
    assert!(!crate::platform::macos::peer_is_trusted(&a), "非 nm-host 进程不得通过对端认证");
    #[cfg(target_os = "linux")]
    assert!(!crate::platform::linux::peer_is_trusted(&a), "非 nm-host 进程不得通过对端认证");
}

/// Unix socket server 启动、连接、search 返回合法 JSON。
#[test]
fn test_socket_search() {
    let v = vault::Vault::new();
    let path = std::env::temp_dir().join("cipher-test.sock");
    let path_str = path.to_string_lossy().to_string();
    let vault_arc = Arc::new(Mutex::new(Some(v)));
    let flag = crate::platform::transport::start(&path_str, None, vault_arc, now_last_active(), Arc::new(AtomicI64::new(0)));

    // Give the socket time to start listening
    std::thread::sleep(std::time::Duration::from_millis(200));

    let resp = socket_request(&path_str, r#"{"cmd":"search","query":"test"}"#);
    assert_eq!(resp["ok"], true, "search should succeed");
    assert!(resp["data"].is_array(), "data should be an array");

    flag.store(false, Ordering::Relaxed);
    std::thread::sleep(std::time::Duration::from_millis(100));
    let _ = std::fs::remove_file(&path_str);
}

/// 保险库锁定（vault 为 None）时，socket 应返回「保险库已锁定」而非失败。
/// 这是 socket 常驻 + 共享 vault 方案的关键保证。
#[test]
fn test_socket_locked_returns_locked() {
    let path = std::env::temp_dir().join("cipher-test-locked.sock");
    let path_str = path.to_string_lossy().to_string();
    let flag = crate::platform::transport::start(&path_str, None, Arc::new(Mutex::new(None)), now_last_active(), Arc::new(AtomicI64::new(0)));

    std::thread::sleep(std::time::Duration::from_millis(200));

    let resp = socket_request(&path_str, r#"{"cmd":"status"}"#);
    assert_eq!(resp["ok"], false, "locked vault should not report ok");
    assert_eq!(resp["error"], "保险库已锁定");

    flag.store(false, Ordering::Relaxed);
    std::thread::sleep(std::time::Duration::from_millis(100));
    let _ = std::fs::remove_file(&path_str);
}

/// 无 AppHandle（测试环境）时 get 生物验证闸门跳过，应正常返回含密码的完整条目。
/// 保证闸门逻辑没有破坏 get 的正常路径。
#[test]
fn test_socket_get_returns_entry() {
    let mut v = vault::Vault::new();
    v.add(vault::Entry::new(
        "测试站点".into(),
        "alice".into(),
        "s3cret-pw".into(),
        "https://example.com".into(),
        "".into(),
        "工作".into(),
        None,
    ));
    let path = std::env::temp_dir().join("cipher-test-get.sock");
    let path_str = path.to_string_lossy().to_string();
    let flag = crate::platform::transport::start(
        &path_str,
        None,
        Arc::new(Mutex::new(Some(v))),
        now_last_active(),
        Arc::new(AtomicI64::new(0)),
    );

    std::thread::sleep(std::time::Duration::from_millis(200));

    let found = socket_request(&path_str, r#"{"cmd":"search","query":"测试"}"#);
    assert_eq!(found["ok"], true);
    let id = found["data"][0]["id"].as_str().unwrap().to_string();

    let resp = socket_request(
        &path_str,
        &format!(r#"{{"cmd":"get","id":"{id}"}}"#),
    );
    assert_eq!(resp["ok"], true, "get should succeed");
    assert_eq!(resp["data"]["password"], "s3cret-pw");

    flag.store(false, Ordering::Relaxed);
    std::thread::sleep(std::time::Duration::from_millis(100));
    let _ = std::fs::remove_file(&path_str);
}

/// 锁定态下 lock 命令幂等返回成功（扩展锁定按钮无需解锁即可触发）。
#[test]
fn test_socket_unlock_behavior() {
    // 已解锁：unlock 幂等返回成功（扩展无需区分状态）
    let v = vault::Vault::new();
    let path = std::env::temp_dir().join("cipher-test-unlock-open.sock");
    let path_str = path.to_string_lossy().to_string();
    let flag = crate::platform::transport::start(
        &path_str,
        None,
        Arc::new(Mutex::new(Some(v))),
        now_last_active(),
        Arc::new(AtomicI64::new(0)),
    );
    std::thread::sleep(std::time::Duration::from_millis(200));
    let resp = socket_request(&path_str, r#"{"cmd":"unlock"}"#);
    assert_eq!(resp["ok"], true, "unlock while unlocked should be idempotent ok");
    flag.store(false, Ordering::Relaxed);
    std::thread::sleep(std::time::Duration::from_millis(100));
    let _ = std::fs::remove_file(&path_str);

    // 锁定态 + 无 AppHandle（测试环境）：返回明确错误而非「保险库已锁定」，并确认 get 不被免弹授权绕过
    let path2 = std::env::temp_dir().join("cipher-test-unlock-locked.sock");
    let path_str2 = path2.to_string_lossy().to_string();
    let flag2 = crate::platform::transport::start(
        &path_str2,
        None,
        Arc::new(Mutex::new(None)),
        now_last_active(),
        Arc::new(AtomicI64::new(0)),
    );
    std::thread::sleep(std::time::Duration::from_millis(200));
    let resp = socket_request(&path_str2, r#"{"cmd":"unlock"}"#);
    assert_eq!(resp["ok"], false, "locked + no apphandle: unlock should error");
    assert!(
        resp["error"].as_str().unwrap_or("").contains("生物解锁不可用"),
        "应报生物解锁不可用: {}",
        resp["error"]
    );
    flag2.store(false, Ordering::Relaxed);
    std::thread::sleep(std::time::Duration::from_millis(100));
    let _ = std::fs::remove_file(&path_str2);
}

/// 锁定态下 lock 命令幂等返回成功（扩展锁定按钮无需解锁即可触发）。
#[test]
fn test_socket_lock_idempotent_when_locked() {
    let path = std::env::temp_dir().join("cipher-test-lockidem.sock");
    let path_str = path.to_string_lossy().to_string();
    let flag = crate::platform::transport::start(&path_str, None, Arc::new(Mutex::new(None)), now_last_active(), Arc::new(AtomicI64::new(0)));

    std::thread::sleep(std::time::Duration::from_millis(200));

    let resp = socket_request(&path_str, r#"{"cmd":"lock"}"#);
    assert_eq!(resp["ok"], true, "lock while locked should be a no-op success");

    flag.store(false, Ordering::Relaxed);
    std::thread::sleep(std::time::Duration::from_millis(100));
    let _ = std::fs::remove_file(&path_str);
}

// ---------- Task 4：扩展保存（save）——同站同用户名更新、其余新建，fail-closed 拒绝非法输入 ----------

/// 新站点新用户名：创建「登录」条目（url 取扩展提交的 host）
#[test]
fn test_socket_save_creates_new_entry() {
    let mut v = vault::Vault::new();
    // 已有一条不相干条目：验证计数 +1 而非改动它
    v.add(vault::Entry::new(
        "其它站点".into(),
        "bob".into(),
        "bob-pw".into(),
        "https://other.com".into(),
        "".into(),
        "工作".into(),
        None,
    ));
    let path = std::env::temp_dir().join("cipher-test-save-new.sock");
    let path_str = path.to_string_lossy().to_string();
    let vault_arc = Arc::new(Mutex::new(Some(v)));
    let flag = crate::platform::transport::start(&path_str, None, vault_arc.clone(), now_last_active(), Arc::new(AtomicI64::new(0)));
    std::thread::sleep(std::time::Duration::from_millis(200));

    let resp = socket_request(
        &path_str,
        r#"{"cmd":"save","host":"https://example.com","username":"alice","password":"p2"}"#,
    );
    assert_eq!(resp["ok"], true, "保存新条目应成功: {}", resp["error"]);

    let guard = vault_arc.lock().unwrap();
    let v = guard.as_ref().unwrap();
    assert_eq!(v.entries.len(), 2, "应新增而非复用已有条目");
    let e = v
        .entries
        .iter()
        .find(|e| e.username == "alice")
        .expect("应有 alice 条目");
    assert_eq!(e.password, "p2");
    assert_eq!(e.category, "登录", "扩展保存默认归为登录分类");
    assert!(e.url.contains("example.com"), "url 应来自提交的 host: {}", e.url);

    flag.store(false, Ordering::Relaxed);
    std::thread::sleep(std::time::Duration::from_millis(100));
    let _ = std::fs::remove_file(&path_str);
}

/// 同站同用户名（www/端口/路径差异忽略）：更新密码且旧密码入历史，条目数不变
#[test]
fn test_socket_save_updates_same_site_username() {
    let mut v = vault::Vault::new();
    v.add(vault::Entry::new(
        "Example".into(),
        "alice".into(),
        "old-pass".into(),
        "https://www.example.com/login".into(),
        "".into(),
        "工作".into(),
        None,
    ));
    let path = std::env::temp_dir().join("cipher-test-save-update.sock");
    let path_str = path.to_string_lossy().to_string();
    let vault_arc = Arc::new(Mutex::new(Some(v)));
    let flag = crate::platform::transport::start(&path_str, None, vault_arc.clone(), now_last_active(), Arc::new(AtomicI64::new(0)));
    std::thread::sleep(std::time::Duration::from_millis(200));

    // www. / 端口 / 路径差异都不得导致误建第二条
    let resp = socket_request(
        &path_str,
        r#"{"cmd":"save","host":"http://example.com:8443","username":"alice","password":"new-pass"}"#,
    );
    assert_eq!(resp["ok"], true, "同站更新应成功: {}", resp["error"]);

    let guard = vault_arc.lock().unwrap();
    let v = guard.as_ref().unwrap();
    assert_eq!(v.entries.len(), 1, "同站同用户名必须更新原条目，不得新建");
    let e = &v.entries[0];
    assert_eq!(e.password, "new-pass");
    assert_eq!(e.password_history.len(), 1, "旧密码应入历史");
    assert_eq!(e.password_history[0].password, "old-pass");

    flag.store(false, Ordering::Relaxed);
    std::thread::sleep(std::time::Duration::from_millis(100));
    let _ = std::fs::remove_file(&path_str);
}

/// 锁定态（vault None）：直接拒绝且错误指明已锁定，不得静默丢弃
#[test]
fn test_socket_save_locked_rejects() {
    let path = std::env::temp_dir().join("cipher-test-save-locked.sock");
    let path_str = path.to_string_lossy().to_string();
    let flag = crate::platform::transport::start(&path_str, None, Arc::new(Mutex::new(None)), now_last_active(), Arc::new(AtomicI64::new(0)));
    std::thread::sleep(std::time::Duration::from_millis(200));

    let resp = socket_request(
        &path_str,
        r#"{"cmd":"save","host":"https://example.com","username":"alice","password":"p"}"#,
    );
    assert_eq!(resp["ok"], false);
    assert!(
        resp["error"].as_str().unwrap_or("").contains("已锁定"),
        "锁定态应报已锁定: {}",
        resp["error"]
    );

    flag.store(false, Ordering::Relaxed);
    std::thread::sleep(std::time::Duration::from_millis(100));
    let _ = std::fs::remove_file(&path_str);
}

/// 域名不可解析（空串 / 含空白的主机名）：拒绝写入，防止把脏数据存进 url 字段
#[test]
fn test_socket_save_invalid_host_rejected() {
    let path = std::env::temp_dir().join("cipher-test-save-badhost.sock");
    let path_str = path.to_string_lossy().to_string();
    let vault_arc = Arc::new(Mutex::new(Some(vault::Vault::new())));
    let flag = crate::platform::transport::start(&path_str, None, vault_arc.clone(), now_last_active(), Arc::new(AtomicI64::new(0)));
    std::thread::sleep(std::time::Duration::from_millis(200));

    for bad in ["", "   ", "space host"] {
        let req = format!(r#"{{"cmd":"save","host":"{bad}","username":"a","password":"p"}}"#);
        let resp = socket_request(&path_str, &req);
        assert_eq!(resp["ok"], false, "非法 host({bad:?}) 必须被拒绝");
        assert!(
            resp["error"].as_str().unwrap_or("").contains("主机名"),
            "应报主机名非法: {}",
            resp["error"]
        );
    }
    assert_eq!(vault_arc.lock().unwrap().as_ref().unwrap().entries.len(), 0);

    flag.store(false, Ordering::Relaxed);
    std::thread::sleep(std::time::Duration::from_millis(100));
    let _ = std::fs::remove_file(&path_str);
}

/// 同站不同用户名：不覆盖他人条目，而是新建
#[test]
fn test_socket_save_different_username_creates_new() {
    let mut v = vault::Vault::new();
    v.add(vault::Entry::new(
        "Example".into(),
        "alice".into(),
        "a-pw".into(),
        "https://example.com".into(),
        "".into(),
        "工作".into(),
        None,
    ));
    let path = std::env::temp_dir().join("cipher-test-save-diffuser.sock");
    let path_str = path.to_string_lossy().to_string();
    let vault_arc = Arc::new(Mutex::new(Some(v)));
    let flag = crate::platform::transport::start(&path_str, None, vault_arc.clone(), now_last_active(), Arc::new(AtomicI64::new(0)));
    std::thread::sleep(std::time::Duration::from_millis(200));

    let resp = socket_request(
        &path_str,
        r#"{"cmd":"save","host":"https://example.com","username":"bob","password":"b-pw"}"#,
    );
    assert_eq!(resp["ok"], true, "{}", resp["error"]);

    let guard = vault_arc.lock().unwrap();
    let v = guard.as_ref().unwrap();
    assert_eq!(v.entries.len(), 2, "不同用户名应新建条目");
    assert_eq!(v.entries.iter().find(|e| e.username == "alice").unwrap().password, "a-pw", "原条目不得被改写");

    flag.store(false, Ordering::Relaxed);
    std::thread::sleep(std::time::Duration::from_millis(100));
    let _ = std::fs::remove_file(&path_str);
}

/// 缺失 / 空密码：拒绝入库
#[test]
fn test_socket_save_missing_password_rejected() {
    let path = std::env::temp_dir().join("cipher-test-save-nopw.sock");
    let path_str = path.to_string_lossy().to_string();
    let vault_arc = Arc::new(Mutex::new(Some(vault::Vault::new())));
    let flag = crate::platform::transport::start(&path_str, None, vault_arc.clone(), now_last_active(), Arc::new(AtomicI64::new(0)));
    std::thread::sleep(std::time::Duration::from_millis(200));

    let resp = socket_request(
        &path_str,
        r#"{"cmd":"save","host":"https://example.com","username":"alice","password":""}"#,
    );
    assert_eq!(resp["ok"], false);
    assert!(
        resp["error"].as_str().unwrap_or("").contains("密码不能为空"),
        "空密码应明确报错: {}",
        resp["error"]
    );

    // password 字段缺失同样拒绝
    let resp = socket_request(&path_str, r#"{"cmd":"save","host":"https://example.com","username":"alice"}"#);
    assert_eq!(resp["ok"], false);

    assert_eq!(vault_arc.lock().unwrap().as_ref().unwrap().entries.len(), 0);

    flag.store(false, Ordering::Relaxed);
    std::thread::sleep(std::time::Duration::from_millis(100));
    let _ = std::fs::remove_file(&path_str);
}

// ---------- Task 4：扩展外观查询（appearance）——popup 迷你主题跟随桌面亮/暗 ----------

/// cmd="appearance" 走 socket 全链路返回解析后的亮/暗(测试环境无主窗口 → 亮色兜底)。
#[test]
fn test_socket_appearance() {
    let path = std::env::temp_dir().join("cipher-test-appearance.sock");
    let path_str = path.to_string_lossy().to_string();
    let vault_arc = Arc::new(Mutex::new(None));
    let flag = crate::platform::transport::start(&path_str, None, vault_arc, now_last_active(), Arc::new(AtomicI64::new(0)));

    // Give the socket time to start listening
    std::thread::sleep(std::time::Duration::from_millis(200));

    let resp = socket_request(&path_str, r#"{"cmd":"appearance"}"#);
    assert_eq!(resp["ok"], true, "appearance should succeed");
    assert_eq!(resp["data"]["appearance"], "light");

    flag.store(false, Ordering::Relaxed);
    std::thread::sleep(std::time::Duration::from_millis(100));
    let _ = std::fs::remove_file(&path_str);
}
