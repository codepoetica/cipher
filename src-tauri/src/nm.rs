use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicI64};
#[cfg(any(unix, windows))]
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
#[cfg(any(unix, windows))]
use tauri::Manager;
#[cfg(any(unix, windows))]
use tauri::Emitter;
#[cfg(unix)]
use std::os::unix::net::UnixListener;
#[cfg(unix)]
use std::thread;

/// V30：当前 epoch 毫秒（用于 fill_auth 30s 时限判断）。
#[cfg(any(unix, windows, test))]
fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
/// V30：武装一次性填充授权（记录当前时刻）。
#[cfg(any(unix, windows, test))]
fn fill_auth_arm(fill_auth: &AtomicI64) {
    fill_auth.store(now_millis(), Ordering::Relaxed);
}
/// V30：读取并消费一次性授权；距武装 >30s 视为陈旧，不放行。
#[cfg(any(unix, windows, test))]
fn fill_auth_consume(fill_auth: &AtomicI64) -> bool {
    let armed_at = fill_auth.swap(0, Ordering::Relaxed);
    armed_at != 0 && now_millis() - armed_at <= 30_000
}

#[cfg(windows)]
use windows::Win32::Foundation::{CloseHandle, HANDLE};
#[cfg(windows)]
use windows::Win32::Storage::FileSystem::{ReadFile, WriteFile};

/// 请求格式
#[derive(Debug, Deserialize)]
pub struct NmRequest {
    pub cmd: String,
    #[serde(default)]
    pub query: Option<String>,
    #[serde(default)]
    pub id: Option<String>,
    /// cmd=save 专用：页面 origin（归一化后按同站同用户名裁决更新/新建）
    #[serde(default)]
    pub host: Option<String>,
    /// cmd=save 专用：表单里的用户名
    #[serde(default)]
    pub username: Option<String>,
    /// cmd=save 专用：仅在用户可信点击保存后由扩展发来，写库即弃
    #[serde(default)]
    pub password: Option<String>,
}

/// 响应格式
#[derive(Debug, Serialize)]
pub struct NmResponse {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// 单条请求/响应长度上限（1 MiB）
#[cfg(any(unix, windows))]
const MAX_MSG: u32 = 1024 * 1024;
/// 最大并发连接数
#[cfg(any(unix, windows))]
pub(crate) const MAX_CONNS: usize = 8;

/// 读取一条 [4B 小端长度][payload] 帧；长度越界直接报错，不按长度分配。
#[cfg(any(unix, windows))]
pub(crate) fn read_framed<R: std::io::Read>(stream: &mut R) -> Result<Vec<u8>, String> {
    let mut len_buf = [0u8; 4];
    stream.read_exact(&mut len_buf).map_err(|e| format!("读取消息长度失败: {e}"))?;
    let len = u32::from_le_bytes(len_buf);
    if len == 0 || len > MAX_MSG {
        return Err(format!("消息长度非法: {len}"));
    }
    let mut buf = vec![0u8; len as usize];
    stream.read_exact(&mut buf).map_err(|e| format!("读取消息失败: {e}"))?;
    Ok(buf)
}

/// 写入一条 [4B 小端长度][payload] 帧。
#[cfg(any(unix, windows))]
pub(crate) fn write_framed<W: std::io::Write>(stream: &mut W, data: &[u8]) -> Result<(), String> {
    stream.write_all(&(data.len() as u32).to_le_bytes()).map_err(|e| e.to_string())?;
    stream.write_all(data).map_err(|e| e.to_string())?;
    stream.flush().map_err(|e| e.to_string())
}

/// 对端进程可执行文件必须是应用安装目录下的 nm-host（Windows 带 .exe 后缀）。
#[cfg(any(unix, windows))]
pub(crate) fn is_nm_host_path(exe_path: &std::path::Path, app_dir: &std::path::Path) -> bool {
    let expected = format!("nm-host{}", std::env::consts::EXE_SUFFIX);
    exe_path.parent().is_some_and(|p| p == app_dir)
        && exe_path.file_name().is_some_and(|n| n == expected.as_str())
}

/// 对端必须是 Cipher 自带的外部助手 nm-host（同 uid + 可执行文件位于应用可执行目录下），
/// 防止任意同用户进程连接拖库元数据 / 骗生物验证取明文。
#[cfg(unix)]
pub(crate) fn run_unix_accept_loop(
    path: &str,
    enforce_peer_auth: bool,
    peer_is_trusted: fn(&std::os::unix::net::UnixStream) -> bool,
    vault: Arc<Mutex<Option<crate::vault::Vault>>>,
    app: Option<tauri::AppHandle>,
    last_active: Arc<AtomicI64>,
    fill_auth: Arc<AtomicI64>,
) -> Arc<AtomicBool> {
    let running = Arc::new(AtomicBool::new(true));
    let flag = running.clone();
    let path = path.to_string();
    thread::spawn(move || {
        eprintln!("[nm] thread spawned");
        // 确保之前残留的 socket 文件被清理
        let _ = std::fs::remove_file(&path);
        let listener = match UnixListener::bind(&path) {
            Ok(l) => {
                eprintln!("[nm] socket 绑定成功: {path}");
                l
            }
            Err(e) => {
                eprintln!("[nm] socket 绑定失败 {path}: {e}");
                return;
            }
        };
        // 设置非阻塞 accept 以检查停止信号
        listener.set_nonblocking(true).ok();
        let active: Arc<std::sync::atomic::AtomicUsize> = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        while running.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    if active.load(Ordering::Relaxed) >= MAX_CONNS {
                        eprintln!("[nm] 连接数达到上限，拒绝新连接");
                        continue;
                    }
                    if enforce_peer_auth && !peer_is_trusted(&stream) {
                        eprintln!("[nm] 拒绝未认证的对端（非 nm-host）");
                        continue;
                    }
                    let vault = vault.clone();
                    let app = app.clone();
                    let last_active = last_active.clone();
                    let fill_auth = fill_auth.clone();
                    let active2 = active.clone();
                    active.fetch_add(1, Ordering::Relaxed);
                    if let Err(e) = thread::Builder::new().spawn(move || {
                        // listener 设了非阻塞，accept() 出的连接会继承该标志；显式改回阻塞
                        let _ = stream.set_nonblocking(false);
                        handle_connection(&mut stream, vault, app, last_active, fill_auth);
                        active2.fetch_sub(1, Ordering::Relaxed);
                    }) {
                        active.fetch_sub(1, Ordering::Relaxed);
                        eprintln!("[nm] 线程创建失败: {e}");
                    }
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    // 无连接，短暂休眠后继续
                    thread::sleep(std::time::Duration::from_millis(100));
                }
                Err(e) => {
                    eprintln!("[nm] accept 错误: {e}");
                    thread::sleep(std::time::Duration::from_millis(500));
                }
            }
        }
        let _ = std::fs::remove_file(&path);
    });
    flag
}


