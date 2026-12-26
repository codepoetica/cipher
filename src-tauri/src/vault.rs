use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};
use thiserror::Error;
use zeroize::{Zeroize, Zeroizing};

#[derive(Debug, Error)]
pub enum VaultError {
    #[error(transparent)]
    Crypto(#[from] crate::crypto::CryptoError),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Utf8(#[from] std::str::Utf8Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub fn now_ts() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PasswordRecord {
    pub password: String,
    pub changed_at: i64,
}

/// 每条目保留的历史密码上限
pub const MAX_PASSWORD_HISTORY: usize = 10;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CustomField {
    pub label: String,
    pub value: String,
    #[serde(rename = "field_type")]
    pub field_type: String,
}

/// Passkey 凭证元数据（仅公钥台账；私钥存在于平台认证器内，本应用无从导出）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PasskeyRecord {
    /// 凭据 ID（base64url，网站下发）
    pub credential_id: String,
    /// 依赖方域名（如 example.com）
    pub rp_id: String,
    #[serde(default)]
    pub rp_name: Option<String>,
    /// 用户句柄（base64url）
    pub user_handle: String,
    /// 凭据公钥（base64url COSE），非敏感
    pub public_key: String,
    #[serde(default)]
    pub created_at: i64,
    #[serde(default)]
    pub last_used_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Entry {
    pub id: String,
    pub title: String,
    pub username: String,
    pub password: String,
    pub url: String,
    pub notes: String,
    /// 条目类型：""/login=登录、note=安全笔记、card=银行卡、identity=身份信息。
    /// 旧库文件缺省 "" = 登录；未知值按登录处理（前向兼容，防御性）。
    #[serde(default)]
    pub entry_type: String,
    /// 遗留单分类字段：仅为兼容旧库文件；多分类以 categories 为准
    #[serde(default)]
    pub category: String,
    /// 多分类（主分类语义：分类筛选/统计按此数组）
    #[serde(default)]
    pub categories: Vec<String>,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(default)]
    pub totp_secret: Option<String>,
    /// TOTP 哈希算法（"SHA1"/"SHA256"/"SHA512"，None = SHA1）
    #[serde(default)]
    pub totp_algorithm: Option<String>,
    /// TOTP 码位数（None = 6）
    #[serde(default)]
    pub totp_digits: Option<u32>,
    /// TOTP 步长秒数（None = 30）
    #[serde(default)]
    pub totp_period: Option<u64>,
    #[serde(default)]
    pub password_changed_at: i64,
    #[serde(default)]
    pub password_history: Vec<PasswordRecord>,
    /// 星标收藏（置顶优先）
    #[serde(default)]
    pub favorite: bool,
    /// 软删除时间：Some 表示在垃圾箱中
    #[serde(default)]
    pub deleted_at: Option<i64>,
    /// 最后使用时间（复制密码/TOTP 时刷新，0 = 从未使用过）
    #[serde(default)]
    pub last_used_at: i64,
    /// 自定义字段
    #[serde(default)]
    pub custom_fields: Vec<CustomField>,
    /// Passkey 公钥元数据台账（私钥在平台认证器内，应用不保存）
    #[serde(default)]
    pub passkeys: Vec<PasskeyRecord>,
    /// SSH/GPG 密钥材料（2026-08-28 密钥柜）；随 Vault 加密，锁定统一擦除。
    /// 旧库 JSON 无此字段 → serde default 兼容为 None，零迁移。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<crate::commands::keys::KeySecret>,
}

impl Entry {
    pub fn new(
        title: String,
        username: String,
        password: String,
        url: String,
        notes: String,
        category: String,
        totp_secret: Option<String>,
    ) -> Self {
        let now = now_ts();
        Entry {
            id: uuid::Uuid::new_v4().to_string(),
            title,
            username,
            password,
            url,
            notes,
            categories: if category.is_empty() { Vec::new() } else { vec![category.clone()] },
            category,
            entry_type: String::new(),
            created_at: now,
            updated_at: now,
            totp_secret,
            totp_algorithm: None,
            totp_digits: None,
            totp_period: None,
            password_changed_at: now,
            password_history: Vec::new(),
            favorite: false,
            deleted_at: None,
            last_used_at: 0,
            custom_fields: Vec::new(),
            passkeys: Vec::new(),
            key: None,
        }
    }

    pub fn touch(&mut self) {
        self.updated_at = now_ts();
    }

    /// 刷新最后使用时间（复制密码/TOTP 时调用，不触发 updated_at 变化避免干扰排序）
    pub fn touch_used(&mut self) {
        self.last_used_at = now_ts();
    }

