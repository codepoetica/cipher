use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use zeroize::Zeroize;

/// F18：备份文件大小上限（256 MiB）
const MAX_BACKUP_BYTES: u64 = 256 * 1024 * 1024;
/// F18：恢复条目上限（防超长 JSON 耗尽内存）
const MAX_BACKUP_ENTRIES: usize = 100_000;

/// 用主密码派生密钥加密保险库 JSON 并写入备份文件（.cipher）。
/// AES-GCM 自带认证标签，解密失败即代表密码错误或文件损坏，无需额外 checksum。
pub fn export_backup(vault_json: &str, password: &str, path: &Path) -> Result<(), String> {
    let enc = crate::crypto::encrypt_vault(vault_json.as_bytes(), password)
        .map_err(|e| e.to_string())?;
    // F38：原子写（tmp → fsync → rename），崩溃半写不会留下残缺备份。
    // 用 write_atomic（不收紧父目录 0700）——导出目标是用户自选目录，不应 chmod 之。
    crate::secfs::write_atomic(path, &enc)
}

/// 读取备份文件并用密码解密，返回校验通过的 Vault。
pub fn restore_backup(path: &Path, password: &str) -> Result<crate::vault::Vault, String> {
    // F18：读前校验文件大小，超限直接拒绝
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if meta.len() > MAX_BACKUP_BYTES {
        return Err(format!("备份文件过大（{} 字节，上限 {MAX_BACKUP_BYTES}）", meta.len()));
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    restore_backup_bytes(&bytes, password)
}

/// 从内存 bytes 解密备份（二维码光学传输导入用），返回校验通过的 Vault。
pub fn restore_backup_bytes(bytes: &[u8], password: &str) -> Result<crate::vault::Vault, String> {
    if bytes.len() as u64 > MAX_BACKUP_BYTES {
        return Err(format!("备份数据过大（{} 字节，上限 {MAX_BACKUP_BYTES}）", bytes.len()));
    }
    let mut plain = crate::crypto::decrypt_vault(bytes, password).map_err(|e| e.to_string())?;
    // F3：错误路径也擦除明文（from_utf8 / from_json 早退不得泄漏明文缓冲）
    let result = std::str::from_utf8(&plain)
        .map_err(|e| e.to_string())
        .and_then(|json| {
            let v = crate::vault::Vault::from_json(json)
                .map_err(|e| format!("备份内容格式无效: {e}"))?;
            if v.entries.len() > MAX_BACKUP_ENTRIES {
                return Err(format!(
                    "备份条目数过多（{}，上限 {MAX_BACKUP_ENTRIES}）",
                    v.entries.len()
                ));
            }
            Ok(v)
        })
        .map(|mut v| {
            v.migrate_categories();
            v
        });
    plain.zeroize();
    result
}

// ── 时间机器命令层核心（spec 2026-08-28，plan Task 2） ─────────────────

/// 快照来源池 → 前端字符串（列表徽标用）
impl SnapshotKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            SnapshotKind::Auto => "auto",
            SnapshotKind::Manual => "manual",
        }
    }
}

/// `snapshot_list` 的条目视图（序列化给前端）
#[derive(Debug, Clone, Serialize)]
pub struct SnapshotMetaView {
    pub name: String,
    /// "auto" | "manual"
    pub kind: String,
    pub mtime: i64,
    pub size: u64,
    /// 当前主密码能否解密该快照（false = 灰条不可浏览/恢复）
    pub readable: bool,
}

impl From<SnapshotMeta> for SnapshotMetaView {
    fn from(m: SnapshotMeta) -> Self {
        SnapshotMetaView {
            name: m.name,
            kind: m.kind.as_str().to_string(),
            mtime: m.mtime,
            size: m.size,
            readable: m.readable,
        }
    }
}

/// 快照列表（两池合并）：逐项读元信息 + 试解密判定 readable。
/// 成本评估（T1 集成提示）：readable 必须经 GCM 认证标签校验，无法只读头部判定；
/// 单份成本 = Argon2id(64 MiB×3) 派生 + 全量读盘 ≈ 数百毫秒，20 份 ≈ 数秒。
/// 因此命令层用 spawn_blocking 异步执行（不冻结 UI 主线程），列表页进入时一次性算完；
/// 不做缓存——快照不可变，但主密码可被更换（旧快照随之变灰），
/// 任何跨调用缓存都必须携带「主密码指纹」才安全，复杂度与泄密面大于收益。
pub fn snapshot_list_view(vault_path: &Path, password: &str) -> Vec<SnapshotMetaView> {
    list_snapshots(vault_path)
        .iter()
        .map(|p| snapshot_info(p, password).into())
        .collect()
}

/// 瘦身条目视图：绝不包含 password/notes/totp/custom_fields/password_history 等敏感字段
/// （结构体无该字段 = 编译期保证，序列化面即全部暴露面）。
#[derive(Debug, Clone, Serialize)]
pub struct SnapshotEntryView {
    pub id: String,
    pub title: String,
    pub username: String,
    /// 主分类（首分类）
    pub category: String,
    pub updated_at: i64,
}

/// 允许的快照文件名前缀（与 list_snapshots 的两池枚举一致）
const SNAPSHOT_NAME_PREFIXES: [&str; 2] = ["backup-", "snapshot-manual-"];

