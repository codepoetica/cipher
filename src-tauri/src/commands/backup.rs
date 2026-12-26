//! 导入导出（CSV / JSON / HTML / 加密备份）与备份提醒命令。

use crate::{AppState, backup, import_export, persist, touch_activity, vault};
use serde::Serialize;
use tauri::{Emitter, State};
use zeroize::{Zeroize, Zeroizing};

// ── 全库时间机器（spec 2026-08-28，plan Task 2） ────────────────────────

/// `snapshot_browse` 的返回：日期标签 + 瘦身条目（无任何敏感字段）
#[derive(Serialize)]
pub struct SnapshotBrowseView {
    pub date_label: String,
    pub entries: Vec<backup::SnapshotEntryView>,
}

/// `snapshot_check_conflict` 的返回
#[derive(Serialize)]
pub struct SnapshotConflictView {
    pub exists: bool,
    pub same_username: bool,
}

/// `snapshot_restore_entry` 的返回：action ∈ "replaced" | "added"
#[derive(Serialize)]
pub struct SnapshotRestoreView {
    pub action: String,
}

/// `snapshot_create_manual` 的返回：新快照文件名（前端选中并立即浏览它）
#[derive(Serialize)]
pub struct SnapshotCreatedView {
    pub name: String,
}

/// 解锁守卫：vault 未解锁（或主密码缺失）一律「保险库已锁定」
fn require_unlocked(state: &State<'_, AppState>) -> Result<(), String> {
    let guard = state.vault.lock().unwrap();
    if guard.is_none() {
        return Err("保险库已锁定".into());
    }
    Ok(())
}

/// 解锁态取主密码克隆（MlockedString::clone 为独立 mlock 副本），锁即取即放
fn unlocked_master(state: &State<'_, AppState>) -> Result<crate::memlock::MlockedString, String> {
    require_unlocked(state)?;
    state
        .master
        .lock()
        .unwrap()
        .clone()
        .ok_or_else(|| "保险库已锁定".to_string())
}

/// 快照列表（时间机器左栏）：两池合并 + readable 试解密。
/// 逐项试解密是秒级开销（见 backup::snapshot_list_view 的成本评估），
/// 全程放 spawn_blocking，避免冻结 UI 主线程。
#[tauri::command]
pub async fn snapshot_list(state: State<'_, AppState>) -> Result<Vec<backup::SnapshotMetaView>, String> {
    touch_activity(&state);
    let master = unlocked_master(&state)?;
    let vault_path = state.vault_path.lock().unwrap().clone();
    tauri::async_runtime::spawn_blocking(move || backup::snapshot_list_view(&vault_path, &master))
        .await
        .map_err(|e| format!("快照列表任务失败: {e}"))
}

/// 浏览快照：按需解密单份快照 → 瘦身条目视图（仅解锁态；路径穿越名在核心内拒绝）
#[tauri::command]
pub async fn snapshot_browse(
    state: State<'_, AppState>,
    name: String,
) -> Result<SnapshotBrowseView, String> {
    touch_activity(&state);
    let master = unlocked_master(&state)?;
    let vault_path = state.vault_path.lock().unwrap().clone();
    let (date_label, entries) =
        tauri::async_runtime::spawn_blocking(move || backup::snapshot_browse_core(&vault_path, &master, &name))
            .await
            .map_err(|e| format!("快照浏览任务失败: {e}"))??;
    Ok(SnapshotBrowseView { date_label, entries })
}

/// 冲突检测：当前库是否已有同 id 条目、username 是否一致（决定恢复弹层给哪些选项）
#[tauri::command]
pub async fn snapshot_check_conflict(
    state: State<'_, AppState>,
    name: String,
    entry_id: String,
) -> Result<SnapshotConflictView, String> {
    touch_activity(&state);
    let master = unlocked_master(&state)?;
    let (exists, same_username) = backup::check_conflict_core(&state, &master, &name, &entry_id)?;
    Ok(SnapshotConflictView { exists, same_username })
}