    /// 设置新密码：当前密码入历史（保留最近 N 条，超限从最旧裁剪）；
    /// 若新密码已在历史中则移除该条（恢复场景下当前密码不出现在历史列表）。
    pub fn set_password(&mut self, new_pw: &str) {
        if self.password == new_pw {
            return;
        }
        self.password_history
            .push(PasswordRecord {
                password: self.password.clone(),
                changed_at: self.password_changed_at,
            });
        if self.password_history.len() > MAX_PASSWORD_HISTORY {
            let overflow = self.password_history.len() - MAX_PASSWORD_HISTORY;
            self.password_history.drain(0..overflow);
        }
        self.password_history.retain(|r| r.password != new_pw);
        self.password = new_pw.to_string();
        self.password_changed_at = now_ts();
    }

    /// 遗留兼容：category 字段始终与首个分类同步（nm.rs/旧格式读者依赖该字段）
    pub fn sync_category_legacy(&mut self) {
        self.category = self.categories.first().cloned().unwrap_or_default();
    }

    /// 转换为 SafeEntry（脱敏 password/totp 字段）
    pub fn to_safe(&self) -> SafeEntry {
        let mask = |s: &str| if s.is_empty() { s.to_string() } else { "••••••".to_string() };
        SafeEntry {
            id: self.id.clone(),
            title: self.title.clone(),
            username: self.username.clone(),
            url: self.url.clone(),
            notes: self.notes.clone(),
            entry_type: self.entry_type.clone(),
            created_at: self.created_at,
            updated_at: self.updated_at,
            last_used_at: self.last_used_at,
            password_changed_at: self.password_changed_at,
            deleted_at: self.deleted_at,
            favorite: self.favorite,
            categories: self.categories.clone(),
            custom_fields: self.custom_fields.iter().map(|cf| SafeCustomField {
                label: cf.label.clone(),
                value: if cf.field_type == "password" { mask(&cf.value) } else { cf.value.clone() },
                field_type: cf.field_type.clone(),
            }).collect(),
            passkeys: self.passkeys.clone(),
            // 密钥材料只暴露非敏感元数据（KeySafeView 无 private_blob 字段 = 编译期保证），
            // 明文/密文本体唯一出口是 gated key_export_private
            key: self.key.as_ref().map(|k| k.safe_view()),
            password_history: self.password_history.iter().map(|ph| PasswordRecord {
                password: mask(&ph.password),
                changed_at: ph.changed_at,
            }).collect(),
            // 只暴露「是否存在」布尔，不暴露密钥本身（列表/统计用于 TOTP 徽章计数）
            has_totp: !self.totp_secret.as_deref().unwrap_or("").is_empty(),
        }
    }
}

/// 安全导出条目（不含 password/totp_secret 等敏感字段，供前端搜索/列表渲染）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SafeEntry {
    pub id: String,
    pub title: String,
    pub username: String,
    pub url: String,
    pub notes: String,
    pub entry_type: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub last_used_at: i64,
    pub password_changed_at: i64,
    /// 垃圾箱条目的删除时间（垃圾箱列表「删除于」展示用）
    pub deleted_at: Option<i64>,
    pub favorite: bool,
    pub categories: Vec<String>,
    pub custom_fields: Vec<SafeCustomField>,
    pub passkeys: Vec<PasskeyRecord>,
    pub password_history: Vec<PasswordRecord>, // 密码 = "••••••"
    /// 是否配置了 TOTP 密钥（仅布尔，不暴露密钥）
    pub has_totp: bool,
    /// SSH/GPG 密钥元数据视图（2026-08-28 密钥柜）：仅 format/algo/fingerprint/comment，
    /// 结构体无 private_blob 字段 = 编译期保证脱敏视图绝不携带密钥本体
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<KeySafeView>,
}

/// SafeEntry 上的密钥元数据视图：绝不包含 private_blob（明文/密文本体不出此视图）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct KeySafeView {
    /// "ssh" | "gpg"
    pub format: String,
    /// SSH 算法名；带口令未解析时为空串
    pub algo: String,
    /// "SHA256:..." 指纹；带口令未解析时为占位文案
    pub fingerprint: String,
    /// OpenSSH 公钥单行文本（公开材料，前端「复制公钥」直用；gpg 为空串）。
    /// Task 2 补充：公开材料无泄，卡片复制无需任何门。
    #[serde(default)]
    pub public_key: String,
    /// 密钥注释
    pub comment: String,
}

/// 安全自定义字段（值脱敏）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SafeCustomField {
    pub label: String,
    /// 值：非 password 类型透传，password 类型 = "••••••"
    pub value: String,
    pub field_type: String,
}