/// `name` 参数路径安全校验：仅接受两池前缀的纯文件名（.enc 结尾、无分隔符/父目录段），
/// 阻断 `../`、绝对路径、反斜杠与 NUL 的路径穿越。
fn validate_snapshot_name(name: &str) -> Result<(), String> {
    let ok = name.ends_with(".enc")
        && SNAPSHOT_NAME_PREFIXES.iter().any(|p| name.starts_with(p))
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
        && !name.contains('\0');
    if ok {
        Ok(())
    } else {
        Err("非法的快照文件名".to_string())
    }
}

/// name → backups/ 下的快照绝对路径（校验先行，join 拼接不含任何用户可控分隔符）
fn snapshot_path(vault_path: &Path, name: &str) -> Result<PathBuf, String> {
    validate_snapshot_name(name)?;
    let dir = vault_path
        .parent()
        .ok_or("无法定位数据目录")?
        .join("backups");
    Ok(dir.join(name))
}

/// 读入并解密单个快照。统一错误文案（密码错误与损坏不区分、不外泄任何内容、不部分返回）；
/// load_vault_file 内部明文 JSON 以 Zeroizing 承载，任何早退路径 drop 即擦。
fn load_snapshot_vault(path: &Path, master: &str) -> Result<crate::vault::Vault, String> {
    if !path.exists() {
        return Err("快照不存在".to_string());
    }
    // 防御性：与 export_backup 同一大小上限，异常巨大的文件在读入前拒绝
    if let Ok(meta) = std::fs::metadata(path) {
        if meta.len() > MAX_BACKUP_BYTES {
            return Err(format!("快照文件过大（上限 {MAX_BACKUP_BYTES} 字节）"));
        }
    }
    crate::vault::load_vault_file(path, master)
        .map_err(|_| "快照无法用当前主密码解密（主密码已更换或快照损坏）".to_string())
}

/// 快照 → 日期标签（列表/浏览页头展示）：auto 池取文件名日期「YYYY-MM-DD」；
/// manual 池取名内 unix 时间戳「YYYY-MM-DD HH:MM」（UTC，与本仓 utc_date_str 口径一致）；
/// 无法解析时原样返回文件名兜底。
pub fn snapshot_date_label(name: &str) -> String {
    if let Some(days) = parse_backup_date(name) {
        let (y, m, d) = civil_from_days(days);
        return format!("{y:04}-{m:02}-{d:02}");
    }
    if let Some(ts) = name
        .strip_prefix("snapshot-manual-")
        .and_then(|s| s.strip_suffix(".enc"))
        .and_then(|s| s.parse::<i64>().ok())
    {
        let (y, m, d) = civil_from_days(ts.div_euclid(86_400));
        let sec = ts.rem_euclid(86_400);
        return format!("{y:04}-{m:02}-{d:02} {:02}:{:02}", sec / 3600, (sec % 3600) / 60);
    }
    name.to_string()
}

/// 浏览快照：解密 → 瘦身条目视图（仅可见条目，垃圾箱条目不在时间机器中展示）。
/// 返回 (日期标签, 条目视图)。
pub fn snapshot_browse_core(
    vault_path: &Path,
    master: &str,
    name: &str,
) -> Result<(String, Vec<SnapshotEntryView>), String> {
    let path = snapshot_path(vault_path, name)?;
    let snapshot = load_snapshot_vault(&path, master)?;
    let entries = snapshot
        .visible_entries()
        .into_iter()
        .map(|e| SnapshotEntryView {
            id: e.id.clone(),
            title: e.title.clone(),
            username: e.username.clone(),
            category: e.categories.first().cloned().unwrap_or_default(),
            updated_at: e.updated_at,
        })
        .collect();
    Ok((snapshot_date_label(name), entries))
}

/// 单条恢复模式：replace=按同 id 覆盖当前条目（走 Vault::update 既有语义，密码变更记历史）；
/// copy=生成新 uuid 存为副本（原条目不动）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreMode {
    Replace,
    Copy,
}

impl RestoreMode {
    /// 前端字符串（"replace" | "copy"）→ 模式；其余一律拒绝
    pub fn parse(s: &str) -> Result<Self, String> {
        match s {
            "replace" => Ok(RestoreMode::Replace),
            "copy" => Ok(RestoreMode::Copy),
            other => Err(format!("未知恢复模式: {other}")),
        }
    }
}

/// 从快照恢复单条到当前库（内存 Vault；落盘由命令层 persist 完成——persist 需要
/// `&State<AppState>`，核心保持 `&AppState` 以便测试直接构造）。
/// 返回动作字面量 "replaced" | "added"。
pub fn snapshot_restore_core(
    state: &crate::AppState,
    master: &str,
    name: &str,
    entry_id: &str,
    mode: RestoreMode,
) -> Result<&'static str, String> {
    let vault_path = state.vault_path.lock().unwrap().clone();
    let path = snapshot_path(&vault_path, name)?;
    let snapshot = load_snapshot_vault(&path, master)?;
    let mut entry = snapshot
        .get(entry_id)
        .cloned()
        .ok_or("快照中不存在该条目")?;
    entry.sync_category_legacy();
    {
        let mut guard = state.vault.lock().unwrap();
        let v = guard.as_mut().ok_or("保险库已锁定")?;
        match mode {
            RestoreMode::Replace => {
                // Vault::update：密码不同即把当前密码压入 password_history（原历史保留），
                // password_changed_at 沿用当前值；条目其余字段=快照值
                if v.update(entry) {
                    Ok("replaced")
                } else {
                    // 当前库无同 id 条目（已被物理删除等）：拒绝而非静默改插入，语义诚实
                    Err("当前库中不存在该条目，无法替换（可改用「存为副本」）".to_string())
                }
            }
            RestoreMode::Copy => {
                entry.id = uuid::Uuid::new_v4().to_string();
                v.add(entry);
                Ok("added")
            }
        }
    }
}

