//! 本地审计日志：敏感操作（解锁/锁定/改密/恢复/导入导出）追加写入 audit.log。
//! 纯本地、追加式、按天轮转；只记操作与时间，不落明文密码/密钥。
use std::io::Write;
use std::path::{Path, PathBuf};

/// 审计日志保留天数
const AUDIT_KEEP_DAYS: u64 = 30;
/// 单文件超过该字节数后按时间戳轮转
const AUDIT_MAX_BYTES: u64 = 1024 * 1024;

/// 追加一条审计记录：`时间 [操作] 详情`
pub fn audit(dir: &Path, action: &str, detail: &str) {
    let path = audit_path(dir);
    if should_rotate(&path) {
        rotate(dir, &path);
    }
    let mut opts = std::fs::OpenOptions::new();
    opts.create(true).append(true);
    // F37：审计日志显式 0600
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    if let Ok(mut f) = opts.open(&path) {
        let ts = crate::vault::now_ts();
        let _ = writeln!(f, "[{}] {} {}", iso8601(ts), action, detail);
    }
    prune_old(dir);
}

/// 审计日志路径：<dir>/audit.log（按天轮转）
fn audit_path(dir: &Path) -> PathBuf {
    dir.join("audit.log")
}

/// 单文件超限时按时间戳轮转（audit.log → audit-<ts>.log）
fn should_rotate(path: &Path) -> bool {
    std::fs::metadata(path).map(|m| m.len() >= AUDIT_MAX_BYTES).unwrap_or(false)
}

fn rotate(dir: &Path, path: &Path) {
    let ts = crate::vault::now_ts();
    let _ = std::fs::rename(path, dir.join(format!("audit-{ts}.log")));
}

/// 清理超过保留天数的轮转日志
fn prune_old(dir: &Path) {
    let cutoff = crate::vault::now_ts() - (AUDIT_KEEP_DAYS * 86400) as i64;
    if let Ok(rd) = std::fs::read_dir(dir) {
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some(rest) = name.strip_prefix("audit-").and_then(|r| r.strip_suffix(".log")) {
                if let Ok(ts) = rest.parse::<i64>() {
                    if ts < cutoff {
                        let _ = std::fs::remove_file(entry.path());
                    }
                }
            }
        }
    }
}

/// 时间戳 -> 本地 ISO8601 字符串（YYYY-MM-DD HH:MM:SS）
fn iso8601(ts: i64) -> String {
    // 转为本地时间（简单 UTC+8 偏移，Windows 本地时区近似）
    let local = ts + 8 * 3600;
    let days = local.div_euclid(86_400);
    let secs = local.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}",
        secs / 3600,
        (secs % 3600) / 60,
        secs % 60
    )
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

/// 时间线条目（`read_timeline` 产物）：`ts` 为 Unix 秒
pub struct AuditEntry {
    pub ts: i64,
    pub action: String,
    pub detail: String,
}

/// 操作类别归类（时间线展示用）：精确匹配 unlock/lock → session；
/// export_ 前缀 → export；含 gate/fallback → gate；_failed 结尾 → failed；其余 → misc。
pub fn action_category(action: &str) -> &'static str {
    match action {
        "unlock" | "lock" => "session",
        _ if action.starts_with("export_") => "export",
        _ if action.contains("gate") || action.contains("fallback") => "gate",
        _ if action.ends_with("_failed") => "failed",
        _ => "misc",
    }
}

/// 读取审计时间线：合并 audit.log 与全部 audit-<ts>.log 轮转文件，按时间降序（最新优先）。
/// `before_ts` 为游标（只返回严格更旧的行）；`category` 为类别谓词（按 action_category
/// 过滤，**在 limit 截断之前生效**——每页都是满额匹配行，游标恒可推进）；
/// `limit` 截断；坏行（格式/时间非法）静默跳过。
/// 只读：不触发轮转、不清理旧文件。
pub fn read_timeline(
    dir: &Path,
    limit: u32,
    before_ts: Option<i64>,
    category: Option<&str>,
) -> Vec<AuditEntry> {
    // audit.log 恒最前（最新），轮转文件按时间戳从新到旧 —— 稳定排序后同一秒内仍保持新→旧
    let mut files = vec![audit_path(dir)];
    if let Ok(rd) = std::fs::read_dir(dir) {
        let mut rotated: Vec<(i64, PathBuf)> = rd
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let rest = name.strip_prefix("audit-")?.strip_suffix(".log")?;
                Some((rest.parse::<i64>().ok()?, e.path()))
            })
            .collect();
        rotated.sort_by(|a, b| b.0.cmp(&a.0));
        files.extend(rotated.into_iter().map(|(_, p)| p));
    }
    let mut entries: Vec<AuditEntry> = Vec::new();
    for f in files {
        let Ok(content) = std::fs::read_to_string(&f) else { continue };
        for line in content.lines() {
            if let Some(e) = parse_line(line) {
                entries.push(e);
            }
        }
    }
    entries.sort_by(|a, b| b.ts.cmp(&a.ts));
    // 谓词与游标都在截断之前：保证每页 limit 条全是命中行，前端游标（末行 ts）恒可推进
    entries
        .into_iter()
        .filter(|e| before_ts.is_none_or(|c| e.ts < c))
        .filter(|e| category.is_none_or(|c| action_category(&e.action) == c))
        .take(limit as usize)
        .collect()
}