/// 封装管道 HANDLE，实现 std Read/Write 供 read_framed/write_framed 复用
#[cfg(windows)]
pub(crate) struct PipeStream {
    handle: HANDLE,
}

// 管道句柄是内核对象，可在线程间安全传递
#[cfg(windows)]
unsafe impl Send for PipeStream {}

#[cfg(windows)]
impl Drop for PipeStream {
    fn drop(&mut self) {
        unsafe { let _ = CloseHandle(self.handle); }
    }
}

#[cfg(windows)]
impl PipeStream {
    pub(crate) fn from_handle(handle: HANDLE) -> Self {
        Self { handle }
    }
}

#[cfg(windows)]
impl std::io::Read for PipeStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let mut n: u32 = 0;
        match unsafe { ReadFile(self.handle, Some(buf), Some(&mut n), None) } {
            Ok(()) => Ok(n as usize),
            Err(e) => {
                let code = (e.code().0 & 0xFFFF) as u32; // HRESULT → Win32 code
                // ERROR_BROKEN_PIPE(109) / ERROR_PIPE_NOT_CONNECTED(233) → EOF，与 Unix read 返回 0 一致
                if code == 109 || code == 233 {
                    return Ok(0);
                }
                Err(std::io::Error::other(e))
            }
        }
    }
}

#[cfg(windows)]
impl std::io::Write for PipeStream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let mut n: u32 = 0;
        match unsafe { WriteFile(self.handle, Some(buf), Some(&mut n), None) } {
            Ok(()) => Ok(n as usize),
            Err(e) => Err(std::io::Error::other(e)),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}


#[cfg(any(unix, windows))]
pub(crate) fn handle_connection<S: std::io::Read + std::io::Write>(
    stream: &mut S,
    vault: Arc<Mutex<Option<crate::vault::Vault>>>,
    app: Option<tauri::AppHandle>,
    last_active: Arc<AtomicI64>,
    fill_auth: Arc<AtomicI64>,
) {
    loop {
        let req: Result<NmRequest, _> = read_framed(stream).and_then(|buf| {
            serde_json::from_slice(&buf).map_err(|e| format!("JSON 解析失败: {e}"))
        });
        let resp = match req {
            Ok(r) => handle_request(r, &vault, &app, &last_active, &fill_auth),
            Err(e) => NmResponse { ok: false, data: None, error: Some(e) },
        };
        let json = serde_json::to_string(&resp).unwrap_or_default();
        if let Err(e) = write_framed(stream, json.as_bytes()) {
            eprintln!("[nm] 写入响应失败: {e}");
            break;
        }
    }
}

