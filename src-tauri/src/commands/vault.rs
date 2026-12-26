//! 条目增删改查 / 垃圾箱 / TOTP 复制 / 分类 / 收藏等命令。

use crate::{AppState, count_dup_groups, note_categories, persist, phish, touch_activity, totp_code_value, vault};
use serde::Serialize;
use tauri::Emitter;
use tauri::State;
use zeroize::Zeroize;

/// V20：列表只返回脱敏 SafeEntry（掩码密码/TOTP），整库明文改走
/// gated `list_entries_full` / `get_entry`。
#[tauri::command]
pub fn list_entries(state: State<AppState>) -> Result<Vec<vault::SafeEntry>, String> {
    touch_activity(&state);
    let guard = state.vault.lock().unwrap();
    let v = guard.as_ref().ok_or("保险库已锁定")?;
    Ok(v.visible_entries().into_iter().map(|e| e.to_safe()).collect())
}

/// V20：整库明文批量读取（健康报告强度分布等确实需要全部密码的路径）。
/// 与 get_entry 同门：hello_confirm 开启时验证，30s 宽限让批量操作只弹一次；
/// 生物验证不可用时接受绑定 get_entry 动作的一次性回退授权。
/// 密钥材料（审查 I-1 同源）不随本出口下发：健康/批量路径无密钥需求，
/// 密钥元数据走 list_entries 的 SafeEntry.key，私钥本体唯一出口是 key_export_private。
#[tauri::command]
pub fn list_entries_full(state: State<AppState>, fallback_token: Option<String>) -> Result<Vec<vault::Entry>, String> {
    touch_activity(&state);
    super::gate::GET_ENTRY.require(&state, fallback_token.as_deref())?;
    let guard = state.vault.lock().unwrap();
    let v = guard.as_ref().ok_or("保险库已锁定")?;
    Ok(v.visible_entries()
        .into_iter()
        .map(|e| {
            let mut e = e.clone();
            e.key = None; // 私钥 blob 绝不进批量出口
            e
        })
        .collect())
}

/// V20：重复组成员（父级域名 + 用户名小写 + 密码 相同，≥2 条成组），
/// 服务端聚合后返回 SafeEntry 组——前端不再为分组拉整库明文。
#[tauri::command]
pub fn duplicate_groups(state: State<AppState>) -> Result<Vec<Vec<vault::SafeEntry>>, String> {
    touch_activity(&state);
    let guard = state.vault.lock().unwrap();
    let v = guard.as_ref().ok_or("保险库已锁定")?;
    Ok(crate::duplicate_group_sets(&v.visible_entries())
        .into_iter()
        .map(|g| g.into_iter().map(|e| e.to_safe()).collect())
        .collect())
}

/// V20：指定条目所在重复组的其余成员（不含自身）；不在任何组则空。
#[tauri::command]
pub fn duplicate_siblings(id: String, state: State<AppState>) -> Result<Vec<vault::SafeEntry>, String> {
    touch_activity(&state);
    let guard = state.vault.lock().unwrap();
    let v = guard.as_ref().ok_or("保险库已锁定")?;
    Ok(crate::duplicate_group_sets(&v.visible_entries())
        .into_iter()
        .find(|g| g.iter().any(|e| e.id == id))
        .map(|g| g.into_iter().filter(|e| e.id != id).map(|e| e.to_safe()).collect())
        .unwrap_or_default())
}

/// 单条目完整读取出口视图：密码/notes 等明文本就属 GET_ENTRY 门控范围，
/// 但密钥材料一律降级为 `KeySafeView` 元数据（审查 I-1）——私钥本体绝不经由
/// get_entry 往返（否则 update_entry 整体替换会迫使前端回传 blob），唯一明文出口是
/// gated `key_export_private`。`entry.key` 已置 None 且序列化时省略，JSON 里
/// 只有一个 `key` 字段 = 元数据视图。
#[derive(Debug, Clone, serde::Serialize)]
pub struct EntryFullView {
    /// 完整条目（key 置空；skip_serializing_if 保证扁平化后不出现空 key 字段）
    #[serde(flatten)]
    pub entry: vault::Entry,
    /// 密钥元数据视图（format/algo/fingerprint/comment，无 private_blob）
    pub key: Option<vault::KeySafeView>,
}