/// 单条恢复：replace=覆盖同 id 条目（走既有更新语义，密码变更记历史）；copy=新 uuid 存副本。
/// 恢复后 persist 落盘 + 广播 vault-changed，并留审计（时间机器改写主库必须可追溯）。
#[tauri::command]
pub async fn snapshot_restore_entry(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    name: String,
    entry_id: String,
    mode: String,
) -> Result<SnapshotRestoreView, String> {
    touch_activity(&state);
    let mode = backup::RestoreMode::parse(&mode)?;
    let master = unlocked_master(&state)?;
    let action = backup::snapshot_restore_core(&state, &master, &name, &entry_id, mode)?;
    persist(&state)?;
    let mode_label = match mode {
        backup::RestoreMode::Replace => "replace",
        backup::RestoreMode::Copy => "copy",
    };
    crate::audit::audit(
        &crate::audit_dir(&state),
        "snapshot_restore",
        &format!("从快照恢复条目({mode_label}): {entry_id}"),
    );
    let _ = app.emit("vault-changed", ());
    Ok(SnapshotRestoreView { action: action.to_string() })
}

/// 手动快照：把当前保险库复制为 snapshot-manual-<ts>.enc（仅解锁态；核心已做上限裁剪）
#[tauri::command]
pub async fn snapshot_create_manual(state: State<'_, AppState>) -> Result<SnapshotCreatedView, String> {
    touch_activity(&state);
    require_unlocked(&state)?;
    let vault_path = state.vault_path.lock().unwrap().clone();
    let dest = tauri::async_runtime::spawn_blocking(move || backup::snapshot_create_manual(&vault_path))
        .await
        .map_err(|e| format!("快照创建任务失败: {e}"))??;
    let name = dest
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .ok_or("快照创建失败")?;
    Ok(SnapshotCreatedView { name })
}

/// 是否从未导出过加密备份（用于首次备份提醒）
#[tauri::command]
pub fn backup_hint(state: State<AppState>) -> bool {
    let path = state.vault_path.lock().unwrap().clone();
    let dir = path
        .parent()
        .map(|p| p.join("backups"))
        .unwrap_or_else(|| std::path::PathBuf::from("backups"));
    std::fs::read_dir(&dir)
        .map(|rd| rd.filter_map(|e| e.ok()).all(|e| !e.path().is_file()))
        .unwrap_or(true)
}

/// 文件对话框必须在主线程打开（macOS 强制要求，Windows 命令线程可用但统一走主线程更稳）。
/// run_on_main_thread + oneshot 同步等待结果；返回用户选择的路径，取消返回「已取消」。
#[cfg(not(target_os = "ios"))]
fn pick_file(
    app: &tauri::AppHandle,
    filters: &[(&str, &[&str])],
) -> Result<std::path::PathBuf, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    let mut dlg = rfd::FileDialog::new();
    for (name, exts) in filters {
        dlg = dlg.add_filter(*name, exts);
    }
    app.run_on_main_thread(move || {
        let _ = tx.send(dlg.pick_file());
    })
    .map_err(|e| format!("打开文件对话框失败: {e}"))?;
    rx.recv()
        .map_err(|_| "打开文件对话框失败".to_string())?
        .ok_or_else(|| "已取消".to_string())
}

#[cfg(not(target_os = "ios"))]
pub(crate) fn save_file(
    app: &tauri::AppHandle,
    filters: &[(&str, &[&str])],
    file_name: &str,
) -> Result<std::path::PathBuf, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    let mut dlg = rfd::FileDialog::new().set_file_name(file_name);
    for (name, exts) in filters {
        dlg = dlg.add_filter(*name, exts);
    }
    app.run_on_main_thread(move || {
        let _ = tx.send(dlg.save_file());
    })
    .map_err(|e| format!("打开文件对话框失败: {e}"))?;
    rx.recv()
        .map_err(|_| "打开文件对话框失败".to_string())?
        .ok_or_else(|| "已取消".to_string())
}

/// F20：CSV 导入文件大小上限（10 MiB）
const MAX_CSV_BYTES: u64 = 10 * 1024 * 1024;

/// 导入预览行：非敏感字段（密码明文留在服务端缓存，不跨 IPC 传输）
#[derive(Serialize)]
pub struct ImportPreviewRow {
    pub title: String,
    pub username: String,
    pub url: String,
    pub category: String,
}

#[derive(Serialize)]
pub struct ImportPreview {
    pub total: usize,
    pub rows: Vec<ImportPreviewRow>,
}