/// 冲突检测：当前库存在同 id 条目？其 username 与快照一致？
/// （以内存 Vault 为准——与 restore 同一事实来源，避免读盘口径漂移）
pub fn check_conflict_core(
    state: &crate::AppState,
    master: &str,
    name: &str,
    entry_id: &str,
) -> Result<(bool, bool), String> {
    let vault_path = state.vault_path.lock().unwrap().clone();
    let path = snapshot_path(&vault_path, name)?;
    let snapshot = load_snapshot_vault(&path, master)?;
    let Some(snap_entry) = snapshot.get(entry_id) else {
        return Ok((false, false));
    };
    let guard = state.vault.lock().unwrap();
    let v = guard.as_ref().ok_or("保险库已锁定")?;
    match v.get(entry_id) {
        Some(cur) => Ok((true, cur.username == snap_entry.username)),
        None => Ok((false, false)),
    }
}

/// 分层保留：近 N 天的每日快照全部保留
pub const RETENTION_DAILY_DAYS: i64 = 7;
/// 分层保留：超过 N 天的快照一律删除
pub const RETENTION_MAX_DAYS: i64 = 90;
/// 手动快照独立池上限
pub const MANUAL_SNAPSHOT_KEEP: usize = 10;

/// 快照来源池
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapshotKind {
    Auto,
    Manual,
}

/// 单个快照的元信息（供时间机器浏览列表使用）
#[derive(Debug, Clone)]
pub struct SnapshotMeta {
    pub name: String,
    pub kind: SnapshotKind,
    pub mtime: i64,
    pub size: u64,
    /// 试解密结果：密码正确且文件未损坏才为 true
    pub readable: bool,
}

/// 枚举 auto + manual 两池快照，合并后按文件名排序（时间机器列表的稳定顺序）。
pub fn list_snapshots(vault_path: &Path) -> Vec<PathBuf> {
    let Some(dir) = vault_path.parent().map(|p| p.join("backups")) else {
        return Vec::new();
    };
    // list_pool 按路径排序；同一目录内即按文件名排序
    list_pool(&dir, &["backup-", "snapshot-manual-"])
}

/// 枚举 backups/ 下匹配任一前缀的 .enc 文件（按名排序）
fn list_pool(dir: &Path, prefixes: &[&str]) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|r| r.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.extension().is_some_and(|x| x == "enc")
                && p.file_name().is_some_and(|n| {
                    let n = n.to_string_lossy();
                    prefixes.iter().any(|pre| n.starts_with(pre))
                })
        })
        .collect();
    files.sort();
    files
}

fn snapshot_kind(file_name: &str) -> SnapshotKind {
    if file_name.starts_with("snapshot-manual-") {
        SnapshotKind::Manual
    } else {
        SnapshotKind::Auto
    }
}

/// 读取单个快照的元信息；`readable` 用给定密码试解密判定（错误密码或文件损坏均 false）。
pub fn snapshot_info(path: &Path, password: &str) -> SnapshotMeta {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let kind = snapshot_kind(&name);
    let (mtime, size) = match std::fs::metadata(path) {
        Ok(m) => (
            m.modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0),
            m.len(),
        ),
        Err(_) => (0, 0),
    };
    let readable = restore_backup(path, password).is_ok();
    SnapshotMeta {
        name,
        kind,
        mtime,
        size,
        readable,
    }
}

/// 手动快照：把当前 vault 复制为 backups/snapshot-manual-<unix-ts>.enc（0600），
/// 手动池超出 MANUAL_SNAPSHOT_KEEP 时删除最旧（按名排序）。不动 auto 池。
pub fn snapshot_create_manual(vault_path: &Path) -> Result<PathBuf, String> {
    if !vault_path.exists() {
        return Err("保险库文件不存在".to_string());
    }
    let dir = vault_path.parent().ok_or("无法定位数据目录")?.join("backups");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // F37：备份目录与副本显式收紧权限（不依赖 umask）
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    let dest = dir.join(format!("snapshot-manual-{}.enc", crate::vault::now_ts()));
    std::fs::copy(vault_path, &dest).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o600));
    }
    // 手动池上限：按名排序（名内是定长 unix 时间戳，字典序即时间序）删最旧
    let mut manual = list_pool(&dir, &["snapshot-manual-"]);
    while manual.len() > MANUAL_SNAPSHOT_KEEP {
        let oldest = manual.remove(0);
        let _ = std::fs::remove_file(&oldest);
    }
    Ok(dest)
}

