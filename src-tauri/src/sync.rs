//! NAS WebDAV 同步：相位机 + 判定表 + 侧车状态（纯逻辑，网络在 webdav.rs，执行在 run_sync）。
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager};

use crate::webdav;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SyncPhase { #[default] Normal, FirstSyncPending, PausedKeyMismatch }

/// 存在 Vault 内部，随 AES-GCM 加密；锁定随 Vault 一起 zeroize（vault.rs 的 Zeroize impl 会调用它）
#[derive(Clone, Serialize, Deserialize)]
pub struct SyncConfig {
    pub url: String,
    pub username: String,
    pub password: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cert_pem: Option<String>,
}

// 手写脱敏 Debug（照 SyncOutcome 先例；验证 concern①）：derive(Debug) 会把 WebDAV
// 密码/用户名/证书 PEM 整段展开，任何 {:?}/unwrap panic/日志都可能泄密。只输出：
// url 的 host、username 长度（用户名也算半敏感）、password 恒 "<redacted>"、cert_pem 只出有无。
impl std::fmt::Debug for SyncConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyncConfig")
            .field("url_host", &debug_host_of(&self.url))
            .field("username_len", &self.username.chars().count())
            .field("password", &"<redacted>")
            .field("has_cert_pem", &self.cert_pem.is_some())
            .finish()
    }
}

/// Debug 脱敏用：取 URL 的 host（含端口）；userinfo（user:pass@，密码可含 @ 故取最后一个）
/// 一并剥掉，无 scheme 时按 authority 处理，解析不出 host 回退为原文长度——绝不回显路径/凭据
fn debug_host_of(url: &str) -> String {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let authority = rest.split(|c| c == '/' || c == '?' || c == '#').next().unwrap_or("");
    let host = authority.rsplit_once('@').map(|(_, h)| h).unwrap_or(authority);
    if host.is_empty() {
        format!("<len:{}>", url.chars().count())
    } else {
        host.to_string()
    }
}
impl zeroize::Zeroize for SyncConfig {
    fn zeroize(&mut self) {
        // 注意：impl 块内方法解析已可见 zeroize::Zeroize，无需 use 导入
        self.url.zeroize(); self.username.zeroize(); self.password.zeroize();
        if let Some(p) = self.cert_pem.as_mut() { p.zeroize(); }
        self.cert_pem = None;
    }
}

/// 侧车 sync-state.json，不含秘密；local_sha/remote_sha 空串 = 尚无基线
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SyncState {
    pub phase: SyncPhase,
    pub local_sha: String,
    pub remote_sha: String,
    pub last_sync_at: i64,
    pub last_error: Option<String>,
    pub conflict_flag: bool,
    pub pinned_cert_sha256: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncPlan { Push, Pull, Noop, Conflict }

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new(); h.update(bytes);
    hex::encode(h.finalize())
}

/// 判定表（spec §plan）。远程 404（None）恒视为「未变」：NAS 侧被删由重推自愈，绝不 Pull 404。
pub fn plan(local_sha: &str, remote_sha: Option<&str>, state: &SyncState) -> SyncPlan {
    let local_changed = local_sha != state.local_sha;
    let remote_changed = match remote_sha {
        Some(r) => r != state.remote_sha,
        None => false, // 404/空
    };
    match (remote_changed, local_changed) {
        (false, true) => SyncPlan::Push,
        (true, false) => SyncPlan::Pull,
        (false, false) => SyncPlan::Noop,
        (true, true) => SyncPlan::Conflict,
    }
}

pub fn conflict_backup_name(now_secs: i64) -> String { format!("conflict-{now_secs}.enc") }
pub fn sync_state_path(vault_path: &Path) -> PathBuf {
    vault_path.parent().unwrap_or(Path::new(".")).join("sync-state.json")
}

// ── run_sync 引擎（相位闸门 → plan 判定 → 动作）────────────────────

/// 一次 run_sync 的结果。action ∈ "push" | "pull" | "noop" | "conflict"。
#[derive(Clone)]
pub struct SyncOutcome {
    pub action: &'static str,
    pub pulled: bool,
    /// Pull 成功时的解密后 JSON（调用方据此替换内存 Vault 并 emit vault-changed）
    pub new_vault_json: Option<Vec<u8>>,
    /// Conflict / AdoptRemote 时本地旧密文的备份文件名（位于 vault 同目录）
    pub conflict_backup: Option<String>,
}

// 手写脱敏 Debug：new_vault_json 是全库明文，任何 {:?}/unwrap panic 都只暴露
// action/pulled/字节数/备份名，绝不含明文内容（防 Task 4 日志泄密）
impl std::fmt::Debug for SyncOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyncOutcome")
            .field("action", &self.action)
            .field("pulled", &self.pulled)
            .field("new_vault_json_bytes", &self.new_vault_json.as_ref().map(Vec::len))
            .field("conflict_backup", &self.conflict_backup)
            .finish()
    }
}

/// 首次同步待确认（FirstSyncPending）时用户的选择
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirstChoice { AdoptRemote, UseLocal }

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn none_outcome() -> SyncOutcome {
    SyncOutcome { action: "", pulled: false, new_vault_json: None, conflict_backup: None }
}