/// 导入预览：选文件（csv/json）→ 解析 → 缓存完整条目 → 返回非敏感预览行。
#[cfg(not(target_os = "ios"))]
#[tauri::command]
pub async fn import_parse_file(app: tauri::AppHandle, state: State<'_, AppState>) -> Result<ImportPreview, String> {
    let path = pick_file(&app, &[("CSV / JSON", &["csv", "json"])])?;
    let meta = std::fs::metadata(&path).map_err(|e| e.to_string())?;
    if meta.len() > MAX_CSV_BYTES {
        return Err(format!("导入文件过大（{} 字节，上限 {MAX_CSV_BYTES}）", meta.len()));
    }
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let entries = if path.to_string_lossy().ends_with(".json") {
        import_export::import_json(&text)?
    } else {
        import_export::import_csv(&text)
    };
    let total = entries.len();
    let rows: Vec<ImportPreviewRow> = entries
        .iter()
        .map(|e| ImportPreviewRow {
            title: e.title.clone(),
            username: e.username.clone(),
            url: e.url.clone(),
            category: e.category.clone(),
        })
        .collect();
    // 缓存解析结果供确认消费；下一次 parse 覆盖旧缓存
    *state.import_pending.lock().unwrap() = Some(entries);
    Ok(ImportPreview { total, rows })
}

/// 确认导入：按行索引从缓存落库（密码明文不二次跨 IPC）。
#[cfg(not(target_os = "ios"))]
#[tauri::command]
pub async fn import_confirm(app: tauri::AppHandle, state: State<'_, AppState>, selected: Vec<usize>) -> Result<usize, String> {
    let entries = state
        .import_pending
        .lock()
        .unwrap()
        .take()
        .ok_or("没有待确认的导入（请先选择文件）")?;
    let mut chosen: Vec<vault::Entry> = Vec::new();
    for i in &selected {
        if let Some(e) = entries.get(*i) {
            chosen.push(e.clone());
        }
    }
    let count = chosen.len();
    {
        let mut guard = state.vault.lock().unwrap();
        let v = guard.as_mut().ok_or("保险库已锁定")?;
        v.entries.extend(chosen);
    }
    persist(&state)?;
    let _ = app.emit("vault-changed", ());
    Ok(count)
}

#[cfg(not(target_os = "ios"))]
#[tauri::command]
pub async fn import_csv_file(app: tauri::AppHandle, state: State<'_, AppState>) -> Result<usize, String> {
    let path = pick_file(&app, &[("CSV", &["csv"])])?;
    let meta = std::fs::metadata(&path).map_err(|e| e.to_string())?;
    if meta.len() > MAX_CSV_BYTES {
        return Err(format!("CSV 文件过大（{} 字节，上限 {MAX_CSV_BYTES}）", meta.len()));
    }
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let entries = import_export::import_csv(&text);
    let count = entries.len();
    {
        let mut guard = state.vault.lock().unwrap();
        let v = guard.as_mut().ok_or("保险库已锁定")?;
        v.entries.extend(entries);
    }
    persist(&state)?;
    let _ = app.emit("vault-changed", ());
    Ok(count)
}

#[cfg(not(target_os = "ios"))]
#[tauri::command]
pub async fn export_csv_file(app: tauri::AppHandle, state: State<'_, AppState>, fallback_token: Option<String>) -> Result<(), String> {
    // V50：明文导出（批量明文落盘）走门矩阵最高等级——每次强制验证；
    // 生物验证不可用/被取消时接受绑定 export_plaintext 的一次性回退授权
    super::gate::EXPORT_PLAINTEXT.require(&state, fallback_token.as_deref())?;
    let path = save_file(&app, &[("CSV", &["csv"])], "passwords.csv")?;
    let entries: Vec<vault::Entry> = {
        let guard = state.vault.lock().unwrap();
        guard.as_ref().ok_or("保险库已锁定")?
            .visible_entries().into_iter().cloned().collect()
    };
    let csv = import_export::export_csv(&entries).map_err(|e| e.to_string())?;
    crate::secfs::write_atomic_secure(&path, csv.as_bytes()).map_err(|e| e.to_string())?;
    // P3：明文导出是最敏感操作之一，必须留痕
    crate::audit::audit(&crate::audit_dir(&state), "export_csv", "导出明文 CSV");
    Ok(())
}

#[cfg(not(target_os = "ios"))]
#[tauri::command]
pub async fn export_json_file(app: tauri::AppHandle, state: State<'_, AppState>, fallback_token: Option<String>) -> Result<(), String> {
    // V50：明文导出（批量明文落盘）走门矩阵最高等级——每次强制验证；
    // 生物验证不可用/被取消时接受绑定 export_plaintext 的一次性回退授权
    super::gate::EXPORT_PLAINTEXT.require(&state, fallback_token.as_deref())?;
    let path = save_file(&app, &[("JSON", &["json"])], "passwords-backup.json")?;
    let entries: Vec<vault::Entry> = {
        let guard = state.vault.lock().unwrap();
        guard.as_ref().ok_or("保险库已锁定")?
            .visible_entries().into_iter().cloned().collect()
    };
    let json = import_export::export_json(&entries);
    crate::secfs::write_atomic_secure(&path, json.as_bytes()).map_err(|e| e.to_string())?;
    // P3：明文导出是最敏感操作之一，必须留痕
    crate::audit::audit(&crate::audit_dir(&state), "export_json", "导出明文 JSON");
    Ok(())
}

