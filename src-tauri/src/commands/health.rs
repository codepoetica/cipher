//! 健康报告 / HIBP 泄露检测命令。

use crate::{AppState, HealthReport, hibp, save_pwned_ids, scan_health};
use tauri::{Emitter, State};
use zeroize::Zeroize;

#[tauri::command]
pub fn health_report(state: State<AppState>) -> Result<HealthReport, String> {
    let guard = state.vault.lock().unwrap();
    let v = guard.as_ref().ok_or("保险库已锁定")?;
    let rotation = state.settings.lock().unwrap().password_rotation_days;
    let pwned = state.pwned_ids.lock().unwrap().clone();
    Ok(scan_health(&v.entries, rotation, &pwned))
}

/// 通过 HIBP k-anonymity API 检查保险库中哪些密码曾在已知泄露中出现。
/// 返回 (被泄露密码的条目 ID 列表, 未完整读取的前缀组数量)。
/// 后者 >0 时结果可能不完整，前端应提示用户。
#[tauri::command]
pub async fn check_breaches(app: tauri::AppHandle, state: State<'_, AppState>) -> Result<(Vec<String>, usize), String> {
    // 标记正在运行，防止并发启动
    {
        let mut running = state.pwned_check_running.lock().unwrap();
        if *running {
            // 已有检测在运行，返回上次结果；并发路径无新检测，跳过计数为 0
            return Ok((state.pwned_ids.lock().unwrap().clone(), 0));
        }
        *running = true;
    }

    let mut entries = {
        let guard = state.vault.lock().unwrap();
        guard.as_ref().ok_or("保险库已锁定")?.entries.clone()
    };
    let proxy = state.settings.lock().unwrap().proxy_url.clone();
    let mut passwords: Vec<String> = entries.iter().map(|e| e.password.clone()).collect();
    let app2 = app.clone();
    let (mut breached, skipped) = match hibp::check_breaches(&passwords, &proxy, move |done, total| {
        let _ = app2.emit("breach-progress", serde_json::json!({"done": done, "total": total}));
    })
    .await
    {
        Ok(v) => v,
        Err(e) => {
            // P2：失败路径同样零化明文，防堆上残留
            passwords.iter_mut().for_each(|p| p.zeroize());
            entries.iter_mut().for_each(|e| e.password.zeroize());
            // 失败也清除运行标记，否则后续检测会永远直接返回旧缓存
            *state.pwned_check_running.lock().unwrap() = false;
            return Err(e);
        }
    };

    // 映射回条目 ID 并持久化（跨锁定、跨重启保留）
    let ids: Vec<String> = entries
        .iter()
        .filter(|e| breached.contains(&e.password))
        .map(|e| e.id.clone())
        .collect();
    {
        let path = state.pwned_ids_path.lock().unwrap().clone();
        save_pwned_ids(&path, &ids);
    }
    *state.pwned_ids.lock().unwrap() = ids.clone();
    *state.pwned_check_running.lock().unwrap() = false;
    // P2：明文集合（passwords / breached / entries 密码字段）用完即零化
    passwords.iter_mut().for_each(|p| p.zeroize());
    breached.iter_mut().for_each(|p| p.zeroize());
    entries.iter_mut().for_each(|e| e.password.zeroize());
    let _ = app.emit("breach-done", serde_json::json!({"ids": ids}));
    Ok((ids, skipped))
}

#[tauri::command]
pub fn get_pwned_ids(state: State<AppState>) -> Vec<String> {
    state.pwned_ids.lock().unwrap().clone()
}