/// 取密码 / 写入保险库前的主线程生物验证。socket 线程不能直接弹 LAContext 弹窗，
/// 走 run_on_main_thread + channel 同步等结果（与 lib.rs 文件对话框同款模式）。
/// action_message 来自 gate.rs 登记表（get=EXTENSION_GET、save=EXTENSION_SAVE），写库不得复用取明文文案。
#[cfg(any(unix, windows))]
fn require_biometric(app: &Option<tauri::AppHandle>, action_message: &'static str) -> Result<(), String> {
    // 无 AppHandle：生产路径属异常状态，fail-closed 拒绝（绝不静默放行敏感操作）；
    // 测试环境无法构造 AppHandle，cfg(test) 下跳过以保证 cargo test 可达性。
    #[cfg(test)]
    if app.is_none() {
        return Ok(());
    }
    #[cfg(not(test))]
    if app.is_none() {
        return Err("生物验证不可用".into());
    }

    // Windows：UserConsentVerifier 自带系统对话框，任意线程可调。验证放工作线程 + 有界等待，
    // 避免主线程被 RequestVerificationAsync().get() 阻塞——对话框不完成时主线程会永久卡死、整个应用冻结。
    // macOS：LAContext 弹窗需主线程，保留 run_on_main_thread。
    #[cfg(windows)]
    {
        let app: tauri::AppHandle = app.clone().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(crate::platform::biometrics::confirm(action_message));
        });
        rx.recv_timeout(std::time::Duration::from_secs(70))
            .map_err(|_| "生物验证超时，请重试".to_string())?
    }
    #[cfg(unix)]
    {
        // None 已在前置守卫返回；此处必为 Some
        let app: tauri::AppHandle = app.clone().expect("AppHandle 应已就绪");
        let (tx, rx) = std::sync::mpsc::channel();
        app.clone()
            .run_on_main_thread(move || {
                let _ = tx.send(crate::platform::biometrics::confirm(action_message));
            })
            .map_err(|e| format!("生物验证不可用: {e}"))?;
        rx.recv_timeout(std::time::Duration::from_secs(70))
            .map_err(|_| "生物验证超时，请重试".to_string())?
    }
}

/// 落盘结果 → 响应映射（单一出口，便于单测）：内存已改不等于已持久化，
/// persist 失败必须如实回报 ok:false，成功才由调用方广播 vault-changed。
#[cfg(any(unix, windows))]
fn respond_after_persist(persist_result: Result<(), String>) -> NmResponse {
    match persist_result {
        Ok(()) => NmResponse { ok: true, data: None, error: None },
        Err(e) => NmResponse { ok: false, data: None, error: Some(format!("落盘失败: {e}")) },
    }
}

/// 锁定态下扩展触发的生物解锁：一次性 Touch ID 完成「解锁 + 授权」。
/// socket 线程不能直接弹 LAContext 弹窗，走 run_on_main_thread + channel 同步等结果
/// （与 lib.rs 文件对话框同款模式）。已解锁时幂等返回成功。
/// 成功后置位 fill_auth（one-shot）：紧接着的那一次 get 视为已被本次授权覆盖，不再弹第二次。
/// iOS：socket 本身不启动（lib.rs 仅 desktop），且依赖的 hello_unlock_state 已目标化移除。
#[cfg(any(windows, all(unix, not(target_os = "ios"))))]
fn handle_unlock(
    vault: &Arc<Mutex<Option<crate::vault::Vault>>>,
    app: &Option<tauri::AppHandle>,
    fill_auth: &Arc<AtomicI64>,
) -> NmResponse {
    if vault.lock().unwrap().is_some() {
        return NmResponse { ok: true, data: None, error: None };
    }
    let Some(app) = app else {
        return NmResponse { ok: false, data: None, error: Some("生物解锁不可用".into()) };
    };
    let app: tauri::AppHandle = app.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    // Windows：解锁验证（含 Windows Hello 对话框 .get() 阻塞）放工作线程，主线程不冻结；
    // 若对话框不完成，socket 线程 70s 超时兜底。macOS 保持主线程弹窗。
    #[cfg(windows)]
    std::thread::spawn(move || {
        let state = app.state::<crate::AppState>();
        let _ = tx.send(crate::hello_unlock_state(&state, &app));
    });
    #[cfg(unix)]
    if let Err(e) = app.clone().run_on_main_thread(move || {
        let state = app.state::<crate::AppState>();
        let _ = tx.send(crate::hello_unlock_state(&state, &app));
    }) {
        return NmResponse { ok: false, data: None, error: Some(format!("生物解锁不可用: {e}")) };
    }
    match rx.recv_timeout(std::time::Duration::from_secs(70)) {
        Ok(Ok(())) => {
            // unlock 即武装 one-shot（spec 2026-09-04）：紧接着的那一次 get 免二次弹窗；
            // 所有 get 来源（🔑 点击、popup 填充按钮、面板点选）均经 isTrusted 真实手势。
            fill_auth_arm(fill_auth);
            NmResponse { ok: true, data: None, error: None }
        }
        Ok(Err(e)) => NmResponse { ok: false, data: None, error: Some(e) },
        Err(_) => NmResponse { ok: false, data: None, error: Some("生物验证超时，请重试".into()) },
    }
}

