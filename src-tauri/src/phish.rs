use serde::{Deserialize, Serialize};
use url::Url;

/// 常用站点注册域清单（中文语境常用目标）。存注册域字面量，不重新派生。
pub const COMMON_DOMAINS: &[&str] = &[
    "taobao.com", "tmall.com", "jd.com", "pinduoduo.com", "alipay.com",
    "wechat.com", "tencent.com", "qq.com", "icbc.com.cn", "ccb.com",
    "abcchina.com", "boc.cn", "paypal.com", "apple.com", "icloud.com",
    "google.com", "gmail.com", "facebook.com", "amazon.com", "microsoft.com",
    "outlook.com", "github.com", "netflix.com", "discord.com", "telegram.org",
    "whatsapp.com", "x.com", "douyin.com", "weibo.com", "zhihu.com",
    "bilibili.com", "163.com", "baidu.com", "aliyun.com", "cloudflare.com",
    "okta.com", "auth0.com",
];

/// 多段 TLD 的首段：`registrable_domain` 据此取 3 段
const SLD_SECOND: &[&str] = &["com", "net", "org", "co"];

/// 子域托造判定：`{trusted}.{R}` 中 R 无点但属 TLD 时也算托造
const TLD_SET: &[&str] = &["com", "net", "org", "cn", "io", "cc", "info", "xyz", "top", "shop", "vip"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PhishKind {
    Homoglyph,
    Typo,
    SubdomainSquat,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PhishFinding {
    pub entry_id: String,
    pub url: String,
    pub trusted: String,
    pub kind: PhishKind,
}

/// 从 URL 提取 hostname。仅接受 http(s)，自动补全缺失 scheme，失败返回 None。
pub fn parse_host(url: &str) -> Option<String> {
    let with_scheme = if url.contains("://") {
        url.to_string()
    } else {
        format!("https://{url}")
    };
    let u = Url::parse(&with_scheme).ok()?;
    match u.scheme() {
        "http" | "https" => u.host_str().map(|h| h.to_string()),
        _ => None,
    }
}

/// 注册域：末 2~3 段。倒数第二段属 SLD 首段集合时取 3 段，否则取 2 段。
pub fn registrable_domain(host: &str) -> String {
    let parts: Vec<&str> = host.split('.').collect();
    if parts.len() >= 3 && SLD_SECOND.contains(&parts[parts.len() - 2]) {
        parts[parts.len() - 3..].join(".")
    } else if parts.len() >= 2 {
        parts[parts.len() - 2..].join(".")
    } else {
        host.to_string()
    }
}

/// 同形归约：ASCII 小写 + 易混字符统一（域名经 punycode 后为 ASCII）。
pub fn canonicalize(s: &str) -> String {
    let lower = s.to_ascii_lowercase();
    let cs: Vec<char> = lower.chars().collect();
    let mut out = String::with_capacity(lower.len());
    let mut i = 0;
    while i < cs.len() {
        match (cs.get(i), cs.get(i + 1)) {
            (Some('r'), Some('n')) => { out.push('m'); i += 2; continue; }
            (Some('v'), Some('v')) => { out.push('w'); i += 2; continue; }
            _ => {}
        }
        out.push(match cs[i] {
            'l' | 'i' | '1' => 'l',
            'o' | '0' => 'o',
            c => c,
        });
        i += 1;
    }
    out
}

/// 编辑距离 ≤ 1（增/删/改一个字符）。`levenshtein1` 从 lib.rs 迁来复用。
pub fn levenshtein1(a: &str, b: &str) -> bool {
    if a == b {
        return false;
    }
    let x: Vec<char> = a.chars().collect();
    let y: Vec<char> = b.chars().collect();
    let (x, y) = if x.len() <= y.len() { (x, y) } else { (y, x) };
    if y.len() - x.len() > 1 {
        return false;
    }
    let (mut i, mut j) = (0usize, 0usize);
    let mut edited = false;
    while i < x.len() && j < y.len() {
        if x[i] == y[j] {
            i += 1;
            j += 1;
        } else {
            if edited {
                return false;
            }
            edited = true;
            if x.len() == y.len() {
                i += 1; // 替换
            }
            j += 1; // 插入（y 更长）
        }
    }
    true
}

/// 同形/近似检测，作用于注册域（不比较完整 host，避免漏掉注册域内的混淆）。
/// 同形仅标记「需要归一化」的一方（含易混字符如 1/l/0/o 的候选），
/// 避免反过来把合法域名标为仿冒（paypal.com 不应被 paypa1.com 反向标记）。
pub fn is_lookalike(reg: &str, trusted: &str) -> Option<PhishKind> {
    if reg == trusted {
        return None;
    }
    let creg = canonicalize(reg);
    let ctrusted = canonicalize(trusted);
    if creg == ctrusted && creg != reg {
        return Some(PhishKind::Homoglyph);
    }
    if levenshtein1(reg, trusted) {
        return Some(PhishKind::Typo);
    }
    None
}

/// 子域托造：host 以 `{trusted}.` 开头且剩余部分是另一域名或 TLD。
/// 注意作用于完整 host——`paypal.com.evil.io` 的注册域是 evil.io，必须看完整链。
pub fn is_subdomain_squat(host: &str, trusted: &str) -> bool {
    let prefix = format!("{trusted}.");
    if !host.starts_with(&prefix) {
        return false;
    }
    let rest = &host[prefix.len()..];
    if rest.is_empty() {
        return false;
    }
    rest.contains('.') || TLD_SET.contains(&rest)
}

/// 扫描全部条目：trusted 集 = COMMON_DOMAINS ∪ 条目的**规范化**注册域。
/// 非规范化域（含易混字符，如 paypa1.com）自身可疑，不作为信任参照，
/// COMMON_DOMAINS 种子刻意不过滤规范化（icloud.com/icbc.com.cn 等非规范化常用站仍是前向参照）；
/// 反向标记由「距任一 COMMON_DOMAIN 编辑距离 1 的用户注册域不种 trusted」阻止。
/// 避免反向把 paypal.com 标为仿冒 paypa1.com。
/// 每条目最多 1 条告警，优先级 Homoglyph > SubdomainSquat > Typo。
pub fn phish_scan(entries: &[crate::vault::Entry]) -> Vec<PhishFinding> {
    use std::collections::HashSet;

    let mut trusted: HashSet<String> = COMMON_DOMAINS.iter().map(|s| s.to_string()).collect();
    for e in entries {
        if e.url.is_empty() { continue; }
        if let Some(host) = parse_host(&e.url) {
            let reg = registrable_domain(&host);
            if !reg.is_empty()
                && canonicalize(&reg) == reg
                && !COMMON_DOMAINS.iter().any(|d| levenshtein1(&reg, d))
            {
                trusted.insert(reg);
            }
        }
    }

    let mut findings = Vec::new();
    for e in entries {
        if e.url.is_empty() { continue; }
        let Some(host) = parse_host(&e.url) else { continue };
        let reg = registrable_domain(&host);
        let mut best: Option<(u8, String, PhishKind)> = None;
        for t in &trusted {
            if reg == *t {
                continue;
            }
            if let Some(k) = is_lookalike(&reg, t) {
                let rank = match k {
                    PhishKind::Homoglyph => 3,
                    PhishKind::SubdomainSquat => 2,
                    PhishKind::Typo => 1,
                };
                if best.as_ref().map_or(true, |(r, _, _)| rank > *r) {
                    best = Some((rank, t.clone(), k));
                }
            }
            if is_subdomain_squat(&host, t)
                && best.as_ref().map_or(true, |(r, _, _)| 2 > *r)
            {
                best = Some((2, t.clone(), PhishKind::SubdomainSquat));
            }
        }
        if let Some((_, t, k)) = best {
            findings.push(PhishFinding {
                entry_id: e.id.clone(),
                url: e.url.clone(),
                trusted: t,
                kind: k,
            });
        }
    }
    findings
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(url: &str) -> crate::vault::Entry {
        crate::vault::Entry::new(
            "t".into(), "u".into(), "pw12345678".into(),
            url.into(), String::new(), String::new(), None,
        )
    }

    #[test]
    fn parse_host_various_forms() {
        assert_eq!(parse_host("https://www.paypal.com/abc?q=1").as_deref(), Some("www.paypal.com"));
        assert_eq!(parse_host("https://paypal.com:8443").as_deref(), Some("paypal.com"));
        assert_eq!(parse_host("paypal.com"), Some("paypal.com".to_string())); // 无 scheme
        assert_eq!(parse_host("not a url"), None);
        assert_eq!(parse_host("ftp://host.com/x"), None); // 非 http(s)
    }

    #[test]
    fn registrable_domain_rules() {
        assert_eq!(registrable_domain("login.paypal.com"), "paypal.com");
        assert_eq!(registrable_domain("www.icbc.com.cn"), "icbc.com.cn");
        assert_eq!(registrable_domain("www.boc.cn"), "boc.cn");
        assert_eq!(registrable_domain("paypal.com"), "paypal.com");
        assert_eq!(registrable_domain("evil.co.uk"), "evil.co.uk");
    }

    #[test]
    fn homoglyph_detected() {
        assert_eq!(is_lookalike("paypa1.com", "paypal.com"), Some(PhishKind::Homoglyph));
        assert_eq!(is_lookalike("go0gle.com", "google.com"), Some(PhishKind::Homoglyph));
    }

    #[test]
    fn typo_detected() {
        assert_eq!(is_lookalike("paypall.com", "paypal.com"), Some(PhishKind::Typo));
        assert_eq!(is_lookalike("paypql.com", "paypal.com"), Some(PhishKind::Typo));
    }

    #[test]
    fn identical_and_legit_subdomain_not_flagged() {
        assert_eq!(is_lookalike("paypal.com", "paypal.com"), None);
        // 合法子域不是仿冒
        assert!(!is_subdomain_squat("login.paypal.com", "paypal.com"));
        assert!(!is_subdomain_squat("www.paypal.com", "paypal.com"));
    }

    #[test]
    fn subdomain_squat_detected() {
        assert!(is_subdomain_squat("paypal.com.evil.io", "paypal.com"));
        assert!(is_subdomain_squat("paypal.com.cn", "paypal.com")); // 剩余 .cn 属 TLD 集
    }

    #[test]
    fn scan_flags_lookalike_entries() {
        let mut entries = vec![entry("https://www.paypal.com"), entry("https://www.paypa1.com")];
        entries[0].id = "a".into();
        entries[1].id = "b".into();
        let f = phish_scan(&entries);
        assert!(
            f.iter().any(|p| p.entry_id == "b" && p.kind == PhishKind::Homoglyph && p.trusted == "paypal.com"),
            "paypa1.com 应被标记为仿冒 paypal.com"
        );
        // 被仿冒条目自身不产生告警
        assert!(!f.iter().any(|p| p.entry_id == "a"));
    }

    #[test]
    fn common_domains_parse_and_unique() {
        let mut seen = std::collections::HashSet::new();
        for d in COMMON_DOMAINS {
            assert!(parse_host(d).is_some(), "{d} 应可解析");
            assert!(seen.insert(d), "{d} 重复");
        }
    }

    #[test]
    fn scan_does_not_reverse_flag_typo() {
        // 用户库同时存了真实域名与近似拼写：真实域名不应被反向标记
        let mut entries = vec![entry("https://www.paypal.com"), entry("https://www.paypall.com")];
        entries[0].id = "a".into();
        entries[1].id = "b".into();
        let f = phish_scan(&entries);
        assert!(f.iter().any(|p| p.entry_id == "b" && p.kind == PhishKind::Typo && p.trusted == "paypal.com"));
        assert!(!f.iter().any(|p| p.entry_id == "a"), "真实域名不应被反向标记");
    }

    #[test]
    fn noncanonical_common_domain_still_forward_detected() {
        // 非规范化 COMMON_DOMAINS（如 icloud.com）仍是前向参照：homoglyph 照常命中
        let mut entries = vec![entry("https://www.ic1oud.com")];
        entries[0].id = "a".into();
        let f = phish_scan(&entries);
        assert!(f.iter().any(|p| p.entry_id == "a" && p.kind == PhishKind::Homoglyph && p.trusted == "icloud.com"));
    }

    #[test]
    fn clean_collision_domain_not_reverse_reference() {
        // 与常用站点编辑距离 1 的域名（lcloud.com ≈ icloud.com）不作信任参照：真实域名不被反向标记
        let mut entries = vec![entry("https://www.icloud.com"), entry("https://www.lcloud.com")];
        entries[0].id = "a".into();
        entries[1].id = "b".into();
        let f = phish_scan(&entries);
        assert!(!f.iter().any(|p| p.entry_id == "a"), "真实 icloud.com 不应被反向标记");
    }

    #[test]
    fn scan_forward_typo_still_detected() {
        let mut entries = vec![entry("https://www.paypall.com")];
        entries[0].id = "a".into();
        let f = phish_scan(&entries);
        assert!(f.iter().any(|p| p.entry_id == "a" && p.kind == PhishKind::Typo && p.trusted == "paypal.com"));
    }
}
