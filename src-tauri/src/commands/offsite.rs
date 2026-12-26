//! 异地备份（offsite）命令：配置读写 / 连接测试 / 立即推送 / 状态查询。
//! 命令层保持薄（照 commands/sync.rs）：AppState 取值、锁定守卫（「保险库已锁定」）与
//! 结果映射；核心在 `crate::offsite`。传输与远端只有密文，本层零解密、零门控（推密文）。

use crate::offsite::{self, OffsiteConfig};
use crate::{persist, AppState};
use serde::Serialize;
use tauri::State;
use zeroize::Zeroize;

// ── 返回视图（前端 Task 2 消费）─────────────────────────────────

/// `offsite_get_config` 的返回：绝不回传密码明文，仅回 `has_password` 布尔
#[derive(Serialize)]
pub struct OffsiteConfigView {
    pub url: String,
    pub username: String,
    pub has_password: bool,
    /// 已钉住证书的 SHA-256 指纹（未导入证书时为 null）；与同步面板同一契约
    pub pinned_cert_sha256: Option<String>,
}

/// `offsite_status` 的返回：configured 仅在已解锁且已配置时为 true（锁定态恒 false）；
/// 时间与错误取侧车 offsite-state.json
#[derive(Serialize)]
pub struct OffsiteStatusView {
    pub configured: bool,
    pub last_push_at: i64,
    pub last_error: Option<String>,
}

fn config_view(cfg: &OffsiteConfig) -> OffsiteConfigView {
    OffsiteConfigView {
        url: cfg.url.clone(),
        username: cfg.username.clone(),
        has_password: !cfg.password.is_empty(),
        pinned_cert_sha256: cfg.cert_pem.as_ref().map(|p| crate::sync::sha256_hex(p.as_bytes())),
    }
}

// ── 配置命令 ────────────────────────────────────────────────

/// 读取异地备份配置。锁定或未配置返回 None（null）；密码只回 `has_password`，绝不回明文。
#[tauri::command]
pub fn offsite_get_config(state: State<AppState>) -> Option<OffsiteConfigView> {
    let guard = state.vault.lock().unwrap();
    guard.as_ref()?.offsite.as_ref().map(config_view)
}

/// 保存异地备份配置并写回 Vault（随主密码加密落盘）。密码留空 = 保持原值（首次保存必须
/// 提供）；cert_pem：None = 保持既有值，Some（含空串）= 替换/清除。配置变更写审计。
#[tauri::command]
pub async fn offsite_set_config(
    state: State<'_, AppState>,
    url: String,
    username: String,
    mut password: Option<String>,
    cert_pem: Option<String>,
) -> Result<(), String> {
    let base = offsite::validate_base_url(&url)?;
    if username.trim().is_empty() {
        password.zeroize();
        return Err("请填写异地备份地址与用户名".into());
    }
    let mut cfg = {
        let guard = state.vault.lock().unwrap();
        let v = match guard.as_ref() {
            Some(v) => v,
            None => {
                password.zeroize();
                return Err("保险库已锁定".into());
            }
        };
        let mut cfg = v.offsite.clone().unwrap_or(OffsiteConfig {
            url: base.clone(),
            username: username.trim().to_string(),
            password: String::new(),
            cert_pem: None,
        });
        cfg.url = base;
        cfg.username = username.trim().to_string();
        match password.as_deref() {
            Some(p) if !p.is_empty() => cfg.password = p.to_string(), // 新密码
            _ if cfg.password.is_empty() => {
                password.zeroize();
                return Err("请输入异地备份密码".into());
            }
            _ => {} // 密码留空 = 保持原值
        }
        if let Some(pem) = cert_pem {
            cfg.cert_pem = if pem.trim().is_empty() { None } else { Some(pem) };
        }
        cfg
    };
    let old = {
        let mut guard = state.vault.lock().unwrap();
        match guard.as_mut() {
            Some(v) => v.offsite.replace(cfg),
            None => {
                // M2：两次取锁间可能已自动锁定——已构建的新配置（含新密码）用毕即擦
                zeroize::Zeroize::zeroize(&mut cfg);
                password.zeroize();
                return Err("保险库已锁定".into());
            }
        }
    };
    // 旧配置（含旧密码明文）用毕即擦
    if let Some(mut old) = old {
        old.zeroize();
    }
    let result = persist(&state);
    password.zeroize(); // 参数本体用毕零化（存储副本在 Vault 内，锁定统一擦除）
    result?;
    crate::audit::audit(&crate::audit_dir(&state), "offsite_config_saved", "保存异地备份配置");
    Ok(())
}