/// host 归一化键：剥 scheme/路径/端口、去 www.、小写；不可解析返回 None。
/// 与扩展 domain.ts normalizeHost 的 hostname 同语义（改动需同步两端）。
#[cfg(any(unix, windows))]
fn host_key(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let with_scheme = if s.contains("://") { s.to_string() } else { format!("https://{s}") };
    let u = url::Url::parse(&with_scheme).ok()?;
    let raw_host = u.host_str()?;
    let key = raw_host.strip_prefix("www.").unwrap_or(raw_host).to_lowercase();
    if key.is_empty() {
        None
    } else {
        Some(key)
    }
}

/// 扩展「保存」命令：同站（host_key 相等）同用户名 → 更新密码（旧密码入历史），否则新建登录条目。
/// fail-closed：host 不可解析 / 空密码 / 锁定态一律拒绝；写入前要求真人确认（与取明文同级），
/// 写库成功后持久化并广播 vault-changed 让前端刷新列表。
#[cfg(any(unix, windows))]
fn handle_save(
    req: NmRequest,
    vault: &Arc<Mutex<Option<crate::vault::Vault>>>,
    app: &Option<tauri::AppHandle>,
) -> NmResponse {
    // 1) 入参校验在加锁前完成：非法输入直接拒绝，不占锁、不弹验证
    let host_raw = req.host.unwrap_or_default();
    let Some(key) = host_key(&host_raw) else {
        return NmResponse { ok: false, data: None, error: Some("主机名非法".into()) };
    };
    let username = req.username.unwrap_or_default().trim().to_string();
    let password = req.password.unwrap_or_default();
    if password.is_empty() {
        return NmResponse { ok: false, data: None, error: Some("密码不能为空".into()) };
    }
    // 存储用 url：无 scheme 时补 https://，保证之后按 URL 匹配可解析
    let trimmed = host_raw.trim();
    let url_stored =
        if trimmed.contains("://") { trimmed.to_string() } else { format!("https://{trimmed}") };

    // 2) 锁定态先拒：不对已锁保险库白弹一次真人确认
    if vault.lock().unwrap().is_none() {
        return NmResponse { ok: false, data: None, error: Some("保险库已锁定".into()) };
    }

    // 3) 写入保险库是敏感操作：独立登记的 EXTENSION_SAVE 门，文案区别于取明文、每次强制
    if let Err(e) = require_biometric(app, crate::commands::gate::EXTENSION_SAVE.message) {
        return NmResponse { ok: false, data: None, error: Some(e) };
    }

    // 4) 同站同用户名命中（仅未删除的登录条目）→ 更新；否则新建
    {
        let mut guard = vault.lock().unwrap();
        let v = match guard.as_mut() {
            Some(v) => v,
            None => return NmResponse { ok: false, data: None, error: Some("保险库已锁定".into()) },
        };
        let hit_id = v
            .visible_entries()
            .into_iter()
            .find(|e| {
                let login_like = e.entry_type.is_empty() || e.entry_type == "login";
                login_like && e.username == username && host_key(&e.url) == Some(key.clone())
            })
            .map(|e| e.id.clone());
        if let Some(id) = hit_id {
            if let Some(mut e) = v.get(&id).cloned() {
                e.set_password(&password); // 旧密码自动入历史
                v.update(e);
            } else {
                // 可见性与 get 之间的极端竞态兜底：直接新建，不丢用户数据
                v.add(new_saved_entry(&key, &username, &password, &url_stored));
            }
        } else {
            v.add(new_saved_entry(&key, &username, &password, &url_stored));
        }
    } // 锁在此处释放：persist 会再取同一把锁

    // 5) 有界面时持久化（失败必须如实回报，绝不谎报保存成功）+ 成功才广播刷新
    let result: Result<(), String> = match app {
        Some(app) => {
            let state = app.state::<crate::AppState>();
            let r = crate::persist(&state);
            if r.is_ok() {
                let _ = app.emit("vault-changed", ());
            }
            r
        }
        None => Ok(()),
    };
    respond_after_persist(result)
}

/// 扩展保存产出的新条目：标题取 host 键、分类「登录」、无备注无 TOTP（明文只来自用户提交的字段）
#[cfg(any(unix, windows))]
fn new_saved_entry(key: &str, username: &str, password: &str, url_stored: &str) -> crate::vault::Entry {
    crate::vault::Entry::new(
        key.to_string(),
        username.to_string(),
        password.to_string(),
        url_stored.to_string(),
        String::new(),
        "登录".into(),
        None,
    )
}

