//! SSH/GPG 密钥柜（plan 2026-08-28 Task 1）：密钥材料数据模型 + 解析/导出命令。
//!
//! 安全不变式：
//! - 口令永不存储：仅用于一次性解密，命令返回前即擦除；
//! - 带口令私钥原样保留加密态：`private_blob` 恒为「原始私钥文件字节」的 base64，
//!   解析不改写原文，口令只影响解析视图的完整度；
//! - 解析/导出错误文案是静态描述，绝不含密钥片段；
//! - 导出是唯一明文出口：门（EXPORT_KEY_SECRET，grace 0，回退令牌支持）+ 0600 + 审计三件套；
//! - 移除密钥材料走独立门控通道（REMOVE_KEY_SECRET，Task 2）：update 的「None 即保留」
//!   合并语义绝不隐式删钥，也绝不提供无门移除。

use base64::Engine as _;
use crate::AppState;
use serde::{Deserialize, Serialize};
use tauri::Emitter;
use zeroize::Zeroize;

/// 单份私钥文本上限 64KB：防御超长输入，也为 UI/同步留出明确边界。
pub const MAX_KEY_TEXT_BYTES: usize = 64 * 1024;

/// 带口令键在未提供口令时的指纹占位文案（前端据此引导输入口令后重解析）。
const PASSPHRASE_PLACEHOLDER: &str = "口令保护，未解析";

/// SSH/GPG 密钥材料：随 Vault 加密落盘，锁定随 Vault 逐位擦除（Entry::zeroize）。
/// 序列化面 = 存储面：`private_blob` 对「未提供口令的带口令键」也保持其原有加密形态。
#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub struct KeySecret {
    /// "ssh"（OpenSSH，可解析）| "gpg"（PGP 块，暂不解析，前端标注）
    pub format: String,
    /// SSH 算法名（如 "ssh-ed25519"/"ssh-rsa"）；带口令未解析时为空串
    pub algo: String,
    /// "SHA256:..." 指纹；带口令未解析时为占位文案
    pub fingerprint: String,
    /// OpenSSH 公钥单行文本（取自私钥头部，非敏感）
    pub public_key: String,
    /// base64(原始私钥文件字节)——解析与导出之间的唯一载体，导出即字节级还原。
    /// serde default：前端回显的元数据视图（无 blob 字段）可反序列化为空 blob，
    /// 更新合并按「未提供密钥」处理（见 Vault::update / has_material），绝不误伤既有密钥。
    /// 上限口径（spec 2026-08-29 裁定）：64KB 指导入文本，存储 blob 为其 base64（约 87KB 上限）。
    #[serde(default)]
    pub private_blob: String,
    /// 密钥注释（生成时的 -C 标识），非敏感
    pub comment: String,
    /// 导入时间（Unix 秒）。serde default：前端两个视图（KeySecretView/KeyParseView）
    /// 均不含该字段（审查 C1）——缺省 0 由服务端补 now（stamp_imported_at），前端值不可信。
    #[serde(default)]
    pub imported_at: i64,
}

// 手写脱敏 Debug（照 SyncConfig 先例）：derive(Debug) 会把私钥整段展开，
// 任何 {:?}/panic/日志都可能泄密。只输出元数据与 blob 长度，绝不回显内容。
impl std::fmt::Debug for KeySecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeySecret")
            .field("format", &self.format)
            .field("algo", &self.algo)
            .field("fingerprint", &self.fingerprint)
            .field("public_key_len", &self.public_key.len())
            .field("private_blob", &"<redacted>")
            .field("comment", &self.comment)
            .field("imported_at", &self.imported_at)
            .finish()
    }
}

impl Zeroize for KeySecret {
    fn zeroize(&mut self) {
        self.format.zeroize();
        self.algo.zeroize();
        self.fingerprint.zeroize();
        self.public_key.zeroize();
        self.private_blob.zeroize();
        self.comment.zeroize();
        self.imported_at = 0;
    }
}

/// `key_parse` 的前端视图：确认解析后由前端存入 `Entry.key`（原样透传 private_blob）。
#[derive(Clone, Serialize, Deserialize)]
pub struct KeyParseView {
    pub format: String,
    pub algo: String,
    pub fingerprint: String,
    pub public_key: String,
    pub comment: String,
    pub private_blob: String,
}

// 手写脱敏 Debug（照 KeySecret 先例，审查 I-3）：derive(Debug) 会把私钥整段展开，
// 任何 {:?}/panic/日志都可能泄密。只输出 format/algo、指纹与公钥的「有无」、blob 字节数，
// 绝不含任何密钥内容。
impl std::fmt::Debug for KeyParseView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyParseView")
            .field("format", &self.format)
            .field("algo", &self.algo)
            .field("has_fingerprint", &!self.fingerprint.is_empty())
            .field("has_public_key", &!self.public_key.is_empty())
            .field("comment", &self.comment)
            .field("private_blob_len", &self.private_blob.len())
            .finish()
    }
}