/// get_entry 核心（命令与测试共用）：门 → 取条目 → 密钥降级为元数据视图。
pub(crate) fn entry_full_view(state: &AppState, id: &str, token: Option<&str>) -> Result<EntryFullView, String> {
    // P1 同类：完整明文读取同样强制 hello_confirm；30s 宽限期让批量/连续取全量
    // （批量分类、编辑、QR 迁移）只弹一次验证；生物不可用走一次性回退授权
    super::gate::GET_ENTRY.require(state, token)?;
    let guard = state.vault.lock().unwrap();
    let v = guard.as_ref().ok_or("保险库已锁定")?;
    let mut entry = v
        .visible_entries()
        .into_iter()
        .find(|e| e.id == id)
        .cloned()
        .ok_or_else(|| "条目不存在".to_string())?;
    let key = entry.key.take().map(|k| k.safe_view());
    Ok(EntryFullView { entry, key })
}

/// 单条目完整读取（含明文）：列表/搜索只用脱敏 SafeEntry，按需取全文，
/// 避免完整密码库常驻前端内存。
#[tauri::command]
pub fn get_entry(id: String, state: State<AppState>, fallback_token: Option<String>) -> Result<EntryFullView, String> {
    touch_activity(&state);
    entry_full_view(&state, &id, fallback_token.as_deref())
}

/// 可合并重复组数（父级域名 + 用户名小写 + 密码 相同，与前端 duplicateGroups 语义一致）。
/// 在 Rust 端计算，前端仅拿数字，避免仅为徽章计数把整库明文拉进 JS。
#[tauri::command]
pub fn count_duplicate_groups(state: State<AppState>) -> Result<usize, String> {
    touch_activity(&state);
    let guard = state.vault.lock().unwrap();
    let v = guard.as_ref().ok_or("保险库已锁定")?;
    Ok(count_dup_groups(&v.visible_entries()))
}

#[tauri::command]
pub fn search_entries(state: State<AppState>, query: String) -> Result<Vec<vault::SafeEntry>, String> {
    touch_activity(&state);
    let guard = state.vault.lock().unwrap();
    let v = guard.as_ref().ok_or("保险库已锁定")?;
    Ok(v.search(&query)
        .into_iter()
        .filter(|e| e.deleted_at.is_none())
        .map(|e| e.to_safe())
        .collect())
}

/// 复制密码到剪贴板，并按设置定时清除；同时刷新条目 last_used_at。
#[tauri::command]
pub fn copy_password(id: String, state: State<AppState>, fallback_token: Option<String>) -> Result<(), String> {
    touch_activity(&state);
    // P1 同类：复制明文到系统剪贴板（可被任意进程读取），每次强制验证，无宽限；
    // 生物验证不可用/被取消时接受绑定 copy_password 的一次性回退授权
    super::gate::COPY_PASSWORD.require(&state, fallback_token.as_deref())?;
    let password = {
        let guard = state.vault.lock().map_err(|e| e.to_string())?;
        let vault = guard.as_ref().ok_or("保险库已锁定")?;
        vault
            .entries
            .iter()
            .find(|e| e.id == id)
            .map(|e| e.password.clone())
            .ok_or("条目不存在")?
    };
    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    clipboard.set_text(password).map_err(|e| e.to_string())?;
    // 定时清除剪贴板（读取设置中的 clipboard_clear_seconds）
    let seconds = state.settings.lock().unwrap().clipboard_clear_seconds;
    if seconds > 0 {
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(seconds));
            if let Ok(mut cb) = arboard::Clipboard::new() {
                let _ = cb.clear();
            }
        });
    }
    // 必须出块释放 vault 锁后再 persist，否则与 persist 内的 vault.lock() 死锁
    let changed = {
        let mut guard = state.vault.lock().map_err(|e| e.to_string())?;
        let v = guard.as_mut().ok_or("保险库已锁定")?;
        v.touch_used(&id)
    };
    if changed {
        persist(&state)
    } else {
        Ok(())
    }
}