// ===== 外观(亮/暗)查询(spec 2026-09-12 §6.1):popup 迷你主题跟随桌面 =====

/// 镜像 src/lib/appearance.ts resolveAppearance(settings, systemMode)(Vault Steel §11 单一真源):
/// appearance_mode 显式 light/dark 时优先;system(或缺省)回落 theme——
/// 除 light/dark/system 外的旧变体值(dark-green/dark-amber/warm/gray)一律按暗处理。
#[cfg(not(target_os = "ios"))]
fn resolved_appearance_mode(settings: &crate::Settings, system_dark: bool) -> &'static str {
    if settings.appearance_mode == "light" {
        return "light";
    }
    if settings.appearance_mode == "dark" {
        return "dark";
    }
    let theme = if settings.theme == "system" || settings.theme.is_empty() {
        if system_dark { "dark" } else { "light" }
    } else {
        settings.theme.as_str()
    };
    if theme == "light" { "light" } else { "dark" }
}

/// cmd="appearance":读主窗口系统配色(跟随系统时的解析输入)+ 当前设置,返回亮/暗。
/// 无 AppHandle(测试环境)或读不到窗口主题时按亮色兜底,popup 永不被阻塞。
#[cfg(not(target_os = "ios"))]
fn handle_appearance(app: &Option<tauri::AppHandle>) -> NmResponse {
    let system_dark = match app {
        Some(handle) => handle
            .get_webview_window("main")
            .and_then(|w| w.theme().ok())
            .map(|t| t == tauri::Theme::Dark)
            .unwrap_or(false),
        None => false,
    };
    let settings = match app {
        Some(handle) => handle.state::<crate::AppState>().settings.lock().unwrap().clone(),
        None => crate::Settings::default(),
    };
    NmResponse {
        ok: true,
        data: Some(serde_json::json!({ "appearance": resolved_appearance_mode(&settings, system_dark) })),
        error: None,
    }
}

#[cfg(any(unix, windows))]
fn handle_request(
    req: NmRequest,
    vault: &Arc<Mutex<Option<crate::vault::Vault>>>,
    app: &Option<tauri::AppHandle>,
    last_active: &Arc<AtomicI64>,
    fill_auth: &Arc<AtomicI64>,
) -> NmResponse {
    // 记录最近活动时间，供自动锁定判断（socket 有请求即视为活跃）
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    last_active.store(now, Ordering::Relaxed);

    // 扩展 unlock：解锁保险库并武装 one-shot 填充授权（unlock 即武装，30s 内紧接着的那一次
    // get 免二次弹窗，与 handle_unlock 文档一致；spec 2026-09-04）
    // iOS：handle_unlock 已目标化移除（socket 在 iOS 不启动），此分支一并剔除
    #[cfg(not(target_os = "ios"))]
    if req.cmd == "unlock" {
        return handle_unlock(vault, app, fill_auth);
    }

    // 扩展提交保存：自有闸门链（入参 → 锁定 → 真人确认），不走 get 分支的 fill_auth 语义
    if req.cmd == "save" {
        return handle_save(req, vault, app);
    }

    // 扩展外观查询(spec 2026-09-12 §6.1):返回解析后的亮/暗,popup 迷你主题跟随。
    // iOS:appearance 分支与 unlock 同理由于 socket 不启动而剔除
    #[cfg(not(target_os = "ios"))]
    if req.cmd == "appearance" {
        return handle_appearance(app);
    }

    // 取完整条目（含明文密码）是唯一敏感操作：填充前需真人确认（Touch ID / 系统密码）。
    // 放在加锁之前验证，避免验证期间长时间持有 vault 锁。
    if req.cmd == "get" {
        // 已锁定时直接返回，别让用户对着已锁保险库白弹一次 Touch ID
        //（锁定态填充由扩展先发 unlock，成功后重试 get）
        let id = req.id.clone().unwrap_or_default();
        let (locked, exists) = {
            let guard = vault.lock().unwrap();
            (guard.is_none(), guard.as_ref().map_or(false, |v| v.get(&id).is_some()))
        };
        if locked {
            return NmResponse {
                ok: false,
                data: None,
                error: Some("保险库已锁定".into()),
            };
        }
        // V30：条目不存在时不消费一次性授权、不弹验证（消灭「条目不存在浪费授权」）
        if !exists {
            return NmResponse {
                ok: false,
                data: None,
                error: Some("条目不存在".into()),
            };
        }
        // 刚由 unlock（锁定态填充的一次性授权）解锁过 → 免第二次弹窗；
        // 否则解锁态每次填充仍需一次真人确认。
        let authorized = fill_auth_consume(fill_auth);
        if !authorized {
            if let Err(e) = require_biometric(app, crate::commands::gate::EXTENSION_GET.message) {
                return NmResponse {
                    ok: false,
                    data: None,
                    error: Some(e),
                };
            }
        }
    }
    let guard = vault.lock().unwrap();
    let v = match guard.as_ref() {
        Some(v) => v,
        None => {
            // 锁定态下 lock 幂等返回成功，其余命令返回「已锁定」
            if req.cmd == "lock" {
                return NmResponse { ok: true, data: None, error: None };
            }
            return NmResponse {
                ok: false,
                data: None,
                error: Some("保险库已锁定".into()),
            }
        }
    };
    match req.cmd.as_str() {
        "status" => {
            let entries = v.visible_entries();
            NmResponse {
                ok: true,
                data: Some(serde_json::json!({
                    "unlocked": true,
                    "count": entries.len(),
                })),
                error: None,
            }
        }
        "search" => {
            let q = req.query.unwrap_or_default();
            let results: Vec<serde_json::Value> = v
                .search(&q)
                .iter()
                .map(|e| {
                    serde_json::json!({
                        "id": e.id,
                        "title": e.title,
                        "username": e.username,
                        "url": e.url,
                        "category": e.category,
                        // 非敏感排序元数据(spec 2026-09-02 §2):仅序列化,排序决策全在扩展侧
                        "favorite": e.favorite,
                        "last_used_at": e.last_used_at,
                    })
                })
                .collect();
            NmResponse {
                ok: true,
                data: Some(serde_json::json!(results)),
                error: None,
            }
        }
        "get" => {
            let id = req.id.unwrap_or_default();
            match v.get(&id) {
                Some(e) => {
                    // 密钥材料绝不出应用进程：序列化前剥离 Entry.key（含 private_blob）。
                    // 扩展填充只需用户名/密码等既有字段，密钥材料对其无用途；
                    // 私钥唯一出口是 gated key_export_private（门 + 0600 + 审计）。
                    let mut out = e.clone();
                    out.key = None;
                    NmResponse {
                        ok: true,
                        data: Some(serde_json::to_value(out).unwrap_or_default()),
                        error: None,
                    }
                }
                None => NmResponse {
                    ok: false,
                    data: None,
                    error: Some("条目不存在".into()),
                },
            }
        }
        // 扩展「锁定」按钮：调到主线程执行真正的 lock()，并刷新前端回到锁定页
        "lock" => handle_lock(app),
        _ => NmResponse {
            ok: false,
            data: None,
            error: Some(format!("未知命令: {}", req.cmd)),
        },
    }
}

