//! NAS WebDAV 同步命令：配置读写 / 连接测试 / 立即同步 / 状态查询 / 首同步两路 / 暂停重验。
//! 命令层保持薄：引擎与相位机在 `crate::sync`，传输在 `crate::webdav`；本文件只做
//! AppState 取值、锁定守卫（「保险库已锁定」）与结果映射，不含任何引擎判定逻辑。

use crate::sync::{FirstChoice, SyncConfig, SyncOp, SyncPhase};
use crate::webdav::WebDavClient;
use crate::{persist, AppState};
use serde::Serialize;
use std::path::Path;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, State};
use zeroize::Zeroize;

// ── 返回视图（前端 Task 5 消费）─────────────────────────────────

/// `sync_get_config` 的返回：绝不回传密码明文，仅回 `has_password` 布尔
#[derive(Serialize)]
pub struct SyncConfigView {
    pub url: String,
    pub username: String,
    pub has_password: bool,
    /// 已钉住证书的 SHA-256 指纹（未导入证书时为 null）；自 vault 配置即时计算
    pub pinned_cert_sha256: Option<String>,
}

/// `sync_now` 的返回：action ∈ "push" | "pull" | "noop" | "conflict"；
/// note 仅冲突时携带本机备份文件名（非秘密，供用户找回旧版本）
#[derive(Serialize)]
pub struct SyncActionView {
    pub action: String,
    pub note: Option<String>,
}

/// `sync_status` 的返回；phase 为 SyncPhase 的 snake_case 序列化
/// （"normal" | "first_sync_pending" | "paused_key_mismatch"）
#[derive(Serialize)]
pub struct SyncStatusView {
    /// 仅在已解锁且已配置同步时为 true（锁定态恒 false）
    pub configured: bool,
    pub phase: SyncPhase,
    pub last_sync_at: i64,
    pub last_error: Option<String>,
    pub conflict_flag: bool,
    /// 远端文件字节数：仅 FirstSyncPending 的确认弹窗需要，其余相位恒 null 不发网
    pub remote_size: Option<u64>,
}

fn config_view(cfg: &SyncConfig) -> SyncConfigView {
    SyncConfigView {
        url: cfg.url.clone(),
        username: cfg.username.clone(),
        has_password: !cfg.password.is_empty(),
        pinned_cert_sha256: cfg.cert_pem.as_ref().map(|p| crate::sync::sha256_hex(p.as_bytes())),
    }
}

/// 锁定/未配置时可复用的引擎三元组（配置克隆 + 主密码克隆 + 库路径）与当前代际。
/// 主密码克隆（MlockedString::clone 为独立 mlock 副本）后立即释放原锁——凭据不滞留共享锁内。
fn take_sync_targets(
    state: &State<'_, AppState>,
) -> Result<(SyncConfig, crate::memlock::MlockedString, std::path::PathBuf, i64), String> {
    let cfg = {
        let guard = state.vault.lock().unwrap();
        guard
            .as_ref()
            .ok_or("保险库已锁定")?
            .sync
            .clone()
            .ok_or("尚未配置同步")?
    };
    let master = state.master.lock().unwrap().clone().ok_or("保险库已锁定")?;
    let vault_path = state.vault_path.lock().unwrap().clone();
    let gen = state.sync_gen.load(Ordering::SeqCst);
    Ok((cfg, master, vault_path, gen))
}

// ── 配置命令 ────────────────────────────────────────────────

/// 读取同步配置。锁定或未配置返回 None（null）；密码只回 `has_password`，绝不回明文。
#[tauri::command]
pub fn sync_get_config(state: State<AppState>) -> Option<SyncConfigView> {
    let guard = state.vault.lock().unwrap();
    guard.as_ref()?.sync.as_ref().map(config_view)
}