/// 分层保留判定：近 RETENTION_DAILY_DAYS(=7) 天全留；更早按 ISO 周分组取组内最早；
/// RETENTION_MAX_DAYS(=90) 天外全删。输入 auto 池文件（backup-YYYYMMDD.enc），
/// 文件名日期为分层依据；非法名视为最旧（倾向删除）。纯函数，不做 IO。
pub fn plan_retention(auto_files: &[PathBuf], now_ts: i64) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let now_days = now_ts.div_euclid(86_400);
    let mut keep: Vec<PathBuf> = Vec::new();
    let mut delete: Vec<PathBuf> = Vec::new();
    let mut dated: Vec<(i64, &PathBuf)> = Vec::new();
    for p in auto_files {
        match p
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(parse_backup_date)
        {
            Some(days) => dated.push((days, p)),
            None => delete.push(p.clone()), // 非法名倾向删除
        }
    }
    dated.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));
    let mut week_kept: HashSet<i64> = HashSet::new();
    for (days, path) in dated {
        let age = now_days - days;
        if age < RETENTION_DAILY_DAYS {
            keep.push(path.clone()); // 近 7 天每日全留
        } else if age >= RETENTION_MAX_DAYS {
            delete.push(path.clone()); // 90 天外全删
        } else if week_kept.insert(iso_week_start(days)) {
            keep.push(path.clone()); // 该 ISO 周最早的一份（已按日期升序）
        } else {
            delete.push(path.clone());
        }
    }
    (keep, delete)
}

/// backup-YYYYMMDD.enc -> epoch 天数；非法名返回 None（含 20250231 之类的假日期）
fn parse_backup_date(file_name: &str) -> Option<i64> {
    let stem = file_name.strip_prefix("backup-")?.strip_suffix(".enc")?;
    if stem.len() != 8 || !stem.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let y: i64 = stem[0..4].parse().ok()?;
    let m: u32 = stem[4..6].parse().ok()?;
    let d: u32 = stem[6..8].parse().ok()?;
    let days = days_from_civil(y, m, d);
    if civil_from_days(days) != (y, m, d) {
        return None; // 日期回查不合法
    }
    Some(days)
}

/// Howard Hinnant days_from_civil：civil 日期 -> epoch 天数（civil_from_days 的逆）
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400; // [0, 399]
    let mp = if m > 2 { m as i64 - 3 } else { m as i64 + 9 }; // [0, 11]
    let doy = (153 * mp + 2) / 5 + d as i64 - 1; // [0, 365]
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy; // [0, 146096]
    era * 146_097 + doe - 719_468
}

/// epoch 天数 -> 该 ISO 周周一的 epoch 天数（周键）。
/// 1970-01-01 是周四：dow = (days + 3) mod 7，0=周一 … 6=周日。
fn iso_week_start(days: i64) -> i64 {
    days - (days + 3).rem_euclid(7)
}

/// 每日自动轮转备份：把当前 vault.enc 复制到 backups/backup-YYYYMMDD.enc（同日覆盖），
/// 并按 plan_retention 分层保留清理（近 7 天每日 + 之后每 ISO 周最早 + 90 天外全删）。
/// 返回本次写入的备份路径（未触发时返回 None）。
pub fn rotate_auto_backup(vault_path: &Path) -> Result<Option<PathBuf>, String> {
    if !vault_path.exists() {
        return Ok(None);
    }
    let dir = vault_path.parent().ok_or("无法定位数据目录")?.join("backups");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // F37：备份目录与副本显式收紧权限（不依赖 umask）
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    let date = utc_date_str(crate::vault::now_ts());
    let dest = dir.join(format!("backup-{date}.enc"));
    if dest.exists() {
        return Ok(None); // 今天已备份过
    }
    std::fs::copy(vault_path, &dest).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o600));
    }

    // 清理：只看 auto 池（backup-*.enc），按分层保留删除应删的快照
    let files = list_pool(&dir, &["backup-"]);
    let (_keep, del) = plan_retention(&files, crate::vault::now_ts());
    for p in del {
        let _ = std::fs::remove_file(&p);
    }
    Ok(Some(dest))
}