#[cfg(any(unix, windows))]
fn handle_lock(app: &Option<tauri::AppHandle>) -> NmResponse {
    let Some(app) = app else {
        return NmResponse { ok: false, data: None, error: Some("lock 不可用".into()) };
    };
    // 显式类型标注：克隆 AppHandle 值而非 &AppHandle 引用（否则引用生命周期逃逸闭包）
    let app: tauri::AppHandle = app.clone();
    let _ = app.clone().run_on_main_thread(move || {
        let state = app.state::<crate::AppState>();
        crate::do_lock(state);
        // 与托盘「立即锁定」一致：刷新窗口，让前端回到锁定页
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.eval("window.location.reload()");
        }
    });
    NmResponse { ok: true, data: None, error: None }
}

/// 泛型帧协议测试助手：验证正常往返、超长长度前缀拒绝、零长度拒绝。
/// 供 `nm_test.rs`（unix）与 `nm_windows_test.rs`（windows）共用，消灭手抄帧测试。
#[cfg(test)]
pub(crate) fn assert_framed_roundtrip<W: std::io::Write, R: std::io::Read>(
    writer: &mut W,
    reader: &mut R,
) {
    // 正常往返
    let payload = b"{\"cmd\":\"status\"}";
    write_framed(writer, payload).unwrap();
    let got = read_framed(reader).unwrap();
    assert_eq!(got, payload);
    // 超长长度前缀 → 拒绝
    writer.write_all(&u32::MAX.to_le_bytes()).unwrap();
    writer.write_all(&[0u8; 8]).unwrap();
    let err = read_framed(reader).unwrap_err();
    assert!(err.contains("长度"), "应报长度非法: {err}");
    // 零长度 → 拒绝
    writer.write_all(&0u32.to_le_bytes()).unwrap();
    let err = read_framed(reader).unwrap_err();
    assert!(err.contains("长度"));
}

