mod platform;
pub mod nm;
pub mod backup;
pub mod audit;
mod phish;
pub mod crypto;
pub mod hello;
mod hibp;
pub mod import_export;
mod lockout;
mod last_unlock;
// debug 构建中 start_monitor 被 cfg 屏蔽,避免 dead_code 警告,release 下照常检查
#[cfg_attr(debug_assertions, allow(dead_code))]
mod anti_debug;
mod memlock;
mod offsite;
pub mod password;
pub mod recovery;
mod secfs;
mod sync;
mod webdav;
pub mod vault;
pub mod weak_passwords;

mod commands;

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{Manager, State};
use zeroize::Zeroize;

pub struct AppState {
    pub vault_path: Mutex<PathBuf>,
    pub settings_path: Mutex<PathBuf>,
    /// 与 socket 线程共享，socket 在应用生命周期内常驻；
    /// 锁定时置 None，socket 返回「保险库已锁定」而非连接失败。
    pub vault: Arc<Mutex<Option<vault::Vault>>>,
    /// mlock 锁定的主密码（阻止换页到磁盘），Drop 自动清零+解锁
    pub master: Mutex<Option<crate::memlock::MlockedString>>,
    pub settings: Mutex<Settings>,
    pub lockout: Mutex<lockout::LockoutState>,
    /// 最近一次泄露检测结果（条目 ID 列表），持久化到磁盘，跨重启保留
    pub pwned_ids_path: Mutex<PathBuf>,
    pub pwned_ids: Mutex<Vec<String>>,
    pub pwned_check_running: Mutex<bool>,
    /// 导入预览缓存：import_parse_file 解析结果暂存，import_confirm 按行索引消费；
    /// 密码明文不跨 IPC 二次传输。锁定/新导入覆盖旧缓存。
    pub import_pending: Mutex<Option<Vec<vault::Entry>>>,
    /// 最近一次活动时间（Unix 秒）。socket 请求与前端主要命令都会刷新，
    /// 后台线程据此判断空闲超时自动锁定。
    pub last_active: Arc<AtomicI64>,
    /// one-shot 填充授权标记：锁定态填充触发的生物解锁成功后置位，
    /// 紧接着的那一次 get 视为已被授权覆盖（解锁即本次填充的真人确认），消费后复位。
    pub fill_auth: Arc<AtomicI64>,
    /// 一次性主密码回退授权（commands::gate）：生物验证不可用/被取消时，经常量时间主密码
    /// 校验签发的「单动作 + 60 秒 + 消费即失效」替代凭据。只存不透明随机令牌，绝不存主密码；
    /// 锁定即作废。
    pub fallback_auth: Mutex<Option<crate::commands::gate::FallbackAuth>>,
    /// 最近一次成功生物验证时间：get_entry 在宽限期内放行（批量/连续取全量不连环弹窗），
    /// 锁定或超时后需重新验证；reveal/copy 不受此宽限（每次强制）。
    pub last_verified_at: Mutex<Option<std::time::Instant>>,
    /// 同步任务代际：锁定/重锁时 +1，在途同步任务（去抖推送/解锁拉取）发现代际不符即静默退出
    pub sync_gen: Arc<AtomicI64>,
    /// 同步操作互斥：引擎对侧车 sync-state.json 的读改写不具跨调用原子性，所有引擎调用点
    /// （命令与后台任务）持此锁串行执行。专用锁而非复用 vault 锁——引擎含网络等待，
    /// 持 vault 锁会冻住全部 UI 命令。
    pub sync_op: tokio::sync::Mutex<()>,
    /// AppHandle（setup 时注入，测试构造为 None）。persist 只有 State 参数没有 app，
    /// 去抖推送的后台线程经此在触发时刻读取最新状态并广播 vault-changed。
    pub app_handle: Option<tauri::AppHandle>,
}

/// MFA 开启时返回拒绝原因；关闭时 Ok。单因素解锁路径（unlock / hello_unlock）共用。
pub(crate) fn mfa_gate_ok(settings: &Settings) -> Result<(), &'static str> {
    if settings.mfa_enabled {
        Err("已开启双重验证，请使用主密码 + 生物识别解锁")
    } else {
        Ok(())
    }
}

/// 当前 Unix 秒
fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// 刷新最近活动时间，供自动锁定判断空闲
pub(crate) fn touch_activity(state: &AppState) {
    state.last_active.store(now_secs(), Ordering::Relaxed);
}

/// 若处于锁定退避期，返回剩余秒数；否则 None。
pub(crate) fn lockout_remaining(state: &AppState) -> Option<i64> {
    let lock = state.lockout.lock().unwrap();
    let secs = lock.remaining_seconds();
    if secs > 0 { Some(secs as i64) } else { None }
}

/// 记录一次失败尝试；达到阈值时设置退避。返回当前累计失败次数。
pub(crate) fn record_failed_attempt(state: &AppState) -> u32 {
    let dir = vault_dir_inner(&state.vault_path.lock().unwrap());
    let mut lock = state.lockout.lock().unwrap();
    lock.record_failure(&dir);
    lock.failed_attempts
}

/// 常量时间字符串比较（不提前返回，避免时间侧信道）。
pub(crate) fn constant_time_eq(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// 从 vault_path 提取父目录（vault 文件所在目录）
pub(crate) fn vault_dir_inner(vault_path: &PathBuf) -> std::path::PathBuf {
    vault_path.parent().unwrap_or(std::path::Path::new(".")).to_path_buf()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Settings {
    pub theme: String,
    pub auto_lock_minutes: u64,
    pub clipboard_clear_seconds: u64,
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default)]
    pub password_rotation_days: u64,
    #[serde(default)]
    pub compact_list: bool,
    /// 显示密码前需 Windows Hello 确认
    #[serde(default)]
    pub hello_confirm: bool,
    /// 双重验证解锁：主密码 + 生物识别
    #[serde(default)]
    pub mfa_enabled: bool,
    /// 防窥模式：窗口失焦自动隐藏密码
    #[serde(default)]
    pub privacy_blur: bool,
    /// HIBP 泄露检测代理地址（如 http://127.0.0.1:6152），空 = 直连
    #[serde(default)]
    pub proxy_url: String,
    /// 防截屏：截图/录屏/远程桌面采集不到窗口内容（Windows/macOS）
    #[serde(default = "default_true")]
    pub capture_protect: bool,
    /// 防剪贴板历史（Windows）：关闭系统剪贴板历史/云剪贴板
    #[serde(default)]
    pub clipboard_protect: bool,
    /// 失焦自动锁定等待秒数（0 = 禁用）
    #[serde(default)]
    pub blur_lock_seconds: u64,
    /// 明暗模式单一真源（Vault Steel §11）：system/light/dark。
    /// 旧字段 accent/skin/appearance_preset/glass_level 已移除，旧 JSON 键由 serde 忽略、下次保存自然清除。
    #[serde(default = "default_appearance_mode")]
    pub appearance_mode: String,
    /// 窗口玻璃(macOS vibrancy):透出桌面
    #[serde(default)]
    pub window_vibrancy: bool,
    /// 宠物养成：等级（1 起）与成长经验，缺省 1/0/0
    #[serde(default = "default_pet_level")]
    pub pet_level: u32,
    #[serde(default)]
    pub pet_xp: u32,
    #[serde(default)]
    pub pet_total_xp: u32,
    /// 已解锁成就 id 列表
    #[serde(default)]
    pub game_achievements: Vec<String>,
    /// 今日日期（用于判断跨天，格式 "2026-08-21"）
    #[serde(default)]
    pub game_daily_date: String,
    /// 今日任务进度 JSON（DailyTaskState[] 序列化）
    #[serde(default)]
    pub game_daily_tasks: String,
    /// 连续打卡天数
    #[serde(default)]
    pub game_streak_count: i32,
    /// 最后打卡日期（格式 "2026-08-21"）
    #[serde(default)]
    pub game_streak_last: String,
    /// 宠物生活感动作与小气泡开关（默认开启）
    #[serde(default = "default_true")]
    pub game_behavior: bool,
}

fn default_true() -> bool {
    true
}

fn default_appearance_mode() -> String {
    "system".to_string()
}

