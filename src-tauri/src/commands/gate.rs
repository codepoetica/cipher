//! C0 敏感操作门注册表：所有触碰明文的操作在此统一登记门配置（单一事实源）。
//! 新增敏感命令必须先在 GATES 登记再放行——代码评审清单项。
//!
//! 执行入口 `Gate::require(&AppState, Option<&str>)`：携带回退授权令牌时直接消费（一次性/绑定/60s），
//! 无令牌才走系统生物验证（hello_confirm 关闭时恒放行，B3 已保证关闭该开关本身需验证）；
//! 生物验证不可用/被取消时，仅接受 `request_sensitive_fallback` 签发的一次性回退授权
//! （绑定单动作、60 秒、成功消费即失效）。
//! 扩展 socket 通道（nm.rs 的 get / save / unlock→fill_auth）不走 AppState，
//! 语义分别登记为 EXTENSION_GET / EXTENSION_SAVE，由 nm.rs 用同款文案自行执行；
//! save 持久化失败经由该门后的 respond_after_persist 如实回报（ok:false），不得伪装成功。

use crate::AppState;
use tauri::State;
use zeroize::Zeroize;

/// 单个敏感操作的门配置。
pub struct Gate {
    /// 操作名（评审/审计标识，与命令名或通道名对齐）
    pub action: &'static str,
    /// 生物验证弹窗文案
    pub message: &'static str,
    /// 验证宽限（秒）：0 = 每次强制；>0 = 距上次成功验证该时长内免弹（批量连续操作）
    pub grace_secs: u64,
}

/// 敏感动作描述：与门配置同构（action/message/grace_secs）。回退授权按 action 绑定单一动作。
pub type SensitiveAction = Gate;

/// 回退授权有效期（秒）：签发后仅在该窗口内可消费一次，超时即作废。
pub const FALLBACK_TTL_SECS: u64 = 60;

/// 生物门错误的稳定前缀（Task 3）：后端不区分不可用/取消/失败（2026-08-27 裁决），
/// 前端仅凭该单一标记判定「弹出主密码回退确认框」，其余错误（锁定、未登记等）不带前缀。
/// 前端镜像常量见 `src/lib/components/common/sensitive-action.ts` 的 `BIOMETRIC_ERROR_PREFIX`，
/// 两处必须逐字一致——改动需同步。仅在展示链路流转，绝不携带任何明文凭据。
pub const BIOMETRIC_ERROR_PREFIX: &str = "[biometric] ";

/// 给生物门拒绝的错误加稳定前缀（单一封装点，便于测试锚定格式）。
fn biometric_gate_error(bio_err: String) -> String {
    format!("{BIOMETRIC_ERROR_PREFIX}{bio_err}")
}

/// 一次性主密码回退授权：生物验证不可用/被取消时，经常量时间主密码校验换得的替代凭据。
/// 只存不透明随机令牌（mlock 保护）+ 绑定动作 + 过期时间——绝不存主密码，也绝不入日志。
/// `pub`：AppState 公开字段的类型可见性要求；因所属模块私有，实际仅 crate 内可达。
pub struct FallbackAuth {
    /// 不透明随机令牌：前端持有并随命令回传，比对失败即拒绝
    pub token: crate::memlock::MlockedString,
    /// 绑定的唯一敏感动作（必须已在 GATES 登记）
    pub action: &'static str,
    /// 过期时间点；到期即拒
    pub expires_at: std::time::Instant,
}

impl FallbackAuth {
    fn expired(&self) -> bool {
        std::time::Instant::now() >= self.expires_at
    }
}

/// 按 action 名查登记表（未登记的动作不得获得回退授权）。
pub(crate) fn find_gate(action: &str) -> Option<&'static SensitiveAction> {
    GATES.iter().copied().find(|g| g.action == action)
}