impl KeySecret {
    /// 元数据视图（SafeEntry / get_entry 出口共用）：结构体无 private_blob 字段 =
    /// 编译期保证脱敏视图绝不携带密钥本体；私钥唯一明文出口是 key_export_private。
    pub fn safe_view(&self) -> crate::vault::KeySafeView {
        crate::vault::KeySafeView {
            format: self.format.clone(),
            algo: self.algo.clone(),
            fingerprint: self.fingerprint.clone(),
            public_key: self.public_key.clone(),
            comment: self.comment.clone(),
        }
    }

    /// 是否携带可导出的密钥材料。前端回显的元数据视图反序列化后 blob 为空串，
    /// 更新合并时按「未提供密钥」处理，绝不覆盖库内既有密钥。
    pub fn has_material(&self) -> bool {
        !self.private_blob.is_empty()
    }

    /// 服务端补时（审查 C1）：前端视图不含 imported_at，反序列化缺省 0、前端值不可信——
    /// 携带真实材料落库（create 挂载 / update 替换）时由服务端补当前时间。
    pub fn stamp_imported_at(&mut self) {
        if self.imported_at == 0 {
            self.imported_at = crate::vault::now_ts();
        }
    }

    /// create_entry 挂载密钥的唯一入口（审查 I1：新建一次性建条目+挂钥，不再两段写）：
    /// 携带真实材料才挂载并补时；None/空 blob 一律不挂（与 update 合并语义一致）。
    pub(crate) fn attach_key_on_create(mut entry: crate::vault::Entry, key: Option<KeySecret>) -> crate::vault::Entry {
        entry.key = match key {
            Some(mut k) if k.has_material() => {
                k.stamp_imported_at();
                Some(k)
            }
            _ => None,
        };
        entry
    }
}

/// 解析私钥文本（纯解析不落库）：
/// - OpenSSH 私钥 → 完整视图（算法/SHA256 指纹/公钥/注释 + 原样 blob）；
/// - 带口令且未提供口令 → 占位视图（algo 空、指纹为提示文案；公钥/注释仍可得自头部）；
/// - 带口令且口令正确 → 解密后完整视图；口令错误 → Err（静态文案）；
/// - 无法按 OpenSSH 解析且含 "PGP" → format:"gpg" 全空视图 + 原样 blob（前端标注）。
pub(crate) fn parse_key_text(text: &str, passphrase: Option<&str>) -> Result<KeyParseView, String> {
    if text.len() > MAX_KEY_TEXT_BYTES {
        return Err("私钥超过 64KB 上限".to_string());
    }
    // blob 恒为「原始文本字节」的 base64：带口令键原样保留加密态，导出可字节级还原
    let blob = base64::engine::general_purpose::STANDARD.encode(text.as_bytes());
    match ssh_key::PrivateKey::from_openssh(text) {
        Ok(pk) if pk.is_encrypted() => match passphrase {
            Some(pass) => {
                // ssh-key 0.6 的解密入口是 PrivateKey::decrypt（0.5 的 decrypt_with_user_data 已改名）；
                // 错误口令经 checkint 校验失败返回 Err，这里收敛为静态文案，绝不回显密钥内容
                let decrypted = pk.decrypt(pass).map_err(|_| "私钥口令错误，无法解密".to_string())?;
                Ok(ssh_view(&decrypted, blob))
            }
            // 未提供口令：绝不假装解析成功——algo 留空、指纹位放提示文案；
            // 公钥/注释取自私钥头部（非敏感），blob 保持加密原文供补口令后重解析
            None => Ok(KeyParseView {
                format: "ssh".to_string(),
                algo: String::new(),
                fingerprint: PASSPHRASE_PLACEHOLDER.to_string(),
                public_key: pk.public_key().to_openssh().unwrap_or_default(),
                comment: pk.comment().to_string(),
                private_blob: blob,
            }),
        },
        Ok(pk) => Ok(ssh_view(&pk, blob)),
        // OpenSSH 解析失败：含 "PGP" 的文本按约定返回 gpg 全空视图（前端标注暂不支持解析）；
        // 其余一律静态错误文案，不回显原始错误（防密钥片段外泄）
        Err(_) if text.contains("PGP") => Ok(KeyParseView {
            format: "gpg".to_string(),
            algo: String::new(),
            fingerprint: String::new(),
            public_key: String::new(),
            comment: String::new(),
            private_blob: blob,
        }),
        Err(_) => Err("无法识别的私钥格式（支持 OpenSSH 私钥，PGP 私钥块按 gpg 标注保存）".to_string()),
    }
}