fn default_pet_level() -> u32 {
    1
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "system".to_string(),
            auto_lock_minutes: 5,
            clipboard_clear_seconds: 30,
            categories: Vec::new(),
            password_rotation_days: 90,
            compact_list: false,
            hello_confirm: false,
            mfa_enabled: false,
            privacy_blur: false,
            proxy_url: String::new(),
            capture_protect: true,
            clipboard_protect: false,
            blur_lock_seconds: 30,
            appearance_mode: "system".to_string(),
            window_vibrancy: false,
            pet_level: 1,
            pet_xp: 0,
            pet_total_xp: 0,
            game_achievements: Vec::new(),
            game_daily_date: String::new(),
            game_daily_tasks: String::new(),
            game_streak_count: 0,
            game_streak_last: String::new(),
            game_behavior: true,
        }
    }
}

fn load_settings(path: &std::path::Path) -> Settings {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub(crate) fn save_settings_file(path: &std::path::Path, settings: &Settings) -> Result<(), String> {
    let json = serde_json::to_string(settings).map_err(|e| e.to_string())?;
    crate::secfs::write_atomic_secure(path, json.as_bytes())
}

/// 读取最近一次泄露检测缓存（磁盘不存在/损坏时返回空）
fn load_pwned_ids(path: &std::path::Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// 写入泄露检测缓存（纯缓存，失败静默忽略）
pub(crate) fn save_pwned_ids(path: &std::path::Path, ids: &[String]) {
    if let Ok(json) = serde_json::to_string(ids) {
        let _ = std::fs::write(path, json);
    }
}

pub(crate) fn note_categories(state: &State<AppState>, categories: &[String]) -> Result<(), String> {
    let mut added = Vec::new();
    {
        let mut settings = state.settings.lock().unwrap();
        for c in categories {
            if c.is_empty() || settings.categories.contains(c) {
                continue;
            }
            settings.categories.push(c.clone());
            added.push(c.clone());
        }
        if !added.is_empty() {
            settings.categories.sort_unstable();
        }
    }
    if !added.is_empty() {
        let path = state.settings_path.lock().unwrap().clone();
        let settings = state.settings.lock().unwrap();
        save_settings_file(&path, &settings)?;
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
pub struct WeakIssue {
    pub id: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct HealthReport {
    pub weak: Vec<WeakIssue>,
    pub reused: Vec<Vec<String>>,
    pub expired: Vec<String>,
    /// 相似密码组（编辑距离 ≤1：增/删/改一个字符），每组含 ≥2 个条目 id
    pub similar: Vec<Vec<String>>,
    /// 冷门条目（180 天以上未使用/复制）
    pub stale: Vec<String>,
    /// 在 HIBP 泄露库中出现的密码对应的条目 ID
    pub pwned: Vec<String>,
    /// 疑似仿冒域名条目（纯本地同形/近似/子域托造检测）
    pub phishing: Vec<phish::PhishFinding>,
    /// 整体健康评分（0-100，问题加权扣分，见 scan_health 内常量）
    pub score: u32,
    /// 未启用两步验证的登录条目 ID（advisory，不扣分）
    pub no2fa: Vec<String>,
    /// HTTP 明文站点登录条目 ID（url 以 http:// 开头且非本机地址；扣分）
    pub insecure_http: Vec<String>,
}

pub(crate) fn weak_reason(pw: &str) -> Option<&'static str> {
    if pw.is_empty() {
        return None; // 空密码 = 无凭据条目（笔记/卡片/身份类），不参与弱密码判定
    }
    if pw.len() < 8 {
        return Some("too_short");
    }
    if weak_passwords::WEAK_PASSWORDS.iter().any(|w| w.eq_ignore_ascii_case(pw)) {
        return Some("in_common_list");
    }
    if pw.chars().all(|c| c.is_ascii_digit()) {
        return Some("all_digits");
    }
    if pw.len() < 16 && pw.chars().all(|c| c.is_ascii_lowercase()) {
        return Some("all_lowercase");
    }
    None
}

// 健康评分权重：问题项加权扣分，每类设上限，防止单类问题拖垮总分
const SCORE_WEAK_PER: u32 = 5;
const SCORE_WEAK_CAP: u32 = 30;
const SCORE_REUSED_PER_EXTRA: u32 = 4; // 每组重复条目的额外项（组内除首个外）
const SCORE_REUSED_CAP: u32 = 20;
const SCORE_SIMILAR_PER: u32 = 3;
const SCORE_SIMILAR_CAP: u32 = 12;
const SCORE_EXPIRED_PER: u32 = 4;
const SCORE_EXPIRED_CAP: u32 = 16;
const SCORE_PWNED_PER: u32 = 12;
const SCORE_PWNED_CAP: u32 = 48;
const SCORE_HTTP_PER: u32 = 8;
const SCORE_HTTP_CAP: u32 = 24;

pub(crate) fn scan_health(entries: &[vault::Entry], rotation_days: u64, pwned_ids: &[String]) -> HealthReport {
    let mut weak = Vec::new();
    let mut by_pw: std::collections::HashMap<&str, Vec<&vault::Entry>> = std::collections::HashMap::new();
    for e in entries {
        if let Some(reason) = weak_reason(&e.password) {
            weak.push(WeakIssue { id: e.id.clone(), reason: reason.to_string() });
        }
        // 空密码跳过重复组（空密码 = 无凭据条目，不参与重复/弱密码判定）
        if !e.password.is_empty() {
            by_pw.entry(e.password.as_str()).or_default().push(e);
        }
    }
    let mut reused: Vec<Vec<String>> = Vec::new();
    for group in by_pw.values() {
        if group.len() >= 2 {
            reused.push(group.iter().map(|e| e.id.clone()).collect());
        }
    }
	// 按首个条目 ID 稳定排序，确保组索引不随 HashMap 迭代顺序变化
	reused.sort_by(|a, b| a[0].cmp(&b[0]));
	    // 相似密码组：两两比较编辑距离 ≤1（条目量小，O(n²) 可接受；跳过空密码）
    let mut similar: Vec<Vec<String>> = Vec::new();
    let list: Vec<&vault::Entry> = entries.iter().filter(|e| !e.password.is_empty()).collect();
    let mut consumed = vec![false; list.len()];
    for i in 0..list.len() {
        if consumed[i] {
            continue;
        }
        let mut group = vec![list[i].id.clone()];
        for j in (i + 1)..list.len() {
            if !consumed[j] && phish::levenshtein1(&list[i].password, &list[j].password) {
                group.push(list[j].id.clone());
                consumed[j] = true;
            }
        }
        if group.len() >= 2 {
            consumed[i] = true;
            similar.push(group);
        }
    }
    let mut expired = Vec::new();
    if rotation_days > 0 {
        let now = vault::now_ts();
        let cutoff = now - (rotation_days * 86_400) as i64;
        for e in entries {
            if e.password_changed_at > 0 && e.password_changed_at < cutoff {
                expired.push(e.id.clone());
            }
        }
    }
    // 冷门条目：180 天以上未使用（last_used_at > 0 才计，从未使用过的不打扰）
    let now = vault::now_ts();
    let stale_cutoff = now - 180 * 86_400;
    let mut stale = Vec::new();
    for e in entries {
        if e.last_used_at > 0 && e.last_used_at < stale_cutoff {
            stale.push(e.id.clone());
        }
    }
    let phishing = phish::phish_scan(entries);
    // 未启用两步验证的登录条目（advisory 提示，不扣分）：
    // 登录类 = entry_type 为空或 "login"（③ 未落地时全为空串，判定等价）
    let mut no2fa = Vec::new();
    for e in entries {
        let is_login = e.entry_type.is_empty() || e.entry_type == "login";
        if is_login && !e.url.is_empty() && e.totp_secret.is_none() {
            no2fa.push(e.id.clone());
        }
    }
    // HTTP 明文站点：url 以 http:// 开头且非本机地址的登录条目（扣分）
    let mut insecure_http = Vec::new();
    for e in entries {
        let is_login = e.entry_type.is_empty() || e.entry_type == "login";
        if !is_login || e.url.is_empty() {
            continue;
        }
        if !e.url.starts_with("http://") {
            continue;
        }
        // 本机豁免：localhost / 127.0.0.1 / [::1]（本地开发服务不算明文风险）
        let host_part = e.url.trim_start_matches("http://").split('/').next().unwrap_or("");
        let host = host_part.trim_start_matches('[').trim_end_matches(']').split(':').next().unwrap_or("");
        if matches!(host, "localhost" | "127.0.0.1" | "::1") {
            continue;
        }
        insecure_http.push(e.id.clone());
    }
    // 整体评分：100 起按问题加权扣分，每类有上限，最后夹取到 [0,100]
    let reused_extra: u32 = reused.iter().map(|g| g.len().saturating_sub(1) as u32).sum();
    let mut score = 100i64;
    score -= (SCORE_WEAK_PER * weak.len() as u32).min(SCORE_WEAK_CAP) as i64;
    score -= (SCORE_REUSED_PER_EXTRA * reused_extra).min(SCORE_REUSED_CAP) as i64;
    score -= (SCORE_SIMILAR_PER * similar.len() as u32).min(SCORE_SIMILAR_CAP) as i64;
    score -= (SCORE_EXPIRED_PER * expired.len() as u32).min(SCORE_EXPIRED_CAP) as i64;
    score -= (SCORE_PWNED_PER * pwned_ids.len() as u32).min(SCORE_PWNED_CAP) as i64;
    score -= (SCORE_HTTP_PER * insecure_http.len() as u32).min(SCORE_HTTP_CAP) as i64;
    let score = score.clamp(0, 100) as u32;
    HealthReport { weak, reused, expired, similar, stale, pwned: pwned_ids.to_vec(), phishing, score, no2fa, insecure_http }
}

pub(crate) fn persist(state: &State<AppState>) -> Result<(), String> {
    let mut snapshot = {
        let guard = state.vault.lock().unwrap();
        match guard.as_ref() {
            Some(v) => v.clone(),
            None => return Err("保险库已锁定".into()),
        }
    };
    let master = state.master.lock().unwrap().clone().ok_or("无主密码")?;
    let path = state.vault_path.lock().unwrap().clone();
    vault::save_vault_file(&path, &snapshot, &master).map_err(|e| e.to_string())?;
    snapshot.zeroize(); // V06：快照用毕擦除明文
    // 每日自动轮转备份（失败不影响主操作）
    let _ = backup::rotate_auto_backup(&path);
    // 写盘成功 → 安排去抖推送（后台任务自会校验代际/解锁/已配置，失败仅落侧车 last_error）
    crate::sync::spawn_debounced_push(state);
    // 异地备份推送（备份异地化 spec 2026-08-28，I2）：侧车未记「今日已推」即欠推——
    // 每日首次落盘必推；失败日不记日期，当日后续保存与次日首次落盘自动补推。
    // 后台线程自会校验代际/解锁/已配置/单飞，失败仅落侧车 offsite-state.json 的 last_error
    if crate::offsite::auto_push_due(&path) {
        crate::offsite::spawn_offsite_push(state);
    }
    Ok(())
}

/// 审计日志目录（vault 文件同目录）
pub(crate) fn audit_dir(state: &State<AppState>) -> std::path::PathBuf {
    state
        .vault_path
        .lock()
        .unwrap()
        .parent()
        .unwrap_or(std::path::Path::new("."))
        .to_path_buf()
}

/// 解锁成功后检查久未变更密码，若有则发送系统通知。
pub(crate) fn notify_expired_entries(app: &tauri::AppHandle, state: &AppState) {
    use tauri_plugin_notification::NotificationExt;

    let vault = state.vault.lock().unwrap();
    let Some(v) = vault.as_ref() else { return };
    let rotation = state.settings.lock().unwrap().password_rotation_days;
    let report = scan_health(&v.entries, rotation, &[]);
    if report.expired.is_empty() {
        return;
    }
    let _ = app
        .notification()
        .builder()
        .title("密语 · 密码久未变更提醒")
        .body(format!(
            "有 {} 条密码久未变更，建议尽快更换",
            report.expired.len()
        ))
        .show();
}

/// 生物解锁实现（供 hello_unlock 命令与扩展填充触发的 socket 解锁共用）。
/// 解锁即授权：通过后保险库解锁，后续填充不再单独弹生物验证。
/// iOS：唯一调用方（hello_unlock 命令 / nm socket）均为桌面路径，目标化移除，
/// 避免 iOS 编译面出现 dead-code（nm 的 handle_unlock 同步目标化，见 nm.rs）。
#[cfg(not(target_os = "ios"))]
pub(crate) fn hello_unlock_state(state: &AppState, app: &tauri::AppHandle) -> Result<(), String> {
    {
        let lock = state.lockout.lock().unwrap();
        if lock.is_locked() {
            let remain = lock.remaining_seconds();
            return Err(format!("尝试次数过多，请 {remain} 秒后再试"));
        }
    }
    // MFA 开启时禁止纯生物解锁，须走 unlock_mfa 双重验证
    mfa_gate_ok(&state.settings.lock().unwrap())?;
    let path = state.vault_path.lock().unwrap().clone();
    let master = hello::recover_master_password(&path, "验证身份以解锁密语")?;
    match vault::load_vault_file(&path, &master) {
        Ok(v) => {
            *state.vault.lock().unwrap() = Some(v);
            *state.master.lock().unwrap() = Some(crate::memlock::MlockedString::new(master));
            let dir = vault_dir_inner(&state.vault_path.lock().unwrap());
            state.lockout.lock().unwrap().record_success(&dir);
            last_unlock::record(&dir, "biometric", &last_unlock::hostname());
            notify_expired_entries(app, state);
            // 解锁成功 → 后台拉取远端改动（静默；pulled 时经 vault-changed 刷新前端）
            crate::sync::spawn_unlock_pull(app);
            Ok(())
        }
        Err(e) => Err(format!("解锁失败: {e}")),
    }
}

/// iOS 切后台时刻（Unix 秒；0 = 前台）。生命周期锁定计时起点（iOS-3 2026-08-29），
/// 仅 lib.rs 生命周期轮询线程读写（主线程闭包内），跨轮询记忆「已经切后台」。
#[cfg(target_os = "ios")]
static IOS_BACKGROUNDED_AT: AtomicI64 = AtomicI64::new(0);

/// 生命周期锁定判定（纯函数，桌面可测）：切后台超过 auto_lock_minutes 未回前台 → 锁定。
/// `auto_lock_minutes == 0` = 不自动锁定；`backgrounded_at <= 0` = 从未切后台；
/// 语义与桌面空闲锁定一致（`now - last >= minutes * 60`，恰满阈值即锁）。
/// 运行时仅 iOS 调用；桌面侧 allow(dead_code) 保住跨平台单测（同 anti_debug 先例）。
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
fn lifecycle_lock_due(backgrounded_at: i64, now: i64, auto_lock_minutes: u64) -> bool {
    if backgrounded_at <= 0 || auto_lock_minutes == 0 {
        return false;
    }
    now - backgrounded_at >= auto_lock_minutes as i64 * 60
}

/// 实际锁定逻辑（供前端命令与扩展 socket 共用）。
/// 单独抽出而非直接复用 #[tauri::command] fn：避免命令宏对可见性的处理差异。

pub(crate) fn do_lock(state: State<AppState>) {
    crate::audit::audit(&audit_dir(&state), "lock", "锁定保险库");
    // 同步代际 +1：在途同步任务（去抖推送/解锁拉取）在下一个校验点发现代际不符即静默退出
    state.sync_gen.fetch_add(1, Ordering::SeqCst);
    // socket 常驻不停止；这里把共享 vault 置空，socket 对所有命令返回「保险库已锁定」
    // 锁定时逐位擦除解密后的明文保险库（密码/历史密码/TOTP），再释放内存
    if let Some(mut v) = state.vault.lock().unwrap().take() {
        v.zeroize();
    }
    // 锁定即清空主密码内存（MlockedString Drop 内先 zeroize 再 munlock，不会被打包优化掉）
    drop(state.master.lock().unwrap().take());
    // 锁定即清除生物验证宽限标记，重新解锁后需再次验证
    *state.last_verified_at.lock().unwrap() = None;
    // V30：锁定即清除扩展填充授权，重新解锁后需再次验证
    state.fill_auth.store(0, Ordering::Relaxed);
    // 锁定即作废未消费的主密码回退授权：60 秒窗口不得跨锁定存活
    *state.fallback_auth.lock().unwrap() = None;
    // 锁定即清剪贴板，防止刚复制的密码残留（尽力而为，剪贴板被占用时忽略）
    if let Ok(mut cb) = arboard::Clipboard::new() {
        let _ = cb.clear();
    }
    // 锁定不清除 pwned_ids，泄露检测结果跨锁定保留
}

/// 可合并重复组数（父级域名 + 用户名小写 + 密码 相同，与前端 duplicateGroups 语义一致）。
/// 在 Rust 端计算，前端仅拿数字，避免仅为徽章计数把整库明文拉进 JS。
pub(crate) fn count_dup_groups(entries: &[&vault::Entry]) -> usize {
    duplicate_group_sets(entries).len()
}

/// 重复组成员聚合（与 count_dup_groups 同一语义）：按「父级域名 + 用户名小写 + 密码」
/// 聚组，仅返回 ≥2 条的组，组间顺序稳定（按各组首个成员出现序）。
/// V20：服务端聚合后以 SafeEntry 下发，前端不再为分组拉整库明文。
pub(crate) fn duplicate_group_sets<'a>(entries: &[&'a vault::Entry]) -> Vec<Vec<&'a vault::Entry>> {
    let mut order: Vec<String> = Vec::new();
    let mut map: std::collections::HashMap<String, Vec<&vault::Entry>> = std::collections::HashMap::new();
    for e in entries {
        if e.url.is_empty() {
            continue;
        }
        let d = aggregate_domain(&e.url);
        if d.is_empty() {
            continue;
        }
        // 分隔符用不可见于域名/用户名的 \u{1f}\u{1e}，避免拼接碰撞
        let key = format!("{}\u{1f}{}\u{1e}{}", d, e.username.to_lowercase(), e.password);
        let group = map.entry(key.clone()).or_insert_with(|| {
            order.push(key);
            Vec::new()
        });
        group.push(e);
    }
    order
        .into_iter()
        .filter_map(|k| {
            let g = map.remove(&k).unwrap();
            (g.len() >= 2).then_some(g)
        })
        .collect()
}

/// 前端 aggregateDomain 的 Rust 对应：剥掉最外层子域（c.a.com → a.com），IPv4 原样返回。
pub(crate) fn aggregate_domain(url: &str) -> String {
    let Some(host) = crate::phish::parse_host(url) else {
        return String::new();
    };
    let parts: Vec<&str> = host.split('.').collect();
    if parts.len() == 4 && parts.iter().all(|p| p.chars().all(|c| c.is_ascii_digit())) {
        return host.to_lowercase();
    }
    if parts.len() > 2 {
        parts[1..].join(".").to_lowercase()
    } else {
        host.to_lowercase()
    }
}

/// 宽松 base32 解码（RFC 4648，去 padding、容忍非 8 倍数余数 2/4/5/7）。
/// 返回 None 表示含非法字符或长度余数无效。
fn base32_decode_loose(input: &str) -> Option<Vec<u8>> {
    let alphabet: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let trimmed = input.trim_end_matches('=');
    let mut bits: u32 = 0;
    let mut nbits = 0u32;
    let mut out = Vec::with_capacity(trimmed.len() * 5 / 8);
    for c in trimmed.bytes() {
        let v = match alphabet.iter().position(|&a| a == c) {
            Some(i) => i as u32,
            None => return None,
        };
        bits = (bits << 5) | v;
        nbits += 5;
        if nbits >= 8 {
            nbits -= 8;
            out.push((bits >> nbits) as u8);
        }
    }
    // 剩余 bits 必须全为 0（base32 标准 padding 位；同时天然兼容 64 字节密钥等长密钥）
    if nbits > 0 && (bits & ((1u32 << nbits) - 1)) != 0 {
        return None;
    }
    Some(out)
}
/// 生成 TOTP 验证码（RFC 6238，HMAC-SHA1 + 动态截断，6 位，30 秒步长）。
/// 自实现替代 totp_rs：其 assert_secret_length 硬性要求 secret ≥128 bits，
/// 但真实密钥常见 80 bits（16 字符 base32，Google Authenticator 兼容）会被误拒。
/// 支持 SHA1 / SHA256 / SHA512，可自定义码位数与步长（None = 6 位 / 30 秒）。
pub fn totp_code_value(
    secret: &str,
    algorithm: Option<&str>,
    digits: Option<u32>,
    period: Option<u64>,
) -> Result<String, String> {
    use std::time::{SystemTime, UNIX_EPOCH};
    // F12：period 越界（尤其 0）会导致除零，必须在除法前拒绝
    let period = period.unwrap_or(30);
    if !(1..=300).contains(&period) {
        return Err(format!("TOTP 步长非法: {period}（支持 1-300 秒）"));
    }
    let counter = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| format!("系统时间错误: {e}"))?
        .as_secs()
        / period;
    totp_code_at(secret, algorithm, digits, counter)
}