/// 签发用不透明令牌：32 字节 CSPRNG 十六进制串（与 recovery/hello 同源 OsRng）。
fn random_token() -> String {
    use rand::RngCore;
    let mut raw = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut raw);
    raw.iter().map(|b| format!("{b:02x}")).collect()
}

/// 主密码回退授权签发核心：生物验证不可用时的兜底路径。
/// 复用改密前的 `verify_current_master`（常量时间比较 + 锁定退避 + 失败审计），
/// 输入校验后立即清零；成功只落「不透明令牌 + 绑定动作 + 过期时间」，新签发覆盖旧签发。
/// （`action` 以登记表的 `&'static str` 入账，IPC 传入的临时 String 不越生命周期。）
pub(crate) fn issue_fallback_token(state: &AppState, action: &str, mut master_password: String) -> Result<String, String> {
    let gate = match find_gate(action) {
        Some(g) => g,
        None => {
            master_password.zeroize();
            return Err(format!("未登记的敏感操作：{action}"));
        }
    };
    if let Err(e) = super::settings::verify_current_master(
        state,
        &master_password,
        "sensitive_fallback",
        "回退授权主密码验证失败",
    ) {
        master_password.zeroize();
        return Err(e);
    }
    master_password.zeroize();
    let token = random_token();
    *state.fallback_auth.lock().unwrap() = Some(FallbackAuth {
        token: crate::memlock::MlockedString::new(token.clone()),
        action: gate.action,
        expires_at: std::time::Instant::now() + std::time::Duration::from_secs(FALLBACK_TTL_SECS),
    });
    // 审计仅记录动作名；令牌与主密码不得出现
    crate::audit::audit(
        &crate::vault_dir_inner(&state.vault_path.lock().unwrap()),
        "sensitive_fallback_authorized",
        gate.action,
    );
    Ok(token)
}

/// 前端命令入口（Task 2 接线）：生物验证不可用/被取消后，前端弹主密码确认框，
/// 校验通过换得绑定单一动作的一次性不透明令牌；随后把该令牌随原命令重试一次。
/// 主密码入参即刻清零，绝不落日志/DOM/分析事件。
#[tauri::command]
pub fn request_sensitive_fallback(state: State<'_, AppState>, action: String, master_password: String) -> Result<String, String> {
    issue_fallback_token(&state, &action, master_password)
}

/// 消费一次性回退授权：令牌、动作、有效期三者全匹配才放行并立即作废；
/// 任何不匹配都不动已签发授权、不放行（fail-closed）。消费成功也不刷新
/// last_verified_at 宽限标记，确保授权严格限定在被绑定的那一个动作上。
pub(crate) fn consume_fallback_auth(state: &AppState, action: &str, token: Option<&str>) -> Result<(), String> {
    let Some(token) = token else {
        return Err("缺少回退授权令牌".into());
    };
    let mut slot = state.fallback_auth.lock().unwrap();
    let matched = matches!(&*slot, Some(a)
        if a.action == action && !a.expired() && crate::constant_time_eq(token, a.token.as_ref()));
    if !matched {
        return Err("回退授权无效或已过期".into());
    }
    slot.take();
    drop(slot);
    crate::audit::audit(
        &crate::vault_dir_inner(&state.vault_path.lock().unwrap()),
        "sensitive_fallback_used",
        action,
    );
    Ok(())
}

impl Gate {
    /// 执行门检查：
    /// - hello_confirm 关闭：恒放行（B3 已保证关闭该开关本身需验证）——行为不变；
    /// - 携带回退授权令牌：直接消费（一次性/绑定动作/60s 不变），有效放行、无效失败，
    ///   **不触发生物验证**——回退授权一经签发，重试就该一步到位（修：主密码确认后二次弹 Touch ID）；
    /// - 无令牌：系统生物验证，成功刷新宽限标记；取消/失败返回带前缀错误（fail-closed），
    ///   前端据此弹主密码回退确认框。
    pub fn require(&self, state: &AppState, token: Option<&str>) -> Result<(), String> {
        if let Some(t) = token {
            return consume_fallback_auth(state, self.action, Some(t));
        }
        super::unlock::require_biometric(state, self.message, self.grace_secs)
            .map_err(biometric_gate_error)
    }
}