#[cfg(test)]
mod unit_tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn is_nm_host_path_accepts_nm_host_in_app_dir() {
        let app_dir = std::path::Path::new("/opt/cipher");
        let nm = app_dir.join(format!("nm-host{}", std::env::consts::EXE_SUFFIX));
        assert!(is_nm_host_path(&nm, app_dir));
    }

    #[test]
    fn is_nm_host_path_rejects_wrong_dir() {
        let app_dir = std::path::Path::new("/opt/cipher");
        let nm = std::path::Path::new("/other/dir").join(format!("nm-host{}", std::env::consts::EXE_SUFFIX));
        assert!(!is_nm_host_path(&nm, app_dir));
    }

    #[test]
    fn is_nm_host_path_rejects_wrong_name() {
        let app_dir = std::path::Path::new("/opt/cipher");
        let other = app_dir.join("other.bin");
        assert!(!is_nm_host_path(&other, app_dir));
    }

    #[test]
    fn framed_roundtrip_memory() {
        let payload = b"{\"cmd\":\"status\"}";
        let mut buf = Cursor::new(Vec::new());
        write_framed(&mut buf, payload).unwrap();
        buf.set_position(0);
        let got = read_framed(&mut buf).unwrap();
        assert_eq!(got, payload);
    }

    #[test]
    fn persist_failure_is_reported_not_swallowed() {
        // I1 回归：落盘失败绝不能被吞掉后谎报 ok:true
        let ok = respond_after_persist(Ok(()));
        assert!(ok.ok);
        let bad = respond_after_persist(Err("disk full".into()));
        assert!(!bad.ok, "落盘失败必须 ok:false");
        assert!(bad.error.unwrap_or_default().contains("落盘失败"));
    }

    #[test]
    fn extension_save_gate_is_registered_and_distinct() {
        // I2 回归：保存是独立的敏感操作——独立登记、独立文案、确认频率不放宽
        let g = crate::commands::gate::EXTENSION_SAVE;
        assert_eq!(g.action, "extension_save");
        assert_ne!(g.message, crate::commands::gate::EXTENSION_GET.message, "写入不得复用取明文文案");
        assert!(g.message.contains("保存"), "文案须表达保存语义: {}", g.message);
        assert_eq!(
            g.grace_secs,
            crate::commands::gate::EXTENSION_GET.grace_secs,
            "不得比既有扩展门更宽松"
        );
        assert!(
            crate::commands::gate::GATES.iter().any(|g2| g2.action == "extension_save"),
            "EXTENSION_SAVE 必须登记进 GATES"
        );
    }

    #[test]
    fn host_key_normalizes_like_extension() {
        // 与扩展 domain.ts normalizeHost 的 hostname 同语义：小写、去 www.、忽略端口与路径
        assert_eq!(host_key("https://GitHub.com/login"), Some("github.com".into()));
        assert_eq!(host_key("http://www.Example.com:8443/x"), Some("example.com".into()));
        assert_eq!(host_key("Example.com"), Some("example.com".into()));
        // fail-closed：空 / 空白 / 含空白不可解析的输入一律 None
        assert_eq!(host_key(""), None);
        assert_eq!(host_key("   "), None);
        assert_eq!(host_key("space host"), None);
    }

    #[test]
    fn fill_auth_is_one_shot_and_time_boxed() {
        let f = AtomicI64::new(0);
        // 未武装：不授权
        assert!(!fill_auth_consume(&f));
        // 武装当前时刻：授权一次
        fill_auth_arm(&f);
        assert!(fill_auth_consume(&f));
        // one-shot：消费后即空
        assert!(!fill_auth_consume(&f));
        // 陈旧授权（31 秒前）：拒绝
        f.store(now_millis() - 31_000, Ordering::Relaxed);
        assert!(!fill_auth_consume(&f));
        // 边界：30 秒内仍有效
        f.store(now_millis() - 29_000, Ordering::Relaxed);
        assert!(fill_auth_consume(&f));
    }

    #[test]
    fn extension_get_never_serializes_key_material() {
        // 审查 C-1 回归：扩展通道 get 曾整条序列化 Entry，新增的 key（含 private_blob）
        // 会随响应跨 native-messaging 出应用进程。剥离后 JSON 不得出现任何密钥键。
        let mut v = crate::vault::Vault::new();
        let mut e = crate::vault::Entry::new(
            "GitHub".into(),
            "sun".into(),
            "pw".into(),
            "https://github.com".into(),
            String::new(),
            "登录".into(),
            None,
        );
        e.key = Some(crate::commands::keys::KeySecret {
            format: "ssh".into(),
            algo: "ssh-ed25519".into(),
            fingerprint: "SHA256:secretfp".into(),
            public_key: "ssh-ed25519 AAAApublic".into(),
            private_blob: "YmxvYg==".into(),
            comment: "sun@host".into(),
            imported_at: 1_700_000_000,
        });
        let id = e.id.clone();
        v.add(e);

        let vault: Arc<Mutex<Option<crate::vault::Vault>>> = Arc::new(Mutex::new(Some(v)));
        let fill_auth = Arc::new(AtomicI64::new(0));
        fill_auth_arm(&fill_auth); // 武装一次性授权 → 跳过真人验证（app=None 无需 AppState）
        let resp = handle_request(
            NmRequest {
                cmd: "get".into(),
                id: Some(id),
                query: None,
                host: None,
                username: None,
                password: None,
            },
            &vault,
            &None::<tauri::AppHandle>,
            &Arc::new(AtomicI64::new(0)),
            &fill_auth,
        );
        assert!(resp.ok, "get 应成功: {:?}", resp.error);
        let data = resp.data.expect("get 应返回 data");
        let json = serde_json::to_string(&data).unwrap();
        assert!(!json.contains("private_blob"), "扩展 get 不得携带 private_blob: {json}");
        assert!(!json.contains("fingerprint"), "扩展 get 不得携带 fingerprint: {json}");
        assert!(!json.contains("public_key"), "扩展 get 不得携带 public_key: {json}");
        assert!(data.get("key").is_none(), "key 字段应整体剥离: {json}");
        // 既有字段保留：扩展填充所需的明文密码仍在
        assert_eq!(data["password"], "pw", "填充所需的明文字段必须保留: {json}");
    }

    #[test]
    fn search_payload_includes_favorite_and_last_used_at() {
        // spec 2026-09-02 §2:扩展排序需要的非敏感元数据随 search 下发(加字段不加逻辑)
        let mut v = crate::vault::Vault::new();
        let mut e = crate::vault::Entry::new(
            "GitHub".into(),
            "sun".into(),
            "pw".into(),
            "https://github.com/login".into(),
            String::new(),
            "登录".into(),
            None,
        );
        e.favorite = true;
        e.last_used_at = 1_700_000_123;
        v.add(e);

        let vault: Arc<Mutex<Option<crate::vault::Vault>>> = Arc::new(Mutex::new(Some(v)));
        let resp = handle_request(
            NmRequest {
                cmd: "search".into(),
                id: None,
                query: Some("github".into()),
                host: None,
                username: None,
                password: None,
            },
            &vault,
            &None::<tauri::AppHandle>,
            &Arc::new(AtomicI64::new(0)),
            &Arc::new(AtomicI64::new(0)),
        );
        assert!(resp.ok, "search 应成功: {:?}", resp.error);
        let data = resp.data.expect("search 应返回 data");
        let arr = data.as_array().expect("search 应返回数组");
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0]["favorite"], true);
        assert_eq!(arr[0]["last_used_at"], 1_700_000_123);
        // 安全边界不变:search 载荷不得携带明文密码与密钥材料
        let json = serde_json::to_string(&data).unwrap();
        assert!(!json.contains("\"password\""), "search 不得携带密码字段: {json}");
        assert!(!json.contains("private_blob"), "search 不得携带密钥材料: {json}");
    }

    // ===== appearance(spec 2026-09-12 §6.1):popup 迷你主题跟随桌面亮/暗 =====
    #[cfg(not(target_os = "ios"))]
    mod appearance_tests {
        use super::*;

        fn settings_with(theme: &str, mode: &str) -> crate::Settings {
            let mut s = crate::Settings::default();
            s.theme = theme.to_string();
            s.appearance_mode = mode.to_string();
            s
        }

        #[test]
        fn appearance_mode_explicit_wins() {
            // appearance_mode 显式 light/dark 时优先于 theme（Vault Steel §11 单一真源）
            assert_eq!(resolved_appearance_mode(&settings_with("light", "dark"), true), "dark");
            assert_eq!(resolved_appearance_mode(&settings_with("dark", "light"), false), "light");
        }

        #[test]
        fn appearance_falls_back_to_legacy_theme() {
            // mode=system:回落 theme;除 light/dark/system 外旧变体一律按暗处理(镜像前端 resolveAppearance)
            assert_eq!(resolved_appearance_mode(&settings_with("light", "system"), false), "light");
            assert_eq!(resolved_appearance_mode(&settings_with("dark", "system"), true), "dark");
            assert_eq!(resolved_appearance_mode(&settings_with("warm", "system"), false), "dark");
            assert_eq!(resolved_appearance_mode(&settings_with("gray", "system"), false), "dark");
            assert_eq!(resolved_appearance_mode(&settings_with("dark-green", "system"), true), "dark");
            assert_eq!(resolved_appearance_mode(&settings_with("system", "system"), true), "dark");
            assert_eq!(resolved_appearance_mode(&settings_with("system", "system"), false), "light");
        }

        #[test]
        fn appearance_without_app_defaults_light() {
            let resp = handle_appearance(&None);
            assert!(resp.ok);
            let data = resp.data.unwrap();
            assert_eq!(data["appearance"], "light");
        }
    }
}