/// HTML 转义（避免用户数据破坏导出的离线页面）
fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// 导出离线只读 HTML 快照（暗色、带搜索与密码显隐，无外部依赖）
#[cfg(not(target_os = "ios"))]
#[tauri::command]
pub async fn export_html_file(app: tauri::AppHandle, state: State<'_, AppState>, fallback_token: Option<String>) -> Result<(), String> {
    // V50：明文导出（批量明文落盘）走门矩阵最高等级——每次强制验证；
    // 生物验证不可用/被取消时接受绑定 export_plaintext 的一次性回退授权
    super::gate::EXPORT_PLAINTEXT.require(&state, fallback_token.as_deref())?;
    let path = save_file(&app, &[("HTML", &["html"])], "passwords.html")?;
    let entries: Vec<vault::Entry> = {
        let guard = state.vault.lock().unwrap();
        guard.as_ref().ok_or("保险库已锁定")?
            .visible_entries().into_iter().cloned().collect()
    };
    let html = build_html(&entries);
    crate::secfs::write_atomic_secure(&path, html.as_bytes()).map_err(|e| e.to_string())?;
    // P3：明文导出是最敏感操作之一，必须留痕
    crate::audit::audit(&crate::audit_dir(&state), "export_html", "导出明文 HTML");
    Ok(())
}