/// 保存同步配置并写回 Vault（随主密码加密落盘）。
/// 密码留空 = 保持原值（密码不回显，前端只出向传入）；首次保存必须提供密码。
/// 保存前用生效配置做一次尽力 GET 探测：远程已有文件且侧车无基线 → 置 FirstSyncPending
/// （与 `sync_test` 共用唯一进入点 `note_first_sync_pending`，引擎不含该逻辑），
/// 避免未点「测试连接」直接保存后，首次自动同步把「远端已有数据」误判成冲突。
#[tauri::command]
pub async fn sync_set_config(
    state: State<'_, AppState>,
    url: String,
    username: String,
    mut password: Option<String>,
) -> Result<(), String> {
    let url = crate::webdav::normalize_file_url(&url)?;
    if url.is_empty() || username.trim().is_empty() {
        password.zeroize();
        return Err("请填写 NAS 地址与用户名".into());
    }
    let cfg = {
        let guard = state.vault.lock().unwrap();
        let v = match guard.as_ref() {
            Some(v) => v,
            None => {
                password.zeroize();
                return Err("保险库已锁定".into());
            }
        };
        let mut cfg = v.sync.clone().unwrap_or(SyncConfig {
            url: url.clone(),
            username: username.trim().to_string(),
            password: String::new(),
            cert_pem: None,
        });
        cfg.url = url;
        cfg.username = username.trim().to_string();
        match password.as_deref() {
            Some(p) if !p.is_empty() => cfg.password = p.to_string(), // 新密码
            _ if cfg.password.is_empty() => {
                password.zeroize();
                return Err("请输入 WebDAV 密码".into());
            }
            _ => {} // 密码留空 = 保持原值
        }
        // 旧配置（含旧密码明文）用毕即擦
        cfg
    };
    // I4：证书指纹随配置保存对齐侧车（cfg 随后移入 Vault，先算好）
    let cert_pin = cfg.cert_pem.as_ref().map(|p| crate::sync::sha256_hex(p.as_bytes()));
    let old = {
        let mut guard = state.vault.lock().unwrap();
        match guard.as_mut() {
            Some(v) => v.sync.replace(cfg),
            None => {
                password.zeroize();
                return Err("保险库已锁定".into());
            }
        }
    };
    if let Some(mut old) = old {
        old.zeroize();
    }
    // I4：侧车 pinned_cert_sha256 与新配置内 cert_pem 对齐（有证钉指纹、无证清除）。
    // 持操作锁：侧车读改写必须与引擎串行
    let vault_path = state.vault_path.lock().unwrap().clone();
    let _op = state.sync_op.lock().await;
    align_cert_pin(&vault_path, cert_pin);
    drop(_op);
    // 尽力探测（网络失败不影响保存；置相位见 note_first_sync_pending）
    let _ = probe_remote(&state).await;
    // persist 写盘成功即触发去抖推送（配置变更也同步到 NAS）；若探测置了 FirstSyncPending，
    // 推送会被引擎相位闸门拦下，等待用户在设置页确认
    let result = persist(&state);
    password.zeroize(); // 参数本体用毕零化（存储副本在 Vault 内，锁定统一擦除）
    result?;
    Ok(())
}

/// I4：侧车 `pinned_cert_sha256` 的唯一维护点——与配置内 cert_pem 对齐。
/// 有证书则钉其 SHA-256，无证书（None）则清除；仅动该字段，相位等其余状态原样保留。
/// 持 `AppState.sync_op` 调用（侧车读改写须与引擎串行）。
fn align_cert_pin(vault_path: &Path, cert_pem_sha256: Option<String>) {
    let mut st = crate::sync::load_state(vault_path);
    st.pinned_cert_sha256 = cert_pem_sha256;
    crate::sync::save_state(vault_path, &st);
}