/// 按需返回明文密码（前端展示用，不落剪贴板）。
/// P1：`hello_confirm` 开启时后端强制生物验证（解锁态也强制，与扩展 socket `get` 通道对齐），
/// 防止前端注入脚本直接 `invoke` 绕过确认拖走明文。
#[tauri::command]
pub fn reveal_password(id: String, state: State<AppState>, fallback_token: Option<String>) -> Result<String, String> {
    touch_activity(&state);
    // grace 0 = 每次强制验证（不因宽限跳过），成功后刷新 last_verified_at，
    // 供 get_entry 宽限期复用「刚验证过」的标记；生物不可用时接受一次性回退授权
    super::gate::REVEAL_PASSWORD.require(&state, fallback_token.as_deref())?;
    let guard = state.vault.lock().map_err(|e| e.to_string())?;
    let vault = guard.as_ref().ok_or("保险库已锁定")?;
    let entry = vault.entries.iter().find(|e| e.id == id).ok_or("条目不存在")?;
    Ok(entry.password.clone())
}

/// V45：按需返回 password 型自定义字段的明文值（列表/详情只拿脱敏 SafeEntry，
/// 掩码值永远无法还原）。非 password 类型走明文透传，无需此通道，直接拒绝。
#[tauri::command]
pub fn reveal_custom_field(id: String, label: String, state: State<AppState>, fallback_token: Option<String>) -> Result<String, String> {
    touch_activity(&state);
    super::gate::REVEAL_CUSTOM_FIELD.require(&state, fallback_token.as_deref())?;
    reveal_custom_field_inner(&state, &id, &label)
}

pub(crate) fn reveal_custom_field_inner(state: &AppState, id: &str, label: &str) -> Result<String, String> {
    let guard = state.vault.lock().map_err(|e| e.to_string())?;
    let vault = guard.as_ref().ok_or("保险库已锁定")?;
    let entry = vault.entries.iter().find(|e| e.id == id).ok_or("条目不存在")?;
    let field = entry.custom_fields.iter().find(|f| f.label == label).ok_or("字段不存在")?;
    if field.field_type != "password" {
        return Err("该字段无需验证即可查看".into());
    }
    Ok(field.value.clone())
}

/// V45：复制 password 型自定义字段到系统剪贴板并按设置定时清除（对齐 copy_password）。
#[tauri::command]
pub fn copy_custom_field(id: String, label: String, state: State<AppState>, fallback_token: Option<String>) -> Result<(), String> {
    touch_activity(&state);
    super::gate::COPY_CUSTOM_FIELD.require(&state, fallback_token.as_deref())?;
    let touched = copy_custom_field_inner(&state, &id, &label)?;
    if touched {
        persist(&state)
    } else {
        Ok(())
    }
}

/// 返回是否刷新了 last_used_at（true 时调用方需 persist）。
pub(crate) fn copy_custom_field_inner(state: &AppState, id: &str, label: &str) -> Result<bool, String> {
    let value = {
        let guard = state.vault.lock().map_err(|e| e.to_string())?;
        let vault = guard.as_ref().ok_or("保险库已锁定")?;
        let entry = vault.entries.iter().find(|e| e.id == id).ok_or("条目不存在")?;
        let field = entry.custom_fields.iter().find(|f| f.label == label).ok_or("字段不存在")?;
        if field.field_type != "password" {
            return Err("该字段无需验证即可复制".into());
        }
        field.value.clone()
    };
    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    clipboard.set_text(value).map_err(|e| e.to_string())?;
    let seconds = state.settings.lock().unwrap().clipboard_clear_seconds;
    if seconds > 0 {
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(seconds));
            if let Ok(mut cb) = arboard::Clipboard::new() {
                let _ = cb.clear();
            }
        });
    }
    let changed = {
        let mut guard = state.vault.lock().map_err(|e| e.to_string())?;
        let v = guard.as_mut().ok_or("保险库已锁定")?;
        v.touch_used(id)
    };
    Ok(changed)
}