/// 读侧车 sync-state.json；缺失/损坏一律回落默认态（Normal、无基线）
pub fn load_state(vault_path: &Path) -> SyncState {
    let p = sync_state_path(vault_path);
    std::fs::read(&p).ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// 写侧车 sync-state.json（原子写 + 0600）；仅含哈希与相位，无秘密
pub fn save_state(vault_path: &Path, s: &SyncState) {
    let p = sync_state_path(vault_path);
    if let Ok(json) = serde_json::to_vec_pretty(s) {
        let _ = crate::secfs::write_atomic(&p, &json);
    }
}

fn mark_err(vault_path: &Path, st: &mut SyncState, msg: &str) {
    st.last_error = Some(msg.to_string());
    save_state(vault_path, st);
}

fn new_client(config: &SyncConfig, vault_path: &Path, st: &mut SyncState) -> Result<webdav::WebDavClient, String> {
    webdav::WebDavClient::new(&config.url, &config.username, &config.password, config.cert_pem.as_deref())
        .inspect_err(|e| mark_err(vault_path, st, e))
}

/// 推送本地密文并落双侧基线（run_sync 的 Push 分支与 resolve_first(UseLocal) 共用）
async fn push_local(client: &webdav::WebDavClient, local_bytes: &[u8], vault_path: &Path,
                    st: &mut SyncState) -> Result<(), String> {
    client.ensure_parent().await
        .map_err(|e| { mark_err(vault_path, st, &e.to_string()); e.to_string() })?;
    client.put(local_bytes).await
        .map_err(|e| { mark_err(vault_path, st, &e.to_string()); e.to_string() })?;
    let sha = sha256_hex(local_bytes);
    st.local_sha = sha.clone();
    st.remote_sha = sha;
    st.last_sync_at = now_secs();
    st.last_error = None;
    save_state(vault_path, st);
    Ok(())
}

/// 冲突/采用远程前把本地密文备份到 vault 同目录（0600 原子写），返回备份文件名
fn backup_local(local_bytes: &[u8], vault_path: &Path) -> Result<String, String> {
    let backup = conflict_backup_name(now_secs());
    let backup_path = vault_path.parent().unwrap_or(Path::new(".")).join(&backup);
    crate::secfs::write_atomic(&backup_path, local_bytes)
        .map_err(|e| format!("冲突备份写入失败：{e}"))?;
    Ok(backup)
}

pub async fn run_sync(config: &SyncConfig, master: &str, vault_path: &Path) -> Result<SyncOutcome, String> {
    // 兜底规范化:历史侧车/旧配置里可能存着裸主机地址(PUT 根集合会被 405 拒绝),
    // 引擎入口统一补全文件路径;幂等,对已规范化的 URL 无操作
    let url = crate::webdav::normalize_file_url(&config.url)?;
    let config = SyncConfig { url, ..config.clone() };
    let mut st = load_state(vault_path);
    // ── 相位闸门：非 Normal 直接 Err，不产生任何网络写 ──
    match st.phase {
        SyncPhase::PausedKeyMismatch => {
            return Err("同步已暂停：远程密钥不匹配，请在设置中重新验证".into())
        }
        SyncPhase::FirstSyncPending => {
            return Err("首次同步待确认：请在设置中选择采用远程或用本机覆盖".into())
        }
        SyncPhase::Normal => {}
    }
    let local_bytes = std::fs::read(vault_path).map_err(|e| format!("读取本地保险库失败：{e}"))?;
    let local_sha = sha256_hex(&local_bytes);
    let client = new_client(&config, vault_path, &mut st)?;
    let remote = match client.get().await {
        Ok(r) => r,
        Err(e) => { mark_err(vault_path, &mut st, &e.to_string()); return Err(e.to_string()); }
    };
    let remote_sha = remote.as_ref().map(|b| sha256_hex(b));
    let p = plan(&local_sha, remote_sha.as_deref(), &st);
    // I3 引擎层兜底：命令层探测（sync_test/sync_set_config）可能因网络失败缺席，引擎对
    // 「远端有数据 + 无任何基线（两 sha 均空）」若照判定表走 Pull/Conflict 会自动采远端，
    // 绕过用户确认裁决。此处拦下置 FirstSyncPending 待用户选择；不写 vault、不备份、不推。
    // Push（远端 404 真首次）不受影响。
    if st.local_sha.is_empty() && st.remote_sha.is_empty()
        && matches!(p, SyncPlan::Pull | SyncPlan::Conflict)
    {
        st.phase = SyncPhase::FirstSyncPending;
        save_state(vault_path, &st);
        return Err("NAS 上已有同步数据，请在设置中确认首次同步方式".into());
    }
    match p {
        SyncPlan::Noop => {
            st.last_sync_at = now_secs();
            st.last_error = None;
            save_state(vault_path, &st);
            Ok(SyncOutcome { action: "noop", ..none_outcome() })
        }
        SyncPlan::Push => {
            push_local(&client, &local_bytes, vault_path, &mut st).await?;
            Ok(SyncOutcome { action: "push", ..none_outcome() })
        }
        SyncPlan::Pull => {
            // Pull 判定蕴含远程数据存在（404 恒判未变，见 plan）
            let bytes = remote.expect("Pull 判定蕴含远程数据存在");
            do_pull(bytes, master, vault_path, &local_sha, &mut st).await
        }
        SyncPlan::Conflict => {
            // 先备份本地，再采用远程；成功后置冲突旗标并引导用户
            let backup = backup_local(&local_bytes, vault_path)?;
            let bytes = remote.expect("Conflict 判定蕴含远程数据存在");
            let r = do_pull(bytes, master, vault_path, &local_sha, &mut st).await;
            if r.is_ok() {
                st.conflict_flag = true;
                // do_pull 的在途保存守卫若又备份了一份（罕见双备份），两份名一并告知
                let names = match r.as_ref().ok().and_then(|o| o.conflict_backup.as_deref()) {
                    Some(inner) => format!("{backup} 与 {inner}"),
                    None => backup.clone(),
                };
                st.last_error = Some(format!("同步冲突：本机版本已备份为 {names}，已采用远程版本"));
                save_state(vault_path, &st);
            }
            r.map(|mut o| { o.action = "conflict"; o.conflict_backup = Some(backup); o })
        }
    }
}

/// 拉取远端密文：解密守卫 → 在途保存守卫（I1）→ 原样落盘（不重加密）→ 落双侧基线并
/// 恢复正常相位。成功恢复 Normal 对所有调用点（Pull/Conflict/首同步采用远程/revalidate）
/// 语义一致。
/// `snapshot_local_sha` 为调用方入口读到的本地文件 sha：GET 网络窗口内用户保存（persist
/// 不经 sync_op）会让现本地偏离快照，此处写盘前复核——先备份现本地（用户保存的数据）为
/// conflict-<ts>.enc 并置冲突旗标，再采用远程；一致则照旧（action="pull"、无备份）。
async fn do_pull(remote_bytes: Vec<u8>, master: &str, vault_path: &Path,
                 snapshot_local_sha: &str, st: &mut SyncState) -> Result<SyncOutcome, String> {
    // 解密守卫：解不开的远程数据绝不覆盖本地，并升级为停推（相位机）
    let plain = match crate::crypto::decrypt_vault(&remote_bytes, master) {
        Ok(p) => p,
        Err(_) => {
            st.phase = SyncPhase::PausedKeyMismatch;
            st.last_error = Some("远程数据无法用当前主密码解密，已保留本地并暂停同步".into());
            save_state(vault_path, st);
            return Err("远程数据无法用当前主密码解密，已保留本地并暂停同步".into());
        }
    };
    // I1 在途保存守卫：快照后本地已被用户保存改写 → 先备份现本地再采用远程。
    // 本地读不到（异常消失）无从比对，照旧落盘（write_atomic 会重建）
    let preempted_backup = match std::fs::read(vault_path) {
        Ok(cur) if sha256_hex(&cur) != snapshot_local_sha => Some(backup_local(&cur, vault_path)?),
        _ => None,
    };
    // 直接落远程密文字节（不重加密）→ 本地 sha 与 remote_sha 天然一致
    crate::secfs::write_atomic(vault_path, &remote_bytes)
        .map_err(|e| format!("写入本地保险库失败：{e}"))?;
    let sha = sha256_hex(&remote_bytes);
    st.phase = SyncPhase::Normal;
    st.local_sha = sha.clone();
    st.remote_sha = sha;
    st.last_sync_at = now_secs();
    st.last_error = None;
    if let Some(b) = &preempted_backup {
        st.conflict_flag = true;
        st.last_error = Some(format!(
            "同步冲突：本机在同步期间的修改已备份为 {b}，已采用远程版本"
        ));
    }
    save_state(vault_path, st);
    let preempted = preempted_backup.is_some();
    Ok(SyncOutcome {
        action: if preempted { "conflict" } else { "pull" },
        pulled: true,
        new_vault_json: Some(plain),
        conflict_backup: preempted_backup,
    })
}

/// 首次同步待确认的两路解除：采用远程（先备份本地）或用本机覆盖（推送本地）。
pub async fn resolve_first(config: &SyncConfig, master: &str, vault_path: &Path,
                           choice: FirstChoice) -> Result<SyncOutcome, String> {
    let mut st = load_state(vault_path);
    if st.phase != SyncPhase::FirstSyncPending {
        return Err("当前不处于首次同步确认状态".into());
    }
    let local_bytes = std::fs::read(vault_path).map_err(|e| format!("读取本地保险库失败：{e}"))?;
    // I1 快照：GET 网络窗口内用户保存须由 do_pull 写盘前守卫发现
    let snapshot_local_sha = sha256_hex(&local_bytes);
    let client = new_client(config, vault_path, &mut st)?;
    match choice {
        FirstChoice::UseLocal => {
            push_local(&client, &local_bytes, vault_path, &mut st).await?;
            st.phase = SyncPhase::Normal;
            save_state(vault_path, &st);
            Ok(SyncOutcome { action: "push", ..none_outcome() })
        }
        FirstChoice::AdoptRemote => {
            let backup = backup_local(&local_bytes, vault_path)?;
            match client.get().await {
                Ok(Some(bytes)) => {
                    do_pull(bytes, master, vault_path, &snapshot_local_sha, &mut st)
                        .await
                        .map(|o| SyncOutcome { conflict_backup: Some(backup), ..o })
                }
                Ok(None) => {
                    // 远端已无文件可采纳：保留本地推上去完成首同步
                    push_local(&client, &local_bytes, vault_path, &mut st).await?;
                    st.phase = SyncPhase::Normal;
                    save_state(vault_path, &st);
                    Ok(SyncOutcome { action: "push", ..none_outcome() })
                }
                Err(e) => { mark_err(vault_path, &mut st, &e.to_string()); Err(e.to_string()) }
            }
        }
    }
}

/// 解密暂停（PausedKeyMismatch）后的重验证：用户确认主密码/修复凭据后在设置中手动触发，
/// 绕过相位闸门重试拉取；解密成功即恢复正常相位。
pub async fn revalidate(config: &SyncConfig, master: &str, vault_path: &Path) -> Result<SyncOutcome, String> {
    let mut st = load_state(vault_path);
    if st.phase != SyncPhase::PausedKeyMismatch {
        return Err("当前未处于密钥不匹配暂停状态".into());
    }
    // I1 快照：revalidate 自身不先备份本地，GET 窗口内的用户保存全靠 do_pull 写盘前守卫
    let snapshot_local_sha = std::fs::read(vault_path)
        .map(|b| sha256_hex(&b))
        .unwrap_or_default();
    let client = new_client(config, vault_path, &mut st)?;
    match client.get().await {
        Ok(Some(bytes)) => do_pull(bytes, master, vault_path, &snapshot_local_sha, &mut st).await,
        Ok(None) => {
            // 远端已无文件：无密钥冲突对象，恢复 Normal（本地保留，改动后自会重推）
            st.phase = SyncPhase::Normal;
            st.remote_sha = String::new();
            st.last_sync_at = now_secs();
            st.last_error = None;
            save_state(vault_path, &st);
            Ok(SyncOutcome { action: "noop", ..none_outcome() })
        }
        Err(e) => { mark_err(vault_path, &mut st, &e.to_string()); Err(e.to_string()) }
    }
}

// ── Task 4 挂接助手：AppState 集成（命令层与后台任务共用的唯一引擎通道）──────

/// 去抖推送的静默窗口：persist 后等待 2s，窗口内的连续保存合并为一次推送
const DEBOUNCE: std::time::Duration = std::time::Duration::from_secs(2);

/// 代际不符时的统一失败语义：对命令表现为「保险库已锁定」，对后台任务被静默忽略
const GEN_ABORT: &str = "保险库已锁定";

/// 三引擎入口的统一调度标签（run_sync / resolve_first / revalidate）
#[derive(Debug, Clone, Copy)]
pub enum SyncOp {
    Run,
    ResolveFirst(FirstChoice),
    Revalidate,
}

fn gen_matches(app: &AppHandle, gen: i64) -> bool {
    app.state::<crate::AppState>().sync_gen.load(Ordering::SeqCst) == gen
}

/// 三引擎入口的统一分发（run_serialized 与 flush_on_exit 共用）
async fn dispatch(
    op: SyncOp,
    config: &SyncConfig,
    master: &crate::memlock::MlockedString,
    vault_path: &Path,
) -> Result<SyncOutcome, String> {
    match op {
        SyncOp::Run => run_sync(config, master, vault_path).await,
        SyncOp::ResolveFirst(c) => resolve_first(config, master, vault_path, c).await,
        SyncOp::Revalidate => revalidate(config, master, vault_path).await,
    }
}

/// 所有引擎调用的唯一通道：持 AppState.sync_op 操作锁串行执行。引擎对侧车
/// sync-state.json 的读改写不具跨调用原子性，必须串行；且是专用锁而非复用 vault 锁——
/// 引擎含网络等待（Reqwest 10s 封顶），持 vault 锁会冻住全部 UI 命令。
/// 代际校验两次：执行前一次、锁等待结束再锁后一次（去抖推送与解锁拉取同时到期时，
/// 后到者持锁等待，唤醒后代际已变即在此放弃；相位层面由引擎闸门兜底）。
pub(crate) async fn run_serialized(
    app: &AppHandle,
    gen: i64,
    op: SyncOp,
    config: SyncConfig,
    master: crate::memlock::MlockedString,
    vault_path: PathBuf,
) -> Result<SyncOutcome, String> {
    let mut config = config;
    let result = if !gen_matches(app, gen) {
        Err(GEN_ABORT.into())
    } else {
        let state = app.state::<crate::AppState>();
        let _op = state.sync_op.lock().await;
        if !gen_matches(app, gen) {
            Err(GEN_ABORT.into())
        } else {
            dispatch(op, &config, &master, &vault_path).await
        }
    };
    // 引擎用毕即擦配置克隆：WebDAV 密码不在本副本滞留堆上（原件仍在已解锁 Vault 内，锁定统一擦除）
    zeroize::Zeroize::zeroize(&mut config);
    result
}

/// 用解密 JSON 替换共享内存 Vault（V06 擦除纪律）：
/// - 替换成功：旧明文库先 take 出 Arc 锁逐位擦除再放新库，绝不让整库明文原样 drop
/// - 非 UTF-8/解析失败：保留旧库不动
/// 两种路径下明文 JSON 均消费即擦（逐位清零并清空）。
/// 返回是否替换成功（供测试断言擦除行为）。
pub(crate) fn replace_memory_vault(
    shared: &Arc<Mutex<Option<crate::vault::Vault>>>,
    json: &mut Option<Vec<u8>>,
) -> bool {
    let parsed = json
        .as_deref()
        .and_then(|b| std::str::from_utf8(b).ok())
        .and_then(|t| crate::vault::Vault::from_json(t).ok());
    let replaced = parsed.is_some();
    if let Some(v) = parsed {
        // V06：被替换的旧明文库 take 出锁逐位擦除，绝不让整库明文原样 drop
        if let Some(mut old) = shared.lock().unwrap().take() {
            zeroize::Zeroize::zeroize(&mut old);
        }
        *shared.lock().unwrap() = Some(v);
    }
    // 消费即擦：整库明文 JSON 逐位清零并置 None，不留堆上副本
    zeroize::Zeroize::zeroize(json);
    replaced
}

/// 引擎结果落回应用态：Pull 成功 → 用解密 JSON 替换内存 Vault 并广播 vault-changed
/// （前端据此刷新列表，backup/nm 同名事件先例）。任何事件只携带空 payload，
/// 绝不携带明文/凭据；Err 的呈现由调用方决定（命令透传、后台静默）。
pub(crate) fn apply_outcome(app: &AppHandle, out: &mut SyncOutcome) {
    replace_memory_vault(&app.state::<crate::AppState>().vault, &mut out.new_vault_json);
    if out.pulled {
        let _ = app.emit("vault-changed", ());
    }
}

/// C1 回灌守卫的纯判定（后台两路 + 命令三入口共用）：引擎网络窗口内锁定（do_lock 对
/// sync_gen +1）时，拉回的整库明文绝不能装回内存 Vault 并广播——锁屏态下扩展 socket
/// 会把刚回灌的库当已解锁内容重新可读（V06 击穿）。代际不符且携带回灌数据（pulled）时
/// 把明文 JSON 消费即擦并拒绝；push/noop 无回灌面，不触内存库与事件，放行。
/// 返回 true = 允许 apply/emit。
pub(crate) fn admit_background_pull(captured: i64, current: i64, out: &mut SyncOutcome) -> bool {
    if out.pulled && captured != current {
        zeroize::Zeroize::zeroize(&mut out.new_vault_json);
        return false;
    }
    true
}

/// C1 全路径守卫入口：run_serialized 返回后、apply_outcome 前调用，内部重读当前代际
/// 后套用 admit_background_pull（后台去抖推送/解锁拉取与命令 sync_now/sync_resolve_first/
/// sync_revalidate 的唯一复检点，遗漏任一入口即 V06 击穿）。
pub(crate) fn admit_outcome_for_gen(app: &AppHandle, gen: i64, out: &mut SyncOutcome) -> bool {
    let current = app.state::<crate::AppState>().sync_gen.load(Ordering::SeqCst);
    admit_background_pull(gen, current, out)
}

/// persist 写盘成功后的 ~2s 去抖推送：spawn 前克隆 master 并立即释放原锁，
/// 后台线程睡 2s → 校验代际/解锁/已配置 → 经操作锁跑引擎；pulled 时刷新前端。
/// 错误仅由引擎写入侧车 last_error（设置页可见），后台路径不弹窗、不打日志。
pub fn spawn_debounced_push(state: &tauri::State<'_, crate::AppState>) {
    let gen = state.sync_gen.load(Ordering::SeqCst);
    let vault_path = state.vault_path.lock().unwrap().clone();
    // 凭据不跨线程滞留共享锁内：克隆（MlockedString::clone 为独立 mlock 副本）后立即释放
    let Some(master) = state.master.lock().unwrap().clone() else { return };
    // persist 只有 State 参数，AppHandle 由 setup 注入 AppState（测试构造为 None → 不派发）
    let Some(app) = state.app_handle.clone() else { return };
    std::thread::spawn(move || {
        std::thread::sleep(DEBOUNCE);
        if !gen_matches(&app, gen) {
            return; // 睡眠期间已锁定/重锁 → 静默放弃
        }
        let cfg = {
            let s = app.state::<crate::AppState>();
            let guard = s.vault.lock().unwrap();
            match guard.as_ref().and_then(|v| v.sync.clone()) {
                Some(c) => c,
                None => return, // 已锁定或未配置同步
            }
        };
        let mut r = tauri::async_runtime::block_on(run_serialized(
            &app, gen, SyncOp::Run, cfg, master, vault_path,
        ));
        if let Ok(out) = &mut r {
            // C1：引擎网络窗口内可能已锁定，回灌前最后一次复检代际
            if admit_outcome_for_gen(&app, gen, out) {
                apply_outcome(&app, out);
            }
        }
    });
}

/// 解锁成功后的后台拉取（unlock 命令与 hello_unlock_state 共用）：捕获当前代际，
/// 执行前与锁后各校验一次；pulled → 替换内存 Vault 并 emit vault-changed 刷新前端；
/// 任何 Err 仅存在于侧车 last_error，不弹窗不打扰。
pub fn spawn_unlock_pull(app: &tauri::AppHandle) {
    let app = app.clone();
    let gen = app.state::<crate::AppState>().sync_gen.load(Ordering::SeqCst);
    let _ = tauri::async_runtime::spawn(async move {
        let cfg = {
            let s = app.state::<crate::AppState>();
            if !gen_matches(&app, gen) {
                return;
            }
            let guard = s.vault.lock().unwrap();
            match guard.as_ref().and_then(|v| v.sync.clone()) {
                Some(c) => c,
                None => return,
            }
        };
        let Some(master) = app.state::<crate::AppState>().master.lock().unwrap().clone() else {
            return;
        };
        let vault_path = app.state::<crate::AppState>().vault_path.lock().unwrap().clone();
        let mut r = run_serialized(&app, gen, SyncOp::Run, cfg, master, vault_path).await;
        if let Ok(out) = &mut r {
            // C1：引擎网络窗口内可能已锁定，回灌前最后一次复检代际
            if admit_outcome_for_gen(&app, gen, out) {
                apply_outcome(&app, out);
            }
        }
    });
}

/// 进程退出前的尽力 flush：不 sleep、不排队、忽略一切错误；锁定/未配置直接返回。
/// try_lock 语义（放弃已就位，绝不等待）：操作锁被在途任务持有时说明已有一场同步正在
/// 读同一份本地密文、写同一份侧车并上传，无需也不应排队第二个引擎（最坏 ~3×10s 拖住
/// 退出）——try_lock 失败即静默放弃；拿到锁后再复检代际，期间已锁定同样放弃。
/// 退出路径不回灌内存、不广播事件（进程即止）；Pull 带回的整库明文 JSON 仍消费即擦。
pub fn flush_on_exit(app: &AppHandle) {
    let s = app.state::<crate::AppState>();
    let gen = s.sync_gen.load(Ordering::SeqCst);
    let cfg_opt = {
        let guard = s.vault.lock().unwrap();
        guard.as_ref().and_then(|v| v.sync.clone())
    };
    let Some(cfg) = cfg_opt else { return };
    let Some(master) = s.master.lock().unwrap().clone() else { return };
    let vault_path = s.vault_path.lock().unwrap().clone();
    let mut config = cfg;
    if let Ok(_op) = s.sync_op.try_lock() {
        // try_lock 成功已排除在途占用；此处只复检期间是否发生锁定，已锁定即放弃
        if gen_matches(app, gen) {
            let mut r = tauri::async_runtime::block_on(dispatch(
                SyncOp::Run,
                &config,
                &master,
                &vault_path,
            ));
            // 退出路径虽不回灌内存/广播事件，但 Pull 带回的整库明文 JSON 仍须照
            // replace_memory_vault 的擦除纪律消费即擦，绝不允许随结果原样 drop
            if let Ok(out) = &mut r {
                zeroize::Zeroize::zeroize(&mut out.new_vault_json);
            }
        }
    }
    // 配置克隆用毕即擦（含跳过路径）
    zeroize::Zeroize::zeroize(&mut config);
}

#[cfg(test)]
mod tests {
use super::*;

#[test]
fn plan_push_when_only_local_changed() {
    let st = SyncState { local_sha: "aaa".into(), remote_sha: "bbb".into(), ..Default::default() };
    assert!(matches!(plan("ccc", Some("bbb"), &st), SyncPlan::Push));
}
#[test]
fn plan_pull_when_only_remote_changed() {
    let st = SyncState { local_sha: "aaa".into(), remote_sha: "bbb".into(), ..Default::default() };
    assert!(matches!(plan("aaa", Some("ddd"), &st), SyncPlan::Pull));
}
#[test]
fn plan_noop_when_neither_changed() {
    let st = SyncState { local_sha: "aaa".into(), remote_sha: "bbb".into(), ..Default::default() };
    assert!(matches!(plan("aaa", Some("bbb"), &st), SyncPlan::Noop));
}
#[test]
fn plan_conflict_when_both_changed() {
    let st = SyncState { local_sha: "aaa".into(), remote_sha: "bbb".into(), ..Default::default() };
    assert!(matches!(plan("ccc", Some("ddd"), &st), SyncPlan::Conflict));
}
#[test]
fn plan_treats_missing_remote_as_unchanged_never_pulls_404() {
    let st = SyncState { local_sha: "aaa".into(), remote_sha: "bbb".into(), ..Default::default() };
    // NAS 侧文件被删 → 视为远程未变 → 本地变则重推（自愈），绝不 Pull 404
    assert!(matches!(plan("ccc", None, &st), SyncPlan::Push));
    assert!(matches!(plan("aaa", None, &st), SyncPlan::Noop));
}
#[test]
fn plan_first_run_no_baseline_local_wins_to_push() {
    let st = SyncState::default(); // 基线为空串
    assert!(matches!(plan("ccc", None, &st), SyncPlan::Push));
}
#[test]
fn sync_state_serializes_roundtrip_with_phase() {
    let st = SyncState { phase: SyncPhase::PausedKeyMismatch, local_sha: "a".into(),
        remote_sha: "b".into(), last_sync_at: 42, last_error: Some("e".into()),
        conflict_flag: true, pinned_cert_sha256: Some("f".into()) };
    let json = serde_json::to_string(&st).unwrap();
    let back: SyncState = serde_json::from_str(&json).unwrap();
    assert_eq!(back.phase, SyncPhase::PausedKeyMismatch);
    assert!(back.conflict_flag);
    // 旧侧车文件（无 phase 字段）反序列化得 Normal
    let legacy: SyncState = serde_json::from_str(r#"{"local_sha":"","remote_sha":"","last_sync_at":0}"#).unwrap();
    assert_eq!(legacy.phase, SyncPhase::Normal);
}
#[test]
fn conflict_backup_name_format() {
    assert_eq!(conflict_backup_name(1_700_000_000), "conflict-1700000000.enc");
}
#[test]
fn sync_state_path_sits_beside_vault() {
    assert_eq!(sync_state_path(Path::new("/data/vault.enc")), PathBuf::from("/data/sync-state.json"));
}
#[test]
fn sync_outcome_debug_is_redacted_never_shows_plaintext() {
    let o = SyncOutcome { action: "pull", pulled: true,
        new_vault_json: Some(b"SECRET-PLAINTEXT-JSON".to_vec()),
        conflict_backup: Some("conflict-1.enc".into()) };
    let d = format!("{o:?}");
    assert!(d.contains("new_vault_json_bytes: Some(21)"), "{d}");
    assert!(!d.contains("SECRET"), "Debug 不得泄露明文：{d}");
    // 备份名非秘密，保留便于排障
    assert!(d.contains("conflict-1.enc"));
}
#[test]
fn sync_config_debug_is_redacted_never_shows_credentials() {
    // 审查 concern①：SyncConfig 曾 derive(Debug)，会整段展开 WebDAV 密码/用户名/证书 PEM
    let cfg = SyncConfig {
        url: "https://alice:S3cret%40x@nas.local:5006/d/vault.enc".into(),
        username: "alice".into(),
        password: "WebDav-明文密码".into(),
        cert_pem: Some("-----BEGIN CERTIFICATE-----".into()),
    };
    let d = format!("{cfg:?}");
    // 可见项：仅 host（便于排障）、用户名长度、占位符、证书有无
    assert!(d.contains("nas.local:5006"), "host 可见：{d}");
    assert!(d.contains("username_len: 5"), "{d}");
    assert!(d.contains(r#""<redacted>""#), "{d}");
    assert!(d.contains("has_cert_pem: true"), "{d}");
    // 明文凭据绝不出现：密码、用户名、URL 内嵌 userinfo（含 @ 转义密码）、路径、证书 PEM
    assert!(!d.contains("alice"), "{d}");
    assert!(!d.contains("WebDav-明文"), "{d}");
    assert!(!d.contains("S3cret"), "{d}");
    assert!(!d.contains("/d/vault.enc"), "{d}");
    assert!(!d.contains("BEGIN CERTIFICATE"), "{d}");
    // 无证书时 has_cert_pem:false；解析不出 host 的退化输入只出长度
    let no_cert = SyncConfig { cert_pem: None, ..cfg };
    assert!(format!("{no_cert:?}").contains("has_cert_pem: false"));
    assert_eq!(debug_host_of("https://"), "<len:8>");
    assert_eq!(debug_host_of("http://h/a/f"), "h");
}
#[test]
fn sha256_hex_known_vector() {
    assert_eq!(sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
}
#[test]
fn apply_pull_replaces_vault_and_zeroizes_old_and_json() {
    // V06 擦除纪律（审查 I2）：Pull 回灌时旧明文库 take 出锁逐位擦除、
    // 明文 JSON 消费即清零，绝不原样 drop 滞留堆上
    let shared: Arc<Mutex<Option<crate::vault::Vault>>> = Arc::new(Mutex::new(
        Some(crate::vault::Vault::from_json(&vault_json("old-entry")).unwrap()),
    ));
    let mut json = Some(vault_json("remote-entry").into_bytes());
    assert!(replace_memory_vault(&shared, &mut json), "合法解密 JSON 应替换成功");
    assert_eq!(shared.lock().unwrap().as_ref().unwrap().entries[0].title, "remote-entry");
    // zeroize(Option<Vec<u8>>)：内层字节逐位清零后 take 置 None（整库明文不再留存）
    assert!(json.is_none(), "整库明文 JSON 不得原样留存：{:?}", json.as_ref().map(Vec::len));

    // 非 UTF-8/解析失败：旧库原样保留（绝不因坏数据清掉内存库），但明文 JSON 仍擦除
    let shared2: Arc<Mutex<Option<crate::vault::Vault>>> = Arc::new(Mutex::new(
        Some(crate::vault::Vault::from_json(&vault_json("kept")).unwrap()),
    ));
    let mut garbage = Some(b"not-a-vault-json".to_vec());
    assert!(!replace_memory_vault(&shared2, &mut garbage));
    assert_eq!(shared2.lock().unwrap().as_ref().unwrap().entries[0].title, "kept");
    assert!(garbage.is_none(), "失败路径的明文 JSON 同样必须擦除");
}

// ── run_sync 引擎集成测试：复用 webdav 的假服务器 ──────────────────

type PutLog = std::sync::Arc<std::sync::Mutex<Vec<Vec<u8>>>>;

fn cfg_for(base: &str) -> SyncConfig {
    SyncConfig {
        url: format!("{base}/d/f"),
        username: "u".into(),
        password: "p".into(),
        cert_pem: None,
    }
}

/// 单条目保险库 JSON（Vault::from_json 可还原）
fn vault_json(title: &str) -> String {
    format!(r#"{{"entries":[{{"id":"e1","title":"{title}","username":"u","password":"p","url":"","notes":"","created_at":0,"updated_at":0}}]}}"#)
}

/// 用主密码 "pw" 加密的远端/本地密文
fn enc(title: &str) -> Vec<u8> {
    crate::crypto::encrypt_vault(vault_json(title).as_bytes(), "pw").unwrap()
}

fn write_vault(dir: &tempfile::TempDir, bytes: &[u8]) -> PathBuf {
    let p = dir.path().join("vault.enc");
    std::fs::write(&p, bytes).unwrap();
    p
}

fn seed_state(vault_path: &Path, st: SyncState) {
    save_state(vault_path, &st);
}

#[tokio::test]
async fn first_run_pushes_local_and_records_baseline() {
    let log: PutLog = Default::default();
    let (base, _h) = crate::webdav::fake_server(vec![
        ("GET", "/d/f", 404, vec![]),
        ("PUT", "/d/f", 201, vec![]),
        ("MKCOL", "/d", 201, vec![]),
    ], log.clone());
    let dir = tempfile::tempdir().unwrap();
    let local = enc("local-entry");
    let vault_path = write_vault(&dir, &local);
    let out = run_sync(&cfg_for(&base), "pw", &vault_path).await.unwrap();
    assert_eq!(out.action, "push");
    assert!(!out.pulled);
    assert_eq!(out.new_vault_json, None);
    assert_eq!(out.conflict_backup, None);
    // PUT 收到的正是本地密文字节
    assert_eq!(log.lock().unwrap().as_slice(), std::slice::from_ref(&local));
    let st = load_state(&vault_path);
    assert_eq!(st.local_sha, sha256_hex(&local));
    assert_eq!(st.remote_sha, st.local_sha, "推送成功后两侧基线一致");
    assert_eq!(st.phase, SyncPhase::Normal);
    assert_eq!(st.last_error, None);
    assert!(st.last_sync_at > 0);
}

#[tokio::test]
async fn pull_replaces_local_file_with_remote_bytes_when_decrypt_ok() {
    let remote = enc("remote-entry");
    let (base, _h) = crate::webdav::fake_server(vec![
        ("GET", "/d/f", 200, remote.clone()),
    ], Default::default());
    let dir = tempfile::tempdir().unwrap();
    let local = enc("local-entry");
    let vault_path = write_vault(&dir, &local);
    // 基线与本地一致、远程不同 → 判定 Pull
    seed_state(&vault_path, SyncState {
        local_sha: sha256_hex(&local), remote_sha: "old-remote".into(), ..Default::default()
    });
    let out = run_sync(&cfg_for(&base), "pw", &vault_path).await.unwrap();
    assert_eq!(out.action, "pull");
    assert!(out.pulled);
    assert_eq!(out.conflict_backup, None);
    // 解密出的 JSON 可还原 Vault，且为远端内容
    let json = out.new_vault_json.expect("Pull 必须带回解密 JSON");
    let v = crate::vault::Vault::from_json(std::str::from_utf8(&json).unwrap()).unwrap();
    assert_eq!(v.entries.len(), 1);
    assert_eq!(v.entries[0].title, "remote-entry");
    // 磁盘文件字节 == 远程密文字节（不重加密，保 sha 一致）
    assert_eq!(std::fs::read(&vault_path).unwrap(), remote);
    let st = load_state(&vault_path);
    let rs = sha256_hex(&remote);
    assert_eq!(st.remote_sha, rs);
    assert_eq!(st.local_sha, rs);
    assert_eq!(st.phase, SyncPhase::Normal);
}

#[tokio::test]
async fn pull_decrypt_failure_pauses_and_blocks_push() {
    let log: PutLog = Default::default();
    let (base, _h) = crate::webdav::fake_server(vec![
        ("GET", "/d/f", 200, b"not-a-vault-file".to_vec()),
    ], log.clone());
    let dir = tempfile::tempdir().unwrap();
    let local = enc("local-entry");
    let vault_path = write_vault(&dir, &local);
    seed_state(&vault_path, SyncState {
        local_sha: sha256_hex(&local), remote_sha: "old".into(), ..Default::default()
    });
    let config = cfg_for(&base);

    // 第一次 run_sync：解密失败 → Err（含「暂停」），相位暂停，本地文件原样
    let err = run_sync(&config, "pw", &vault_path).await.unwrap_err();
    assert!(err.contains("暂停"), "错误须引导用户：{err}");
    let st = load_state(&vault_path);
    assert_eq!(st.phase, SyncPhase::PausedKeyMismatch);
    assert_eq!(st.last_error.as_deref(),
        Some("远程数据无法用当前主密码解密，已保留本地并暂停同步"));
    assert_eq!(std::fs::read(&vault_path).unwrap(), local, "本地文件绝不被覆盖");

    // 本地重新保存（文件变了）再 run_sync → 仍 Err，且 put_log 为空（闸门拦推）
    let local2 = enc("changed-locally");
    std::fs::write(&vault_path, &local2).unwrap();
    let err2 = run_sync(&config, "pw", &vault_path).await.unwrap_err();
    assert!(err2.contains("暂停"));
    assert!(log.lock().unwrap().is_empty(), "暂停相位不得产生任何网络写");
    assert_eq!(std::fs::read(&vault_path).unwrap(), local2);

    // 远端换成当前密码可解的数据后 revalidate → Ok、phase=Normal、文件被替换
    let good = enc("good-remote");
    let (base2, _h2) = crate::webdav::fake_server(vec![
        ("GET", "/d/f", 200, good.clone()),
    ], Default::default());
    let out = revalidate(&cfg_for(&base2), "pw", &vault_path).await.unwrap();
    assert_eq!(out.action, "pull");
    assert!(out.pulled);
    let st = load_state(&vault_path);
    assert_eq!(st.phase, SyncPhase::Normal);
    assert_eq!(st.last_error, None);
    assert_eq!(std::fs::read(&vault_path).unwrap(), good);
}

#[tokio::test]
async fn revalidate_bad_remote_stays_paused_and_keeps_local() {
    let (base, _h) = crate::webdav::fake_server(vec![
        ("GET", "/d/f", 200, b"still-garbage".to_vec()),
    ], Default::default());
    let dir = tempfile::tempdir().unwrap();
    let local = enc("local-entry");
    let vault_path = write_vault(&dir, &local);
    seed_state(&vault_path, SyncState { phase: SyncPhase::PausedKeyMismatch, ..Default::default() });

    // 远端仍是解不开的数据：revalidate 失败，但不得降级相位或动本地文件
    let err = revalidate(&cfg_for(&base), "pw", &vault_path).await.unwrap_err();
    assert!(err.contains("暂停"), "{err}");
    let st = load_state(&vault_path);
    assert_eq!(st.phase, SyncPhase::PausedKeyMismatch, "失败后必须留在暂停相位");
    assert_eq!(st.last_error.as_deref(),
        Some("远程数据无法用当前主密码解密，已保留本地并暂停同步"));
    assert_eq!(std::fs::read(&vault_path).unwrap(), local, "本地文件未动");
}

#[tokio::test]
async fn revalidate_network_error_stays_paused() {
    let dir = tempfile::tempdir().unwrap();
    let local = enc("local-entry");
    let vault_path = write_vault(&dir, &local);
    seed_state(&vault_path, SyncState { phase: SyncPhase::PausedKeyMismatch, ..Default::default() });
    // 127.0.0.1:1 拒连
    let config = SyncConfig {
        url: "http://127.0.0.1:1/d/f".into(),
        username: "u".into(), password: "p".into(), cert_pem: None,
    };

    let err = revalidate(&config, "pw", &vault_path).await.unwrap_err();
    assert!(err.contains("不可达"), "{err}");
    let st = load_state(&vault_path);
    assert_eq!(st.phase, SyncPhase::PausedKeyMismatch, "网络失败不改变相位");
    assert!(st.last_error.as_deref().is_some_and(|e| e.contains("不可达")));
    assert_eq!(std::fs::read(&vault_path).unwrap(), local, "本地文件未动");
}

#[tokio::test]
async fn conflict_backs_up_local_then_adopts_remote() {
    let remote = enc("remote-entry");
    let (base, _h) = crate::webdav::fake_server(vec![
        ("GET", "/d/f", 200, remote.clone()),
    ], Default::default());
    let dir = tempfile::tempdir().unwrap();
    let local = enc("local-entry");
    let vault_path = write_vault(&dir, &local);
    // 基线既非本地也非远程 → 双向都变了 → Conflict
    seed_state(&vault_path, SyncState {
        local_sha: "old-local".into(), remote_sha: "old-remote".into(), ..Default::default()
    });
    let out = run_sync(&cfg_for(&base), "pw", &vault_path).await.unwrap();
    assert_eq!(out.action, "conflict");
    let backup = out.conflict_backup.expect("冲突必须先备份本地");
    assert!(backup.starts_with("conflict-") && backup.ends_with(".enc"));
    // 备份在 vault 同目录且内容 == 本地原始密文字节
    assert_eq!(std::fs::read(dir.path().join(&backup)).unwrap(), local);
    // 磁盘 vault.enc 采用远程字节
    assert_eq!(std::fs::read(&vault_path).unwrap(), remote);
    let st = load_state(&vault_path);
    assert!(st.conflict_flag);
    assert!(st.last_error.as_deref().is_some_and(|e| e.contains(&backup)),
        "last_error 应指明备份文件名：{:?}", st.last_error);
}

#[tokio::test]
async fn first_sync_pending_gates_and_resolves_both_ways() {
    // 预置 phase=FirstSyncPending：run_sync 被闸门拦下
    let remote = enc("remote-entry");
    let (base1, _h1) = crate::webdav::fake_server(vec![
        ("GET", "/d/f", 200, remote.clone()),
    ], Default::default());
    let dir1 = tempfile::tempdir().unwrap();
    let local1 = enc("local-entry");
    let path1 = write_vault(&dir1, &local1);
    seed_state(&path1, SyncState { phase: SyncPhase::FirstSyncPending, ..Default::default() });
    let err = run_sync(&cfg_for(&base1), "pw", &path1).await.unwrap_err();
    assert!(err.contains("首次同步"), "{err}");
    assert_eq!(load_state(&path1).phase, SyncPhase::FirstSyncPending);

    // resolve_first(AdoptRemote)：备份本地 + 采用远程 + phase=Normal
    let out = resolve_first(&cfg_for(&base1), "pw", &path1, FirstChoice::AdoptRemote).await.unwrap();
    let backup = out.conflict_backup.expect("采用远程前必须备份本地");
    assert_eq!(std::fs::read(dir1.path().join(&backup)).unwrap(), local1);
    assert_eq!(std::fs::read(&path1).unwrap(), remote);
    assert_eq!(load_state(&path1).phase, SyncPhase::Normal);

    // 另一 tempdir 预置同相位，resolve_first(UseLocal)：put 被调用 + phase=Normal
    let log: PutLog = Default::default();
    let (base2, _h2) = crate::webdav::fake_server(vec![
        ("GET", "/d/f", 404, vec![]),
        ("PUT", "/d/f", 201, vec![]),
        ("MKCOL", "/d", 201, vec![]),
    ], log.clone());
    let dir2 = tempfile::tempdir().unwrap();
    let local2 = enc("local-2");
    let path2 = write_vault(&dir2, &local2);
    seed_state(&path2, SyncState { phase: SyncPhase::FirstSyncPending, ..Default::default() });
    let out = resolve_first(&cfg_for(&base2), "pw", &path2, FirstChoice::UseLocal).await.unwrap();
    assert_eq!(out.action, "push");
    assert_eq!(log.lock().unwrap().as_slice(), std::slice::from_ref(&local2));
    let st = load_state(&path2);
    assert_eq!(st.phase, SyncPhase::Normal);
    assert_eq!(st.local_sha, sha256_hex(&local2));
    assert_eq!(st.remote_sha, st.local_sha);
}

#[tokio::test]
async fn network_error_records_last_error_and_keeps_phase() {
    let dir = tempfile::tempdir().unwrap();
    let local = enc("local-entry");
    let vault_path = write_vault(&dir, &local);
    // 127.0.0.1:1（tcpmux）本机无监听 → 拒连
    let config = SyncConfig {
        url: "http://127.0.0.1:1/d/f".into(),
        username: "u".into(), password: "p".into(), cert_pem: None,
    };
    let err = run_sync(&config, "pw", &vault_path).await.unwrap_err();
    assert!(err.contains("不可达"), "{err}");
    let st = load_state(&vault_path);
    assert!(st.last_error.as_deref().is_some_and(|e| e.contains("不可达")));
    assert_eq!(st.phase, SyncPhase::Normal, "网络错误不得改变相位");
    assert_eq!(std::fs::read(&vault_path).unwrap(), local, "本地文件未动");
}

// ── 终审修复回归（C1 / I1 / I3）─────────────────────────────────

#[test]
fn background_pull_discarded_when_generation_advanced_during_engine() {
    // C1 回归：引擎网络窗口内锁定（do_lock 对 sync_gen fetch_add）→ 拉回的整库明文
    // 必须消费即擦、不 apply 不 emit（否则锁屏态经扩展 socket 把回灌库当已解锁可读）
    let mut out = SyncOutcome {
        action: "pull",
        pulled: true,
        new_vault_json: Some(vault_json("remote-entry").into_bytes()),
        conflict_backup: None,
    };
    let captured = 7;
    assert!(admit_background_pull(captured, captured, &mut out), "代际未变 → 照常回灌");
    assert!(out.new_vault_json.is_some());

    assert!(
        !admit_background_pull(captured, captured + 1, &mut out),
        "引擎执行期间代际已变 → 必须丢弃 outcome"
    );
    assert!(
        out.new_vault_json.is_none(),
        "拒绝回灌时整库明文 JSON 必须消费即擦：{:?}",
        out.new_vault_json.as_ref().map(Vec::len)
    );

    // push/noop 无回灌面（不触内存库、不发事件）：代际不符也放行，不误擦
    let mut push = SyncOutcome { action: "push", ..none_outcome() };
    assert!(admit_background_pull(captured, captured + 1, &mut push));
    assert_eq!(push.action, "push");
}

#[tokio::test]
async fn pull_rechecks_local_before_write_and_backs_up_user_save() {
    // I1 回归：快照后、写盘前本地被用户保存改写（persist 不经 sync_op）→
    // 先把用户保存的数据备份为 conflict-<ts>.enc 并置旗标，再采用远程
    let remote = enc("remote-entry");
    let dir = tempfile::tempdir().unwrap();
    let local = enc("local-entry");
    let vault_path = write_vault(&dir, &local);
    let mut st = load_state(&vault_path);
    let snapshot = sha256_hex(&local);
    // 模拟引擎 GET 网络窗口内的用户保存：本地文件已偏离快照
    let saved = enc("user-saved-during-network-window");
    std::fs::write(&vault_path, &saved).unwrap();

    let out = do_pull(remote.clone(), "pw", &vault_path, &snapshot, &mut st).await.unwrap();
    assert_eq!(out.action, "conflict", "快照失配须走 Conflict 语义");
    let backup = out.conflict_backup.expect("用户保存必须先备份再被远程覆盖");
    assert_eq!(
        std::fs::read(dir.path().join(&backup)).unwrap(),
        saved,
        "备份的必须是用户保存的数据，而非快照旧字节"
    );
    assert_eq!(std::fs::read(&vault_path).unwrap(), remote, "随后照常采用远程");
    let st = load_state(&vault_path);
    assert!(st.conflict_flag, "在途保存被覆盖须置冲突旗标引导用户");
    assert!(
        st.last_error.as_deref().is_some_and(|e| e.contains(&backup)),
        "last_error 须指明备份文件名：{:?}",
        st.last_error
    );
    assert_eq!(st.local_sha, sha256_hex(&remote));
    assert_eq!(st.remote_sha, st.local_sha);

    // 对照：快照一致 → 照旧 pull（无备份、无旗标）
    let dir2 = tempfile::tempdir().unwrap();
    let local2 = enc("local-2");
    let path2 = write_vault(&dir2, &local2);
    let mut st2 = load_state(&path2);
    let snapshot2 = sha256_hex(&local2);
    let out2 = do_pull(remote.clone(), "pw", &path2, &snapshot2, &mut st2).await.unwrap();
    assert_eq!(out2.action, "pull");
    assert_eq!(out2.conflict_backup, None);
    assert!(!load_state(&path2).conflict_flag);
}

#[tokio::test]
async fn engine_bails_out_to_first_sync_pending_when_remote_has_data_and_no_baseline() {
    // I3 回归：命令层探测缺席时，引擎对「无基线 + 远端有数据」不得自动采远端，
    // 须置 FirstSyncPending 待用户确认，且不产生任何写（vault / 备份 / 网络写）
    let log: PutLog = Default::default();
    let remote = enc("remote-entry");
    let (base, _h) = crate::webdav::fake_server(vec![
        ("GET", "/d/f", 200, remote.clone()),
        ("PUT", "/d/f", 201, vec![]),
        ("MKCOL", "/d", 201, vec![]),
    ], log.clone());
    let dir = tempfile::tempdir().unwrap();
    let local = enc("local-entry");
    let vault_path = write_vault(&dir, &local);
    // 无侧车文件 = 两 sha 均空（无基线）

    let err = run_sync(&cfg_for(&base), "pw", &vault_path).await.unwrap_err();
    assert!(err.contains("确认首次同步方式"), "错误须引导用户确认：{err}");
    let st = load_state(&vault_path);
    assert_eq!(st.phase, SyncPhase::FirstSyncPending, "必须落在待确认相位");
    assert!(!st.conflict_flag);
    assert_eq!(st.local_sha, "", "不得落任何基线");
    assert_eq!(st.remote_sha, "");
    assert_eq!(std::fs::read(&vault_path).unwrap(), local, "本地文件零写");
    assert!(log.lock().unwrap().is_empty(), "不得产生任何网络写");
    let has_backup = std::fs::read_dir(dir.path()).unwrap().filter_map(|e| e.ok()).any(|e| {
        e.file_name().to_string_lossy().starts_with("conflict-")
    });
    assert!(!has_backup, "不得产生冲突备份");

    // 用户确认用本机覆盖后即可正常解除（UseLocal 通路不受兜底影响）
    let out = resolve_first(&cfg_for(&base), "pw", &vault_path, FirstChoice::UseLocal).await.unwrap();
    assert_eq!(out.action, "push");
    assert_eq!(load_state(&vault_path).phase, SyncPhase::Normal, "确认后恢复正常相位");
}

#[tokio::test]
async fn first_sync_engine_bailout_still_allows_true_first_push() {
    // I3 边界：远端 404（真首次）+ 无基线 → 照常 Push，不落 FirstSyncPending
    let log: PutLog = Default::default();
    let (base, _h) = crate::webdav::fake_server(vec![
        ("GET", "/d/f", 404, vec![]),
        ("PUT", "/d/f", 201, vec![]),
        ("MKCOL", "/d", 201, vec![]),
    ], log.clone());
    let dir = tempfile::tempdir().unwrap();
    let local = enc("local-entry");
    let vault_path = write_vault(&dir, &local);
    let out = run_sync(&cfg_for(&base), "pw", &vault_path).await.unwrap();
    assert_eq!(out.action, "push");
    assert_eq!(load_state(&vault_path).phase, SyncPhase::Normal);
    assert_eq!(load_state(&vault_path).local_sha, sha256_hex(&local));
}
}