/// 紧急恢复码：只存盐+哈希，原文仅生成时展示一次（存独立文件，主密码遗忘时仍可校验）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RecoveryCode {
    pub salt: String,
    pub hash: String,
    pub created_at: i64,
    /// 哈希算法：None/缺省 = 遗留 SHA-256；Some("argon2id") = Argon2id（hash 存 PHC 字符串）。
    /// 旧文件无此字段，靠 #[serde(default)] 兼容；旧码无明文无法重哈希，保持 SHA-256 直至消费。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub algo: Option<String>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Vault {
    pub entries: Vec<Entry>,
    /// NAS WebDAV 同步配置（spec 2026-08-27）：含 WebDAV 凭据，随 Vault 加密落盘，
    /// 锁定随 Vault 一起 zeroize；旧库文件无此字段，serde default 兼容为 None
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync: Option<crate::sync::SyncConfig>,
    /// 异地备份配置（备份异地化 spec 2026-08-28）：独立于同步配置的完整一套 WebDAV 凭据，
    /// 随 Vault 加密落盘，锁定随 Vault 一起 zeroize；旧库文件无此字段，serde default 兼容为 None
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offsite: Option<crate::offsite::OffsiteConfig>,
}

/// 锁定时擦除明文：密码、历史密码、TOTP 密钥逐位清零，防内存转储残留
impl Zeroize for PasswordRecord {
    fn zeroize(&mut self) {
        self.password.zeroize();
    }
}

impl Zeroize for Entry {
    fn zeroize(&mut self) {
        self.password.zeroize();
        self.password_history.zeroize();
        if let Some(s) = self.totp_secret.as_mut() {
            s.zeroize();
        }
        // 密钥材料（含私钥 blob）随锁定逐位擦除；Vault::zeroize 经 entries.zeroize() 统一触达
        if let Some(k) = self.key.as_mut() {
            k.zeroize();
        }
        self.key = None;
    }
}

impl Zeroize for Vault {
    fn zeroize(&mut self) {
        self.entries.zeroize();
        // 同步配置含 WebDAV 密码明文，随锁定/退出一起逐位擦除
        if let Some(s) = self.sync.as_mut() {
            s.zeroize();
        }
        self.sync = None;
        // 异地备份配置同理（独立一套 WebDAV 凭据）
        if let Some(o) = self.offsite.as_mut() {
            o.zeroize();
        }
        self.offsite = None;
    }
}

impl Vault {
    pub fn new() -> Self {
        Vault { entries: Vec::new(), sync: None, offsite: None }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap()
    }

    pub fn from_json(s: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(s)
    }

    pub fn get(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }

    pub fn add(&mut self, entry: Entry) {
        self.entries.push(entry);
    }

    pub fn update(&mut self, mut entry: Entry) -> bool {
        if let Some(existing) = self.entries.iter_mut().find(|e| e.id == entry.id) {
            // 密钥材料合并（密钥柜 2026-08-28，审查 I-1）：完整明文读取出口已把 key 降级为
            // KeySafeView（无 private_blob），前端编辑往返不再携带密钥本体——请求 key 为 None
            // 或「空 blob 的元数据回显」时保留库内既有密钥，防止整体替换把密钥静默抹掉；
            // 仅 Some(含真实 blob) 的导入路径才替换，且 imported_at 缺省(0)由服务端补时（审查 C1）。
            entry.key = match entry.key {
                Some(mut k) if k.has_material() => {
                    k.stamp_imported_at();
                    Some(k)
                }
                _ => existing.key.clone(),
            };
            if existing.password != entry.password {
                // 密码变更：旧密码入历史（保留最近 N 条），刷新 changed_at
                existing.set_password(&entry.password);
            }
            let mut updated = entry;
            // 沿用已有 changed_at（set_password 已刷新；未变分支沿用旧值），
            // 避免被前端回传的旧值覆盖
            updated.password_changed_at = existing.password_changed_at;
            updated.password_history = std::mem::take(&mut existing.password_history);
            *existing = updated;
            true
        } else {
            false
        }
    }

    /// 批量改密码：对每个存在的未删除条目设置新密码（各自记历史），返回实际更新条数
    pub fn update_passwords(&mut self, ids: &[String], new_pw: &str) -> usize {
        let mut n = 0;
        for id in ids {
            if let Some(e) = self.entries.iter_mut().find(|e| e.id == *id && e.deleted_at.is_none()) {
                if e.password != new_pw {
                    e.set_password(new_pw);
                    e.touch();
                    n += 1;
                }
            }
        }
        n
    }

    /// 显式移除条目密钥材料（密钥柜 2026-08-28 Task 2）：update 的合并语义（审查 I-1）
    /// 对 key=None 的编辑请求一律保留既有密钥——纯移除必须走这条独立通道，
    /// 仅供门控 key_remove 命令调用。返回是否确有移除（条目存在且原本携带密钥）；
    /// 摘下的密钥即逐位擦除。
    pub fn remove_key(&mut self, id: &str) -> bool {
        if let Some(e) = self.entries.iter_mut().find(|e| e.id == id) {
            if let Some(mut k) = e.key.take() {
                k.zeroize();
                e.touch();
                return true;
            }
        }
        false
    }

    pub fn delete(&mut self, id: &str) -> bool {
        let before = self.entries.len();
        self.entries.retain(|e| e.id != id);
        self.entries.len() != before
    }

