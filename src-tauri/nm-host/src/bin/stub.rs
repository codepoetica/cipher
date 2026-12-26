//! Cipher 扩展跨版本矩阵用的 Native Messaging 桩宿主。
//!
//! 与生产 nm-host 同帧协议（4 字节小端长度 + JSON），但不对接桌面端——
//! 直接按 cmd 返回 canned 数据，替换「真实桌面端」这一环，供 CI 无头跑矩阵。
//! 生产 nm-host/src/main.rs 零改动。

use std::io::{self, Read, Write};

use serde_json::{json, Value};

/// 从 stdin 读取一条 NM 消息（4 字节小端长度 + JSON）
fn read_nm_message() -> Result<Vec<u8>, String> {
    let mut len_buf = [0u8; 4];
    io::stdin().read_exact(&mut len_buf).map_err(|e| format!("读取长度失败: {e}"))?;
    let len = u32::from_le_bytes(len_buf) as usize;
    if len == 0 || len > 1024 * 1024 {
        return Err(format!("消息长度非法: {len}"));
    }
    let mut buf = vec![0u8; len];
    io::stdin().read_exact(&mut buf).map_err(|e| format!("读取消息失败: {e}"))?;
    Ok(buf)
}

/// 写一条 NM 消息到 stdout
fn write_nm_message(data: &[u8]) -> Result<(), String> {
    let len = data.len() as u32;
    let mut stdout = io::stdout();
    stdout.write_all(&len.to_le_bytes()).map_err(|e| format!("写入长度失败: {e}"))?;
    stdout.write_all(data).map_err(|e| format!("写入消息失败: {e}"))?;
    stdout.flush().map_err(|e| format!("flush 失败: {e}"))
}

/// canned 条目：url 必须与矩阵测试页同 host（含端口）才能通过扩展的域名校验。
/// 测试页 origin 是 http://localhost:<随机端口>，故由矩阵通过 CIPHER_STUB_URL 注入真实
/// origin（Chrome 由矩阵进程启动，NM 宿主继承其环境）；缺省回退 http://localhost。
fn canned_entry() -> Value {
    json!({
        "id": "stub-1",
        "title": "测试站点",
        "username": "alice@example.com",
        "url": std::env::var("CIPHER_STUB_URL").unwrap_or_else(|_| "http://localhost".into()),
        "category": "login"
    })
}

fn handle(req: &Value) -> Value {
    let cmd = req.get("cmd").and_then(Value::as_str).unwrap_or("");
    match cmd {
        "status" => json!({ "ok": true, "data": { "unlocked": true, "count": 1 } }),
        "search" => {
            let query = req.get("query").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
            let e = canned_entry();
            let hay = format!(
                "{} {} {}",
                e["title"].as_str().unwrap_or(""),
                e["username"].as_str().unwrap_or(""),
                e["url"].as_str().unwrap_or(""),
            )
            .to_ascii_lowercase();
            // 扩展侧 search 的 query 是页面域名（如 localhost），故把 url 纳入匹配
            let hit = !query.is_empty() && hay.contains(&query);
            json!({ "ok": true, "data": if hit { vec![e] } else { vec![] } })
        }
        "get" => {
            let mut e = canned_entry();
            e["password"] = json!("s3cret-pass");
            json!({ "ok": true, "data": e })
        }
        _ => json!({ "ok": false, "error": "未知命令" }),
    }
}

fn main() {
    loop {
        let req = match read_nm_message() {
            Ok(b) => b,
            Err(_) => return, // stdin 关闭（Chrome 退出）→ 正常结束
        };
        let req: Value = match serde_json::from_slice(&req) {
            Ok(v) => v,
            Err(_) => json!({ "ok": false, "error": "JSON 解析失败" }),
        };
        if write_nm_message(handle(&req).to_string().as_bytes()).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_reports_unlocked() {
        let resp = handle(&json!({ "cmd": "status" }));
        assert_eq!(resp["ok"], true);
        assert_eq!(resp["data"]["unlocked"], true);
        assert_eq!(resp["data"]["count"], 1);
    }

    #[test]
    fn search_matches_localhost_query() {
        let resp = handle(&json!({ "cmd": "search", "query": "localhost" }));
        assert_eq!(resp["ok"], true);
        assert_eq!(resp["data"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn entry_url_honors_cipher_stub_url_env() {
        // 矩阵注入真实 origin（含随机端口）时，条目 url 必须跟随，否则扩展域名校验拒绝填充
        std::env::set_var("CIPHER_STUB_URL", "http://localhost:4113");
        let resp = handle(&json!({ "cmd": "search", "query": "localhost" }));
        std::env::remove_var("CIPHER_STUB_URL");
        assert_eq!(resp["data"][0]["url"], "http://localhost:4113");
    }

    #[test]
    fn search_miss_returns_empty() {
        let resp = handle(&json!({ "cmd": "search", "query": "zzz-no-such" }));
        assert_eq!(resp["data"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn get_returns_password() {
        let resp = handle(&json!({ "cmd": "get", "id": "stub-1" }));
        assert_eq!(resp["ok"], true);
        assert_eq!(resp["data"]["password"], "s3cret-pass");
    }

    #[test]
    fn unknown_cmd_returns_error() {
        let resp = handle(&json!({ "cmd": "explode" }));
        assert_eq!(resp["ok"], false);
    }
}