/// 清除已导入的自签证书（回到系统 CA 校验）。配置存于 Vault 内，锁定态拒绝。
#[tauri::command]
pub async fn sync_clear_cert(state: State<'_, AppState>) -> Result<(), String> {
    {
        let mut guard = state.vault.lock().unwrap();
        let v = guard.as_mut().ok_or("保险库已锁定")?;
        let cfg = v.sync.as_mut().ok_or("尚未配置同步")?;
        if let Some(mut pem) = cfg.cert_pem.take() {
            pem.zeroize();
        }
    }
    // I4：证书清除时同步拆掉侧车指纹钉（持操作锁与引擎串行）
    let vault_path = state.vault_path.lock().unwrap().clone();
    let _op = state.sync_op.lock().await;
    align_cert_pin(&vault_path, None);
    persist(&state)?;
    Ok(())
}

// ── 连接测试与首同步进入点 ──────────────────────────────────

/// 用传入参数临时建 client GET 一次验证连通性（不影响已保存配置）。
/// 返回 Ok(None) = 连接成功；Ok(Some(分类文案)) = 失败原因（含原始错误逃生通道）。
/// 密码/证书留空 = 复用已保存配置的值（密码不回显，测试时无需重输）。
/// GET 成功且远端已有文件、侧车无基线 → 置 FirstSyncPending（唯一进入点）。
#[tauri::command]
pub async fn sync_test(
    state: State<'_, AppState>,
    url: String,
    username: String,
    mut password: Option<String>,
    cert_pem: Option<String>,
) -> Result<Option<String>, String> {
    let url = crate::webdav::normalize_file_url(&url)?;
    if url.is_empty() || username.trim().is_empty() {
        password.zeroize();
        return Err("请填写 NAS 地址与用户名".into());
    }
    let (saved_password, saved_cert) = {
        let guard = state.vault.lock().unwrap();
        guard
            .as_ref()
            .and_then(|v| v.sync.as_ref())
            .map(|c| (c.password.clone(), c.cert_pem.clone()))
            .unwrap_or_default()
    };
    let password_value = match password.as_deref() {
        Some(p) if !p.is_empty() => p.to_string(),
        _ if saved_password.is_empty() => {
            password.zeroize();
            return Err("请输入 WebDAV 密码".into());
        }
        _ => saved_password, // 留空 = 用已保存密码
    };
    let cert_pem = match cert_pem.as_deref() {
        Some(p) if !p.trim().is_empty() => Some(p.to_string()),
        _ => saved_cert, // 留空 = 用已保存证书
    };
    let mut cfg = SyncConfig {
        url,
        username: username.trim().to_string(),
        password: password_value,
        cert_pem,
    };
    // 客户端构造失败（如证书 PEM 无效）直接透传中文错误
    let client = match WebDavClient::new(&cfg.url, &cfg.username, &cfg.password, cfg.cert_pem.as_deref())
    {
        Ok(c) => c,
        Err(e) => {
            password.zeroize();
            zeroize::Zeroize::zeroize(&mut cfg);
            return Err(e);
        }
    };
    let vault_path = state.vault_path.lock().unwrap().clone();
    // 持同步操作锁 GET：首次 GET 会读改写侧车，必须与引擎的侧车读改写串行
    let _op = state.sync_op.lock().await;
    let r = client.get().await;
    if let Ok(Some(bytes)) = &r {
        note_first_sync_pending(&vault_path, Some(bytes.as_slice()));
    }
    let out = match r {
        Ok(_) => None,
        Err(e) => Some(test_failure_text(&e)),
    };
    password.zeroize();
    zeroize::Zeroize::zeroize(&mut cfg); // 临时凭据用毕即擦
    Ok(out)
}

/// 分类文案；Cert 分支附原始错误（Task 2 审查留档：证书关键字启发可能漏判/误判，
/// 用户需能看到底层 OS 文案人工甄别，而非被归入笼统的「不可达」）
fn test_failure_text(e: &crate::webdav::WebDavError) -> String {
    match e {
        crate::webdav::WebDavError::Cert(raw) => format!("需要信任 NAS 证书（{raw}）"),
        other => other.to_string(),
    }
}