    pub fn search(&self, query: &str) -> Vec<&Entry> {
        let q = query.to_lowercase();
        self.entries
            .iter()
            .filter(|e| {
                e.title.to_lowercase().contains(&q)
                    || e.username.to_lowercase().contains(&q)
                    || e.url.to_lowercase().contains(&q)
                    || e.notes.to_lowercase().contains(&q)
                    // V49：password 型自定义字段值不参与搜索——能搜到掩码等于泄露
                    // 存在性 + 内容（掩码语义的搜索旁路）；label 仍可搜
                    || e.custom_fields.iter().any(|f| f.field_type != "password" && f.value.to_lowercase().contains(&q))
                    || e.custom_fields.iter().any(|f| f.label.to_lowercase().contains(&q))
                    || e.categories.iter().any(|c| c.to_lowercase().contains(&q))
            })
            .collect()
    }

    pub fn categories(&self) -> Vec<String> {
        let mut set: Vec<String> = self
            .entries
            .iter()
            .flat_map(|e| e.categories.iter().cloned())
            .filter(|c| !c.is_empty())
            .collect();
        set.sort();
        set.dedup();
        set
    }

    /// 可见条目（不含垃圾箱），星标优先、最近更新在前
    pub fn visible_entries(&self) -> Vec<&Entry> {
        let mut list: Vec<&Entry> = self.entries.iter().filter(|e| e.deleted_at.is_none()).collect();
        list.sort_by(|a, b| b.favorite.cmp(&a.favorite).then(b.updated_at.cmp(&a.updated_at)));
        list
    }

    /// 垃圾箱条目（按删除时间倒序）
    pub fn trash_entries(&self) -> Vec<&Entry> {
        let mut list: Vec<&Entry> = self.entries.iter().filter(|e| e.deleted_at.is_some()).collect();
        list.sort_by(|a, b| b.deleted_at.cmp(&a.deleted_at));
        list
    }

    /// 软删除：移入垃圾箱（已在垃圾箱则物理删除）
    pub fn soft_delete(&mut self, id: &str) -> bool {
        if let Some(e) = self.entries.iter_mut().find(|e| e.id == id) {
            if e.deleted_at.is_none() {
                e.deleted_at = Some(now_ts());
                true
            } else {
                self.entries.retain(|e| e.id != id);
                true
            }
        } else {
            false
        }
    }

    /// 从垃圾箱恢复
    pub fn restore(&mut self, id: &str) -> bool {
        if let Some(e) = self.entries.iter_mut().find(|e| e.id == id) {
            e.deleted_at = None;
            e.touch();
            true
        } else {
            false
        }
    }

    /// 物理删除
    pub fn purge(&mut self, id: &str) -> bool {
        self.delete(id)
    }

    /// 清空垃圾箱，返回删除数量
    pub fn purge_trash(&mut self) -> usize {
        let before = self.entries.len();
        self.entries.retain(|e| e.deleted_at.is_none());
        before - self.entries.len()
    }

    /// 刷新最后使用时间，返回是否找到条目
    pub fn touch_used(&mut self, id: &str) -> bool {
        if let Some(e) = self.entries.iter_mut().find(|e| e.id == id && e.deleted_at.is_none()) {
            e.touch_used();
            true
        } else {
            false
        }
    }

    /// 设置星标
    pub fn set_favorite(&mut self, id: &str, favorite: bool) -> bool {
        if let Some(e) = self.entries.iter_mut().find(|e| e.id == id && e.deleted_at.is_none()) {
            e.favorite = favorite;
            e.touch();
            true
        } else {
            false
        }
    }

    /// 老库迁移：category → categories（幂等，categories 非空时不动）
    pub fn migrate_categories(&mut self) {
        for e in &mut self.entries {
            if e.categories.is_empty() && !e.category.is_empty() {
                e.categories = vec![e.category.clone()];
            }
            e.sync_category_legacy();
        }
    }
}

/// V05：全进程串行化 vault 文件写入。唯一 tmp 名已防止并发写互相截断，
/// 此锁是双保险——保证「加密→rename」整体串行，落盘语义为最后完成的完整快照。
/// 覆盖 persist / 改密 / 解锁重存 / 恢复码改密全部四条写入路径。
static VAULT_SAVE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn save_vault_file(
    path: &std::path::Path,
    vault: &Vault,
    password: &str,
) -> Result<(), VaultError> {
    let _guard = VAULT_SAVE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let json = Zeroizing::new(vault.to_json());
    let encrypted = crate::crypto::encrypt_vault(json.as_bytes(), password)?;
    // F37/F40：原子写 + 0600 + fsync（VaultError 无 From<String>，用 Io 包装）
    crate::secfs::write_atomic_secure(path, &encrypted)
        .map_err(|e| VaultError::Io(std::io::Error::new(std::io::ErrorKind::Other, e)))?;
    Ok(())
}