const HTML_STYLE: &str = r#"
  :root{color-scheme:dark}
  body{font-family:system-ui,"Segoe UI","Microsoft YaHei",sans-serif;background:#0e0f1a;color:#eceef7;margin:0;padding:32px 20px}
  .wrap{max-width:720px;margin:0 auto}
  h1{font-weight:300;letter-spacing:.18em;font-size:22px;color:#eceef7}
  h1 small{font-size:12px}
  input{width:100%;box-sizing:border-box;padding:10px 14px;border:1px solid rgba(255,255,255,.12);border-radius:10px;background:rgba(255,255,255,.06);color:inherit;font-size:14px;outline:none}
  input:focus{border-color:#7c6cff}
  #list{display:flex;flex-direction:column;gap:10px;margin-top:16px}
  .item{background:rgba(255,255,255,.06);border:1px solid rgba(255,255,255,.1);border-radius:14px;padding:14px 16px}
  .head .t{display:flex;align-items:center;gap:8px;font-size:15px;font-weight:500}
  .chip{background:rgba(124,108,255,.16);color:#8f81ff;font-size:12px;padding:2px 10px;border-radius:999px}
  .det{font-size:13px;color:#a2a7c0;margin-top:8px;line-height:1.7}
  .pw{font-family:monospace;letter-spacing:2px;color:#eceef7;background:rgba(0,0,0,.2);padding:2px 8px;border-radius:6px;user-select:none}
  .pw.show{color:#4ade80}
  .eye{margin-left:8px;background:none;border:1px solid rgba(255,255,255,.2);color:#a2a7c0;border-radius:6px;padding:2px 8px;font-size:12px;cursor:pointer}
  .notes{margin-top:4px}
  a{color:#8f81ff;text-decoration:none}
"#;

const HTML_JS: &str = r#"
  const q=document.getElementById('q');
  q.addEventListener('input',()=>{const v=q.value.trim().toLowerCase();document.querySelectorAll('.item').forEach(it=>{it.style.display=it.textContent.toLowerCase().includes(v)?'':'none';});});
"#;

fn build_html(entries: &[vault::Entry]) -> String {
    let mut items = String::new();
    for e in entries.iter().filter(|e| e.deleted_at.is_none()) {
        let title = escape_html(if e.title.trim().is_empty() { &e.url } else { &e.title });
        let cat = e
            .categories
            .iter()
            .map(|c| format!("<span class=\"chip\">{}</span>", escape_html(c)))
            .collect::<Vec<_>>()
            .join(" ");
        let mut det = String::new();
        if !e.username.is_empty() {
            det.push_str(&format!("<div>用户名: {}</div>", escape_html(&e.username)));
        }
        det.push_str(&format!(
            "<div>密码: <span class=\"pw\">{}</span><button class=\"eye\" onclick=\"this.previousElementSibling.classList.toggle('show');this.textContent=this.previousElementSibling.classList.contains('show')?'隐藏':'显示'\">显示</button></div>",
            escape_html(&e.password)
        ));
        if !e.url.is_empty() {
            let u = escape_html(&e.url);
            det.push_str(&format!(
                "<div>网址: <a href=\"{}\" target=\"_blank\" rel=\"noopener\">{}</a></div>",
                u, u
            ));
        }
        if !e.notes.is_empty() {
            det.push_str(&format!("<div class=\"notes\">备注: {}</div>", escape_html(&e.notes)));
        }
        items.push_str(&format!(
            "<div class=\"item\"><div class=\"head\"><div class=\"t\">{}<span class=\"title\">{}</span></div></div><div class=\"det\">{}</div></div>",
            cat, title, det
        ));
    }
    let visible = entries.iter().filter(|e| e.deleted_at.is_none()).count();
    format!(
        "<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>密语 · 密码库导出</title><style>{}</style></head><body><div class=\"wrap\"><h1>密语 · 密码库导出 <small>{} 条</small></h1><input id=\"q\" placeholder=\"搜索标题、用户名或网址…\"><div id=\"list\">{}</div></div><script>{}</script></body></html>",
        HTML_STYLE, visible, items, HTML_JS
    )
}

#[cfg(not(target_os = "ios"))]
#[tauri::command]
pub async fn export_encrypted_backup(app: tauri::AppHandle, state: State<'_, AppState>) -> Result<String, String> {
    let path = save_file(
        &app,
        &[("密语加密备份", &["cipher"])],
        &format!("cipher-backup-{}.cipher", vault::now_ts()),
    )?;
    let mut snapshot = {
        let guard = state.vault.lock().unwrap();
        guard.as_ref().ok_or("保险库已锁定")?.clone()
    };
    let master = state.master.lock().unwrap().clone().ok_or("无主密码")?;
    // F7：to_json 明文用 Zeroizing 包裹，作用域结束后自动擦除
    let json = Zeroizing::new(snapshot.to_json());
    backup::export_backup(&json, &master, &path)?;
    snapshot.zeroize(); // V06：快照用毕擦除明文
    // P3：加密备份导出同样留痕（与明文导出对齐）
    crate::audit::audit(&crate::audit_dir(&state), "export_encrypted", "导出加密备份");
    Ok(path.display().to_string())
}

/// 生成加密备份字节（不弹保存框），供二维码动态流传输到手机
#[tauri::command]
pub fn export_encrypted_backup_bytes(state: State<AppState>) -> Result<Vec<u8>, String> {
    let mut snapshot = {
        let guard = state.vault.lock().unwrap();
        guard.as_ref().ok_or("保险库已锁定")?.clone()
    };
    let master = state.master.lock().unwrap().clone().ok_or("无主密码")?;
    let json = Zeroizing::new(snapshot.to_json());
    snapshot.zeroize(); // V06：快照用毕擦除明文
    crate::crypto::encrypt_vault(json.as_bytes(), &master)
        .map_err(|e| format!("加密备份失败: {e}"))
}

#[cfg(not(target_os = "ios"))]
#[tauri::command]
pub async fn import_encrypted_backup(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    mut password: String,
) -> Result<usize, String> {
    let path = pick_file(&app, &[("密语备份", &["cipher", "enc"])])?;
    let v = match backup::restore_backup(&path, &password) {
        Ok(v) => v,
        Err(e) => {
            password.zeroize();
            return Err(e);
        }
    };
    password.zeroize();
    let count = v.entries.len();
    {
        let mut guard = state.vault.lock().unwrap();
        *guard.as_mut().ok_or("保险库已锁定")? = v;
    }
    persist(&state)?;
    let _ = app.emit("vault-changed", ());
    Ok(count)
}

/// 二维码光学传输导入：接收端还原出的加密备份 bytes 直接入库（不弹文件框）。
#[tauri::command]
pub fn import_encrypted_backup_bytes(
    app: tauri::AppHandle,
    state: State<AppState>,
    bytes: Vec<u8>,
    mut password: String,
) -> Result<usize, String> {
    // F8：restore 成功/失败路径统一先擦除密码明文
    let result = backup::restore_backup_bytes(&bytes, &password);
    password.zeroize();
    let v = result?;
    let count = v.entries.len();
    {
        let mut guard = state.vault.lock().unwrap();
        *guard.as_mut().ok_or("保险库已锁定")? = v;
    }
    persist(&state)?;
    let _ = app.emit("vault-changed", ());
    Ok(count)
}