/// L01：删除分类时剥离所有条目上的该分类引用，防止分类「复活」。
/// 返回是否发生变更（true 时命令层 persist + 审计）。
pub(crate) fn remove_category_refs_inner(state: &AppState, name: &str) -> Result<bool, String> {
    let mut guard = state.vault.lock().map_err(|e| e.to_string())?;
    let v = guard.as_mut().ok_or("保险库已锁定")?;
    let mut changed = false;
    for e in v.entries.iter_mut() {
        if e.categories.iter().any(|c| c == name) {
            e.categories.retain(|c| c != name);
            changed = true;
        }
    }
    Ok(changed)
}

/// L01：删除分类引用（非明文泄露操作，不挂门；改动即 persist + 审计）。
#[tauri::command]
pub fn remove_category_refs(name: String, state: State<AppState>) -> Result<(), String> {
    touch_activity(&state);
    if remove_category_refs_inner(&state, &name)? {
        crate::audit::audit(&crate::audit_dir(&state), "remove_category", &format!("删除分类引用: {name}"));
        crate::persist(&state)?;
    }
    Ok(())
}

/// 复制用户名到剪贴板，并刷新条目 last_used_at。
#[tauri::command]
pub fn copy_username(id: String, state: State<AppState>) -> Result<(), String> {
    touch_activity(&state);
    let username = {
        let guard = state.vault.lock().map_err(|e| e.to_string())?;
        let vault = guard.as_ref().ok_or("保险库已锁定")?;
        vault
            .entries
            .iter()
            .find(|e| e.id == id)
            .map(|e| e.username.clone())
            .ok_or("条目不存在")?
    };
    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    clipboard.set_text(username).map_err(|e| e.to_string())?;
    let seconds = state.settings.lock().unwrap().clipboard_clear_seconds;
    if seconds > 0 {
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(seconds));
            if let Ok(mut cb) = arboard::Clipboard::new() {
                let _ = cb.clear();
            }
        });
    }
    let changed = {
        let mut guard = state.vault.lock().map_err(|e| e.to_string())?;
        let v = guard.as_mut().ok_or("保险库已锁定")?;
        v.touch_used(&id)
    };
    if changed {
        persist(&state)
    } else {
        Ok(())
    }
}

/// TOTP 密钥元数据（不含密钥本身，供前端渲染配置展示）。
#[derive(Serialize)]
pub struct TotpMeta {
    pub algorithm: Option<String>,
    pub digits: Option<u32>,
    pub period: Option<u64>,
}

/// 返回条目的 TOTP 配置元数据（算法/位数/步长，不含 secret）。
#[tauri::command]
pub fn get_totp_secret_meta(id: String, state: State<AppState>) -> Result<TotpMeta, String> {
    let guard = state.vault.lock().map_err(|e| e.to_string())?;
    let vault = guard.as_ref().ok_or("保险库已锁定")?;
    let entry = vault.entries.iter().find(|e| e.id == id).ok_or("条目不存在")?;
    Ok(TotpMeta {
        algorithm: entry.totp_algorithm.clone(),
        digits: entry.totp_digits,
        period: entry.totp_period,
    })
}