/// 逆解析单行审计记录 `[ISO8601] action detail`；detail 可含空格，action 不含。
/// 任何一段不合法（缺括号/时间解析失败/空 action）都返回 None（坏行跳过）。
fn parse_line(line: &str) -> Option<AuditEntry> {
    let rest = line.strip_prefix('[')?;
    let close = rest.find(']')?;
    let ts = parse_iso8601(&rest[..close]).ok()?;
    let after = rest[close + 1..].strip_prefix(' ')?;
    let (action, detail) = match after.find(' ') {
        Some(i) => (&after[..i], &after[i + 1..]),
        None => (after, ""),
    };
    if action.is_empty() {
        return None;
    }
    Some(AuditEntry { ts, action: action.to_string(), detail: detail.to_string() })
}

/// `iso8601` 的逆解析：`YYYY-MM-DD HH:MM:SS`（宽容 `T` 分隔符）→ Unix 秒。
/// 手写零依赖：固定列取数 + `days_from_civil`（`civil_from_days` 的逆变换），并做字段范围校验。
fn parse_iso8601(s: &str) -> Result<i64, ()> {
    let b = s.as_bytes();
    if b.len() != 19
        || b[4] != b'-'
        || b[7] != b'-'
        || (b[10] != b' ' && b[10] != b'T')
        || b[13] != b':'
        || b[16] != b':'
    {
        return Err(());
    }
    let num = |r: std::ops::Range<usize>| -> Result<i64, ()> { s.get(r).ok_or(())?.parse::<i64>().map_err(|_| ()) };
    let (y, mo, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, mi, sec) = (num(11..13)?, num(14..16)?, num(17..19)?);
    if !(1..=12).contains(&mo)
        || !(1..=31).contains(&d)
        || !(0..=23).contains(&h)
        || !(0..=59).contains(&mi)
        || !(0..=59).contains(&sec)
    {
        return Err(());
    }
    // 与 iso8601 的写入端对称：本地时间 = UTC + 8h
    let days = days_from_civil(y, mo as u32, d as u32);
    Ok(days * 86_400 + h * 3600 + mi * 60 + sec - 8 * 3600)
}