/// FirstSyncPending 的唯一进入点（命令层；引擎不含该逻辑）：
/// 测试连接/保存配置的首次 GET 发现远程已有文件（非 404）且侧车无任何基线
/// （local_sha/remote_sha 均空）→ 置 FirstSyncPending，由 `sync_status` 暴露给前端确认。
/// 已有基线（两侧任一非空）或已处于其他相位时不动。
fn note_first_sync_pending(vault_path: &Path, remote: Option<&[u8]>) {
    if remote.is_none() {
        return; // 404 = 远端尚无文件，本机直接推送即可，无需确认
    }
    let mut st = crate::sync::load_state(vault_path);
    if st.phase != SyncPhase::Normal
        || !st.local_sha.is_empty()
        || !st.remote_sha.is_empty()
    {
        return;
    }
    st.phase = SyncPhase::FirstSyncPending;
    crate::sync::save_state(vault_path, &st);
}

/// sync_set_config 保存前的尽力探测：持操作锁 GET 一次（侧车读改写与引擎串行），
/// 网络失败静默返回（不影响保存，也不写 last_error——此时用户可能只是暂时离线）。
async fn probe_remote(state: &State<'_, AppState>) -> Result<(), ()> {
    let mut cfg = {
        let guard = state.vault.lock().unwrap();
        guard.as_ref().and_then(|v| v.sync.clone()).ok_or(())?
    };
    let vault_path = state.vault_path.lock().unwrap().clone();
    let _op = state.sync_op.lock().await;
    let client = WebDavClient::new(&cfg.url, &cfg.username, &cfg.password, cfg.cert_pem.as_deref())
        .map_err(|_| ())?;
    let remote = client.get().await.map_err(|_| ())?;
    if let Some(bytes) = &remote {
        note_first_sync_pending(&vault_path, Some(bytes.as_slice()));
    }
    zeroize::Zeroize::zeroize(&mut cfg); // 探测用的凭据副本用毕即擦
    Ok(())
}

// ── 手动同步 / 状态 / 相位解除 ──────────────────────────────

/// 立即同步一次（拉/推/冲突自动判定由引擎决定）。引擎 Err 时透传中文错误。
#[tauri::command]
pub async fn sync_now(app: AppHandle, state: State<'_, AppState>) -> Result<SyncActionView, String> {
    let (cfg, master, vault_path, gen) = take_sync_targets(&state)?;
    let mut out = crate::sync::run_serialized(&app, gen, SyncOp::Run, cfg, master, vault_path).await?;
    // C1 复检：命令路径无 touch_activity 刷新活跃时间，自动锁可落在引擎网络窗口内
    // （代际 +1）；apply 前重读代际，失配则擦整库明文并跳过 apply/emit——否则锁屏态下
    // 内存 Vault 会被拉回数据复活，扩展 socket 重新可读（V06 击穿）
    if crate::sync::admit_outcome_for_gen(&app, gen, &mut out) {
        crate::sync::apply_outcome(&app, &mut out); // 整库明文 JSON 在此消费即擦
    }
    Ok(SyncActionView { action: out.action.to_string(), note: out.conflict_backup })
}

/// 解除 FirstSyncPending：adopt_remote = 备份本机后采用远程；use_local = 用本机覆盖远程。
#[tauri::command]
pub async fn sync_resolve_first(
    app: AppHandle,
    state: State<'_, AppState>,
    choice: String,
) -> Result<(), String> {
    let choice = match choice.as_str() {
        "adopt_remote" => FirstChoice::AdoptRemote,
        "use_local" => FirstChoice::UseLocal,
        other => return Err(format!("未知的首同步选择：{other}")),
    };
    let (cfg, master, vault_path, gen) = take_sync_targets(&state)?;
    let mut out =
        crate::sync::run_serialized(&app, gen, SyncOp::ResolveFirst(choice), cfg, master, vault_path)
            .await?;
    // C1 复检：同 sync_now——命令路径无活跃刷新，自动锁可落在引擎窗口内，失配即擦明文不回灌
    if crate::sync::admit_outcome_for_gen(&app, gen, &mut out) {
        crate::sync::apply_outcome(&app, &mut out);
    }
    Ok(())
}