/// 生成 TOTP 验证码并复制到剪贴板，返回验证码；刷新条目 last_used_at。
#[tauri::command]
pub fn copy_totp(id: String, state: State<AppState>) -> Result<String, String> {
    touch_activity(&state);
    let code = {
        let guard = state.vault.lock().map_err(|e| e.to_string())?;
        let vault = guard.as_ref().ok_or("保险库已锁定")?;
        let entry = vault.entries.iter().find(|e| e.id == id).ok_or("条目不存在")?;
        let secret = entry.totp_secret.as_deref().ok_or("无 TOTP 密钥")?;
        totp_code_value(secret, entry.totp_algorithm.as_deref(), entry.totp_digits, entry.totp_period)
            .map_err(|e| e.to_string())?
    };
    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    clipboard.set_text(&code).map_err(|e| e.to_string())?;
    let seconds = state.settings.lock().unwrap().clipboard_clear_seconds;
    if seconds > 0 {
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(seconds));
            if let Ok(mut cb) = arboard::Clipboard::new() {
                let _ = cb.clear();
            }
        });
    }
    let changed = {
        let mut guard = state.vault.lock().map_err(|e| e.to_string())?;
        let v = guard.as_mut().ok_or("保险库已锁定")?;
        v.touch_used(&id)
    };
    if changed {
        persist(&state)?;
    }
    Ok(code)
}

/// 生成条目的 TOTP 验证码（仅返回，不落剪贴板，供前端展示）。
/// 注意：不调用 touch_activity —— 该命令由前端每 30s 轮询刷新，若刷新活动时间会
/// 让自动锁定永远无法触发（卡片持续刷新验证码）。
#[tauri::command]
pub fn get_totp_code(id: String, state: State<AppState>) -> Result<String, String> {
    let guard = state.vault.lock().map_err(|e| e.to_string())?;
    let vault = guard.as_ref().ok_or("保险库已锁定")?;
    let entry = vault.entries.iter().find(|e| e.id == id).ok_or("条目不存在")?;
    let secret = entry.totp_secret.as_deref().ok_or("无 TOTP 密钥")?;
    totp_code_value(secret, entry.totp_algorithm.as_deref(), entry.totp_digits, entry.totp_period)
        .map_err(|e| e.to_string())
}

/// 检查单条目是否命中仿冒检测（供 QuickPanel 复制密码前确认，与主界面打开前一致）。
#[tauri::command]
pub fn phish_check(state: State<AppState>, id: String) -> Result<Option<phish::PhishFinding>, String> {
    let guard = state.vault.lock().unwrap();
    let v = guard.as_ref().ok_or("保险库已锁定")?;
    let findings = phish::phish_scan(&v.entries);
    Ok(findings.into_iter().find(|f| f.entry_id == id))
}

#[tauri::command]
pub fn get_categories(state: State<AppState>) -> Vec<String> {
    state.settings.lock().unwrap().categories.clone()
}

#[tauri::command(rename_all = "snake_case")]
pub fn create_entry(
    app: tauri::AppHandle,
    state: State<AppState>,
    title: String,
    username: String,
    password: String,
    url: String,
    notes: String,
    entry_type: String,
    categories: Vec<String>,
    totp_secret: Option<String>,
    totp_algorithm: Option<String>,
    totp_digits: Option<u32>,
    totp_period: Option<u64>,
    custom_fields: Vec<vault::CustomField>,
    // 密钥材料（审查 I1：新建一次性建条目+挂钥，不再 create→update 两段写）；
    // None/空 blob 不挂载，imported_at 缺省由服务端补时（见 KeySecret::attach_key_on_create）。
    key: Option<crate::commands::keys::KeySecret>,
) -> Result<vault::Entry, String> {
    touch_activity(&state);
    let first = categories.first().cloned().unwrap_or_default();
    let mut e = vault::Entry::new(title, username, password, url, notes, first, totp_secret);
    e.categories = categories;
    e.entry_type = entry_type;
    e.sync_category_legacy();
    e.totp_algorithm = totp_algorithm;
    e.totp_digits = totp_digits;
    e.totp_period = totp_period;
    e.custom_fields = custom_fields;
    e = crate::commands::keys::KeySecret::attach_key_on_create(e, key);
    {
        let mut guard = state.vault.lock().unwrap();
        guard.as_mut().ok_or("保险库已锁定")?.add(e.clone());
    }
    persist(&state)?;
    note_categories(&state, &e.categories)?;
    let _ = app.emit("vault-changed", ());
    Ok(e)
}