/// 指定时间步长的 TOTP（可测，RFC 6238 向量验证用）。
pub fn totp_code_at(
    secret: &str,
    algorithm: Option<&str>,
    digits: Option<u32>,
    counter: u64,
) -> Result<String, String> {
    use hmac::{Hmac, Mac};
    use sha1::Sha1;
    use sha2::{Sha256, Sha512};

    let normalized = secret.trim().replace(' ', "").to_uppercase();
    let key =
        base32_decode_loose(&normalized).ok_or("无效的 TOTP 密钥（应为 base32：A-Z 和 2-7）")?;
    if key.is_empty() {
        return Err("TOTP 密钥不能为空".into());
    }
    // F12：digits 越界会让 10u32.pow 溢出，必须在取模前拒绝
    let digits = digits.unwrap_or(6);
    if !(4..=9).contains(&digits) {
        return Err(format!("TOTP 码位数非法: {digits}（支持 4-9 位）"));
    }
    let algo = algorithm.unwrap_or("SHA1").to_uppercase();
    match algo.as_str() {
        "SHA1" => {
            let mut mac = Hmac::<Sha1>::new_from_slice(&key).map_err(|e| format!("密钥处理失败: {e}"))?;
            mac.update(&counter.to_be_bytes());
            Ok(otp_from_output(&mac.finalize().into_bytes(), digits))
        }
        "SHA256" => {
            let mut mac = Hmac::<Sha256>::new_from_slice(&key).map_err(|e| format!("密钥处理失败: {e}"))?;
            mac.update(&counter.to_be_bytes());
            Ok(otp_from_output(&mac.finalize().into_bytes(), digits))
        }
        "SHA512" => {
            let mut mac = Hmac::<Sha512>::new_from_slice(&key).map_err(|e| format!("密钥处理失败: {e}"))?;
            mac.update(&counter.to_be_bytes());
            Ok(otp_from_output(&mac.finalize().into_bytes(), digits))
        }
        other => Err(format!("不支持的 TOTP 算法: {other}")),
    }
}