/// 复制密码到系统剪贴板（任意进程可读）——每次强制。
pub const COPY_PASSWORD: Gate = Gate {
    action: "copy_password",
    message: "确认身份以复制密码",
    grace_secs: 0,
};
/// 前端展示明文密码——每次强制；成功后刷新 last_verified_at 供宽限门复用。
pub const REVEAL_PASSWORD: Gate = Gate {
    action: "reveal_password",
    message: "确认身份以显示密码",
    grace_secs: 0,
};
/// V21：历史密码是明文旧密码——低频显式操作，按最高等级每次强制。
pub const ENTRY_HISTORY: Gate = Gate {
    action: "entry_history",
    message: "确认身份以查看历史密码",
    grace_secs: 0,
};
/// V50：明文导出（CSV/JSON/HTML）——批量明文落盘，最高等级。
pub const EXPORT_PLAINTEXT: Gate = Gate {
    action: "export_plaintext",
    message: "确认身份以导出明文",
    grace_secs: 0,
};
/// SSH/GPG 私钥导出落盘（密钥柜 2026-08-28）：应用侧唯一明文私钥出口——每次强制。
pub const EXPORT_KEY_SECRET: Gate = Gate {
    action: "export_key_secret",
    message: "验证身份以导出私钥",
    grace_secs: 0,
};
/// SSH/GPG 密钥材料移除（密钥柜 2026-08-28 Task 2）：与导出同级敏感的破坏性操作——
/// 每次强制。独立登记而非复用 EXPORT_KEY_SECRET：生物验证弹窗/回退确认文案必须
/// 与真实动作一致（移除不是导出），回退授权也按动作绑定、互不串用。
pub const REMOVE_KEY_SECRET: Gate = Gate {
    action: "key_remove",
    message: "验证身份以移除密钥材料",
    grace_secs: 0,
};
/// 单条目完整明文读取（编辑/批量分类/QR 迁移）——30s 宽限避免连环弹窗。
pub const GET_ENTRY: Gate = Gate {
    action: "get_entry",
    message: "确认身份以查看完整条目",
    grace_secs: 30,
};
/// V17：设置页关闭安全防护——每次强制。
pub const SETTINGS_SECURITY: Gate = Gate {
    action: "settings_security",
    message: "验证身份以关闭安全防护",
    grace_secs: 0,
};
/// V18：关闭防剪贴板历史——每次强制。
pub const SETTINGS_CLIPBOARD: Gate = Gate {
    action: "settings_clipboard",
    message: "验证身份以关闭防剪贴板历史",
    grace_secs: 0,
};
/// V45：显示 password 型自定义字段的明文值——每次强制。
pub const REVEAL_CUSTOM_FIELD: Gate = Gate {
    action: "reveal_custom_field",
    message: "确认身份以显示字段内容",
    grace_secs: 0,
};
/// V45：复制 password 型自定义字段到剪贴板——每次强制。
pub const COPY_CUSTOM_FIELD: Gate = Gate {
    action: "copy_custom_field",
    message: "确认身份以复制字段内容",
    grace_secs: 0,
};
/// 扩展 socket `get` 通道（nm.rs）：填充前真人确认，每次强制；
/// 锁定态由 unlock 通道一次性「解锁+授权」，紧随的 get 免二次弹窗（fill_auth one-shot）。
pub const EXTENSION_GET: Gate = Gate {
    action: "extension_get",
    message: "使用密语 · Cipher 填充密码",
    grace_secs: 0,
};
/// 改主密码：整库重加密并作废旧生物凭据（wrap_key.enc）——每次强制。
/// 本身已验当前主密码（V16），门补齐的是 hello_confirm 开启时的人在场确认。
pub const CHANGE_MASTER_PASSWORD: Gate = Gate {
    action: "change_master_password",
    message: "验证身份以修改主密码",
    grace_secs: 0,
};
/// 删除保险库：最高破坏性操作（设计 2026-08-25 确认的保护范围）——每次强制。
/// 当前尚无对应命令；先行登记入表，防止该功能落地时绕过注册表放行。
pub const DELETE_VAULT: Gate = Gate {
    action: "delete_vault",
    message: "验证身份以删除保险库",
    grace_secs: 0,
};
/// 扩展 socket `save` 通道（nm.rs）：向保险库写入/更新凭据——与取明文同级、每次强制；
/// 文案必须与 EXTENSION_GET 区分（写库不得伪装成取明文），确认频率不放宽（grace 均为每次强制）。
pub const EXTENSION_SAVE: Gate = Gate {
    action: "extension_save",
    message: "使用密语 · Cipher 保存密码",
    grace_secs: 0,
};