/// 更新条目。密钥合并契约（审查 I-1，合并实现在 `Vault::update` 数据层，扩展保存等
/// 全部写路径同享）：请求 entry.key 为 None 或空 blob 元数据回显（get_entry 已不下发
/// blob，前端编辑往返天然不带）→ 保留库内既有密钥；仅 Some(含真实 blob) 的导入路径替换。
#[tauri::command]
pub fn update_entry(app: tauri::AppHandle, state: State<AppState>, entry: vault::Entry) -> Result<(), String> {
    touch_activity(&state);
    let cats = entry.categories.clone();
    let mut e = entry;
    e.touch();
    e.sync_category_legacy();
    {
        let mut guard = state.vault.lock().unwrap();
        let v = guard.as_mut().ok_or("保险库已锁定")?;
        if !v.update(e) {
            return Err("条目不存在".into());
        }
    }
    persist(&state)?;
    note_categories(&state, &cats)?;
    let _ = app.emit("vault-changed", ());
    Ok(())
}

#[tauri::command]
pub fn delete_entry(app: tauri::AppHandle, state: State<AppState>, id: String) -> Result<(), String> {
    touch_activity(&state);
    {
        let mut guard = state.vault.lock().unwrap();
        let v = guard.as_mut().ok_or("保险库已锁定")?;
        if !v.soft_delete(&id) {
            return Err("条目不存在".into());
        }
    }
    persist(&state)?;
    let _ = app.emit("vault-changed", ());
    Ok(())
}

#[tauri::command]
pub fn delete_entries(app: tauri::AppHandle, state: State<AppState>, ids: Vec<String>) -> Result<(), String> {
    touch_activity(&state);
    {
        let mut guard = state.vault.lock().unwrap();
        let v = guard.as_mut().ok_or("保险库已锁定")?;
        let mut any = false;
        for id in &ids {
            if v.soft_delete(id) {
                any = true;
            }
        }
        if !any {
            return Err("没有可删除的条目".into());
        }
    }
    persist(&state)?;
    let _ = app.emit("vault-changed", ());
    Ok(())
}

#[tauri::command]
pub fn update_entries_password(app: tauri::AppHandle, state: State<AppState>, ids: Vec<String>, mut password: String) -> Result<(), String> {
    touch_activity(&state);
    let n = {
        let mut guard = state.vault.lock().unwrap();
        match guard.as_mut() {
            Some(v) => v.update_passwords(&ids, &password),
            None => {
                password.zeroize();
                return Err("保险库已锁定".into());
            }
        }
    };
    if n == 0 {
        password.zeroize();
        return Err("没有可更新的条目".into());
    }
    password.zeroize();
    persist(&state)?;
    let _ = app.emit("vault-changed", ());
    Ok(())
}

#[tauri::command]
pub fn trash_list(state: State<AppState>) -> Result<Vec<vault::SafeEntry>, String> {
    let guard = state.vault.lock().unwrap();
    let v = guard.as_ref().ok_or("保险库已锁定")?;
    Ok(v.trash_entries().into_iter().map(|e| e.to_safe()).collect())
}

#[tauri::command]
pub fn trash_restore(app: tauri::AppHandle, state: State<AppState>, id: String) -> Result<(), String> {
    {
        let mut guard = state.vault.lock().unwrap();
        let v = guard.as_mut().ok_or("保险库已锁定")?;
        if !v.restore(&id) {
            return Err("条目不存在".into());
        }
    }
    persist(&state)?;
    let _ = app.emit("vault-changed", ());
    Ok(())
}