/// 通用 OTP 计算：HMAC 结果末字节低 4 位定位起点，取 4 字节对 10^digits 取模
fn otp_from_output(result: &[u8], digits: u32) -> String {
    let offset = (result[result.len() - 1] & 0x0f) as usize;
    let code = ((result[offset] & 0x7f) as u32) << 24
        | (result[offset + 1] as u32) << 16
        | (result[offset + 2] as u32) << 8
        | result[offset + 3] as u32;
    let modulus = 10u32.pow(digits);
    format!("{:0width$}", code % modulus, width = digits as usize)
}

/// 统一恢复主窗口：隐藏/最小化后按 还原→显示→聚焦 顺序唤回（托盘/菜单/快捷键/Dock 共用）。
#[cfg(desktop)]
fn show_main_window(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// 系统托盘：左键点击/菜单「显示」唤起窗口，菜单「立即锁定」锁库并刷新界面，「退出」真正退出。
/// 关闭窗口默认最小化到托盘（不退出进程）。
/// 防截屏：Windows SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)
/// / macOS NSWindow.sharingType=.none。开启后截图、录屏、远程桌面采集不到窗口内容。
#[cfg(desktop)]
fn setup_tray(app: &tauri::App) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    use tauri::Manager;

    let main = app.get_webview_window("main").expect("主窗口不存在");
    let handler = main.clone();
    main.on_window_event(move |event| {
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            // 关窗不退出：最小化到托盘（托盘图标常驻系统栏）
            api.prevent_close();
            let _ = handler.hide();
        }
    });

    let show_item = MenuItem::with_id(app, "show", "显示密语", true, None::<&str>)?;
    let lock_item = MenuItem::with_id(app, "lock", "立即锁定", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show_item, &lock_item, &quit_item])?;

    TrayIconBuilder::with_id("main-tray")
        .icon(app.default_window_icon().expect("缺少应用图标").clone())
        .tooltip("密语 · Cipher")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => {
                // ponytail: dispatch 到主线程确保 show() 生效
                let app_handle = app.clone();
                let _ = app.run_on_main_thread(move || show_main_window(&app_handle));
            }
            "lock" => {
                let state = app.state::<AppState>();
                let _ = do_lock(state);
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.eval("window.location.reload()");
                }
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle().clone();
                // ponytail: tray 回调可能不在主线程，dispatch 确保 show() 生效
                let _ = app.clone().run_on_main_thread(move || show_main_window(&app));
            }
        })
        .build(app)?;
    Ok(())
}

