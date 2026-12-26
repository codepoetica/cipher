//! 审计日志时间线命令：解锁态读取本地审计日志（audit.log + 轮转文件）并按类别归类/过滤。
//! 命令层保持薄：行解析、跨文件合并、排序全在 `crate::audit`；本文件只做
//! 锁定守卫、默认值（limit=200）与结果视图映射，不含任何文件解析逻辑。

use crate::AppState;
use serde::Serialize;
use tauri::State;

/// 未显式传 limit 时的默认页大小
const DEFAULT_TIMELINE_LIMIT: u32 = 200;

/// `audit_timeline` 的返回视图：`ts` 为 Unix 秒；`category` 由后端按 action 归类
/// （session | export | gate | failed | misc）
#[derive(Serialize)]
pub struct AuditEntryView {
    pub ts: i64,
    pub action: String,
    pub category: String,
    pub detail: String,
}

/// 读取审计时间线（最新优先）。锁定态拒绝（「保险库已锁定」）。
/// 分页游标 `before_ts` 与 `category` 类别谓词（按 action_category 归类，前端不自判）
/// 都下推到 `crate::audit::read_timeline`，且都在 `limit` 截断之前生效——
/// 每页都是满额匹配行，前端游标（末行 ts）恒可推进；`limit` 缺省 200。
#[tauri::command]
pub fn audit_timeline(
    state: State<'_, AppState>,
    category: Option<String>,
    limit: Option<u32>,
    before_ts: Option<i64>,
) -> Result<Vec<AuditEntryView>, String> {
    {
        let guard = state.vault.lock().unwrap();
        if guard.is_none() {
            return Err("保险库已锁定".into());
        }
    }
    let dir = crate::audit_dir(&state);
    let want = category.as_deref().map(str::trim).filter(|c| !c.is_empty());
    Ok(crate::audit::read_timeline(
        &dir,
        limit.unwrap_or(DEFAULT_TIMELINE_LIMIT),
        before_ts,
        want,
    )
    .into_iter()
    .map(|e| {
        let category = crate::audit::action_category(&e.action);
        AuditEntryView {
            ts: e.ts,
            action: e.action,
            category: category.to_string(),
            detail: e.detail,
        }
    })
    .collect())
}