/// 天数（Unix 纪元起算）← 民用日期；Howard Hinnant 算法，`civil_from_days` 的逆。
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400; // [0, 399]
    let mp = if m > 2 { m - 3 } else { m + 9 } as i64; // [0, 11]
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_format_sane() {
        let s = iso8601(1_755_561_600);
        assert_eq!(s.len(), 19);
        assert!(s.starts_with("2025-"));
    }

    #[test]
    fn append_creates_file() {
        let dir = std::env::temp_dir().join(format!("pv-audit-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        audit(&dir, "unlock", "解锁成功");
        audit(&dir, "lock", "锁定");
        let content = std::fs::read_to_string(audit_path(&dir)).unwrap();
        assert!(content.contains("unlock"));
        assert!(content.contains("lock"));
        assert!(content.lines().count() == 2);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn audit_rotates_and_keeps_0600() {
        let dir = std::env::temp_dir().join(format!("pv-audit-rot-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        audit(&dir, "unlock", "解锁成功");
        let path = audit_path(&dir);
        assert!(path.exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "audit.log 必须 0600");
        }
        // 手工制造轮转：塞一个超限文件 → 下次 audit 触发轮转
        std::fs::write(&path, vec![b'x'; AUDIT_MAX_BYTES as usize]).unwrap();
        audit(&dir, "lock", "锁定");
        assert!(audit_path(&dir).exists(), "轮转后新 audit.log 存在");
        let rotated = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|r| r.ok())
            .any(|e| e.file_name().to_string_lossy().starts_with("audit-"));
        assert!(rotated, "存在轮转文件 audit-*.log");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn action_category_maps_all_known_classes() {
        assert_eq!(action_category("unlock"), "session");
        assert_eq!(action_category("lock"), "session");
        assert_eq!(action_category("export_csv"), "export");
        assert_eq!(action_category("gate_issued"), "gate");
        assert_eq!(action_category("sync_cert_trusted"), "misc");
        assert_eq!(action_category("unlock_failed"), "failed");
    }

    #[test]
    fn read_timeline_merges_files_newest_first_with_cursor() {
        let dir = tempfile::tempdir().unwrap();
        // 旧侧：轮转文件 audit-<ts>.log（3 行，末行与游标同秒——锁死严格小于语义）
        std::fs::write(
            dir.path().join("audit-1700000000.log"),
            "[2026-01-01 10:00:00] unlock 最早\n\
             [2026-01-01 11:00:00] lock 次早\n\
             [2026-01-02 10:00:00] lock 与游标同秒\n",
        )
        .unwrap();
        // 新侧：当前 audit.log（3 行）
        std::fs::write(
            dir.path().join("audit.log"),
            "[2026-01-02 10:00:00] export_csv 导出\n\
             [2026-01-02 11:00:00] gate_issued 门禁\n\
             [2026-01-02 12:00:00] unlock 最新\n",
        )
        .unwrap();

        // limit=10：跨文件合并共 6 行，ts 降序
        let all = read_timeline(dir.path(), 10, None, None);
        assert_eq!(all.len(), 6);
        for w in all.windows(2) {
            assert!(w[0].ts >= w[1].ts, "必须按时间降序");
        }
        // 解析正确性用写入端 iso8601 校验（新旧文件都必须被读到）
        assert_eq!(iso8601(all[0].ts), "2026-01-02 12:00:00");
        assert_eq!(all[0].action, "unlock");
        assert_eq!(all[0].detail, "最新");
        assert_eq!(iso8601(all[5].ts), "2026-01-01 10:00:00");
        assert_eq!(all[5].action, "unlock");
        // 同秒平局：audit.log（新文件）的行必须排在轮转文件之前（稳定排序保持新→旧）
        assert_eq!(all[2].ts, all[3].ts, "fixture 必须真有同秒对");
        assert_eq!(
            (all[2].action.as_str(), all[3].action.as_str()),
            ("export_csv", "lock"),
            "同秒内新文件的行在前"
        );

        // limit=3：只取最新 3 条
        let top3 = read_timeline(dir.path(), 3, None, None);
        assert_eq!(top3.len(), 3);
        assert_eq!(iso8601(top3[2].ts), "2026-01-02 10:00:00");

        // before_ts=中间行：只返回严格更旧一侧 —— 与游标同秒的行属游标一侧，不得混入
        // （若误写 <= 此处会拿到 3 行）
        let older = read_timeline(dir.path(), 10, Some(all[2].ts), None);
        assert_eq!(older.len(), 2, "同秒行不得重复下发");
        assert!(older.iter().all(|e| e.ts < all[2].ts), "游标只放行严格更旧侧");
        assert_eq!(iso8601(older[0].ts), "2026-01-01 11:00:00");

        // 类别谓词下推：过滤在 limit 截断之前 —— 限 1 条也能拿到该类最新的那条
        // （若先截断后过滤，limit=1 会命中最新 unlock 再被滤空）
        let gates = read_timeline(dir.path(), 1, None, Some("gate"));
        assert_eq!(gates.len(), 1, "谓词在先、截断在后：满额匹配行");
        assert_eq!(gates[0].action, "gate_issued");
        // 游标 + 类别同时生效
        let older_gates = read_timeline(dir.path(), 10, Some(all[2].ts), Some("gate"));
        assert!(older_gates.is_empty());
        // 无匹配类别：空页
        assert!(read_timeline(dir.path(), 10, None, Some("failed")).is_empty());
    }

    #[test]
    fn read_timeline_skips_malformed_lines() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("audit.log"),
            "not a line\n\
             \n\
             [2026-01-03 09:30:00] unlock 好行\n\
             bad [2026-01-03 10:00:00] broken\n\
             [not-a-date] export_csv 坏时间\n",
        )
        .unwrap();
        let all = read_timeline(dir.path(), 10, None, None);
        assert_eq!(all.len(), 1, "坏行与空行必须被跳过");
        assert_eq!(all[0].action, "unlock");
        assert_eq!(iso8601(all[0].ts), "2026-01-03 09:30:00");
    }
}