/// OpenSSH 私钥 → 完整解析视图。ssh-key 0.6 API：
/// `algorithm().as_str()` 取算法名，`fingerprint(HashAlg::Sha256)` 的 Display 即 "SHA256:..."。
fn ssh_view(pk: &ssh_key::PrivateKey, blob: String) -> KeyParseView {
    KeyParseView {
        format: "ssh".to_string(),
        algo: pk.algorithm().as_str().to_string(),
        fingerprint: pk.fingerprint(ssh_key::HashAlg::Sha256).to_string(),
        public_key: pk.public_key().to_openssh().unwrap_or_default(),
        comment: pk.comment().to_string(),
        private_blob: blob,
    }
}

/// 导出私钥核心（供命令与测试复用）：门 → 解析目标路径 → 读取密钥材料 → base64 还原
/// → 0600 原子写 → 审计。目标路径以闭包供给：门验证通过后才解析，保存对话框与
/// export_csv_file 同序（先验证身份再弹框），也避免被拒时无谓弹框。
pub(crate) fn export_key_material(
    state: &AppState,
    entry_id: &str,
    token: Option<&str>,
    dest: impl FnOnce() -> Result<std::path::PathBuf, String>,
) -> Result<(), String> {
    // 唯一明文出口三件套之一：门（grace 0，生物验证不可用/被取消时仅接受一次性回退授权）
    super::gate::EXPORT_KEY_SECRET.require(state, token)?;
    let dest_path = dest()?;
    let mut blob = {
        let guard = state.vault.lock().unwrap();
        let v = guard.as_ref().ok_or("保险库已锁定")?;
        let secret = v
            .get(entry_id)
            .and_then(|e| e.key.as_ref())
            .ok_or("条目不含密钥材料")?;
        secret.private_blob.clone()
    };
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(blob.as_bytes())
        .map_err(|_| "密钥材料损坏（无法还原私钥字节）".to_string());
    blob.zeroize(); // 中间态即擦，落盘只走还原后的字节
    let mut bytes = decoded?;
    // 三件套之二：0600 原子写。write_atomic 对新建文件即 0600；此处再显式收紧一次，
    // 覆盖「目标文件已存在且权限更宽」的重导出场景（OpenOptions 的 mode 只作用于新建）
    let written = crate::secfs::write_atomic(&dest_path, &bytes).map(|_| {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&dest_path, std::fs::Permissions::from_mode(0o600));
        }
    });
    bytes.zeroize(); // 还原后的明文字节用毕即擦（含写失败路径，F3 同款）
    written?;
    // 三件套之三：审计只记动作，绝不落密钥片段/路径外的敏感信息
    crate::audit::audit(
        &crate::vault_dir_inner(&state.vault_path.lock().unwrap()),
        super::gate::EXPORT_KEY_SECRET.action,
        "导出私钥",
    );
    Ok(())
}

/// 解析私钥文本：纯解析不落库；成功与否都不改变保险库状态。
#[tauri::command]
pub fn key_parse(mut text: String, passphrase: Option<String>) -> Result<KeyParseView, String> {
    let result = parse_key_text(&text, passphrase.as_deref());
    // 口令与私钥原文用完即擦（blob 已按约定承载原文，命令侧不留额外明文副本）
    if let Some(mut p) = passphrase {
        p.zeroize();
    }
    text.zeroize();
    result
}

/// 保存对话框（与 export_csv_file 同款后端 rfd 模式——前端不持有路径，对话框不出应用层）。
/// OpenSSH 私钥惯例不带扩展名：默认名 id_openssh，且不设扩展名过滤（两者一致，顺手修）。
#[cfg(not(target_os = "ios"))]
fn save_key_dialog(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    super::backup::save_file(app, &[], "id_openssh")
}

#[cfg(target_os = "ios")]
fn save_key_dialog(_app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    Err("当前平台不支持导出私钥到文件".to_string())
}

/// 导出条目内私钥：应用侧唯一明文私钥出口。门在先，验证通过后才弹系统保存对话框
/// （前端不传路径；`dest_path` 仅供测试/内部直写指定，None 即走对话框）。
/// async：对话框阻塞等待用户选择，必须离开主线程（照 export_csv_file 先例）。
#[tauri::command]
pub async fn key_export_private(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    entry_id: String,
    fallback_token: Option<String>,
    dest_path: Option<String>,
) -> Result<(), String> {
    crate::touch_activity(&state);
    export_key_material(&state, &entry_id, fallback_token.as_deref(), || {
        match dest_path.as_deref().map(str::trim) {
            Some(p) if !p.is_empty() => Ok(std::path::PathBuf::from(p)),
            _ => save_key_dialog(&app),
        }
    })
}