/// 密钥不匹配暂停（PausedKeyMismatch）后的重验证：用户对齐主密码/修复凭据后手动触发。
#[tauri::command]
pub async fn sync_revalidate(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let (cfg, master, vault_path, gen) = take_sync_targets(&state)?;
    let mut out =
        crate::sync::run_serialized(&app, gen, SyncOp::Revalidate, cfg, master, vault_path).await?;
    // C1 复检：同 sync_now——命令路径无活跃刷新，自动锁可落在引擎窗口内，失配即擦明文不回灌
    if crate::sync::admit_outcome_for_gen(&app, gen, &mut out) {
        crate::sync::apply_outcome(&app, &mut out);
    }
    Ok(())
}

/// 冲突横幅「知道了」（I2）：清除侧车 conflict_flag，确认后不再于下次启动复发。
/// 属已解锁会话的意图，锁定态拒绝；持操作锁与引擎的侧车读改写串行。
#[tauri::command]
pub async fn sync_ack_conflict(state: State<'_, AppState>) -> Result<(), String> {
    {
        let guard = state.vault.lock().unwrap();
        if guard.is_none() {
            return Err("保险库已锁定".into());
        }
    }
    let vault_path = state.vault_path.lock().unwrap().clone();
    let _op = state.sync_op.lock().await;
    ack_conflict_flag(&vault_path);
    Ok(())
}

/// I2：conflict_flag 的唯一清除点（全仓写 true 处仅引擎冲突分支）。已在解锁态校验后调用。
/// 幂等：无旗标时不动侧车直接成功。
fn ack_conflict_flag(vault_path: &Path) {
    let mut st = crate::sync::load_state(vault_path);
    if st.conflict_flag {
        st.conflict_flag = false;
        crate::sync::save_state(vault_path, &st);
    }
}

/// 同步状态：configured/相位/上次同步时间/最近错误/冲突旗标。锁定态 configured:false。
/// phase=FirstSyncPending 时尽力 GET 一次取远端大小（确认弹窗展示用，失败仅少一个数字）。
#[tauri::command]
pub async fn sync_status(state: State<'_, AppState>) -> Result<SyncStatusView, String> {
    let cfg = {
        let guard = state.vault.lock().unwrap();
        guard.as_ref().and_then(|v| v.sync.clone())
    };
    let vault_path = state.vault_path.lock().unwrap().clone();
    let mut view = status_view(cfg.as_ref(), &vault_path);
    if view.phase == SyncPhase::FirstSyncPending {
        if let Some(c) = &cfg {
            // 只读探测（不写侧车，无需操作锁）；失败静默
            if let Ok(client) =
                WebDavClient::new(&c.url, &c.username, &c.password, c.cert_pem.as_deref())
            {
                if let Ok(Some(bytes)) = client.get().await {
                    view.remote_size = Some(bytes.len() as u64);
                }
            }
        }
    }
    Ok(view)
}

/// 纯状态组装（无网络）：相位/时间戳/错误取侧车 sync-state.json（缺失回落默认 Normal）
fn status_view(cfg: Option<&SyncConfig>, vault_path: &Path) -> SyncStatusView {
    let st = crate::sync::load_state(vault_path);
    SyncStatusView {
        configured: cfg.is_some(),
        phase: st.phase,
        last_sync_at: st.last_sync_at,
        last_error: st.last_error,
        conflict_flag: st.conflict_flag,
        remote_size: None,
    }
}

// ── 证书 TOFU（2026-08-28：IP 访问自签 NAS 的现实路径） ─────────────

#[derive(Serialize)]
pub struct CertProbeView {
    pub pem: String,
    pub fingerprint: String,
}