// ── 连接测试 ────────────────────────────────────────────────

/// 用传入参数临时建 client GET 基础目录一次验证连通性（不影响已保存配置；404 = 可达，
/// 远端目录尚未创建时推送自会 MKCOL 兜底）。密码/证书留空 = 复用已保存配置的值
/// （密码不回显，测试时无需重输）。
#[tauri::command]
pub async fn offsite_test(
    state: State<'_, AppState>,
    url: String,
    username: String,
    mut password: Option<String>,
    cert_pem: Option<String>,
) -> Result<(), String> {
    let base = offsite::validate_base_url(&url)?;
    if username.trim().is_empty() {
        password.zeroize();
        return Err("请填写异地备份地址与用户名".into());
    }
    let (saved_password, saved_cert) = {
        let guard = state.vault.lock().unwrap();
        guard
            .as_ref()
            .and_then(|v| v.offsite.as_ref())
            .map(|c| (c.password.clone(), c.cert_pem.clone()))
            .unwrap_or_default()
    };
    let password_value = match password.as_deref() {
        Some(p) if !p.is_empty() => p.to_string(),
        _ if saved_password.is_empty() => {
            password.zeroize();
            return Err("请输入异地备份密码".into());
        }
        _ => saved_password, // 留空 = 用已保存密码
    };
    let cert_pem = match cert_pem.as_deref() {
        Some(p) if !p.trim().is_empty() => Some(p.to_string()),
        _ => saved_cert, // 留空 = 用已保存证书
    };
    let mut cfg = OffsiteConfig {
        url: base,
        username: username.trim().to_string(),
        password: password_value,
        cert_pem,
    };
    let r = offsite::test_connection(&cfg).await;
    zeroize::Zeroize::zeroize(&mut cfg); // 临时凭据用毕即擦
    password.zeroize();
    r
}

// ── 立即推送 / 状态 ─────────────────────────────────────────

/// 立即推送当日快照（同日重推幂等；当日快照缺失 → Ok 跳过）。推送成功写审计；
/// 失败已落侧车 last_error，此处透传给前端按钮反馈（仅后台自动路径才静默无横幅）。
#[tauri::command]
pub async fn offsite_push_now(state: State<'_, AppState>) -> Result<(), String> {
    let mut cfg = {
        let guard = state.vault.lock().unwrap();
        guard
            .as_ref()
            .ok_or("保险库已锁定")?
            .offsite
            .clone()
            .ok_or("尚未配置异地备份")?
    };
    let vault_path = state.vault_path.lock().unwrap().clone();
    let result = offsite::push_latest(&vault_path, &cfg).await;
    zeroize::Zeroize::zeroize(&mut cfg); // 配置克隆用毕即擦（原件在已解锁 Vault 内）
    if result.is_ok() {
        crate::audit::audit(&crate::audit_dir(&state), "offsite_push", "异地快照推送成功");
    }
    result
}

/// 异地备份状态：configured/上次推送时间/最近错误（时间与错误取侧车，无网络）。
/// 锁定态 configured:false，但侧车状态照常返回（设置页仍能看到上次推送结果）。
#[tauri::command]
pub fn offsite_status(state: State<AppState>) -> OffsiteStatusView {
    let configured = {
        let guard = state.vault.lock().unwrap();
        guard.as_ref().is_some_and(|v| v.offsite.is_some())
    };
    let vault_path = state.vault_path.lock().unwrap().clone();
    let st = offsite::load_state(&vault_path);
    OffsiteStatusView { configured, last_push_at: st.last_push_at, last_error: st.last_error }
}