/// 移除条目密钥材料核心（供命令与测试复用）：门 → 显式置 key=None（独立通道，
/// 绕过 update 的「None 即保留」合并语义）→ 审计。persist 与 vault-changed 广播
/// 由命令层完成（State/AppHandle 仅命令层可持有）。
pub(crate) fn remove_key_material(
    state: &AppState,
    entry_id: &str,
    token: Option<&str>,
) -> Result<(), String> {
    super::gate::REMOVE_KEY_SECRET.require(state, token)?;
    let removed = {
        let mut guard = state.vault.lock().unwrap();
        let v = guard.as_mut().ok_or("保险库已锁定")?;
        v.remove_key(entry_id)
    };
    if !removed {
        return Err("条目不存在或不含密钥材料".into());
    }
    // 审计只记动作：绝不落密钥片段/路径外的敏感信息
    crate::audit::audit(
        &crate::vault_dir_inner(&state.vault_path.lock().unwrap()),
        super::gate::REMOVE_KEY_SECRET.action,
        "移除密钥材料",
    );
    Ok(())
}

/// 移除条目上的密钥材料（Task 2）：update 的合并语义按设计绝不响应 key=None 的编辑，
/// 纯移除只能走这条显式门控通道——不提供无门移除。
#[tauri::command]
pub fn key_remove(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    entry_id: String,
    fallback_token: Option<String>,
) -> Result<(), String> {
    crate::touch_activity(&state);
    remove_key_material(&state, &entry_id, fallback_token.as_deref())?;
    crate::persist(&state)?;
    let _ = app.emit("vault-changed", ());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::{Entry, Vault};
    use std::sync::atomic::AtomicI64;
    use std::sync::{Arc, Mutex};

    fn fixture(name: &str) -> String {
        std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name),
        )
        .unwrap()
    }

    fn decode_blob(blob: &str) -> Vec<u8> {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.decode(blob).unwrap()
    }

    /// 解析视图 → 密钥材料（前端「解析确认后存入条目」路径的最小镜像）
    fn key_secret_from_view(view: &KeyParseView) -> KeySecret {
        KeySecret {
            format: view.format.clone(),
            algo: view.algo.clone(),
            fingerprint: view.fingerprint.clone(),
            public_key: view.public_key.clone(),
            private_blob: view.private_blob.clone(),
            comment: view.comment.clone(),
            imported_at: crate::vault::now_ts(),
        }
    }

    /// 把解析视图装进条目（前端导入路径的最小镜像）
    fn make_key_entry(title: &str, view: &KeyParseView) -> Entry {
        let mut e = Entry::new(
            title.to_string(),
            "key-user".to_string(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            None,
        );
        e.key = Some(key_secret_from_view(view));
        e
    }

    /// 测试态：tempdir + 可注入保险库/主密码/hello_confirm（照 gate.rs test_state 先例）。
    /// 返回 (AppState, 数据目录) 便于断言审计日志。
    fn test_state(
        hello_confirm: bool,
        vault: Option<Vault>,
        master: Option<&str>,
    ) -> (AppState, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap().keep();
        let mut settings = crate::Settings::default();
        settings.hello_confirm = hello_confirm;
        let state = AppState {
            vault_path: Mutex::new(dir.join("vault.enc")),
            settings_path: Mutex::new(dir.join("settings.json")),
            vault: Arc::new(Mutex::new(vault)),
            master: Mutex::new(master.map(|m| crate::memlock::MlockedString::new(m.to_string()))),
            settings: Mutex::new(settings),
            lockout: Mutex::new(crate::lockout::LockoutState { failed_attempts: 0, locked_until: 0 }),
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
        };
        (state, dir)
    }

    #[test]
    fn parse_ed25519_unencrypted_returns_fingerprint_and_algo() {
        let original = fixture("ed25519_test");
        let view = parse_key_text(&original, None).unwrap();
        assert_eq!(view.format, "ssh");
        assert_eq!(view.algo, "ssh-ed25519");
        assert!(view.fingerprint.starts_with("SHA256:"), "指纹应为 SHA256 格式: {}", view.fingerprint);
        assert_eq!(view.comment, "cipher-test");
        assert!(view.public_key.starts_with("ssh-ed25519 "), "公钥应为 OpenSSH 单行: {}", view.public_key);
        // blob 解码后与原私钥文件字节一致（导出可字节级还原的前提）
        assert_eq!(decode_blob(&view.private_blob), original.as_bytes());
    }

    #[test]
    fn parse_rsa_with_passphrase_two_paths() {
        let text = fixture("rsa_test");

        // 路径一：不提供口令 → 占位视图（algo 空、指纹为「口令保护」提示），blob 仍为原文
        let no_pass = parse_key_text(&text, None).unwrap();
        assert_eq!(no_pass.format, "ssh");
        assert_eq!(no_pass.algo, "", "未提供口令时不得谎称已解析出算法");
        assert!(no_pass.fingerprint.contains("口令保护"), "指纹位应为占位提示: {}", no_pass.fingerprint);
        assert!(!no_pass.fingerprint.starts_with("SHA256:"));
        assert_eq!(decode_blob(&no_pass.private_blob), text.as_bytes(), "带口令键必须原样保留加密态");

        // 路径二：提供正确口令 → 完整视图
        let with_pass = parse_key_text(&text, Some("testpass")).unwrap();
        assert_eq!(with_pass.algo, "ssh-rsa");
        assert!(with_pass.fingerprint.starts_with("SHA256:"), "解密后应算出 SHA256 指纹: {}", with_pass.fingerprint);
        assert_eq!(with_pass.comment, "cipher-rsa");
        assert_eq!(decode_blob(&with_pass.private_blob), text.as_bytes());

        // 错误口令 → Err（静态文案，不得含密钥片段）
        let err = parse_key_text(&text, Some("wrong-pass")).unwrap_err();
        assert!(!err.contains("OPENSSH"), "错误文案不得含密钥片段: {err}");
        assert!(!text.contains(&err), "错误文案不得含密钥片段: {err}");
    }

    #[test]
    fn roundtrip_import_export_bytes_identical() {
        let original = fixture("ed25519_test");
        let view = parse_key_text(&original, None).unwrap();

        // 存库路径（审查 I-1d）：先建无密钥条目（create 语义），再经 update 合并挂上密钥
        // ——与前端「创建后导入」的真实路径一致，锁死 Vault::update 的替换语义
        let mut entry = Entry::new(
            "服务器".to_string(),
            "key-user".to_string(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            None,
        );
        let id = entry.id.clone();
        let mut vault = Vault::new();
        vault.add(entry);
        let mut with_key = vault.get(&id).unwrap().clone();
        with_key.key = Some(key_secret_from_view(&view));
        assert!(vault.update(with_key), "update 应命中既有条目");
        assert!(vault.get(&id).unwrap().key.as_ref().unwrap().has_material(), "挂载后应带密钥材料");

        // 照 vault.rs 往返模式：真实持久化路径（加密落盘 → 解密加载）
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.enc");
        crate::vault::save_vault_file(&path, &vault, "master-A1b2").unwrap();
        let loaded = crate::vault::load_vault_file(&path, "master-A1b2").unwrap();
        let secret = loaded.get(&id).unwrap().key.as_ref().expect("密钥材料应随 Vault 往返保留");
        assert_eq!(decode_blob(&secret.private_blob), original.as_bytes());

        // 再经导出核心落盘（blob 取自库内条目，非参数）→ 文件字节 == 原私钥文件
        let (state, sdir) = test_state(false, Some(loaded), Some("master-A1b2"));
        let dest = sdir.join("id_ed25519_export");
        export_key_material(&state, &id, None, || Ok(dest.clone())).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), original.as_bytes(), "导出必须字节级还原");
        // 落盘权限 0600
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&dest).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "导出的私钥必须 0600");
        }
    }

    #[test]
    fn get_entry_full_view_excludes_private_blob() {
        // 审查 I-1a：get_entry 出口只给 KeySafeView 元数据，绝不携带 blob——
        // 否则 update_entry 整体替换会迫使前端明文往返私钥
        let original = fixture("ed25519_test");
        let view = parse_key_text(&original, None).unwrap();
        let entry = make_key_entry("服务器", &view);
        let id = entry.id.clone();
        let mut vault = Vault::new();
        vault.add(entry);
        let (state, _dir) = test_state(false, Some(vault), Some("master-A1b2"));

        let full = super::super::vault::entry_full_view(&state, &id, None).unwrap();
        assert!(full.entry.key.is_none(), "完整条目出口不得携带密钥材料");
        let view = full.key.as_ref().expect("应带元数据视图");
        assert_eq!(view.format, "ssh");
        assert_eq!(view.algo, "ssh-ed25519");
        assert!(view.fingerprint.starts_with("SHA256:"));
        let json = serde_json::to_string(&full).unwrap();
        assert!(!json.contains("private_blob"), "get_entry 序列化面不得出现 blob 字段: {json}");
        assert!(!json.contains("OPENSSH"), "get_entry 序列化面不得泄漏密钥内容: {json}");
        // 不存在的条目照旧报错
        assert!(super::super::vault::entry_full_view(&state, "ghost", None).is_err());
    }

    #[test]
    fn update_merge_preserves_key_on_metadata_echo() {
        // 审查 I-1b：编辑往返（key=None / 空 blob 元数据回显）不得抹掉库内密钥；
        // 仅携带真实 blob 的导入路径才替换
        let original = fixture("ed25519_test");
        let view = parse_key_text(&original, None).unwrap();
        let entry = make_key_entry("服务器", &view);
        let id = entry.id.clone();
        let mut vault = Vault::new();
        vault.add(entry);
        let stored_blob = vault.get(&id).unwrap().key.as_ref().unwrap().private_blob.clone();

        // 1) key=None（前端编辑未携带密钥）→ 保留
        let mut edit = vault.get(&id).unwrap().clone();
        edit.key = None;
        edit.title = "服务器-改名".into();
        assert!(vault.update(edit));
        assert_eq!(
            vault.get(&id).unwrap().key.as_ref().unwrap().private_blob,
            stored_blob,
            "key=None 的编辑不得抹掉既有密钥"
        );

        // 2) get_entry 元数据回显（KeySafeView 形状反序列化为空 blob）→ 保留
        let mut echo = vault.get(&id).unwrap().clone();
        echo.key = Some(KeySecret {
            private_blob: String::new(),
            ..echo.key.clone().unwrap()
        });
        assert!(!echo.key.as_ref().unwrap().has_material());
        assert!(vault.update(echo));
        assert_eq!(
            vault.get(&id).unwrap().key.as_ref().unwrap().private_blob,
            stored_blob,
            "空 blob 回显不得抹掉既有密钥"
        );

        // 3) 携带真实 blob 的导入 → 替换
        let rsa_text = fixture("rsa_test");
        let rsa_view = parse_key_text(&rsa_text, Some("testpass")).unwrap();
        let mut reimport = vault.get(&id).unwrap().clone();
        reimport.key = Some(key_secret_from_view(&rsa_view));
        assert!(vault.update(reimport));
        let replaced = vault.get(&id).unwrap().key.as_ref().unwrap();
        assert_ne!(replaced.private_blob, stored_blob, "真实导入应替换密钥");
        assert_eq!(decode_blob(&replaced.private_blob), rsa_text.as_bytes());
    }

    #[test]
    fn export_requires_gate_token_and_is_one_shot() {
        let original = fixture("ed25519_test");
        let view = parse_key_text(&original, None).unwrap();
        let entry = make_key_entry("服务器", &view);
        let id = entry.id.clone();
        let mut vault = Vault::new();
        vault.add(entry);
        // hello_confirm 开启：门走生物验证 → 不可用时仅接受一次性回退授权。
        // 测试用 ForceBiometricFail 短路真实生物验证（macOS 会弹 Touch ID 阻塞 60s），
        // 使 Gate::require 恰好走「验证失败 → 消费回退授权」的生产分支。
        let (state, dir) = test_state(true, Some(vault), Some("master-A1b2"));
        let dest = dir.join("exported.key");
        let _bio_fail = crate::commands::unlock::ForceBiometricFail::on();

        // 无 token → 生物门拒绝，错误带稳定前缀，且不落盘
        let err = export_key_material(&state, &id, None, || Ok(dest.clone())).unwrap_err();
        assert!(
            err.starts_with(crate::commands::gate::BIOMETRIC_ERROR_PREFIX),
            "门拒绝错误必须带 [biometric] 前缀: {err}"
        );
        assert!(!dest.exists(), "被拒绝的导出不得落盘");

        // request_sensitive_fallback 同源签发（按 action 绑定）→ 携带正确 token → Ok
        let token = crate::commands::gate::issue_fallback_token(
            &state,
            crate::commands::gate::EXPORT_KEY_SECRET.action,
            "master-A1b2".to_string(),
        )
        .expect("登记后的动作应可签发回退授权");
        export_key_material(&state, &id, Some(&token), || Ok(dest.clone())).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), original.as_bytes());

        // 同 token 二次 → Err（one-shot）；令牌错误非生物失败，不带前缀即证明不回退生物验证
        let err2 = export_key_material(&state, &id, Some(&token), || Ok(dest.clone())).unwrap_err();
        assert!(
            !err2.starts_with(crate::commands::gate::BIOMETRIC_ERROR_PREFIX),
            "消费后的令牌不得复用,且不回退生物验证(非前缀错误): {err2}"
        );

        // 审计留痕，且不含任何密钥片段
        let log = std::fs::read_to_string(dir.join("audit.log")).unwrap_or_default();
        assert!(log.contains("export_key_secret"), "导出必须审计留痕: {log}");
        assert!(!log.contains("OPENSSH"), "审计不得含密钥片段: {log}");
        assert!(!log.contains(&token), "审计不得含回退令牌: {log}");
    }

    #[test]
    fn blob_over_64kb_rejected() {
        let big = "x".repeat(MAX_KEY_TEXT_BYTES + 1);
        let err = parse_key_text(&big, None).unwrap_err();
        assert!(err.contains("私钥超过 64KB 上限"), "实际错误: {err}");
    }

    #[test]
    fn old_vault_json_without_key_field_deserializes_none() {
        // 既有最小 Vault JSON 字面量（无 key 字段）→ 零迁移直接兼容，entry.key = None
        let json = r#"{"entries":[{"id":"x","title":"t","username":"u","password":"p","url":"","notes":"","category":"","categories":[],"created_at":0,"updated_at":0}]}"#;
        let v = Vault::from_json(json).unwrap();
        assert_eq!(v.entries.len(), 1);
        assert!(v.entries[0].key.is_none());
    }

    #[test]
    fn safe_view_exposes_public_key_but_never_blob() {
        // Task 2：元数据视图带公钥（公开材料，前端复制无门），blob 永不出视图
        let original = fixture("ed25519_test");
        let view = parse_key_text(&original, None).unwrap();
        let secret = key_secret_from_view(&view);
        let safe = secret.safe_view();
        assert_eq!(safe.public_key, view.public_key);
        assert_eq!(safe.algo, "ssh-ed25519");
        let json = serde_json::to_string(&safe).unwrap();
        assert!(!json.contains("private_blob"), "KeySafeView 序列化面不得出现 blob 字段: {json}");
        assert!(!json.contains("OPENSSH"), "KeySafeView 序列化面不得泄漏密钥内容: {json}");
    }

    #[test]
    fn key_remove_requires_gate_and_clears_material_with_token() {
        let original = fixture("ed25519_test");
        let view = parse_key_text(&original, None).unwrap();
        let entry = make_key_entry("服务器", &view);
        let id = entry.id.clone();
        let mut vault = Vault::new();
        vault.add(entry);
        // hello_confirm 开启 + 生物验证短路：门走「验证失败 → 消费回退授权」生产分支
        let (state, dir) = test_state(true, Some(vault), Some("master-A1b2"));
        let _bio_fail = crate::commands::unlock::ForceBiometricFail::on();

        // 门拒：无 token → [biometric] 前缀错误，密钥原封不动
        let err = remove_key_material(&state, &id, None).unwrap_err();
        assert!(
            err.starts_with(crate::commands::gate::BIOMETRIC_ERROR_PREFIX),
            "门拒绝错误必须带 [biometric] 前缀: {err}"
        );
        assert!(
            state.vault.lock().unwrap().as_ref().unwrap().get(&id).unwrap().key.as_ref().unwrap().has_material(),
            "被拒绝的移除不得触碰密钥"
        );

        // 移除动作未获授权时不得留痕（审计只记已执行的动作）
        let log_before = std::fs::read_to_string(dir.join("audit.log")).unwrap_or_default();
        assert!(!log_before.contains("key_remove"));

        // 门放：绑定 key_remove 动作的一次性回退授权 → 移除成功
        let token = crate::commands::gate::issue_fallback_token(
            &state,
            crate::commands::gate::REMOVE_KEY_SECRET.action,
            "master-A1b2".to_string(),
        )
        .expect("登记后的动作应可签发回退授权");
        remove_key_material(&state, &id, Some(&token)).unwrap();
        let cleared = state.vault.lock().unwrap();
        assert!(cleared.as_ref().unwrap().get(&id).unwrap().key.is_none(), "移除后条目不得再携带密钥");

        // 令牌一次性：二次使用被拒；令牌错误非生物失败，不带前缀即证明不回退生物验证
        let err2 = remove_key_material(&state, &id, Some(&token)).unwrap_err();
        assert!(!err2.starts_with(crate::commands::gate::BIOMETRIC_ERROR_PREFIX), "消费后的令牌不得复用: {err2}");

        // 审计留痕且不含密钥片段/令牌
        let log = std::fs::read_to_string(dir.join("audit.log")).unwrap_or_default();
        assert!(log.contains("key_remove"), "移除必须审计留痕: {log}");
        assert!(!log.contains("OPENSSH"), "审计不得含密钥片段: {log}");
        assert!(!log.contains(&token), "审计不得含回退令牌: {log}");
        drop(cleared);
        drop(_bio_fail);

        // 移除结果随持久化往返（save/load 后仍为 None——老库文件迁移回写不复活密钥）
        let final_vault = state.vault.lock().unwrap().clone().unwrap();
        let path = dir.join("vault.enc");
        crate::vault::save_vault_file(&path, &final_vault, "master-A1b2").unwrap();
        let loaded = crate::vault::load_vault_file(&path, "master-A1b2").unwrap();
        assert!(loaded.get(&id).unwrap().key.is_none(), "持久化往返后密钥不得复活");
    }

    #[test]
    fn remove_key_on_entry_without_key_is_noop_error() {
        let entry = Entry::new(
            "普通条目".to_string(),
            "u".to_string(),
            "p".to_string(),
            String::new(),
            String::new(),
            String::new(),
            None,
        );
        let id = entry.id.clone();
        let mut vault = Vault::new();
        vault.add(entry);
        let (state, _dir) = test_state(false, Some(vault), Some("master-A1b2"));
        // hello_confirm 关闭恒放行：无密钥条目 → 显式报错（而非静默成功）
        let err = remove_key_material(&state, &id, None).unwrap_err();
        assert!(err.contains("不含密钥"), "实际错误: {err}");
    }

    #[test]
    fn frontend_ipc_payloads_with_key_views_deserialize_and_stamp() {
        // 审查 C1 回归锁：真实 IPC 边界探针——载荷与前端 types.ts 视图逐字段一致
        //（KeySecretView / KeyParseView 均无 imported_at），反序列化必须通过且语义正确。
        let metadata_key = serde_json::json!({
            "format": "ssh", "algo": "ssh-ed25519",
            "fingerprint": "SHA256:AbCdEfGh12345678",
            "public_key": "ssh-ed25519 AAAA cipher-test",
            "comment": "cipher-test"
        });
        // 编辑回传（update_entry 的 entry 参数）：完整条目字段 + key 元数据视图
        let update_payload = serde_json::json!({
            "id": "entry-1", "title": "服务器", "username": "deploy", "password": "pw",
            "url": "", "notes": "", "entry_type": "login",
            "categories": [], "created_at": 0, "updated_at": 0,
            "totp_secret": null, "password_changed_at": 0, "password_history": [],
            "last_used_at": 0, "favorite": false, "deleted_at": null,
            "custom_fields": [], "passkeys": [],
            "key": metadata_key.clone()
        });
        let entry: Entry = serde_json::from_value(update_payload).unwrap();
        let echoed = entry.key.expect("key 元数据视图应反序列化成功（C1 前此处报 missing imported_at）");
        assert!(!echoed.has_material(), "元数据视图无 blob → 合并按「未提供密钥」处理");
        assert_eq!(echoed.imported_at, 0, "视图缺 imported_at → serde default 补 0");

        // 新建挂钥（create_entry 的 key 参数）：解析视图含 private_blob、无 imported_at
        let parse_key = serde_json::json!({
            "format": "ssh", "algo": "ssh-rsa",
            "fingerprint": "SHA256:ZZZZ99998888",
            "public_key": "ssh-rsa AAAA cipher-rsa",
            "comment": "cipher-rsa",
            "private_blob": "QUJDREVGRw=="
        });
        let secret: KeySecret = serde_json::from_value(parse_key.clone()).unwrap();
        assert!(secret.has_material());
        assert_eq!(secret.imported_at, 0, "解析视图无 imported_at → 缺省 0，前端值不可信");

        // 语义一：create 挂载（审查 I1 的一次性路径）→ 服务端补时
        let e0 = Entry::new(
            "服务器".to_string(),
            "deploy".to_string(),
            "pw".to_string(),
            String::new(),
            String::new(),
            String::new(),
            None,
        );
        let id = e0.id.clone();
        let mounted = KeySecret::attach_key_on_create(e0, Some(secret));
        let stamp = mounted.key.as_ref().unwrap().imported_at;
        assert!(stamp > 0, "create 挂载应由服务端补 imported_at，而非落库 0");

        // 语义二：update 替换路径（真实 blob + imported_at 0）→ 同样服务端补时
        let mut vault = Vault::new();
        vault.add(mounted);
        let again: KeySecret = serde_json::from_value(parse_key).unwrap();
        let mut replace = vault.get(&id).unwrap().clone();
        replace.key = Some(again);
        assert!(vault.update(replace));
        let stored = vault.get(&id).unwrap().key.as_ref().unwrap();
        assert!(stored.has_material());
        assert!(stored.imported_at >= stamp, "替换路径也必须服务端补时，不得落库 0");

        // 语义三：元数据回显（编辑往返）→ 保留库内密钥与其原 stamp
        let before = vault.get(&id).unwrap().key.clone().unwrap();
        let echo: Entry = serde_json::from_value(
            serde_json::json!({ "id": id, "title": "改名", "username": "", "password": "",
                "url": "", "notes": "", "categories": [], "created_at": 0, "updated_at": 0,
                "key": metadata_key }),
        ).unwrap();
        assert!(vault.update(echo));
        let preserved = vault.get(&id).unwrap().key.as_ref().unwrap();
        assert!(preserved.has_material(), "回显不得抹掉既有密钥");
        assert_eq!(preserved.imported_at, before.imported_at, "回显不得重置导入时间");
    }
}