/// 全局快捷键 Ctrl+Shift+Space：任意窗口唤起密语。
/// 注册失败（热键被其他程序/残留进程占用）时降级为不注册，应用照常运行。
#[cfg(desktop)]
fn setup_shortcut(app: &tauri::App) {
    use tauri::Emitter;
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

    if let Err(e) = app.global_shortcut().on_shortcut(
        "CommandOrControl+Shift+Space",
        |app, _shortcut, event| {
            if event.state() == ShortcutState::Pressed {
                // ⚠️ on_shortcut 回调运行在全局快捷键线程，窗口 API 必须调度回主线程，
                // 否则 show() 返回 Ok 但窗口不显示（消息没泵到 GUI 事件循环）
                let app_handle = app.clone();
                let _ = app.run_on_main_thread(move || {
                    show_main_window(&app_handle);
                    // 通知前端弹出速查面板（窗口恢复后事件会送达）
                    let _ = app_handle.emit("quick-panel-toggle", ());
                });
            }
        },
    ) {
        // 占用时不再静默：弹一次系统通知，让用户知道全局唤起不可用
        use tauri_plugin_notification::NotificationExt;
        let _ = app
            .notification()
            .builder()
            .title("密语")
            .body("全局快捷键 Ctrl+Shift+Space 已被其他程序占用，快速唤起暂时不可用。")
            .show();
        eprintln!("[shortcut] Ctrl+Shift+Space 已被占用，全局唤起快捷键不可用：{e}");
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let mut builder = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init());

    #[cfg(desktop)]
    {
        use tauri_plugin_global_shortcut::Builder as ShortcutBuilder;
        use tauri_plugin_autostart::MacosLauncher;
        builder = builder
            .plugin(ShortcutBuilder::new().build())
            .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, None))
            .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.set_focus();
                }
            }));
    }

    // iOS Face ID 门控（iOS-3 2026-08-29）：tauri-plugin-biometric 经 Rust 侧 API
    // 调 LocalAuthentication（依赖仅在 iOS target 声明，crate 本身 #![cfg(mobile)]）。
    #[cfg(target_os = "ios")]
    {
        builder = builder.plugin(tauri_plugin_biometric::init());
    }

    builder
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            // 迁移：自动解锁已移除，清理旧版本残留在系统钥匙串里的主密码
            let _ = keyring::Entry::new("com.local.passwordvault", "master")
                .and_then(|e| e.delete_credential());
            let handle = app.handle().clone();
            app.manage(AppState {
                vault_path: Mutex::new(dir.join("vault.enc")),
                settings_path: Mutex::new(dir.join("settings.json")),
                vault: Arc::new(Mutex::new(None)),
                master: Mutex::new(None),
                settings: Mutex::new(load_settings(&dir.join("settings.json"))),
                lockout: Mutex::new(lockout::LockoutState::load(&dir)),
                pwned_ids_path: Mutex::new(dir.join("breach_cache.json")),
                pwned_ids: Mutex::new(load_pwned_ids(&dir.join("breach_cache.json"))),
                pwned_check_running: Mutex::new(false),
            import_pending: Mutex::new(None),
                last_active: Arc::new(AtomicI64::new(now_secs())),
                fill_auth: Arc::new(AtomicI64::new(0)),
                fallback_auth: Mutex::new(None),
                last_verified_at: Mutex::new(None),
                sync_gen: Arc::new(AtomicI64::new(0)),
                sync_op: tokio::sync::Mutex::new(()),
                app_handle: Some(handle),
            });
            #[cfg(desktop)]
            setup_tray(app)?;
            #[cfg(desktop)]
            setup_shortcut(app);
            // iOS：注入全局 AppHandle（Face ID 插件句柄经 Manager 取用，门面无 app 参数）
            #[cfg(target_os = "ios")]
            crate::platform::ios::init(app.handle().clone());
            {
                let state = app.state::<AppState>();
                let on = state.settings.lock().unwrap().capture_protect;
                crate::platform::capture::apply(app.handle(), on);
            }
            // Native Messaging socket 常驻：应用启动即监听，锁定/解锁实时反映 vault 状态
            //（仅桌面端：iOS 上无 Chrome 扩展，不启动 socket 避免本地网络/文件系统访问）
            #[cfg(desktop)]
            {
                let state = app.state::<AppState>();
                let socket_path = crate::platform::transport::path(&dir);
                let _ = crate::platform::transport::start(
                    &socket_path,
                    Some(app.handle().clone()),
                    Arc::clone(&state.vault),
                    Arc::clone(&state.last_active),
                    Arc::clone(&state.fill_auth),
                );
            }
            // 自动锁定：空闲超过 auto_lock_minutes 自动锁定（socket 请求与前端主要命令都会刷新 last_active）。
            // 用后台线程每 30s 检查，避免依赖 webview 定时器（窗口挂起时定时器不可靠）。
            {
                let handle = app.handle().clone();
                std::thread::spawn(move || loop {
                    std::thread::sleep(std::time::Duration::from_secs(30));
                    let h = handle.clone(); // run_on_main_thread 接收者
                    let sh = handle.clone(); // 移入闭包取 state
                    let _ = h.run_on_main_thread(move || {
                        let state = sh.state::<AppState>();
                        let minutes = state.settings.lock().unwrap().auto_lock_minutes;
                        if minutes == 0 {
                            return; // 0 = 不自动锁定
                        }
                        if state.vault.lock().unwrap().is_none() {
                            return; // 已锁定
                        }
                        let last = state.last_active.load(Ordering::Relaxed);
                        if now_secs() - last >= minutes as i64 * 60 {
                            do_lock(state);
                        }
                    });
                });
            }
            // 反调试守护：生产构建中每 30 秒检查调试器/DevTools，发现后触发锁定
            #[cfg(not(debug_assertions))]
            anti_debug::start_monitor(app.handle().clone());
            // iOS 生命周期锁定（iOS-3 2026-08-29 设计 §3）：桌面「空闲计时」依赖键鼠/命令活动，
            // iOS 切后台后无输入，改用「切后台计时」——记录切后台时刻，超过 auto_lock_minutes
            // 即锁定（回前台时结算，后台宽限期内也尽力提前锁）。路线 b（轮询）：5 秒读一次
            // UIApplication.applicationState（主线程读，UIKit 非线程安全），经 run_on_main_thread
            // 复用桌面空闲线程的锁定挂接模式，锁定动作统一走 do_lock（清理/代际/审计同语义）。
            // 不选 a（gen/apple Swift 桥 emit 事件）：gen/apple 整体在 src-tauri/.gitignore 内，
            // 桥接文件无法入库，且 tauri iOS 模板无 AppDelegate，需重构模板生命周期，侵入面大。
            #[cfg(target_os = "ios")]
            {
                let handle = app.handle().clone();
                std::thread::spawn(move || loop {
                    std::thread::sleep(std::time::Duration::from_secs(5));
                    let h = handle.clone(); // run_on_main_thread 接收者
                    let sh = handle.clone(); // 移入闭包取 state
                    let _ = h.run_on_main_thread(move || {
                        let active = crate::platform::ios::app_active();
                        if active {
                            // 回前台：一次性结算——超时锁定，未超时清计时原样继续
                            let bg = IOS_BACKGROUNDED_AT.swap(0, Ordering::Relaxed);
                            if bg > 0 {
                                let state = sh.state::<AppState>();
                                let minutes = state.settings.lock().unwrap().auto_lock_minutes;
                                if state.vault.lock().unwrap().is_some()
                                    && lifecycle_lock_due(bg, now_secs(), minutes)
                                {
                                    do_lock(state);
                                }
                            }
                        } else {
                            // 切后台（含 inactive：通知中心/多任务）：首次记录时刻；
                            // 已在后台且超时（auto_lock_minutes 极短 / 后台宽限期内）也锁定
                            let existing = IOS_BACKGROUNDED_AT.load(Ordering::Relaxed);
                            if existing == 0 {
                                IOS_BACKGROUNDED_AT.store(now_secs(), Ordering::Relaxed);
                            } else {
                                let state = sh.state::<AppState>();
                                let minutes = state.settings.lock().unwrap().auto_lock_minutes;
                                if state.vault.lock().unwrap().is_some()
                                    && lifecycle_lock_due(existing, now_secs(), minutes)
                                {
                                    do_lock(state);
                                    IOS_BACKGROUNDED_AT.store(0, Ordering::Relaxed);
                                }
                            }
                        }
                    });
                });
            }
            Ok(())
        })
        .invoke_handler(commands::register_commands())
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| match event {
            tauri::RunEvent::Exit => {
                // 进程退出前尽力推送未同步的改动（best-effort：忽略一切错误，不 sleep，
                // 最坏等待一个在途请求超时）；再做与锁定路径一致的逐位擦除
                crate::sync::flush_on_exit(app);
                // 进程退出时同样逐位擦除明文保险库与主密码（与锁定路径一致，best-effort）
                let state = app.state::<AppState>();
                let vault = state.vault.lock().unwrap().take();
                let master = state.master.lock().unwrap().take();
                if let Some(mut v) = vault {
                    v.zeroize();
                }
                // MlockedString Drop 内先 zeroize 再 munlock
                drop(master);
            }
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Reopen { has_visible_windows, .. } if !has_visible_windows => {
                show_main_window(app);
            }
            _ => {}
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_settings_path() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("pv-settings-test-{}", uuid::Uuid::new_v4()))
    }

    #[test]
    fn missing_file_loads_default() {
        let p = temp_settings_path();
        assert_eq!(load_settings(&p), Settings::default());
        std::fs::remove_file(&p).ok();
    }

    #[test]
    fn mfa_gate_rejects_single_factor_when_enabled() {
        let on = Settings {
            mfa_enabled: true,
            ..Default::default()
        };
        assert_eq!(
            mfa_gate_ok(&on),
            Err("已开启双重验证，请使用主密码 + 生物识别解锁")
        );
        let off = Settings {
            mfa_enabled: false,
            ..Default::default()
        };
        assert!(mfa_gate_ok(&off).is_ok());
    }

    #[test]
    fn settings_without_mfa_field_defaults_off() {
        // 旧版 settings.json 无 mfa_enabled 字段，须兼容为关闭
        let p = temp_settings_path();
        std::fs::write(
            &p,
            r#"{"theme":"dark","auto_lock_minutes":5,"clipboard_clear_seconds":30,"hello_confirm":true}"#,
        )
        .unwrap();
        let s = load_settings(&p);
        assert_eq!(s.theme, "dark");
        assert!(s.hello_confirm);
        assert!(!s.mfa_enabled);
        std::fs::remove_file(&p).ok();
    }

    #[test]
    fn settings_without_appearance_fields_defaults_to_custom_system() {
        let p = temp_settings_path();
        std::fs::write(
            &p,
            r#"{"theme":"dark-green","auto_lock_minutes":5,"clipboard_clear_seconds":30,"skin":"dragon","accent":""}"#,
        )
        .unwrap();
        let s = load_settings(&p);
        assert_eq!(s.theme, "dark-green");
        assert_eq!(s.appearance_mode, "system");
        std::fs::remove_file(&p).ok();
    }

    #[test]
    fn settings_without_window_vibrancy_defaults_off() {
        // 旧版 settings.json 无 window_vibrancy 字段,须兼容为关闭(spec 2026-09-13 §3.1)
        let p = temp_settings_path();
        std::fs::write(
            &p,
            r#"{"theme":"dark","auto_lock_minutes":5,"clipboard_clear_seconds":30,"appearance_mode":"system"}"#,
        )
        .unwrap();
        let s = load_settings(&p);
        assert_eq!(s.theme, "dark");
        assert!(!s.window_vibrancy);
        // 往返:置 true 后 save/load 保留
        let p2 = temp_settings_path();
        let mut s2 = Settings::default();
        s2.window_vibrancy = true;
        save_settings_file(&p2, &s2).unwrap();
        let s3 = load_settings(&p2);
        assert!(s3.window_vibrancy);
        std::fs::remove_file(&p).ok();
        std::fs::remove_file(&p2).ok();
    }

    #[test]
    fn corrupted_file_loads_default() {
        let p = temp_settings_path();
        std::fs::write(&p, "not json").unwrap();
        assert_eq!(load_settings(&p), Settings::default());
        std::fs::remove_file(&p).ok();
    }

    #[test]
    fn save_load_roundtrip() {
        let p = temp_settings_path();
        let s = Settings {
            theme: "dark".into(),
            auto_lock_minutes: 0,
            clipboard_clear_seconds: 45,
            categories: vec!["工作".into()],
            password_rotation_days: 90,
            compact_list: false,
            hello_confirm: true,
            mfa_enabled: false,
            privacy_blur: true,
            proxy_url: String::new(),
            capture_protect: true,
            clipboard_protect: false,
            blur_lock_seconds: 0,
            appearance_mode: "system".to_string(),
            window_vibrancy: false,
            pet_level: 1,
            pet_xp: 0,
            pet_total_xp: 0,
            game_achievements: Vec::new(),
            game_daily_date: String::new(),
            game_daily_tasks: String::new(),
            game_streak_count: 0,
            game_streak_last: String::new(),
            game_behavior: true,
        };
        save_settings_file(&p, &s).unwrap();
        assert_eq!(load_settings(&p), s);
        std::fs::remove_file(&p).ok();
    }

    #[test]
    fn totp_code_behavior() {
        // ponytail: "JBSWY3DPEHPK3PXP" too short (80 bits), totp-rs 5.x requires >= 128 bits
        let c = crate::totp_code_value("JBSWY3DPEHPK3PXPE7Q2YVNMJBSWY3DPEHPK3PXP", None, None, None).unwrap();
        assert_eq!(c.len(), 6);
        assert!(c.chars().all(|ch| ch.is_ascii_digit()));
        // invalid base32 -> error
        assert!(crate::totp_code_value("!!!notbase32!!!", None, None, None).is_err());
    }

    #[test]
    fn health_scan_detects_weak_reused_expired() {
        use crate::vault::Entry;
        fn mk(title: &str, pw: &str, changed_at: i64) -> Entry {
            let mut e = Entry::new(title.into(), "u".into(), pw.into(), "".into(), "".into(), "".into(), None);
            e.password_changed_at = changed_at;
            e
        }
        // 修正简报测试数据：原 A–F 用 1000000（1970 年）会被判“已过期”，改用当前时间；
        // D/E 原用全小写 "sharedsecret" 会命中 all_lowercase，改为混合大小写的复用口令。
        let recent = crate::vault::now_ts();
        let entries = vec![
            mk("A", "123456", recent),              // too_short（且命中清单）
            mk("B", "password1", recent),           // in_common_list
            mk("C", "9876543210", recent),          // all_digits
            mk("D", "SharedSecret1!", recent),      // 重复 1/2
            mk("E", "SharedSecret1!", recent),      // 重复 2/2
            mk("F", "CorrectHorse!99", recent),     // 健康
            mk("G", "GoodPass!2026", 10),           // 到期（changed_at 过旧）
            mk("H", "abcdefgh", recent),            // all_lowercase（<16 且不在清单内）
            mk("I", "SimilarPass!99", recent),      // 相似 1/2（仅末字符不同）
            mk("J", "SimilarPass!98", recent),      // 相似 2/2
        ];
        let report = scan_health(&entries, 90, &[]);
        assert_eq!(report.weak.len(), 4);
        assert!(report.weak.iter().any(|w| w.reason == "too_short"));
        assert!(report.weak.iter().any(|w| w.reason == "in_common_list"));
        assert!(report.weak.iter().any(|w| w.reason == "all_digits"));
        assert!(report.weak.iter().any(|w| w.reason == "all_lowercase"));
        assert_eq!(report.reused.len(), 1);
        assert_eq!(report.reused[0].len(), 2);
        // 重复组按首个条目 ID 排序，确保组索引稳定
        assert_eq!(report.reused[0][0], entries[3].id); // D 是首个重复组条目
        assert_eq!(report.expired.len(), 1);
        assert_eq!(report.expired[0], entries[6].id);
        // 相似密码组：I/J 差一个字符
        assert_eq!(report.similar.len(), 1);
        assert_eq!(report.similar[0].len(), 2);
        // rotation_days=0 时不判到期
        let report_off = scan_health(&entries, 0, &[]);
        assert!(report_off.expired.is_empty());
    }

    #[test]
    fn aggregate_domain_strips_outer_subdomain() {
        use crate::vault::Entry;
        fn mk(url: &str, user: &str, pw: &str) -> Entry {
            Entry::new("t".into(), user.into(), pw.into(), url.into(), "".into(), "".into(), None)
        }
        // 裸主域保持原样
        assert_eq!(aggregate_domain("https://a.com"), "a.com");
        // 剥最外层子域
        assert_eq!(aggregate_domain("c.a.com"), "a.com");
        assert_eq!(aggregate_domain("d.c.a.com"), "c.a.com");
        // IPv4 原样返回
        assert_eq!(aggregate_domain("http://192.168.1.1:8080"), "192.168.1.1");
        // 无效 URL → 空
        assert_eq!(aggregate_domain("not a url"), "");
        // 计数：域名+用户名+密码 全同才算一组；用户名大小写不敏感；不同密码/域名不算
        let entries = vec![
            mk("https://a.com", "User", "pw1"), // 组1
            mk("https://a.com", "user", "pw1"), // 组1（用户名大小写不敏感）
            mk("https://www.a.com", "user", "pw1"), // 组1（www 剥掉同域）
            mk("https://a.com", "user", "pw2"), // 不同密码，不计
            mk("https://b.com", "user", "pw1"), // 不同域名，不计
            mk("https://c.com", "solo", "pw9"), // 单条，不计
        ];
        let refs: Vec<&vault::Entry> = entries.iter().collect();
        assert_eq!(count_dup_groups(&refs), 1);
        assert_eq!(count_dup_groups(&[]), 0);
    }

    #[test]
    fn duplicate_group_sets_membership_and_order() {
        use crate::vault::Entry;
        fn mk(url: &str, user: &str, pw: &str, title: &str) -> Entry {
            Entry::new(title.into(), user.into(), pw.into(), url.into(), "".into(), "".into(), None)
        }
        let mut a = mk("https://a.com", "User", "pw1", "A");
        a.id = "a".into();
        let mut b = mk("https://www.a.com", "user", "pw1", "B");
        b.id = "b".into();
        let mut c = mk("https://a.com", "user", "pw2", "C");
        c.id = "c".into();
        let mut solo = mk("https://solo.com", "u", "pw9", "S");
        solo.id = "solo".into();
        let entries = vec![c.clone(), a, b, solo]; // 故意乱序：组首出现在后
        let refs: Vec<&Entry> = entries.iter().collect();
        let groups = duplicate_group_sets(&refs);
        assert_eq!(groups.len(), 1, "不同密码/单条不成组");
        let ids: Vec<&str> = groups[0].iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, vec!["a", "b"], "组内保持出现序，且不含非组成员");
    }

    #[test]
    fn overwrite_existing_file() {
        let p = temp_settings_path();
        save_settings_file(&p, &Settings::default()).unwrap();
        let modified = Settings {
            theme: "dark".into(),
            auto_lock_minutes: 0,
            clipboard_clear_seconds: 45,
            categories: vec!["财务".into()],
            password_rotation_days: 90,
            compact_list: false,
            hello_confirm: false,
            mfa_enabled: false,
            privacy_blur: false,
            proxy_url: String::new(),
            capture_protect: true,
            clipboard_protect: false,
            blur_lock_seconds: 0,
            appearance_mode: "system".to_string(),
            window_vibrancy: false,
            pet_level: 1,
            pet_xp: 0,
            pet_total_xp: 0,
            game_achievements: Vec::new(),
            game_daily_date: String::new(),
            game_daily_tasks: String::new(),
            game_streak_count: 0,
            game_streak_last: String::new(),
            game_behavior: true,
        };
        save_settings_file(&p, &modified).unwrap();
        assert_eq!(load_settings(&p), modified);
        std::fs::remove_file(&p).ok();
    }

    #[test]
    fn scan_health_flags_lookalike_urls() {
        let mut a = vault::Entry::new(
            "PayPal".into(), "u".into(), "pw12345678".into(),
            "https://www.paypal.com".into(), String::new(), String::new(), None,
        );
        a.id = "id-a".into();
        let mut b = vault::Entry::new(
            "PayPai".into(), "u".into(), "pw12345679".into(),
            "https://www.paypa1.com".into(), String::new(), String::new(), None,
        );
        b.id = "id-b".into();
        let report = scan_health(&[a, b], 0, &[]);
        assert!(
            report.phishing.iter().any(|p| p.entry_id == "id-b"
                && p.kind == phish::PhishKind::Homoglyph
                && p.trusted == "paypal.com"),
            "paypa1.com 应被标记为仿冒 paypal.com"
        );
        assert!(!report.phishing.iter().any(|p| p.entry_id == "id-a"));
    }

    #[test]
    fn scan_health_flags_http_insecure() {
        use crate::vault::Entry;
        let mut a = Entry::new(
            "http-site".into(), "u".into(), "StrongPassA1!".into(),
            "http://example.com/login".into(), "".into(), "".into(), None,
        );
        a.id = "id-http".into();
        a.entry_type = "login".into();
        let mut b = Entry::new(
            "https-site".into(), "u".into(), "StrongPassB2@".into(),
            "https://example.com/login".into(), "".into(), "".into(), None,
        );
        b.id = "id-https".into();
        b.entry_type = "login".into();
        let mut c = Entry::new(
            "local".into(), "u".into(), "StrongPassC3#".into(),
            "http://localhost:5173/".into(), "".into(), "".into(), None,
        );
        c.id = "id-local".into();
        c.entry_type = "login".into();
        let mut d = Entry::new(
            "lan".into(), "u".into(), "StrongPassD4$".into(),
            "http://192.168.1.5/".into(), "".into(), "".into(), None,
        );
        d.id = "id-lan".into();
        d.entry_type = "login".into();
        let mut note = Entry::new(
            "note".into(), "u".into(), "StrongPassE5%".into(),
            "http://example.com/x".into(), "".into(), "".into(), None,
        );
        note.id = "id-note".into();
        note.entry_type = "note".into();
        let report = scan_health(&[a, b, c, d, note], 90, &[]);
        // http 站 + 内网 IP 计入（设计：内网默认不豁免）；https / localhost / 非登录条目不算
        assert_eq!(report.insecure_http, vec!["id-http".to_string(), "id-lan".to_string()]);
        assert!(!report.insecure_http.contains(&"id-https".to_string()));
        assert!(!report.insecure_http.contains(&"id-local".to_string()));
        assert!(!report.insecure_http.contains(&"id-note".to_string()));
        // 扣分：2 条 http → -16
        assert_eq!(report.score, 84);
    }

    #[test]
    fn scan_health_skips_empty_password_false_positives() {
        use crate::vault::Entry;
        let mut e = Entry::new(
            "安全笔记".into(), "".into(), "".into(), "".into(),
            "内容".into(), "".into(), None,
        );
        e.id = "id-note".into();
        let report = scan_health(&[e], 90, &[]);
        assert!(report.weak.is_empty(), "空密码不应被判为弱密码");
        assert!(report.reused.is_empty(), "空密码不应计入重复组");
        assert!(report.similar.is_empty(), "空密码不应计入相似组");
        assert_eq!(report.score, 100, "无问题条目应满分");
    }

    #[test]
    fn scan_health_scores_and_no2fa() {
        use crate::vault::Entry;
        fn mk(id: &str, pw: &str, url: &str, totp: Option<&str>) -> Entry {
            let mut e = Entry::new(
                id.into(), "u".into(), pw.into(), url.into(),
                "".into(), "".into(), None,
            );
            e.id = id.into();
            e.totp_secret = totp.map(|s| s.to_string());
            e
        }
        let a = mk("id-a", "123456", "https://a.com", None); // 弱(清单) + no2fa
        let b = mk("id-b", "123456", "https://b.com", None); // 弱 + 重复(与 a) + no2fa
        let c = mk("id-c", "S3cure-Pass-2024!", "https://c.com", Some("JBSWY3DPEHPK3PXP")); // 强 + 有 TOTP
        let report = scan_health(&[a, b, c], 0, &["id-c".into()]);
        // 扣分：weak=2 → -10；reused extra=1 → -4；similar=0（相同密码不判相似）；expired=0；pwned=1 → -12
        assert_eq!(report.score, 74);
        assert!(report.no2fa.contains(&"id-a".to_string()));
        assert!(report.no2fa.contains(&"id-b".to_string()));
        assert!(!report.no2fa.contains(&"id-c".to_string()), "有 TOTP 不应标记");
        assert_eq!(report.pwned, vec!["id-c".to_string()]);
    }

    #[test]
    fn totp_rejects_invalid_params() {
        let secret = "JBSWY3DPEHPK3PXP";
        // digits 越界：10u32.pow(digits) 会溢出，现实现必须返回 Err
        assert!(crate::totp_code_at(secret, None, Some(100), 1).is_err());
        assert!(crate::totp_code_at(secret, None, Some(2), 1).is_err());
        assert!(crate::totp_code_at(secret, None, Some(10), 1).is_err());
        // period 越界：0 会除零 panic，必须返回 Err
        assert!(crate::totp_code_value(secret, None, None, Some(0)).is_err());
        assert!(crate::totp_code_value(secret, None, None, Some(100_000)).is_err());
        // 合法参数仍正常
        assert!(crate::totp_code_at(secret, None, Some(6), 1).is_ok());
        assert!(crate::totp_code_value(secret, None, None, Some(30)).is_ok());
    }

    impl AppState {
        /// 测试专用构造器：临时目录路径 + 空状态（仅测试代码使用）。
        pub fn default_for_test() -> AppState {
            let dir = std::env::temp_dir().join(format!("pv-test-{}", uuid::Uuid::new_v4()));
            AppState {
                vault_path: Mutex::new(dir.join("vault.enc")),
                settings_path: Mutex::new(dir.join("settings.json")),
                vault: Arc::new(Mutex::new(None)),
                master: Mutex::new(None),
                settings: Mutex::new(Settings::default()),
                lockout: Mutex::new(lockout::LockoutState { failed_attempts: 0, locked_until: 0 }),
                pwned_ids_path: Mutex::new(dir.join("pwned_ids.json")),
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
    }

    #[test]
    fn constant_time_eq_works() {
        assert!(crate::constant_time_eq("abc", "abc"));
        assert!(!crate::constant_time_eq("abc", "abd"));
        assert!(!crate::constant_time_eq("abc", "abcd"));
        assert!(!crate::constant_time_eq("", "a"));
        assert!(crate::constant_time_eq("", ""));
    }

    #[test]
    fn lockout_helpers_gate_and_reset() {
        let state = crate::AppState::default_for_test();
        assert!(crate::lockout_remaining(&state).is_none());
        // 累计失败达到阈值后进入退避（第 6 次起产生 1s 退避）
        for _ in 0..=lockout::MAX_FAILED_ATTEMPTS {
            crate::record_failed_attempt(&state);
        }
        assert!(crate::lockout_remaining(&state).is_some());
        // 清零后解除
        let dir = vault_dir_inner(&state.vault_path.lock().unwrap());
        state.lockout.lock().unwrap().record_success(&dir);
        assert!(crate::lockout_remaining(&state).is_none());
    }

    #[test]
    fn settings_missing_pet_fields_use_defaults() {
        let json = r#"{"theme":"dark","auto_lock_minutes":5,"clipboard_clear_seconds":30}"#;
        let s: Settings = serde_json::from_str(json).unwrap();
        assert_eq!(s.pet_level, 1);
        assert_eq!(s.pet_xp, 0);
        assert_eq!(s.pet_total_xp, 0);
    }

    // ---- iOS 生命周期锁定判定（iOS-3 2026-08-29；纯函数桌面可测，与桌面空闲
    // 锁定 `now - last >= minutes*60` 阈值语义逐字对齐）----

    #[test]
    fn lifecycle_lock_fires_after_timeout() {
        // 切后台 5 分钟（auto_lock_minutes=5）：恰满阈值即锁（>=，同桌面空闲路径）
        assert!(lifecycle_lock_due(1_000, 1_000 + 5 * 60, 5));
        // 超过阈值
        assert!(lifecycle_lock_due(1_000, 1_000 + 5 * 60 + 1, 5));
        // 未满阈值不锁（回前台原样继续）
        assert!(!lifecycle_lock_due(1_000, 1_000 + 5 * 60 - 1, 5));
        assert!(!lifecycle_lock_due(1_000, 1_000, 5));
    }

    #[test]
    fn lifecycle_lock_respects_never_backgrounded_and_disabled() {
        // 从未切后台（0 哨兵）不锁
        assert!(!lifecycle_lock_due(0, 100_000, 5));
        // auto_lock_minutes = 0（不自动锁定）不锁，无论后台多久
        assert!(!lifecycle_lock_due(1_000, 1_000 + 86_400, 0));
    }
}

#[cfg(test)]
mod totp_tests {
    #[test]
    fn rfc6238_vectors_sha1() {
        // RFC 6238 附录 B：secret = "12345678901234567890"（ASCII），base32 = GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ
        // 前 4 行（T 为秒，counter = T/30；8 位向量取后 6 位）：
        //   59 → 94287082 → 287082；1111111109 → 07081804 → 081804
        //   1111111111 → 14050471 → 050471；1234567890 → 89005924 → 005924
        // 第 5 行（69279037）为 RFC 附录 B 已知笔误（counter 表述不一致），业界库不采用。
        let s = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
        assert_eq!(crate::totp_code_at(s, None, None, 59 / 30).unwrap(), "287082"); // T=59 → counter=1
        assert_eq!(crate::totp_code_at(s, None, None, 1_111_111_109 / 30).unwrap(), "081804");
        assert_eq!(crate::totp_code_at(s, None, None, 1_111_111_111 / 30).unwrap(), "050471");
        assert_eq!(crate::totp_code_at(s, None, None, 1_234_567_890 / 30).unwrap(), "005924");
    }

    /// 测试辅助：ASCII → base32（RFC 6238 附录 B 的 ASCII 密钥转 base32）
    fn b32(s: &str) -> String {
        const ALPHA: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
        let mut bits = 0u32;
        let mut nbits = 0u32;
        let mut out = String::new();
        for b in s.bytes() {
            bits = (bits << 8) | b as u32;
            nbits += 8;
            while nbits >= 5 {
                nbits -= 5;
                out.push(ALPHA[((bits >> nbits) & 31) as usize] as char);
            }
        }
        if nbits > 0 {
            out.push(ALPHA[((bits << (5 - nbits)) & 31) as usize] as char);
        }
        out
    }

    #[test]
    fn rfc6238_vectors_sha256_sha512() {
        // RFC 6238 附录 B：SHA256（32 字节）/ SHA512（64 字节）密钥的 8 位向量
        let s256 = b32("12345678901234567890123456789012");
        assert_eq!(crate::totp_code_at(&s256, Some("SHA256"), Some(8), 1).unwrap(), "46119246");
        assert_eq!(crate::totp_code_at(&s256, Some("SHA256"), Some(8), 1_111_111_109 / 30).unwrap(), "68084774");
        let s512 = b32("1234567890123456789012345678901234567890123456789012345678901234");
        assert_eq!(crate::totp_code_at(&s512, Some("SHA512"), Some(8), 1).unwrap(), "90693936");
        assert_eq!(crate::totp_code_at(&s512, Some("SHA512"), Some(8), 1_111_111_111 / 30).unwrap(), "99943326");
    }

    #[test]
    fn totp_digits_supported() {
        // 8 位码（部分站点用）：SHA1 + digits=8，RFC 6238 附录 B SHA1 8 位向量
        let s = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
        assert_eq!(crate::totp_code_at(s, None, Some(8), 59 / 30).unwrap(), "94287082");
    }

    #[test]
    fn short_80bit_secret_accepted() {
        // 真实世界常见 80 bits（16 字符）密钥，Google Authenticator 兼容，旧 totp_rs 会误拒
        assert!(crate::totp_code_value("JBSWY3DPEHPK3PXP", None, None, None).is_ok());
        // 带空格/小写自动规范化
        assert!(crate::totp_code_value(" jbsw y3dpehpk3pxp ", None, None, None).is_ok());
    }

    #[test]
    fn invalid_secret_rejected() {
        assert!(crate::totp_code_value("!!!notbase32!!!", None, None, None).is_err());
        assert!(crate::totp_code_value("1ABCDEFG", None, None, None).is_err()); // 1/0 不在 base32 字母表
        assert!(crate::totp_code_value("", None, None, None).is_err());
    }
}

#[cfg(all(unix, test))]
#[path = "tests/nm_test.rs"]
mod nm_test;

#[cfg(all(windows, test))]
#[path = "tests/nm_windows_test.rs"]
mod nm_windows_test;