pub fn load_vault_file(path: &std::path::Path, password: &str) -> Result<Vault, VaultError> {
    let bytes = std::fs::read(path)?;
    let mut plain = crate::crypto::decrypt_vault(&bytes, password)?;
    let result = std::str::from_utf8(&plain)
        .map_err(VaultError::from)
        .and_then(|json| Vault::from_json(json).map_err(VaultError::from))
        .map(|mut vault| {
            // 老库迁移：category → categories（幂等，categories 非空时不动）
            vault.migrate_categories();
            vault
        });
    plain.zeroize();
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_entry(title: &str, username: &str, url: &str, category: &str) -> Entry {
        Entry::new(
            title.to_string(),
            username.to_string(),
            "pw".to_string(),
            url.to_string(),
            "".to_string(),
            category.to_string(),
            None,
        )
    }

    #[test]
    fn vault_sync_config_survives_roundtrip_and_old_files_get_none() {
        // 新库：NAS 同步配置（含 WebDAV 凭据）随 Vault JSON 往返不丢，随主密码一起加密落盘
        let mut v = Vault::new();
        v.sync = Some(crate::sync::SyncConfig {
            url: "https://n/f".into(),
            username: "u".into(),
            password: "p".into(),
            cert_pem: None,
        });
        let json = v.to_json();
        let back = Vault::from_json(&json).unwrap();
        let cfg = back.sync.as_ref().unwrap();
        assert_eq!(cfg.url, "https://n/f");
        assert_eq!(cfg.username, "u");
        assert_eq!(cfg.password, "p");
        // 旧库 JSON（无 sync 字段）→ None：serde default 兼容，升级用户无需迁移
        let old = Vault::from_json(r#"{"entries":[]}"#).unwrap();
        assert!(old.sync.is_none());
    }

    #[test]
    fn add_get_update_delete() {
        let mut v = Vault::new();
        let e = make_entry("GitHub", "me", "https://github.com", "工作");
        let id = e.id.clone();
        v.add(e);
        assert!(v.get(&id).is_some());
        assert!(v.get("nope").is_none());

        let mut changed = v.get(&id).unwrap().clone();
        changed.title = "GitLab".to_string();
        assert!(v.update(changed));
        assert_eq!(v.get(&id).unwrap().title, "GitLab");

        assert!(!v.update(make_entry("x", "y", "z", ""))); // 不存在的 id
        assert!(v.delete(&id));
        assert!(!v.delete(&id));
        assert!(v.get(&id).is_none());
    }

    #[test]
    fn search_matches_title_username_url_category() {
        let mut v = Vault::new();
        v.add(make_entry("GitHub", "me@example.com", "https://github.com", "工作"));
        v.add(make_entry("银行", "user1", "https://bank.com", "财务"));
        v.add(make_entry("邮箱", "a@b.com", "https://mail.com", ""));
        assert_eq!(v.search("github").len(), 1);
        assert_eq!(v.search("com").len(), 3);
        assert_eq!(v.search("me@").len(), 1);
        assert_eq!(v.search("财务").len(), 1);
        assert_eq!(v.search("zzz").len(), 0);

        // 多分类守护：非首分类也要能命中搜索（遗留 category 字段仅"工作"）
        let mut mv = Vault::new();
        let mut multi = make_entry("双分类", "u2", "https://multi.com", "工作");
        multi.categories = vec!["工作".into(), "财务".into()];
        multi.sync_category_legacy();
        mv.add(multi);
        assert_eq!(mv.search("财务").len(), 1);
    }

    #[test]
    fn search_covers_notes_and_custom_fields() {
        let mut v = Vault::new();
        // 备注命中
        let mut note = Entry::new("".into(), "".into(), "".into(), "".into(), "备用服务器登录".into(), "".into(), None);
        note.entry_type = "note".into();
        v.add(note);
        // 无标题仅靠自定义字段命中（卡号后 4 位）
        let mut card = Entry::new("".into(), "".into(), "".into(), "".into(), "".into(), "".into(), None);
        card.entry_type = "card".into();
        card.custom_fields = vec![CustomField {
            label: "卡号".into(),
            value: "6222 0202 1234 5678".into(),
            field_type: "text".into(),
        }];
        v.add(card);
        assert_eq!(v.search("备用").len(), 1);
        assert_eq!(v.search("5678").len(), 1);
        assert_eq!(v.search("6222").len(), 1);
        assert_eq!(v.search("不存在的词").len(), 0);
    }

    #[test]
    fn search_skips_password_type_custom_field_values() {
        // V49：password 型字段值唯一出现的条目，搜该值不得命中（掩码语义）
        let mut v = Vault::new();
        let mut e = Entry::new("银行卡".into(), "u".into(), "p".into(), "".into(), "".into(), "".into(), None);
        e.custom_fields = vec![
            CustomField { label: "查询密码".into(), value: "secret-pw-99".into(), field_type: "password".into() },
            CustomField { label: "手机号".into(), value: "13800001111".into(), field_type: "text".into() },
        ];
        v.add(e);
        assert_eq!(v.search("secret-pw-99").len(), 0, "password 型字段值不可被搜索命中");
        assert_eq!(v.search("1380000").len(), 1, "text 型字段值仍可命中");
        assert_eq!(v.search("查询密码").len(), 1, "字段 label 仍可命中（label 非敏感）");
    }

    #[test]
    fn entry_type_defaults_to_login_on_old_json() {
        // 旧库 JSON 无 entry_type 字段 → 反序列化为 ""（登录），零迁移
        let json = r#"{"id":"x","title":"t","username":"u","password":"p","url":"","notes":"","category":"","categories":[],"created_at":0,"updated_at":0}"#;
        let e: Entry = serde_json::from_str(json).unwrap();
        assert_eq!(e.entry_type, "");
    }

    #[test]
    fn entry_type_serde_roundtrip() {
        let mut e = Entry::new("卡".into(), "".into(), "".into(), "".into(), "".into(), "".into(), None);
        e.entry_type = "card".into();
        let back: Entry = serde_json::from_str(&serde_json::to_string(&e).unwrap()).unwrap();
        assert_eq!(back.entry_type, "card");
    }

    #[test]
    fn categories_unique_sorted_excludes_empty() {
        let mut v = Vault::new();
        v.add(make_entry("a", "u", "x", "工作"));
        v.add(make_entry("b", "u", "y", "财务"));
        v.add(make_entry("c", "u", "z", "工作"));
        v.add(make_entry("d", "u", "w", ""));
        assert_eq!(v.categories(), vec!["工作", "财务"]);

        // 多分类守护：categories() 要收集非首分类（遗留 category 字段仅"工作"）
        let mut mv = Vault::new();
        let mut multi = make_entry("双分类", "u2", "https://multi.com", "工作");
        multi.categories = vec!["工作".into(), "财务".into()];
        multi.sync_category_legacy();
        mv.add(multi);
        assert_eq!(mv.categories(), vec!["工作", "财务"]);
    }

    #[test]
    fn json_roundtrip() {
        let mut v = Vault::new();
        v.add(make_entry("GitHub", "me", "https://g.com", "工作"));
        let json = v.to_json();
        let v2 = Vault::from_json(&json).unwrap();
        assert_eq!(v2.entries.len(), 1);
        assert_eq!(v2.entries[0].title, "GitHub");
    }

    #[test]
    fn save_load_roundtrip() {
        let dir = std::env::temp_dir().join(format!("pv-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("vault.enc");
        let mut v = Vault::new();
        v.add(make_entry("GitHub", "me", "https://g.com", "工作"));
        save_vault_file(&path, &v, "master123").unwrap();
        let loaded = load_vault_file(&path, "master123").unwrap();
        assert_eq!(loaded.entries.len(), 1);
        assert_eq!(loaded.entries[0].title, "GitHub");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn load_migrates_legacy_category_to_categories() {
        // 老格式 vault 文件：entry 只有 category、无 categories 字段 → load 路径应自动迁移到数组
        let dir = std::env::temp_dir().join(format!("pv-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("vault.enc");
        let mut v = Vault::new();
        let old: Entry = serde_json::from_str(
            r#"{"id":"legacy-1","title":"银行","username":"u","password":"p","url":"","notes":"","category":"财务","created_at":1,"updated_at":1}"#,
        ).unwrap();
        v.add(old);
        save_vault_file(&path, &v, "master123").unwrap();
        let loaded = load_vault_file(&path, "master123").unwrap();
        assert_eq!(loaded.entries[0].categories, vec!["财务".to_string()]);
        assert_eq!(loaded.entries[0].category, "财务"); // 遗留字段同步为首分类
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn wrong_password_errors() {
        let dir = std::env::temp_dir().join(format!("pv-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("vault.enc");
        let v = Vault::new();
        save_vault_file(&path, &v, "master123").unwrap();
        assert!(load_vault_file(&path, "wrong").is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn tampered_file_detected() {
        let dir = std::env::temp_dir().join(format!("pv-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("vault.enc");
        let v = Vault::new();
        save_vault_file(&path, &v, "master123").unwrap();
        let mut bytes = std::fs::read(&path).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 0x01;
        std::fs::write(&path, &bytes).unwrap();
        assert!(load_vault_file(&path, "master123").is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn update_refreshes_password_changed_at_only_on_password_change() {
        let mut v = Vault::new();
        let e = Entry::new("GitHub".into(), "me".into(), "oldpw".into(), "https://g.com".into(), "".into(), "".into(), None);
        let id = e.id.clone();
        let first = e.password_changed_at;
        v.add(e);

        // 改标题，不改密码：不刷新 changed_at、不追加历史
        let mut edit = v.get(&id).unwrap().clone();
        edit.title = "GitLab".to_string();
        assert!(v.update(edit));
        let after = v.get(&id).unwrap();
        assert_eq!(after.password_changed_at, first);
        assert!(after.password_history.is_empty());

        // 改密码：刷新 changed_at + 旧密码入历史
        let mut edit2 = v.get(&id).unwrap().clone();
        edit2.password = "newpw".to_string();
        assert!(v.update(edit2));
        let after2 = v.get(&id).unwrap();
        assert!(after2.password_changed_at >= first);
        assert_eq!(after2.password_history.len(), 1);
        assert_eq!(after2.password_history[0].password, "oldpw");

        // 前端回传不带历史的 entry，历史不能被清空
        let mut edit3 = v.get(&id).unwrap().clone();
        edit3.password_history = Vec::new();
        edit3.notes = "note".to_string();
        assert!(v.update(edit3));
        assert_eq!(v.get(&id).unwrap().password_history.len(), 1);
    }

    #[test]
    fn password_history_capped_at_max() {
        let mut v = Vault::new();
        let e = Entry::new("A".into(), "u".into(), "pw0".into(), "".into(), "".into(), "".into(), None);
        let id = e.id.clone();
        v.add(e);
        for i in 1..=MAX_PASSWORD_HISTORY + 3 {
            let mut next = v.get(&id).unwrap().clone();
            next.password = format!("pw{i}");
            v.update(next);
        }
        let e = v.get(&id).unwrap();
        assert_eq!(e.password_history.len(), MAX_PASSWORD_HISTORY);
        // 最旧被淘汰：pw0/pw1/pw2 被挤出，历史第一条是 pw3
        assert_eq!(e.password_history[0].password, "pw3");
        // 最后一次修改（i=13 改为 pw13）push 的是 pw12
        assert_eq!(e.password_history.last().unwrap().password, "pw12");
    }

    #[test]
    fn entry_serde_roundtrip_new_fields() {
        let e = Entry::new("A".into(), "u".into(), "p".into(), "".into(), "".into(), "".into(), Some("JBSWY3DPEHPK3PXP".into()));
        let json = serde_json::to_string(&e).unwrap();
        let e2: Entry = serde_json::from_str(&json).unwrap();
        assert_eq!(e2.totp_secret, Some("JBSWY3DPEHPK3PXP".to_string()));

        // 缺新字段的旧 JSON 也能解析
        let old_json = r#"{"id":"x","title":"t","username":"u","password":"p","url":"","notes":"","category":"","created_at":1,"updated_at":1}"#;
        let old: Entry = serde_json::from_str(old_json).unwrap();
        assert_eq!(old.totp_secret, None);
        assert_eq!(old.password_changed_at, 0);
    }

    #[test]
    fn key_secret_roundtrip_safe_view_and_zeroize() {
        // 新字段往返：密钥材料随 Entry JSON 保留
        let mut e = make_entry("服务器", "u", "", "工作");
        e.key = Some(crate::commands::keys::KeySecret {
            format: "ssh".into(),
            algo: "ssh-ed25519".into(),
            fingerprint: "SHA256:test".into(),
            public_key: "ssh-ed25519 AAAA cipher-test".into(),
            private_blob: "YmxvYg==".into(),
            comment: "cipher-test".into(),
            imported_at: 1,
        });
        let json = serde_json::to_string(&e).unwrap();
        let e2: Entry = serde_json::from_str(&json).unwrap();
        assert_eq!(e2.key.as_ref().unwrap().private_blob, "YmxvYg==");

        // SafeEntry 视图只含元数据，绝不携带 blob（序列化面即证据）
        let safe = e2.to_safe();
        let view = safe.key.as_ref().expect("SafeEntry 应带密钥元数据视图");
        assert_eq!(view.format, "ssh");
        assert_eq!(view.algo, "ssh-ed25519");
        assert_eq!(view.fingerprint, "SHA256:test");
        assert_eq!(view.comment, "cipher-test");
        let safe_json = serde_json::to_string(&safe).unwrap();
        assert!(!safe_json.contains("private_blob"), "SafeEntry 不得出现 blob 字段: {safe_json}");
        assert!(!safe_json.contains("YmxvYg=="), "SafeEntry 不得泄漏密钥字节: {safe_json}");

        // 锁定擦除：Entry zeroize 清空密钥材料
        let mut z = e2;
        z.zeroize();
        assert!(z.key.is_none(), "锁定必须擦除密钥材料");
    }

    #[test]
    fn passkeys_serde_default_and_roundtrip() {
        // 新字段往返
        let mut e = Entry::new("A".into(), "u".into(), "p".into(), "".into(), "".into(), "".into(), None);
        e.passkeys.push(PasskeyRecord {
            credential_id: "abc123".into(),
            rp_id: "example.com".into(),
            rp_name: Some("示例站".into()),
            user_handle: "handle".into(),
            public_key: "pubkey".into(),
            created_at: 1,
            last_used_at: 2,
        });
        let json = serde_json::to_string(&e).unwrap();
        let e2: Entry = serde_json::from_str(&json).unwrap();
        assert_eq!(e2.passkeys.len(), 1);
        assert_eq!(e2.passkeys[0].credential_id, "abc123");
        assert_eq!(e2.passkeys[0].rp_name.as_deref(), Some("示例站"));

        // 缺 passkeys 字段的旧 JSON 解析为空数组
        let old_json = r#"{"id":"x","title":"t","username":"u","password":"p","url":"","notes":"","category":"","created_at":1,"updated_at":1}"#;
        let old: Entry = serde_json::from_str(old_json).unwrap();
        assert!(old.passkeys.is_empty());
    }

    #[test]
    fn multi_categories_roundtrip_and_legacy_migration() {
        // 新格式：categories 正常往返
        let mut e = Entry::new("A".into(), "u".into(), "p".into(), "".into(), "".into(), "工作".into(), None);
        e.categories = vec!["工作".into(), "财务".into()];
        let json = serde_json::to_string(&e).unwrap();
        let e2: Entry = serde_json::from_str(&json).unwrap();
        assert_eq!(e2.categories, vec!["工作".to_string(), "财务".to_string()]);

        // 老格式：只有 category，没有 categories → migrate_categories 迁到数组
        let old: Entry = serde_json::from_str(
            r#"{"id":"x","title":"t","username":"u","password":"p","url":"","notes":"","category":"银行","created_at":1,"updated_at":1}"#,
        ).unwrap();
        assert!(old.categories.is_empty());
        let mut v = Vault::new();
        v.add(old);
        v.migrate_categories();
        let migrated = v.get(&v.entries[0].id).unwrap();
        assert_eq!(migrated.categories, vec!["银行".to_string()]);
        assert_eq!(migrated.category, "银行"); // 遗留字段同步为首分类
    }

    #[test]
    fn update_restore_moves_current_to_history_and_dedupes() {
        let mut v = Vault::new();
        let mut e = Entry::new("A".into(), "u".into(), "pw3".into(), "".into(), "".into(), "".into(), None);
        e.password_history = vec![
            PasswordRecord { password: "pw1".into(), changed_at: 1 },
            PasswordRecord { password: "pw2".into(), changed_at: 2 },
        ];
        let id = e.id.clone();
        v.add(e);

        // 恢复 pw1：当前 pw3 入历史，历史中的 pw1 被移除
        let mut edit = v.get(&id).unwrap().clone();
        edit.password = "pw1".to_string();
        assert!(v.update(edit));
        let after = v.get(&id).unwrap();
        assert_eq!(after.password, "pw1");
        assert_eq!(after.password_history.len(), 2);
        assert_eq!(after.password_history[0].password, "pw2");
        assert_eq!(after.password_history[1].password, "pw3");
    }

    #[test]
    fn set_password_not_in_history_grows_history() {
        let mut e = Entry::new("A".into(), "u".into(), "old".into(), "".into(), "".into(), "".into(), None);
        e.set_password("new");
        assert_eq!(e.password, "new");
        assert_eq!(e.password_history.len(), 1);
        assert_eq!(e.password_history[0].password, "old");
    }

    #[test]
    fn update_passwords_batches_and_skips_deleted() {
        let mut v = Vault::new();
        let e1 = Entry::new("A".into(), "u".into(), "old1".into(), "".into(), "".into(), "".into(), None);
        let id1 = e1.id.clone();
        let e2 = Entry::new("B".into(), "u".into(), "old2".into(), "".into(), "".into(), "".into(), None);
        let id2 = e2.id.clone();
        let e3 = Entry::new("C".into(), "u".into(), "old3".into(), "".into(), "".into(), "".into(), None);
        let id3 = e3.id.clone();
        v.add(e1);
        v.add(e2);
        v.add(e3);
        v.soft_delete(&id3);

        assert_eq!(v.update_passwords(&[id1.clone(), id2.clone(), id3.clone(), "ghost".into()], "new"), 2);
        assert_eq!(v.get(&id1).unwrap().password, "new");
        assert_eq!(v.get(&id2).unwrap().password, "new");
        // 垃圾箱条目不动
        assert_eq!(v.get(&id3).unwrap().password, "old3");
        // 各自入历史
        assert_eq!(v.get(&id1).unwrap().password_history[0].password, "old1");
        assert_eq!(v.get(&id2).unwrap().password_history[0].password, "old2");
        // 已是目标密码的条目不计数
        assert_eq!(v.update_passwords(&[id1.clone()], "new"), 0);
    }

    #[test]
    fn update_ignores_stale_frontend_changed_at() {
        let mut v = Vault::new();
        let e = Entry::new("A".into(), "u".into(), "pw".into(), "".into(), "".into(), "".into(), None);
        let id = e.id.clone();
        let original = e.password_changed_at;
        v.add(e);

        // 前端回传一个陈旧 changed_at，密码未变：应沿用原有值而非前端值
        let mut edit = v.get(&id).unwrap().clone();
        edit.password_changed_at = 999_999_999;
        edit.notes = "note".to_string();
        assert!(v.update(edit));
        assert_eq!(v.get(&id).unwrap().password_changed_at, original);
    }
}