/// 全部已登记的门——评审清单：新增敏感操作必须加入此表。
pub const GATES: &[&Gate] = &[
    &COPY_PASSWORD,
    &REVEAL_PASSWORD,
    &ENTRY_HISTORY,
    &EXPORT_PLAINTEXT,
    &EXPORT_KEY_SECRET,
    &REMOVE_KEY_SECRET,
    &GET_ENTRY,
    &SETTINGS_SECURITY,
    &SETTINGS_CLIPBOARD,
    &REVEAL_CUSTOM_FIELD,
    &COPY_CUSTOM_FIELD,
    &EXTENSION_GET,
    &CHANGE_MASTER_PASSWORD,
    &DELETE_VAULT,
    &EXTENSION_SAVE,
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Settings;
    use std::sync::atomic::{AtomicBool, AtomicI64};
    use std::sync::{Arc, Mutex};

    fn test_state(hello_confirm: bool) -> AppState {
        let dir = tempfile::tempdir().unwrap().keep();
        let mut settings = Settings::default();
        settings.hello_confirm = hello_confirm;
        AppState {
            vault_path: Mutex::new(dir.join("vault.enc")),
            settings_path: Mutex::new(dir.join("settings.json")),
            vault: Arc::new(Mutex::new(None)),
            master: Mutex::new(None),
            settings: Mutex::new(settings),
            lockout: Mutex::new(crate::lockout::LockoutState {
                failed_attempts: 0,
                locked_until: 0,
            }),
            pwned_ids_path: Mutex::new(dir.join("pwned.json")),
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

    #[test]
    fn registry_actions_unique_and_named() {
        let mut names: Vec<&str> = GATES.iter().map(|g| g.action).collect();
        let total = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), total, "action 必须唯一");
        for g in GATES {
            assert!(!g.action.is_empty(), "action 不能为空");
            assert!(!g.message.is_empty(), "message 不能为空");
        }
    }

    #[test]
    fn plaintext_exit_gates_are_strict() {
        // 明文离开应用边界（剪贴板/落盘/历史/扩展填充）必须每次强制
        for g in [
            &COPY_PASSWORD,
            &REVEAL_PASSWORD,
            &ENTRY_HISTORY,
            &EXPORT_PLAINTEXT,
            &EXPORT_KEY_SECRET,
            &REMOVE_KEY_SECRET,
            &REVEAL_CUSTOM_FIELD,
            &COPY_CUSTOM_FIELD,
            &EXTENSION_GET,
            &CHANGE_MASTER_PASSWORD,
            &DELETE_VAULT,
        ] {
            assert_eq!(g.grace_secs, 0, "{} 必须每次强制", g.action);
        }
    }

    #[test]
    fn get_entry_keeps_batch_grace() {
        assert_eq!(GET_ENTRY.grace_secs, 30);
    }

    #[test]
    fn require_passes_through_when_hello_confirm_off() {
        let state = test_state(false);
        for g in GATES {
            // 行为不变：关闭开关时无令牌恒放行（B3 语义）
            assert!(g.require(&state, None).is_ok(), "{} 在 hello_confirm 关闭时应放行", g.action);
        }
    }

    // ---- 令牌优先(2026-12-27 规格 §①):回退授权一经签发,重试直接消费,不再二次弹生物验证 ----

    #[test]
    fn require_with_valid_token_skips_biometric() {
        let state = unlocked_state(true, "master-A1b2");
        let token = issue_fallback_token(&state, REVEAL_PASSWORD.action, "master-A1b2".to_string()).unwrap();
        // ForceBiometricFail 置位:若 require 仍先跑生物验证会先失败;
        // 携带有效令牌直接放行即证明未触发生物验证
        let _bio_fail = crate::commands::unlock::ForceBiometricFail::on();
        assert!(
            REVEAL_PASSWORD.require(&state, Some(&token)).is_ok(),
            "有效令牌应直接消费放行,不触发生物验证"
        );
    }

    #[test]
    fn require_with_invalid_token_fails_without_biometric() {
        let state = unlocked_state(true, "master-A1b2");
        let _token = issue_fallback_token(&state, REVEAL_PASSWORD.action, "master-A1b2".to_string()).unwrap();
        // 用错动作的令牌 → 绑定不匹配 → 无效;同时 ForceBiometricFail 证明未回退到生物验证
        let foreign = issue_fallback_token(&state, COPY_PASSWORD.action, "master-A1b2".to_string()).unwrap();
        let _bio_fail = crate::commands::unlock::ForceBiometricFail::on();
        let err = REVEAL_PASSWORD.require(&state, Some(&foreign)).unwrap_err();
        assert!(
            !err.starts_with(crate::commands::gate::BIOMETRIC_ERROR_PREFIX),
            "无效令牌应 fail-closed 且不回退生物验证(非前缀错误): {err}"
        );
    }

    // ---- 主密码回退授权（一次性、绑定单动作、60 秒）----

    /// 已解锁 + 已持有主密码的状态：回退授权的真实前提。
    fn unlocked_state(hello_confirm: bool, master: &str) -> AppState {
        let mut state = test_state(hello_confirm);
        *state.master.lock().unwrap() = Some(crate::memlock::MlockedString::new(master.to_string()));
        state
    }

    #[test]
    fn fallback_ttl_is_sixty_seconds() {
        assert_eq!(FALLBACK_TTL_SECS, 60, "约束：回退授权固定 60 秒有效期");
    }

    /// Task 3：生物门拒绝的错误必须带稳定前缀——前端只凭它决定是否弹主密码回退确认框。
    /// 单一标记、不分子类型；原文保留在后面供展示层剥前缀后显示。
    #[test]
    fn biometric_rejection_error_is_prefixed_for_frontend_fallback() {
        let e = biometric_gate_error("身份验证未通过".to_string());
        assert!(
            e.starts_with(BIOMETRIC_ERROR_PREFIX),
            "生物门错误必须以稳定前缀开头: {e}"
        );
        assert_eq!(e, format!("{BIOMETRIC_ERROR_PREFIX}身份验证未通过"),);
        // 其他（非生物门）错误不得被此函数触碰——该封装只在 Gate::require 生物失败路径调用
        assert!(!"保险库未锁定".starts_with(BIOMETRIC_ERROR_PREFIX));
    }

    #[test]
    fn valid_master_password_creates_bound_authorization() {
        let dir = tempfile::tempdir().unwrap();
        let state = unlocked_state(true, "master-A1b2");
        *state.vault_path.lock().unwrap() = dir.path().join("vault.enc");

        let token =
            issue_fallback_token(&state, COPY_PASSWORD.action, "master-A1b2".to_string()).expect("正确主密码应签发授权");
        assert!(!token.is_empty(), "令牌必须非空（前端持有不透明值）");

        // 只存不透明令牌 + 绑定动作 + 过期时间；60s 内未过期
        let slot = state.fallback_auth.lock().unwrap();
        let auth = slot.as_ref().expect("签发后应存在待消费授权");
        assert_eq!(auth.action, COPY_PASSWORD.action);
        assert!(auth.expires_at > std::time::Instant::now(), "应处于有效期内");
        drop(slot);

        // 密码与令牌都不得进入审计日志
        let log = std::fs::read_to_string(dir.path().join("audit.log")).unwrap_or_default();
        assert!(!log.contains("master-A1b2"), "主密码不得写日志: {log}");
        assert!(!log.contains(&token), "授权令牌不得写日志: {log}");

        // 绑定动作可凭令牌消费
        assert!(consume_fallback_auth(&state, COPY_PASSWORD.action, Some(&token)).is_ok());
    }

    #[test]
    fn authorization_rejected_for_other_action_and_binding_survives() {
        let state = unlocked_state(true, "master-A1b2");
        let token = issue_fallback_token(&state, COPY_PASSWORD.action, "master-A1b2".to_string()).unwrap();

        // 同一令牌换个动作即拒绝（越权导出）
        assert!(
            consume_fallback_auth(&state, EXPORT_PLAINTEXT.action, Some(&token)).is_err(),
            "绑定 copy_password 的授权不得用于 export_plaintext"
        );
        // 跨动作拒绝不得销毁原授权——copy_password 仍可正常消费
        assert!(
            consume_fallback_auth(&state, COPY_PASSWORD.action, Some(&token)).is_ok(),
            "被拒的越权尝试不应销毁已签发授权"
        );
    }

    #[test]
    fn consumed_authorization_cannot_be_reused() {
        let state = unlocked_state(true, "master-A1b2");
        let token = issue_fallback_token(&state, REVEAL_PASSWORD.action, "master-A1b2".to_string()).unwrap();

        assert!(consume_fallback_auth(&state, REVEAL_PASSWORD.action, Some(&token)).is_ok(), "首次消费应通过");
        assert!(
            consume_fallback_auth(&state, REVEAL_PASSWORD.action, Some(&token)).is_err(),
            "成功消费后必须立即失效（one-shot）"
        );
        assert!(state.fallback_auth.lock().unwrap().is_none(), "消费后不留残留状态");
    }

    #[test]
    fn expired_authorization_is_rejected() {
        let state = unlocked_state(true, "master-A1b2");
        // 直接把待消费授权的过期时间拨到过去，模拟「等满 60 秒后才来用」
        *state.fallback_auth.lock().unwrap() = Some(FallbackAuth {
            token: crate::memlock::MlockedString::new("opaque-token".to_string()),
            action: ENTRY_HISTORY.action,
            expires_at: std::time::Instant::now() - std::time::Duration::from_secs(1),
        });
        assert!(
            consume_fallback_auth(&state, ENTRY_HISTORY.action, Some("opaque-token")).is_err(),
            "过期令牌即使动作、值全对也必须拒绝"
        );
    }

    #[test]
    fn wrong_password_creates_no_authorization() {
        let state = unlocked_state(true, "right-master-A1b2");
        assert!(
            issue_fallback_token(&state, COPY_PASSWORD.action, "wrong-master".to_string()).is_err(),
            "错误主密码必须拒绝"
        );
        assert!(state.fallback_auth.lock().unwrap().is_none(), "错误密码不得产生任何授权");
        assert_eq!(state.lockout.lock().unwrap().failed_attempts, 1, "失败必须计入解锁退避");
    }

    #[test]
    fn cancelled_biometric_grants_nothing_without_token() {
        // 生物验证被取消后：没有任何已签发授权，也没有令牌可出示 → 必须保持拒绝
        let state = unlocked_state(true, "master-A1b2");
        assert!(
            consume_fallback_auth(&state, REVEAL_PASSWORD.action, None).is_err(),
            "取消生物验证不得放行"
        );
        assert!(state.fallback_auth.lock().unwrap().is_none(), "取消路径不得残留授权");
    }

    #[test]
    fn unregistered_action_cannot_request_fallback() {
        let state = unlocked_state(true, "master-A1b2");
        assert!(
            issue_fallback_token(&state, "rogue_action", "master-A1b2".to_string()).is_err(),
            "未在 GATES 登记的动作不得获得回退授权"
        );
        assert!(state.fallback_auth.lock().unwrap().is_none());
    }

    // ---- Task 2：登记缺失的门 + 全量动作绑定的命令级契约 ----

    /// 门注册表补齐断言：改主密码与删除保险库属于设计确认的保护范围，
    /// 必须以 `grace_secs: 0` 登记进 GATES（一次授权也绝不允许顺带完成这两类操作）。
    #[test]
    fn change_master_and_delete_vault_gates_registered_strictly() {
        for expected in ["change_master_password", "delete_vault"] {
            let gate = find_gate(expected).unwrap_or_else(|| panic!("{expected} 必须登记进 GATES"));
            assert_eq!(gate.grace_secs, 0, "{expected} 是高风险操作，必须每次强制");
        }
        // 直接引用常量，确保存在且消息非空
        assert_eq!(CHANGE_MASTER_PASSWORD.action, "change_master_password");
        assert!(!CHANGE_MASTER_PASSWORD.message.is_empty());
        assert_eq!(DELETE_VAULT.action, "delete_vault");
        assert!(!DELETE_VAULT.message.is_empty());
    }

    /// 补齐的两个门同样能签发回退授权（登记后才可被前端申请），且互相不通用。
    #[test]
    fn new_gates_issue_and_consume_fallback_like_others() {
        for g in [&CHANGE_MASTER_PASSWORD, &DELETE_VAULT] {
            let state = unlocked_state(true, "master-A1b2");
            let token =
                issue_fallback_token(&state, g.action, "master-A1b2".to_string()).expect("登记后的动作应可签发回退授权");
            // 绑定外动作一律拒绝（用另一个补齐门做越权对拼）
            let foreign = if g.action == CHANGE_MASTER_PASSWORD.action { DELETE_VAULT.action } else { CHANGE_MASTER_PASSWORD.action };
            assert!(
                consume_fallback_auth(&state, foreign, Some(&token)).is_err(),
                "{} 的授权不得用于 {}",
                g.action,
                foreign
            );
            // 自有动作恰好消费一次
            assert!(consume_fallback_auth(&state, g.action, Some(&token)).is_ok());
            assert!(consume_fallback_auth(&state, g.action, Some(&token)).is_err(), "{} 授权必须一次性", g.action);
            assert!(state.fallback_auth.lock().unwrap().is_none(), "消费后不留残留状态");
        }
    }

    /// 命令级契约的全量版本：任意门的授权换到其他任何门都必须拒绝；
    /// 自有令牌恰好放行一次。覆盖所有受保护命令共用的裁决路径。
    #[test]
    fn every_gate_rejects_foreign_tokens_and_accepts_own_exactly_once() {
        let state = unlocked_state(true, "master-A1b2");
        for owner in GATES {
            let token =
                issue_fallback_token(&state, owner.action, "master-A1b2".to_string()).expect("自有动作应可签发");
            for other in GATES {
                if std::ptr::eq(*owner, *other) {
                    continue;
                }
                assert!(
                    consume_fallback_auth(&state, other.action, Some(&token)).is_err(),
                    "{} 的授权不得用于 {}",
                    owner.action,
                    other.action
                );
            }
            assert!(
                consume_fallback_auth(&state, owner.action, Some(&token)).is_ok(),
                "{} 应接受自己的新鲜令牌",
                owner.action
            );
            assert!(
                consume_fallback_auth(&state, owner.action, Some(&token)).is_err(),
                "{} 的授权成功消费后必须失效",
                owner.action
            );
        }
    }
}