#[tauri::command]
pub fn trash_restore_many(app: tauri::AppHandle, state: State<AppState>, ids: Vec<String>) -> Result<(), String> {
    {
        let mut guard = state.vault.lock().unwrap();
        let v = guard.as_mut().ok_or("保险库已锁定")?;
        let mut any = false;
        for id in &ids {
            if v.restore(id) {
                any = true;
            }
        }
        if !any {
            return Err("没有可恢复的条目".into());
        }
    }
    persist(&state)?;
    let _ = app.emit("vault-changed", ());
    Ok(())
}

#[tauri::command]
pub fn trash_purge(app: tauri::AppHandle, state: State<AppState>, id: String) -> Result<(), String> {
    {
        let mut guard = state.vault.lock().unwrap();
        let v = guard.as_mut().ok_or("保险库已锁定")?;
        if !v.purge(&id) {
            return Err("条目不存在".into());
        }
    }
    persist(&state)?;
    let _ = app.emit("vault-changed", ());
    Ok(())
}

#[tauri::command]
pub fn trash_purge_all(app: tauri::AppHandle, state: State<AppState>) -> Result<usize, String> {
    let n = {
        let mut guard = state.vault.lock().unwrap();
        let v = guard.as_mut().ok_or("保险库已锁定")?;
        v.purge_trash()
    };
    persist(&state)?;
    let _ = app.emit("vault-changed", ());
    Ok(n)
}

#[tauri::command]
pub fn touch_used(app: tauri::AppHandle, state: State<AppState>, id: String) -> Result<(), String> {
    // 必须出块释放 vault 锁后再 persist，否则与 persist 内的 vault.lock() 死锁（主线程卡死）
    let changed = {
        let mut guard = state.vault.lock().unwrap();
        let v = guard.as_mut().ok_or("保险库已锁定")?;
        v.touch_used(&id)
    };
    if changed {
        persist(&state)?;
        let _ = app.emit("vault-changed", ());
    }
    Ok(())
}

#[tauri::command]
pub fn set_favorite(app: tauri::AppHandle, state: State<AppState>, id: String, favorite: bool) -> Result<(), String> {
    {
        let mut guard = state.vault.lock().unwrap();
        let v = guard.as_mut().ok_or("保险库已锁定")?;
        if !v.set_favorite(&id, favorite) {
            return Err("条目不存在".into());
        }
    }
    persist(&state)?;
    let _ = app.emit("vault-changed", ());
    Ok(())
}

#[tauri::command]
pub fn get_vault_path(state: State<AppState>) -> String {
    state.vault_path.lock().unwrap().display().to_string()
}