/// Unix 时间戳 -> UTC 日期字符串 YYYYMMDD（Howard Hinnant 的 civil_from_days 算法）
fn utc_date_str(ts: i64) -> String {
    let (y, m, d) = civil_from_days(ts.div_euclid(86_400));
    format!("{y:04}{m:02}{d:02}")
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m as u32, d as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_date_known_values() {
        assert_eq!(utc_date_str(0), "19700101");
        assert_eq!(utc_date_str(86_400), "19700102");
        assert_eq!(utc_date_str(1_752_883_200), "20250719"); // 2025-07-19
        assert_eq!(utc_date_str(1_755_561_600), "20250819"); // 2025-08-19
    }

    #[test]
    fn export_restore_roundtrip() {
        let dir = std::env::temp_dir().join(format!("pv-backup-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("backup.cipher");
        let json = r#"{"entries":[{"id":"x","title":"GitHub","username":"me","password":"p","url":"","notes":"","category":"","created_at":1,"updated_at":1,"totp_secret":null,"password_changed_at":1}]}"#;
        export_backup(json, "master-pw", &path).unwrap();
        let v = restore_backup(&path, "master-pw").unwrap();
        assert_eq!(v.entries.len(), 1);
        assert_eq!(v.entries[0].title, "GitHub");
        // 错误密码
        assert!(restore_backup(&path, "wrong").is_err());
        // 篡改检测
        let mut bytes = std::fs::read(&path).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 0x01;
        std::fs::write(&path, &bytes).unwrap();
        assert!(restore_backup(&path, "master-pw").is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn restore_migrates_legacy_category() {
        // 升级前生成的备份：entry 只有 category、无 categories → restore 路径应迁移到数组
        let dir = std::env::temp_dir().join(format!("pv-backup-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("backup.cipher");
        let json = r#"{"entries":[{"id":"x","title":"GitHub","username":"me","password":"p","url":"","notes":"","category":"工作","created_at":1,"updated_at":1,"totp_secret":null,"password_changed_at":1}]}"#;
        export_backup(json, "master-pw", &path).unwrap();
        let v = restore_backup(&path, "master-pw").unwrap();
        assert_eq!(v.entries[0].categories, vec!["工作".to_string()]);
        assert_eq!(v.entries[0].category, "工作"); // 遗留字段同步为首分类
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn rotate_applies_tiered_retention() {
        let dir = std::env::temp_dir().join(format!("pv-rotate-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let vault = dir.join("vault.enc");
        std::fs::write(&vault, b"encrypted-bytes").unwrap();
        let backups = dir.join("backups");
        std::fs::create_dir_all(&backups).unwrap();
        // 近 7 天（1..=6 天前）全留；100 天前的古董应被分层保留清除
        let now = crate::vault::now_ts();
        for age in [1, 2, 3, 4, 5, 6, 100] {
            let date = utc_date_str(now - age * 86_400);
            std::fs::write(backups.join(format!("backup-{date}.enc")), b"old").unwrap();
        }
        let dest = rotate_auto_backup(&vault).unwrap().unwrap();
        assert!(dest.exists());
        let mut names: Vec<String> = std::fs::read_dir(&backups)
            .unwrap()
            .filter_map(|r| r.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        names.sort();
        let mut expected: Vec<String> = (0..=6)
            .map(|age| format!("backup-{}.enc", utc_date_str(now - age * 86_400)))
            .collect();
        expected.sort();
        assert_eq!(names, expected, "近 7 天每日保留，90 天外删除");
        std::fs::remove_dir_all(&dir).ok();
    }

    const NOW_2025_01_30: i64 = 1_738_195_200; // 2025-01-30T00:00:00Z

    #[test]
    fn plan_retention_keeps_daily_7d_weekly_oldest_beyond() {
        // 30 个连续日文件 backup-20250101.enc … backup-20250130.enc；now = 2025-01-30
        let files: Vec<PathBuf> = (1..=30)
            .map(|d| PathBuf::from(format!("backup-202501{d:02}.enc")))
            .collect();
        let (keep, delete) = plan_retention(&files, NOW_2025_01_30);
        // 近 7 天（0124-0130）全留；更早按 ISO 周分组取组内最早：
        // 0101（2024-12-29 那周的最早）、0106、0113、0120（0123 与 0120 同属 0120 那周）；
        // 0127 那周（0127-0130）整体落在近 7 天窗口内，不再产生周保留点
        let expected_keep: Vec<String> = [
            "20250101", "20250106", "20250113", "20250120", "20250124", "20250125", "20250126",
            "20250127", "20250128", "20250129", "20250130",
        ]
        .iter()
        .map(|d| format!("backup-{d}.enc"))
        .collect();
        let keep_names: Vec<String> = keep
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert_eq!(keep_names, expected_keep);
        assert_eq!(keep.len() + delete.len(), 30, "keep+delete 应覆盖全部输入");
        // 其余 18 份进 delete
        let delete_names: Vec<String> = delete
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        let expected_delete: Vec<String> = (1..=30)
            .map(|d| format!("backup-202501{d:02}.enc"))
            .filter(|n| !expected_keep.contains(n))
            .collect();
        assert_eq!(delete_names, expected_delete);
    }

    #[test]
    fn plan_retention_deletes_beyond_90d() {
        // 100 天前的文件全进 delete；恰满 90 天仍在删除侧；非法名视为最旧（倾向删除）
        let files = vec![
            PathBuf::from("backup-20241022.enc"), // 距 now 恰 100 天
            PathBuf::from("backup-20240801.enc"), // 更早
            PathBuf::from("backup-20241101.enc"), // 距 now 恰 90 天（边界）
            PathBuf::from("backup-20250125.enc"), // 近 7 天
            PathBuf::from("backup-20250130.enc"), // 当天
            PathBuf::from("backup-broken.enc"),   // 非法名
        ];
        let (keep, delete) = plan_retention(&files, NOW_2025_01_30);
        let names = |v: &[PathBuf]| -> Vec<String> {
            let mut n: Vec<String> = v
                .iter()
                .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
                .collect();
            n.sort();
            n
        };
        assert_eq!(names(&keep), vec!["backup-20250125.enc", "backup-20250130.enc"]);
        assert_eq!(
            names(&delete),
            vec![
                "backup-20240801.enc",
                "backup-20241022.enc",
                "backup-20241101.enc",
                "backup-broken.enc"
            ]
        );
    }

    #[test]
    fn manual_snapshot_cap_ten_drops_oldest() {
        let dir = std::env::temp_dir().join(format!("pv-manual-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let vault = dir.join("vault.enc");
        std::fs::write(&vault, b"encrypted-bytes").unwrap();
        let backups = dir.join("backups");
        std::fs::create_dir_all(&backups).unwrap();
        // 预置 11 份手动快照 + 1 份 auto 备份
        for i in 0..11 {
            std::fs::write(
                backups.join(format!("snapshot-manual-{}.enc", 1_700_000_000 + i)),
                b"m",
            )
            .unwrap();
        }
        let auto = backups.join("backup-20260101.enc");
        std::fs::write(&auto, b"old").unwrap();

        let dest = snapshot_create_manual(&vault).unwrap();
        assert!(dest.exists());
        let file_names: Vec<String> = std::fs::read_dir(&backups)
            .unwrap()
            .filter_map(|r| r.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        // auto 池不受影响
        assert!(file_names.contains(&"backup-20260101.enc".to_string()));
        let mut manual: Vec<&String> = file_names
            .iter()
            .filter(|n| n.starts_with("snapshot-manual-"))
            .collect();
        assert_eq!(manual.len(), MANUAL_SNAPSHOT_KEEP, "手动池上限 10 份");
        // 最旧的两份被删（原 11 份 + 新 1 份 = 12 → 删最旧 2 份）
        assert!(!backups.join("snapshot-manual-1700000000.enc").exists());
        assert!(!backups.join("snapshot-manual-1700000001.enc").exists());
        assert!(backups.join("snapshot-manual-1700000010.enc").exists());
        manual.sort();
        let dest_name = dest.file_name().unwrap().to_string_lossy().to_string();
        assert!(manual.iter().any(|n| **n == dest_name), "新建快照应保留");
        // 两池合并按名排序：auto 在前，manual 在后
        let merged: Vec<String> = list_snapshots(&vault)
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert_eq!(merged.len(), 11);
        assert_eq!(merged[0], "backup-20260101.enc");
        assert!(
            merged.windows(2).all(|w| w[0] < w[1]),
            "应按名排序: {merged:?}"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn snapshot_create_manual_names_and_locks_permissions() {
        let dir = std::env::temp_dir().join(format!("pv-manual-perm-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let vault = dir.join("vault.enc");
        let json = r#"{"entries":[{"id":"x","title":"GitHub","username":"me","password":"p","url":"","notes":"","category":"","created_at":1,"updated_at":1,"totp_secret":null,"password_changed_at":1}]}"#;
        export_backup(json, "master-pw", &vault).unwrap();

        let dest = snapshot_create_manual(&vault).unwrap();
        let name = dest.file_name().unwrap().to_string_lossy().to_string();
        assert!(name.starts_with("snapshot-manual-"), "前缀 snapshot-manual-: {name}");
        assert!(name.ends_with(".enc"), "后缀 .enc: {name}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&dest).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "手动快照应锁定 0600");
            let dir_mode =
                std::fs::metadata(dir.join("backups")).unwrap().permissions().mode() & 0o777;
            assert_eq!(dir_mode, 0o700, "backups 目录应锁定 0700");
        }
        // snapshot_info：kind / mtime / size / readable（试解密）
        let meta = snapshot_info(&dest, "master-pw");
        assert_eq!(meta.name, name);
        assert_eq!(meta.kind, SnapshotKind::Manual);
        assert!(meta.mtime > 0);
        assert_eq!(meta.size, std::fs::metadata(&dest).unwrap().len());
        assert!(meta.readable, "正确密码应可解密");
        assert!(!snapshot_info(&dest, "wrong").readable, "错误密码不可解密");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn backup_date_parse_and_invalid_names() {
        // 合法名 <-> epoch 天数 双向往返
        for days in [0i64, 1, 20_000, 20_089, 20_118, 100_000] {
            let name = format!("backup-{}.enc", utc_date_str(days * 86_400));
            assert_eq!(parse_backup_date(&name), Some(days), "roundtrip: {name}");
        }
        assert_eq!(parse_backup_date("backup-20250231.enc"), None, "2 月 31 日非法");
        assert_eq!(parse_backup_date("backup-2025013.enc"), None, "长度不足");
        assert_eq!(parse_backup_date("backup-broken.enc"), None);
        assert_eq!(parse_backup_date("snapshot-manual-123.enc"), None, "手动池不适用日期解析");
    }

    // ── Task 2：快照命令层（列表/浏览/冲突/恢复） ──────────────────

    /// 测试条目工厂：带首分类（主分类语义）
    fn tm_entry(title: &str, username: &str, password: &str) -> crate::vault::Entry {
        let mut e = crate::vault::Entry::new(
            title.to_string(),
            username.to_string(),
            password.to_string(),
            "".to_string(),
            "".to_string(),
            "".to_string(),
            None,
        );
        e.categories = vec!["工作".to_string()];
        e.sync_category_legacy();
        e
    }

    /// 造一个「保险库文件存在 + backups/ 目录」的临时环境，返回 (dir, vault_path, backups)
    fn tm_env() -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let vault_path = dir.path().join("vault.enc");
        let mut v = crate::vault::Vault::new();
        v.add(tm_entry("当前库", "me", "current-pw"));
        crate::vault::save_vault_file(&vault_path, &v, "master-pw").unwrap();
        let backups = dir.path().join("backups");
        std::fs::create_dir_all(&backups).unwrap();
        (dir, vault_path, backups)
    }

    #[test]
    fn snapshot_readable_distinguishes_good_and_garbage() {
        let (_dir, vault_path, backups) = tm_env();
        let mut v = crate::vault::Vault::new();
        v.add(tm_entry("GitHub", "me", "pw"));
        crate::vault::save_vault_file(&backups.join("backup-20260101.enc"), &v, "master-pw").unwrap();
        std::fs::write(backups.join("backup-20260102.enc"), b"garbage-not-encrypted").unwrap();

        assert!(snapshot_info(&backups.join("backup-20260101.enc"), "master-pw").readable);
        assert!(!snapshot_info(&backups.join("backup-20260102.enc"), "master-pw").readable);

        let views = snapshot_list_view(&vault_path, "master-pw");
        assert_eq!(views.len(), 2);
        let good = views.iter().find(|m| m.name == "backup-20260101.enc").unwrap();
        let bad = views.iter().find(|m| m.name == "backup-20260102.enc").unwrap();
        assert!(good.readable, "好密文应可解密");
        assert!(!bad.readable, "垃圾字节应不可解密");
        assert_eq!(good.kind, "auto");
        assert!(good.size > 0 && good.mtime > 0);
    }

    #[test]
    fn browse_returns_views_and_never_plaintext() {
        let (_dir, vault_path, backups) = tm_env();
        let mut v = crate::vault::Vault::new();
        let e1 = tm_entry("GitHub", "me", "pw-one-secret");
        let e2 = tm_entry("银行", "you", "pw-two-secret");
        let (id1, updated1) = (e1.id.clone(), e1.updated_at);
        v.add(e1);
        v.add(e2);
        let name = "snapshot-manual-1700000000.enc";
        crate::vault::save_vault_file(&backups.join(name), &v, "master-pw").unwrap();

        let (label, views) = snapshot_browse_core(&vault_path, "master-pw", name).unwrap();
        assert_eq!(views.len(), 2);
        let v1 = views.iter().find(|x| x.id == id1).unwrap();
        assert_eq!(v1.title, "GitHub");
        assert_eq!(v1.username, "me");
        assert_eq!(v1.category, "工作");
        assert_eq!(v1.updated_at, updated1);
        // 手动快照按 unix 时间戳出日期标签（UTC）
        assert!(label.starts_with("2023-11-14"), "manual 快照日期标签: {label}");
        assert!(label.contains("22:13"), "manual 快照时间标签: {label}");

        // 瘦身视图序列化绝不携带密码类键或密码值（结构体无该字段=编译期保证）
        let json = serde_json::to_string(&views).unwrap();
        assert!(!json.contains("password"), "序列化不得出现 password 键: {json}");
        assert!(!json.contains("secret"), "序列化不得出现敏感字段: {json}");
        assert!(!json.contains("pw-one-secret"));
        assert!(!json.contains("pw-two-secret"));
    }

    #[test]
    fn browse_rejects_traversal_and_foreign_names() {
        let (_dir, vault_path, _backups) = tm_env();
        for bad in [
            "../vault.enc",
            "vault.enc",
            "other-20260101.enc",
            "backup-20260101.enc/../vault.enc",
            "sub/backup-20260101.enc",
            "backup-20260101.enc\\..\\vault.enc",
            "backup-..",
            "snapshot-manual-1/../../vault.enc",
            "",
        ] {
            assert!(
                snapshot_browse_core(&vault_path, "master-pw", bad).is_err(),
                "非法名必须被拒绝: {bad}"
            );
        }
    }

    #[test]
    fn restore_replace_updates_and_records_history() {
        let (_dir, _vault_path, backups) = tm_env();
        let state = crate::AppState::default_for_test();
        *state.vault_path.lock().unwrap() = _dir.path().join("vault.enc");
        // 当前库：同 id 条目（密码 current-pw，已有 1 条历史）
        let mut cur = crate::vault::Vault::new();
        let mut e = tm_entry("新标题", "new-user", "current-pw");
        e.id = "same-id".to_string();
        e.password_history = vec![crate::vault::PasswordRecord {
            password: "even-older".to_string(),
            changed_at: 1,
        }];
        cur.add(e);
        *state.vault.lock().unwrap() = Some(cur);
        // 快照：同 id 旧值
        let mut sv = crate::vault::Vault::new();
        let mut se = tm_entry("旧标题", "old-user", "snapshot-pw");
        se.id = "same-id".to_string();
        sv.add(se);
        crate::vault::save_vault_file(&backups.join("backup-20260101.enc"), &sv, "master-pw").unwrap();

        // 快照中不存在的条目 → Err
        assert!(snapshot_restore_core(
            &state, "master-pw", "backup-20260101.enc", "ghost-id", RestoreMode::Replace
        )
        .is_err());

        let action =
            snapshot_restore_core(&state, "master-pw", "backup-20260101.enc", "same-id", RestoreMode::Replace)
                .unwrap();
        assert_eq!(action, "replaced");
        let guard = state.vault.lock().unwrap();
        let v = guard.as_ref().unwrap();
        assert_eq!(v.entries.len(), 1, "replace 不新增条目");
        let e = v.get("same-id").unwrap();
        assert_eq!(e.title, "旧标题", "字段=快照值");
        assert_eq!(e.username, "old-user");
        assert_eq!(e.password, "snapshot-pw");
        assert_eq!(e.password_history.len(), 2, "历史追加");
        assert!(e.password_history.iter().any(|r| r.password == "current-pw"));
        assert!(e.password_history.iter().any(|r| r.password == "even-older"), "原历史保留");
    }

    #[test]
    fn restore_copy_inserts_new_id() {
        let (_dir, _vault_path, backups) = tm_env();
        let state = crate::AppState::default_for_test();
        *state.vault_path.lock().unwrap() = _dir.path().join("vault.enc");
        let mut cur = crate::vault::Vault::new();
        let mut e = tm_entry("新标题", "new-user", "current-pw");
        e.id = "same-id".to_string();
        cur.add(e);
        *state.vault.lock().unwrap() = Some(cur);
        let mut sv = crate::vault::Vault::new();
        let mut se = tm_entry("旧标题", "old-user", "snapshot-pw");
        se.id = "same-id".to_string();
        sv.add(se);
        crate::vault::save_vault_file(&backups.join("backup-20260101.enc"), &sv, "master-pw").unwrap();

        let action =
            snapshot_restore_core(&state, "master-pw", "backup-20260101.enc", "same-id", RestoreMode::Copy)
                .unwrap();
        assert_eq!(action, "added");
        let guard = state.vault.lock().unwrap();
        let v = guard.as_ref().unwrap();
        assert_eq!(v.entries.len(), 2, "copy 新增一条");
        // 原条目不动
        let orig = v.get("same-id").unwrap();
        assert_eq!(orig.title, "新标题");
        assert_eq!(orig.password, "current-pw");
        // 新 id 副本 = 快照字段
        let copy = v.entries.iter().find(|e| e.id != "same-id").unwrap();
        assert_ne!(copy.id, "same-id");
        assert_eq!(copy.title, "旧标题");
        assert_eq!(copy.username, "old-user");
        assert_eq!(copy.password, "snapshot-pw");
    }

    #[test]
    fn conflict_check_reports_id_and_username() {
        let (_dir, _vault_path, backups) = tm_env();
        let state = crate::AppState::default_for_test();
        *state.vault_path.lock().unwrap() = _dir.path().join("vault.enc");
        let mut sv = crate::vault::Vault::new();
        let mut se = tm_entry("快照条目", "snap-user", "pw");
        se.id = "same-id".to_string();
        sv.add(se);
        crate::vault::save_vault_file(&backups.join("backup-20260101.enc"), &sv, "master-pw").unwrap();

        // 场景1：当前库同 id、不同 username
        let mut cur = crate::vault::Vault::new();
        let mut e = tm_entry("当前条目", "cur-user", "pw");
        e.id = "same-id".to_string();
        cur.add(e);
        *state.vault.lock().unwrap() = Some(cur);
        let (exists, same_username) =
            check_conflict_core(&state, "master-pw", "backup-20260101.enc", "same-id").unwrap();
        assert!(exists);
        assert!(!same_username);

        // 场景2：同 id 且 username 相同
        let mut cur = crate::vault::Vault::new();
        let mut e = tm_entry("当前条目", "snap-user", "pw");
        e.id = "same-id".to_string();
        cur.add(e);
        *state.vault.lock().unwrap() = Some(cur);
        let (exists, same_username) =
            check_conflict_core(&state, "master-pw", "backup-20260101.enc", "same-id").unwrap();
        assert!(exists);
        assert!(same_username);

        // 场景3：当前库无该 id → 双 false
        let (exists, same_username) =
            check_conflict_core(&state, "master-pw", "backup-20260101.enc", "gone-id").unwrap();
        assert!(!exists);
        assert!(!same_username);
    }

    #[test]
    fn browse_undecryptable_returns_error_not_partial() {
        let (_dir, vault_path, backups) = tm_env();
        std::fs::write(backups.join("snapshot-manual-1700000001.enc"), b"garbage-not-encrypted").unwrap();
        let err = snapshot_browse_core(&vault_path, "master-pw", "snapshot-manual-1700000001.enc")
            .unwrap_err();
        assert!(err.contains("无法用当前主密码解密"), "应给统一解密失败文案: {err}");
        // 不存在与解密失败分开报（不外泄任何快照内容）
        assert!(snapshot_browse_core(&vault_path, "master-pw", "snapshot-manual-404.enc").is_err());
    }

    #[test]
    fn restore_mode_parses_only_replace_and_copy() {
        assert_eq!(RestoreMode::parse("replace").unwrap(), RestoreMode::Replace);
        assert_eq!(RestoreMode::parse("copy").unwrap(), RestoreMode::Copy);
        assert!(RestoreMode::parse("merge").is_err());
        assert!(RestoreMode::parse("").is_err());
        assert!(RestoreMode::parse("REPLACE").is_err(), "大小写敏感，前端契约只有小写");
    }

    #[test]
    fn restore_rejects_oversize_file() {
        let dir = std::env::temp_dir().join(format!("pv-big-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("big.cipher");
        // 稀疏文件占位超限大小（set_len 不占真实磁盘），metadata 校验应先于读取拒绝
        let f = std::fs::File::create(&path).unwrap();
        f.set_len(MAX_BACKUP_BYTES + 1).unwrap();
        drop(f);
        let err = restore_backup(&path, "pw").unwrap_err();
        assert!(err.contains("过大"), "应提示过大: {err}");
        std::fs::remove_dir_all(&dir).ok();
    }
}