/// 抓取指定地址的对端证书供用户确认（不落盘不改配置；探测连接接受一切证书，
/// 目的就是取到那张不可信的证书）。返回 PEM 与 SHA-256 指纹。
#[tauri::command]
pub fn sync_probe_cert(url: String) -> Result<CertProbeView, String> {
    let probe = crate::webdav::probe_cert_pem(&url)?;
    Ok(CertProbeView {
        fingerprint: probe.sha256,
        pem: probe.pem,
    })
}

/// 一键信任:对已保存同步配置的地址执行探测,把对端证书写入 cert_pem 并钉住指纹。
/// 用户在面板上看到的指纹即本次写入的指纹——信任裁决由确认动作承担。
#[tauri::command]
pub async fn sync_trust_cert(state: State<'_, AppState>) -> Result<String, String> {
    let url = {
        let guard = state.vault.lock().unwrap();
        let v = guard.as_ref().ok_or("保险库已锁定")?;
        let cfg = v.sync.as_ref().ok_or("请先保存同步配置")?;
        cfg.url.clone()
    };
    let probe = tauri::async_runtime::spawn_blocking(move || crate::webdav::probe_cert_pem(&url))
        .await
        .map_err(|e| format!("探测任务失败：{e}"))??;
    let fingerprint = probe.sha256.clone();
    {
        let mut guard = state.vault.lock().unwrap();
        let v = guard.as_mut().ok_or("保险库已锁定")?;
        let cfg = v.sync.as_mut().ok_or("请先保存同步配置")?;
        cfg.cert_pem = Some(probe.pem);
    }
    let vault_path = state.vault_path.lock().unwrap().clone();
    let _op = state.sync_op.lock().await;
    align_cert_pin(&vault_path, Some(fingerprint.clone()));
    drop(_op);
    persist(&state)?;
    crate::audit::audit(
        &crate::audit_dir(&state),
        "sync_cert_trusted",
        "信任 NAS 自签证书（TOFU）",
    );
    Ok(fingerprint)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_status_locked_reports_unconfigured() {
        // 照 lib.rs 测试既有构造法：临时目录 + 空 vault（锁定态）
        let state = crate::AppState::default_for_test();
        let path = state.vault_path.lock().unwrap().clone();
        // 锁定态读不到 vault → cfg = None → configured:false；
        // 相位等字段取侧车文件默认（文件不存在 → Normal/0/无错误/无冲突）
        let view = status_view(None, &path);
        assert!(!view.configured);
        assert_eq!(view.phase, SyncPhase::Normal);
        assert_eq!(view.last_sync_at, 0);
        assert!(view.last_error.is_none());
        assert!(!view.conflict_flag);
        assert!(view.remote_size.is_none());
    }

    #[test]
    fn first_sync_pending_only_enters_with_remote_and_no_baseline() {
        // 唯一进入点的判定表：远程有文件 + 两 sha 均空 + Normal → 置相位；
        // 其余组合一律不动（404 / 已有基线 / 已在确认或暂停相位）
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.enc");

        note_first_sync_pending(&path, None);
        assert_eq!(crate::sync::load_state(&path).phase, SyncPhase::Normal, "404 不置相位");

        note_first_sync_pending(&path, Some(b"remote-bytes"));
        assert_eq!(
            crate::sync::load_state(&path).phase,
            SyncPhase::FirstSyncPending,
            "远程有文件且无基线 → 置相位"
        );

        // 已有基线（local_sha 非空）→ 不置相位
        let dir2 = tempfile::tempdir().unwrap();
        let path2 = dir2.path().join("vault.enc");
        crate::sync::save_state(
            &path2,
            &crate::sync::SyncState { local_sha: "a".into(), ..Default::default() },
        );
        note_first_sync_pending(&path2, Some(b"remote-bytes"));
        assert_eq!(crate::sync::load_state(&path2).phase, SyncPhase::Normal);

        // 已在 PausedKeyMismatch → 不降级覆盖
        let dir3 = tempfile::tempdir().unwrap();
        let path3 = dir3.path().join("vault.enc");
        crate::sync::save_state(
            &path3,
            &crate::sync::SyncState { phase: SyncPhase::PausedKeyMismatch, ..Default::default() },
        );
        note_first_sync_pending(&path3, Some(b"remote-bytes"));
        assert_eq!(crate::sync::load_state(&path3).phase, SyncPhase::PausedKeyMismatch);
    }

    #[test]
    fn ack_conflict_flag_clears_once_and_preserves_other_fields() {
        // I2 回归：conflict_flag 的唯一清除点须幂等，且不动相位/基线/指纹钉
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.enc");
        crate::sync::save_state(
            &path,
            &crate::sync::SyncState {
                phase: SyncPhase::Normal,
                local_sha: "l".into(),
                remote_sha: "r".into(),
                conflict_flag: true,
                pinned_cert_sha256: Some("fp".into()),
                ..Default::default()
            },
        );
        ack_conflict_flag(&path);
        let st = crate::sync::load_state(&path);
        assert!(!st.conflict_flag, "「知道了」后旗标必须被清除");
        assert_eq!(st.phase, SyncPhase::Normal);
        assert_eq!(st.local_sha, "l");
        assert_eq!(st.remote_sha, "r");
        assert_eq!(st.pinned_cert_sha256.as_deref(), Some("fp"));

        // 幂等：已清除再确认不动侧车（无旗标时无写）
        ack_conflict_flag(&path);
        assert!(!crate::sync::load_state(&path).conflict_flag);
    }

    #[test]
    fn align_cert_pin_pins_and_clears_without_touching_phase() {
        // I4 回归：保存证书 → 钉指纹；清除证书 → 拆指纹；其余状态原样保留
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.enc");
        crate::sync::save_state(
            &path,
            &crate::sync::SyncState { phase: SyncPhase::FirstSyncPending, ..Default::default() },
        );
        let pem = "-----BEGIN CERTIFICATE-----TEST-----END CERTIFICATE-----";
        let want = crate::sync::sha256_hex(pem.as_bytes());
        align_cert_pin(&path, Some(want.clone()));
        let st = crate::sync::load_state(&path);
        assert_eq!(st.pinned_cert_sha256.as_deref(), Some(want.as_str()));
        assert_eq!(st.phase, SyncPhase::FirstSyncPending, "仅动指纹钉，不碰相位");
        align_cert_pin(&path, None);
        assert!(crate::sync::load_state(&path).pinned_cert_sha256.is_none());
    }

    #[test]
    fn command_outcome_guard_discards_pull_when_generation_advanced() {
        // C1 命令路径回归：sync_now/sync_resolve_first/sync_revalidate 无 touch_activity
        // 刷新活跃时间，自动锁可落在引擎网络窗口内（代际 +1）；三入口 apply_outcome 前
        // 经 admit_outcome_for_gen 复检，失配必须拒绝回灌并消费即擦整库明文（V06 击穿）
        let mut out = crate::sync::SyncOutcome {
            action: "conflict",
            pulled: true,
            new_vault_json: Some(b"WHOLE-VAULT-PLAINTEXT-JSON".to_vec()),
            conflict_backup: Some("conflict-1.enc".into()),
        };
        assert!(
            !crate::sync::admit_background_pull(7, 8, &mut out),
            "引擎窗口内代际已变 → 必须拒绝回灌"
        );
        assert!(
            out.new_vault_json.is_none(),
            "整库明文必须消费即擦：{:?}",
            out.new_vault_json.as_ref().map(Vec::len)
        );
        // 对照：代际未变 → outcome 原样放行，照常 apply/emit
        let mut fresh = crate::sync::SyncOutcome {
            action: "pull",
            pulled: true,
            new_vault_json: Some(b"{}".to_vec()),
            conflict_backup: None,
        };
        assert!(crate::sync::admit_background_pull(7, 7, &mut fresh));
        assert!(fresh.new_vault_json.is_some());
    }
}
