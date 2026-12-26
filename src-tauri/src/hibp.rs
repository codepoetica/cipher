use sha1::{Digest, Sha1};
use std::collections::{HashMap, HashSet};

const HIBP_API: &str = "https://api.pwnedpasswords.com/range/";
const TIMEOUT_SECS: u64 = 10;

/// Check which passwords appear in known breaches via HIBP k-anonymity API.
/// Sends only the first 5 hex chars of SHA-1 hash. Returns the set of
/// breached passwords (exact match)，以及「未完整读取」的前缀组数量
/// （这些组的密码未真正检测，结果可能不完整）。
/// `proxy_url` — 可选代理地址（如 `http://127.0.0.1:6152`），空字符串 = 直连
/// `on_progress` — 每查完一组前缀的回调，(当前, 总数)
pub async fn check_breaches(
    passwords: &[String],
    proxy_url: &str,
    on_progress: impl Fn(usize, usize),
) -> Result<(Vec<String>, usize), String> {
    let mut builder = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(TIMEOUT_SECS));
    if !proxy_url.is_empty() {
        let proxy = reqwest::Proxy::all(proxy_url)
            .map_err(|e| format!("代理地址格式错误: {e}"))?;
        builder = builder.proxy(proxy);
    }
    let client = builder.build()
        .map_err(|e| format!("HTTP client 初始化失败: {e}"))?;

    // Deduplicate and hash
    let unique: HashSet<&str> = passwords.iter().map(|s| s.as_str()).collect();
    let mut prefix_map: HashMap<String, Vec<(&str, String)>> = HashMap::new(); // prefix → [(password, full_hash)]

    for pw in &unique {
        let hash = hex::encode_upper(Sha1::digest(pw.as_bytes()));
        if hash.len() < 5 {
            continue;
        }
        let prefix = hash[..5].to_string();
        let suffix = hash[5..].to_string();
        prefix_map.entry(prefix).or_default().push((pw, suffix));
    }

    let total = prefix_map.len();
    let mut breached = HashSet::new();
    // F19 兜底：因 1 MiB 上限或读取中断而未完整读取的前缀组数量，
    // 这些组的密码未被真正检测，需要上浮给用户提示「结果可能不完整」。
    let mut skipped = 0usize;

    for (i, (prefix, entries)) in prefix_map.iter().enumerate() {
        let url = format!("{HIBP_API}{prefix}");
        let mut resp = match client.get(&url).send().await {
            Ok(r) => r,
            Err(_) => {
                on_progress(i + 1, total);
                continue; // 网络失败不影响其他组
            }
        };

        if !resp.status().is_success() {
            on_progress(i + 1, total);
            continue; // 单组 HTTP 失败不影响其他组
        }

        // F19：单组响应限 1 MiB，防止异常大响应耗尽内存
        let mut body = String::new();
        let mut skip = false;
        loop {
            match resp.chunk().await {
                Ok(Some(chunk)) => {
                    if body.len() + chunk.len() > 1024 * 1024 {
                        skip = true;
                        break;
                    }
                    body.push_str(&String::from_utf8_lossy(&chunk));
                }
                Ok(None) => break,
                Err(_) => {
                    skip = true;
                    break;
                }
            }
        }
        if skip {
            skipped += 1; // 该组未完整读取，计数以便前端提示结果不完整
            on_progress(i + 1, total);
            continue; // 响应超 1 MiB 或读取失败，跳过该组
        }

        // Response format: "SUFFIX:COUNT\r\nSUFFIX:COUNT\r\n..."
        let suffixes: HashSet<&str> = body
            .lines()
            .filter_map(|line| line.split(':').next())
            .collect();

        for (pw, suffix) in entries {
            if suffixes.contains(suffix.as_str()) {
                breached.insert(pw.to_string());
            }
        }

        on_progress(i + 1, total);
    }

    Ok((breached.into_iter().collect(), skipped))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha1_hibp_format() {
        // "password" 的 SHA-1 哈希应为 5BAA61E4C9B93F3F0682250B6CF8331B7EE68FD8
        let hash = hex::encode_upper(Sha1::digest(b"password"));
        assert_eq!(hash, "5BAA61E4C9B93F3F0682250B6CF8331B7EE68FD8");
        // 前 5 位就是 HIBP 查询前缀
        assert_eq!(&hash[..5], "5BAA6");
    }
}