#[tauri::command]
pub fn entry_history(state: State<AppState>, id: String, fallback_token: Option<String>) -> Result<Vec<vault::PasswordRecord>, String> {
    touch_activity(&state);
    // V21：历史密码是明文旧密码，hello_confirm 开启时强制验证（每次，无宽限）；
    // 生物不可用时接受绑定 entry_history 的一次性回退授权
    super::gate::ENTRY_HISTORY.require(&state, fallback_token.as_deref())?;
    let guard = state.vault.lock().unwrap();
    let v = guard.as_ref().ok_or("保险库已锁定")?;
    let e = v.get(&id).ok_or("条目不存在")?;
    Ok(e.password_history.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    fn test_state(entry: Option<vault::Entry>) -> AppState {
        let dir = tempfile::tempdir().unwrap().keep();
        let vault = entry.map(|e| {
            let mut v = vault::Vault::new();
            v.entries.push(e);
            v
        });
        AppState {
            vault_path: Mutex::new(dir.join("vault.enc")),
            settings_path: Mutex::new(dir.join("settings.json")),
            vault: Arc::new(Mutex::new(vault)),
            master: Mutex::new(None),
            settings: Mutex::new(crate::Settings::default()),
            lockout: Mutex::new(crate::lockout::LockoutState { failed_attempts: 0, locked_until: 0 }),
            pwned_ids_path: Mutex::new(dir.join("pwned.json")),
            pwned_ids: Mutex::new(Vec::new()),
            pwned_check_running: Mutex::new(false),
            import_pending: Mutex::new(None),
            last_active: Arc::new(std::sync::atomic::AtomicI64::new(0)),
            fill_auth: Arc::new(std::sync::atomic::AtomicI64::new(0)),
            fallback_auth: Mutex::new(None),
            last_verified_at: Mutex::new(None),
            sync_gen: Arc::new(std::sync::atomic::AtomicI64::new(0)),
            sync_op: tokio::sync::Mutex::new(()),
            app_handle: None,
        }
    }

    fn entry_with_fields() -> vault::Entry {
        let mut e = vault::Entry::new(
            "测试站点".into(), "u".into(), "p".into(), "https://a.com".into(), "".into(), "".into(), None,
        );
        e.custom_fields = vec![
            vault::CustomField { label: "API 密钥".into(), value: "secret-field-1".into(), field_type: "password".into() },
            vault::CustomField { label: "手机号".into(), value: "13800001111".into(), field_type: "text".into() },
        ];
        e
    }

    #[test]
    fn reveal_custom_field_returns_plaintext_only_for_password_type() {
        let state = test_state(Some(entry_with_fields()));
        let id = state.vault.lock().unwrap().as_ref().unwrap().entries[0].id.clone();
        assert_eq!(reveal_custom_field_inner(&state, &id, "API 密钥").unwrap(), "secret-field-1");
        // 非 password 类型本就以明文下发，走此通道 = 调用方搞错了，直接拒绝
        assert_eq!(reveal_custom_field_inner(&state, &id, "手机号").unwrap_err(), "该字段无需验证即可查看");
        assert_eq!(reveal_custom_field_inner(&state, &id, "不存在").unwrap_err(), "字段不存在");
        assert_eq!(reveal_custom_field_inner(&state, "no-such-id", "API 密钥").unwrap_err(), "条目不存在");
    }

    #[test]
    fn reveal_custom_field_rejects_when_locked() {
        let state = test_state(None);
        assert!(reveal_custom_field_inner(&state, "any", "any").unwrap_err().contains("保险库已锁定"));
    }

    #[test]
    fn copy_custom_field_rejects_non_password_and_missing_before_clipboard() {
        let state = test_state(Some(entry_with_fields()));
        let id = state.vault.lock().unwrap().as_ref().unwrap().entries[0].id.clone();
        // 这些分支在触碰剪贴板之前就返回，测试无需真实剪贴板
        assert_eq!(copy_custom_field_inner(&state, &id, "手机号").unwrap_err(), "该字段无需验证即可复制");
        assert_eq!(copy_custom_field_inner(&state, &id, "不存在").unwrap_err(), "字段不存在");
        assert!(copy_custom_field_inner(&state, "no-such-id", "x").unwrap_err().contains("条目不存在"));
    }

    fn entry_with_categories() -> vault::Entry {
        let mut e = vault::Entry::new(
            "银行".into(), "u".into(), "p".into(), "".into(), "".into(), "".into(), None,
        );
        e.categories = vec!["银行".into(), "工作".into()];
        e
    }

    #[test]
    fn remove_category_refs_strips_entries_and_reports_change() {
        let state = test_state(Some(entry_with_categories()));
        let id = state.vault.lock().unwrap().as_ref().unwrap().entries[0].id.clone();
        // 存在该分类：剥离引用并报告变更
        assert!(remove_category_refs_inner(&state, "银行").unwrap());
        let v = state.vault.lock().unwrap();
        let e = v.as_ref().unwrap().entries.iter().find(|e| e.id == id).unwrap();
        assert_eq!(e.categories, vec!["工作".to_string()]);
        // 已无该分类：不再报告变更
        drop(v);
        assert!(!remove_category_refs_inner(&state, "银行").unwrap());
    }
}
