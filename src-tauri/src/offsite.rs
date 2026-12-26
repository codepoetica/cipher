//! 异地备份（备份异地化 spec 2026-08-28）：把每日自动轮转的加密快照推送到用户自配的
//! 独立 WebDAV 目录（独立于 NAS 同步配置）。传输与远端只有密文，永不解密；失败静默
//! 落侧车 offsite-state.json（设置页可见），无主界面横幅。远端保留与本地分层保留同口径镜像。
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::Manager;
use zeroize::Zeroize;

/// 异地备份配置（spec 2026-08-28）：`url` 为基础目录 URL（如 https://nas:5006/cipher-backup，
/// 快照文件名由本地拼接），含独立 WebDAV 凭据，随 Vault 加密落盘；锁定随 Vault 一起
/// zeroize；旧库反序列化 None，零迁移。
#[derive(Clone, Serialize, Deserialize)]
pub struct OffsiteConfig {
    pub url: String,
    pub username: String,
    pub password: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cert_pem: Option<String>,
}

// 手写脱敏 Debug（照 sync::SyncConfig 先例）：derive(Debug) 会把 WebDAV 密码/用户名/
// 证书 PEM 整段展开，任何 {:?}/unwrap panic/日志都可能泄密。只出 host、用户名长度、
// 占位符与证书有无，绝不回显路径与凭据。
impl std::fmt::Debug for OffsiteConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let rest = self.url.split_once("://").map(|(_, r)| r).unwrap_or(&self.url);
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        let host = authority.rsplit_once('@').map(|(_, h)| h).unwrap_or(authority);
        f.debug_struct("OffsiteConfig")
            .field("url_host", &host)
            .field("username_len", &self.username.chars().count())
            .field("password", &"<redacted>")
            .field("has_cert_pem", &self.cert_pem.is_some())
            .finish()
    }
}

impl Zeroize for OffsiteConfig {
    fn zeroize(&mut self) {
        self.url.zeroize();
        self.username.zeroize();
        self.password.zeroize();
        if let Some(p) = self.cert_pem.as_mut() {
            p.zeroize();
        }
        self.cert_pem = None;
    }
}

/// 侧车 offsite-state.json：仅时间戳/日期与错误文案，不含秘密（spec 2026-08-28）
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct OffsiteState {
    pub last_push_at: i64,
    /// 最近一次成功推送覆盖的快照日期（YYYYMMDD，UTC）：自动补推判据——与今日不同
    /// 即视为欠推（I2，失败日未记日期 → 后续保存与次日首次落盘自动补推）；
    /// 旧侧车文件缺省空串，语义即「从未推过」
    pub last_push_date: String,
    pub last_error: Option<String>,
}

/// 侧车路径：与 vault 同目录
pub fn offsite_state_path(vault_path: &Path) -> PathBuf {
    vault_path.parent().unwrap_or(Path::new(".")).join("offsite-state.json")
}

/// 读侧车 offsite-state.json；缺失/损坏一律回落默认态
pub fn load_state(vault_path: &Path) -> OffsiteState {
    std::fs::read(offsite_state_path(vault_path))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// 写侧车 offsite-state.json（原子写 + 0600）；仅时间戳与错误文案，无秘密
pub fn save_state(vault_path: &Path, s: &OffsiteState) {
    if let Ok(json) = serde_json::to_vec_pretty(s) {
        let _ = crate::secfs::write_atomic(&offsite_state_path(vault_path), &json);
    }
}

/// 异地备份远端基址校验：必须 http(s) 且带主机名，剥尾斜杠；快照名由本地拼接
/// （spec：`PUT <url>/backup-YYYYMMDD.enc`）。
pub fn validate_base_url(url: &str) -> Result<String, String> {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://")) {
        return Err("地址需以 https:// 或 http:// 开头".into());
    }
    let rest = trimmed.split_once("://").map(|(_, r)| r).unwrap_or("");
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() {
        return Err("地址缺少主机名".into());
    }
    Ok(trimmed.trim_end_matches('/').to_string())
}

/// Unix 秒 → UTC 日期 YYYYMMDD（与 backup.rs 的 utc_date_str 同一 Hinnant 算法；
/// 该文件不在本任务可改清单，故就近实现）
fn utc_date_str(ts: i64) -> String {
    let (y, m, d) = civil_from_days(ts.div_euclid(86_400));
    format!("{y:04}{m:02}{d:02}")
}

/// epoch 天数 -> civil 日期（Howard Hinnant civil_from_days）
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

/// 远端保留清扫窗口（天）：本地删除地平线（backup::RETENTION_MAX_DAYS = 90）
/// 再加 7 天清扫缓冲（I1）——超期候选在 91..97 天龄仍有每日一次的 DELETE 机会，
/// 恰满 90 天那天失败/漏扫不至永久残留；98 天起出窗（有界清扫的代价）。
const RETENTION_SWEEP_DAYS: i64 = crate::backup::RETENTION_MAX_DAYS + 7;

/// 97 天窗口内的候选远端名（含 today 共 98 个，按新→旧）：远端可能存在的名字全集
/// 直接按文件名模式做日期算术推算（零 PROPFIND，不依赖本地现存名——本地 rotate
/// 删掉的旧名不再从名单里消失）。窗口外（>97 天）的远端残留不在清扫范围。
fn retention_candidates(now_ts: i64) -> Vec<String> {
    let today_days = now_ts.div_euclid(86_400);
    (0..=RETENTION_SWEEP_DAYS)
        .map(|age| format!("backup-{}.enc", utc_date_str((today_days - age) * 86_400)))
        .collect()
}

/// 枚举本地 auto 池（backups/backup-*.enc）文件名，按名排序
/// （与 backup.rs 的 auto 池同口径；该文件不在本任务可改清单，故就近实现）
fn local_auto_names(vault_path: &Path) -> Vec<String> {
    let Some(dir) = vault_path.parent().map(|p| p.join("backups")) else {
        return Vec::new();
    };
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|r| r.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.starts_with("backup-") && n.ends_with(".enc"))
        .collect();
    names.sort();
    names
}

/// 远端应保留名单（纯函数）：对本地 auto 池「实际文件名」套用 backup.rs 的分层保留
/// （近 7 天每日全留 + 之后每 ISO 周最早 + 90 天外全删），keep 集合即远端应留名单
/// （本地每日齐全时 ~20 份）。锚点必须取本地实际那一份而非合成日历周首——停机日/
/// 推送缺席日造成的「日历周一缺席」若按合成日历推算，会把该周已推送的其余日期逐日
/// DELETE，而本地仍保留实际那份到 90 天 → 整周异地零覆盖且静默（终审 I1）。
/// spec 2026-08-28「按本地保留推算」的字面口径。
fn remote_keep_dates(local_names: Vec<String>, now_ts: i64) -> Vec<String> {
    let files: Vec<PathBuf> = local_names.iter().map(PathBuf::from).collect();
    let (keep, _) = crate::backup::plan_retention(&files, now_ts);
    keep.into_iter()
        .map(|p| {
            p.file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default()
        })
        .collect()
}

/// 推送当日快照（纯密文字节，永不解密）：当日 `backups/backup-YYYYMMDD.enc` 不存在 →
/// Ok 跳过（零网络写）；PUT `<base>/backup-YYYYMMDD.enc`（ensure_parent 先行，同日重推幂等）；
/// 成功后做远端保留清扫——97 天窗口（90 删除地平线 + 7 清扫缓冲）内非「本地保留 keep」
/// 的候选日期逐个 DELETE（404 容忍），清理失败不改变推送结果（成败只由 PUT 决定），仅把
/// 失败计数记入侧车 last_error（失败候选在出窗前每日自动重试）。
/// 成功另记 `last_push_date`（自动补推判据，I2）；错误文案不含 URL/凭据。
pub async fn push_latest(vault_path: &Path, cfg: &OffsiteConfig) -> Result<(), String> {
    let now = crate::vault::now_ts();
    let today = format!("backup-{}.enc", utc_date_str(now));
    let snapshot = vault_path
        .parent()
        .ok_or("无法定位数据目录")?
        .join("backups")
        .join(&today);
    if !snapshot.exists() {
        return Ok(()); // 今日尚未轮转出快照 → 无事可做，零网络写
    }
    let bytes = std::fs::read(&snapshot).map_err(|e| format!("读取当日快照失败：{e}"))?;
    let base = validate_base_url(&cfg.url)?;
    let file_url = format!("{base}/{today}");
    let client = crate::webdav::WebDavClient::new(
        &file_url,
        &cfg.username,
        &cfg.password,
        cfg.cert_pem.as_deref(),
    )?;
    let run = async {
        client.ensure_parent().await.map_err(|e| e.to_string())?;
        client.put(&bytes).await.map_err(|e| e.to_string())?;
        Ok::<(), String>(())
    };
    match run.await {
        Ok(()) => {
            // 远端保留清扫（非致命）：窗口内非「本地保留 keep」的候选逐个 DELETE，
            // 404 = 远端本就没有（容忍）；单项失败只计数——推送本身的成败只由 PUT 决定，
            // 失败候选在出窗（98 天龄）前每日自动重试
            let keep: HashSet<String> =
                remote_keep_dates(local_auto_names(vault_path), now).into_iter().collect();
            let mut failed = 0usize;
            for name in retention_candidates(now) {
                if keep.contains(&name) {
                    continue;
                }
                if delete_remote(&base, cfg, &name).await.is_err() {
                    failed += 1;
                }
            }
            let mut st = load_state(vault_path);
            st.last_push_at = crate::vault::now_ts();
            // I2：成功即记「今日已推」，当日后续落盘不再自动补推
            st.last_push_date = utc_date_str(now);
            st.last_error = if failed > 0 {
                Some(format!("远端清理 {failed} 项失败，近期将自动重试"))
            } else {
                None
            };
            save_state(vault_path, &st);
            Ok(())
        }
        Err(e) => {
            let mut st = load_state(vault_path);
            st.last_error = Some(e.clone());
            save_state(vault_path, &st);
            Err(e)
        }
    }
}

/// 连接测试：GET 基础目录一次（404 视为可达——远端目录尚未创建，推送时 MKCOL 兜底）。
/// 不影响已保存配置；错误走 webdav 分类文案（without_url 防凭据泄漏）。
pub async fn test_connection(cfg: &OffsiteConfig) -> Result<(), String> {
    let client = crate::webdav::WebDavClient::new(
        &cfg.url,
        &cfg.username,
        &cfg.password,
        cfg.cert_pem.as_deref(),
    )?;
    client.get().await.map(|_| ()).map_err(|e| e.to_string())
}

/// 自动补推判据（I2）：侧车未记「今日已推」即欠推——每日首次落盘必推；
/// 失败日不写日期，当日后续保存与次日首次落盘都会自动补推。
pub fn auto_push_due(vault_path: &Path) -> bool {
    load_state(vault_path).last_push_date != utc_date_str(crate::vault::now_ts())
}

/// DELETE 单个远端快照。WebDavClient 无 DELETE 方法且 webdav.rs 不在本任务可改清单，
/// 故就近用 reqwest 建最小 client（TOFU 证书钉住与 10s 超时照 WebDavClient::new）；
/// 错误统一先 without_url 再归入 WebDavError 文案口径（绝不回显 URL/凭据）。
async fn delete_remote(base: &str, cfg: &OffsiteConfig, name: &str) -> Result<(), String> {
    let mut builder = reqwest::Client::builder().timeout(Duration::from_secs(10));
    if let Some(pem) = &cfg.cert_pem {
        let cert = reqwest::Certificate::from_pem(pem.as_bytes())
            .map_err(|e| format!("证书格式无效：{e}"))?;
        // TOFU 钉住模式与 WebDavClient::new 一致：指纹钉死承担身份校验，放宽主机名校验
        builder = builder
            .add_root_certificate(cert)
            .danger_accept_invalid_hostnames(true);
    }
    let http = builder.build().map_err(|e| format!("HTTP client 初始化失败：{e}"))?;
    let url = format!("{base}/{name}");
    let path = url_path_of(&url);
    let resp = http
        .delete(&url)
        .basic_auth(&cfg.username, Some(&cfg.password))
        .send()
        .await
        .map_err(|e| crate::webdav::WebDavError::Other(network_root_cause(e)).to_string())?;
    let status = resp.status().as_u16();
    if resp.status().is_success() || status == 404 {
        Ok(()) // 404 容忍：远端本就没有（spec 2026-08-28）
    } else if status == 401 {
        Err(crate::webdav::WebDavError::Auth.to_string())
    } else {
        Err(crate::webdav::WebDavError::Http { status, path }.to_string())
    }
}

/// 网络层错误 → 脱敏根因文本：剥 URL（reqwest Display 携带完整请求 URL，可含 userinfo
/// 凭据），再挖 source 链尾（与 webdav.rs 的 classify/deepest_source 同思路）。
fn network_root_cause(e: reqwest::Error) -> String {
    use std::error::Error as _;
    let e = e.without_url();
    let mut root = e.to_string();
    let mut src = e.source();
    while let Some(s) = src {
        root = s.to_string();
        src = s.source();
    }
    root
}

/// URL 的路径部分（仅路径，无 userinfo/query），供 WebDavError::Http 文案自解释；
/// 照 webdav.rs 同名逻辑就近实现
fn url_path_of(url: &str) -> String {
    let full = url.trim_end_matches('/');
    full.find("://")
        .and_then(|i| full[i + 3..].find('/').map(|j| full[i + 3 + j..].to_string()))
        .unwrap_or_else(|| "/".to_string())
}

/// 单飞护栏：同一场推送（含 ~98 个候选的清扫 DELETE）未结束时不叠加第二场并发推送。
/// 被挡下的触发不作数（成功才写 last_push_date），下一次落盘仍会补推。
static PUSH_IN_FLIGHT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// persist 落盘后按 auto_push_due 派发：后台线程推送（线程 + `block_on` + 代际校验，
/// 照 sync::spawn_debounced_push 模式；触发频度由侧车 last_push_date 把关，无需去抖）。
/// 代际复用 sync_gen（锁定/重锁 +1；plan 取最小不另设 offsite_gen——本任务零回灌面，
/// 只上传密文、只写自己的侧车，代际不符静默放弃即足）。失败仅落侧车 last_error，无横幅。
pub fn spawn_offsite_push(state: &tauri::State<'_, crate::AppState>) {
    use std::sync::atomic::Ordering;
    let gen = state.sync_gen.load(Ordering::SeqCst);
    let vault_path = state.vault_path.lock().unwrap().clone();
    let cfg = {
        let guard = state.vault.lock().unwrap();
        guard.as_ref().and_then(|v| v.offsite.clone())
    };
    let Some(cfg) = cfg else { return }; // 锁定或未配置 → 静默不派发
    let Some(app) = state.app_handle.clone() else { return }; // 测试构造 None → 不派发
    std::thread::spawn(move || {
        let mut cfg = cfg;
        let gen_ok = app.state::<crate::AppState>().sync_gen.load(Ordering::SeqCst) == gen;
        if gen_ok
            // 再看一眼侧车：今日已推过（如手动推送刚成功）就不再打网络（I2 判据收口）
            && auto_push_due(&vault_path)
            // 单飞：已有一场推送在途 → 放弃本次，欠推状态留给下一次落盘补推
            && PUSH_IN_FLIGHT
                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
        {
            // 失败已由 push_latest 落侧车 last_error 且不写 last_push_date；后台路径无横幅、无日志
            let _ = tauri::async_runtime::block_on(push_latest(&vault_path, &cfg));
            PUSH_IN_FLIGHT.store(false, Ordering::SeqCst);
        }
        // M1：凭据克隆全路径（含代际失配/欠推豁免/单飞让位早退）用毕即擦
        zeroize::Zeroize::zeroize(&mut cfg);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg_for(base: &str) -> OffsiteConfig {
        OffsiteConfig {
            url: format!("{base}/d"),
            username: "u".into(),
            password: "p".into(),
            cert_pem: None,
        }
    }

    /// 造 vault.enc + backups/ 目录（可按名写入快照密文）的临时环境
    fn env_with(snapshots: &[(&str, &[u8])]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("vault.enc"), b"vault-ciphertext").unwrap();
        let backups = dir.path().join("backups");
        std::fs::create_dir_all(&backups).unwrap();
        for (name, bytes) in snapshots {
            std::fs::write(backups.join(name), bytes).unwrap();
        }
        dir
    }

    /// fake 服务器路由里的动态段需要 'static，就地泄漏（测试一次性进程，量小无害）
    fn leak(s: String) -> &'static str {
        Box::leak(s.into_boxed_str())
    }

    /// ISO 星期（backup.rs 同式）：0=周一 … 6=周日
    fn iso_dow(now: i64, age: i64) -> u32 {
        ((now.div_euclid(86_400) - age + 3).rem_euclid(7)) as u32
    }

    #[test]
    fn retention_candidates_cover_horizon_and_seven_day_buffer() {
        // 候选枚举覆盖 90 天删除地平线 + 7 天清扫缓冲，共 98 个；98 天前不在窗口
        const NOW: i64 = 1_738_195_200; // 2025-01-30T00:00:00Z（与 backup.rs 测试同锚点）
        let candidates = retention_candidates(NOW);
        assert_eq!(candidates.len(), 98, "98 个候选 = today 往回 97 天逐日");
        assert_eq!(candidates[0], format!("backup-{}.enc", utc_date_str(NOW)));
        assert_eq!(
            candidates[90],
            format!("backup-{}.enc", utc_date_str(NOW - 90 * 86_400)),
            "窗口必须覆盖到恰 90 天的删除地平线"
        );
        assert_eq!(
            candidates[97],
            format!("backup-{}.enc", utc_date_str(NOW - 97 * 86_400)),
            "窗口末端 = 97 天龄（缓冲尾）"
        );
        assert!(!candidates.contains(&format!("backup-{}.enc", utc_date_str(NOW - 98 * 86_400))));
    }

    #[test]
    fn remote_keep_dates_anchor_on_local_actual_files() {
        // I1 锁死：keep 由本地「实际文件」推算——锚点是本地实际那一份而非合成日历周首。
        // 本地缺某个日历周一（停机日/推送缺席日）时，该周实际在场的最早日必须被保留，
        // 其余日照常清扫；keep 集合绝不包含本地没有的合成日历名。
        const NOW: i64 = 1_738_195_200;
        let name = |age: i64| {
            format!("backup-{}.enc", utc_date_str((NOW.div_euclid(86_400) - age) * 86_400))
        };
        // 14..=20 之间必有恰一个日历周一；本地缺该日（停机日）
        let m = (14..=20).find(|&age| iso_dow(NOW, age) == 0).expect("7 天里必有周一");
        let mut local: Vec<String> = (0..=40).map(name).collect();
        let monday = name(m);
        local.retain(|n| *n != monday);
        local.sort();

        let keep = remote_keep_dates(local.clone(), NOW);
        // 本地实际集与远端 keep 集一致性：keep 恰为 plan_retention(本地实际集).keep
        let files: Vec<PathBuf> = local.iter().map(PathBuf::from).collect();
        let (expect, _) = crate::backup::plan_retention(&files, NOW);
        let mut expect: Vec<String> = expect
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        let mut got = keep.clone();
        got.sort();
        expect.sort();
        assert_eq!(got, expect, "keep 必须与本地实际集的分层保留结果一致");
        // 绝无合成日历幽灵名：keep ⊆ 本地实际文件
        assert!(keep.iter().all(|n| local.contains(n)), "keep 混入本地没有的日历名：{keep:?}");
        // 该周实际在场的最早日（周二，m-1）被保留——合成日历口径会把它逐日 DELETE
        assert!(keep.contains(&name(m - 1)), "本地实际的周锚点必须保留：{keep:?}");
        // 同周其余日（m-2..=m-6）与缺席的日历周一（m）都在 DELETE 名单
        let del: HashSet<String> = {
            let k: HashSet<String> = keep.into_iter().collect();
            retention_candidates(NOW).into_iter().filter(|n| !k.contains(n)).collect()
        };
        for age in (m - 6)..=(m - 2) {
            assert!(del.contains(&name(age)), "age {age} 非锚点应清扫");
        }
        assert!(del.contains(&monday), "缺席的日历周一不在 keep（远端若有也应清扫）");
    }

    #[test]
    fn sweep_window_gives_seven_day_retry_buffer_past_retention_horizon() {
        // 滑窗缓冲锁死：即使本地历史完整（每日齐全），age 91-97 的候选仍在 DELETE 名单——
        // 恰满 90 天那天失败/漏扫，出地平线后还有 7 次逐日重试机会，不会一失即永久残留
        const NOW: i64 = 1_738_195_200;
        let name = |age: i64| {
            format!("backup-{}.enc", utc_date_str((NOW.div_euclid(86_400) - age) * 86_400))
        };
        // 完整本地历史（0..=97 每日齐全）：keep 恒为分层保留的 ~20 份（稳态上限）
        let full: Vec<String> = (0..=97).map(name).collect();
        let keep = remote_keep_dates(full, NOW);
        assert_eq!(keep.len(), 20, "本地每日齐全时 keep 恒 ~20 份：{keep:?}");
        let del: HashSet<String> = {
            let k: HashSet<String> = keep.into_iter().collect();
            retention_candidates(NOW).into_iter().filter(|n| !k.contains(n)).collect()
        };
        for age in 91..=97 {
            assert!(del.contains(&name(age)), "age {age} 仍在清扫窗口");
        }
        // 98 天龄起出窗（有界清扫的代价，不在缓冲范围）
        assert!(!retention_candidates(NOW).contains(&name(98)));
    }

    #[test]
    fn auto_push_due_until_today_recorded() {
        // I2 锁死：侧车 last_push_date 与今日不同即欠推——从未推过/昨日推过今日未推
        // 都要触发自动补推；成功记下今日后当日不再重推
        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path().join("vault.enc");
        let today = utc_date_str(crate::vault::now_ts());
        let yesterday = utc_date_str(crate::vault::now_ts() - 86_400);

        // 从未推过（空侧车，含旧版无 last_push_date 字段的侧车文件反序列化）→ 欠推
        assert!(auto_push_due(&vault));
        save_state(
            &vault,
            &OffsiteState { last_push_date: yesterday.clone(), ..Default::default() },
        );
        assert!(
            auto_push_due(&vault),
            "昨日记录不得豁免今日推送（失败日次日自动补推的判据）"
        );
        save_state(&vault, &OffsiteState { last_push_date: today, ..Default::default() });
        assert!(!auto_push_due(&vault), "今日已记 → 当日不再自动补推");
    }

    #[tokio::test]
    async fn push_uploads_snapshot_bytes_and_records_state() {
        let today = format!("backup-{}.enc", utc_date_str(crate::vault::now_ts()));
        let log: std::sync::Arc<std::sync::Mutex<Vec<Vec<u8>>>> = Default::default();
        let (base, _h) = crate::webdav::fake_server(
            vec![
                ("MKCOL", "/d", 201, vec![]),
                ("PUT", leak(format!("/d/{today}")), 201, vec![]),
                ("DELETE", "/", 404, vec![]), // 清扫 DELETE 一律容忍为 404（远端本就没有）
            ],
            log.clone(),
        );
        let dir = env_with(&[(&today, b"SNAPSHOT-CIPHERTEXT")]);
        let vault = dir.path().join("vault.enc");

        push_latest(&vault, &cfg_for(&base)).await.unwrap();
        // PUT 体 == 当日快照密文字节
        assert_eq!(
            log.lock().unwrap().as_slice(),
            std::slice::from_ref(&b"SNAPSHOT-CIPHERTEXT".to_vec())
        );
        let st = load_state(&vault);
        assert!(st.last_push_at > 0, "成功后必须记录推送时间");
        assert_eq!(
            st.last_push_date,
            utc_date_str(crate::vault::now_ts()),
            "成功后必须记「今日已推」（I2 自动补推判据）"
        );
        assert!(!auto_push_due(&vault), "今日已成功推送 → 不再欠推");
        assert_eq!(st.last_error, None);
        // 同日幂等：二次 push 仅覆盖同名，仍 Ok（spec：同名字节相同直接覆盖）
        push_latest(&vault, &cfg_for(&base)).await.unwrap();
        assert_eq!(log.lock().unwrap().len(), 2);
        assert!(load_state(&vault).last_error.is_none());
    }

    #[tokio::test]
    async fn push_missing_snapshot_is_ok_noop() {
        let log: std::sync::Arc<std::sync::Mutex<Vec<Vec<u8>>>> = Default::default();
        let (base, _h) = crate::webdav::fake_server(
            vec![("MKCOL", "/d", 201, vec![]), ("PUT", "/d/anything", 201, vec![])],
            log.clone(),
        );
        let dir = env_with(&[]); // 空 backups/：无当日快照
        let vault = dir.path().join("vault.enc");

        push_latest(&vault, &cfg_for(&base)).await.unwrap();
        assert!(log.lock().unwrap().is_empty(), "快照缺失必须零网络写");
        let st = load_state(&vault);
        assert_eq!(st.last_push_at, 0, "跳过不得伪造推送时间");
        assert_eq!(st.last_error, None);
    }

    #[tokio::test]
    async fn push_failure_records_last_error_silently() {
        let today = format!("backup-{}.enc", utc_date_str(crate::vault::now_ts()));
        let dir = env_with(&[(&today, b"SNAPSHOT-CIPHERTEXT")]);
        let vault = dir.path().join("vault.enc");
        // 127.0.0.1:1（tcpmux）本机无监听 → 拒连
        let cfg = OffsiteConfig {
            url: "http://127.0.0.1:1/d".into(),
            username: "u".into(),
            password: "p".into(),
            cert_pem: None,
        };

        let err = push_latest(&vault, &cfg).await.unwrap_err();
        assert!(err.contains("不可达"), "须是分类后的中文文案：{err}");
        let st = load_state(&vault);
        assert!(
            st.last_error.as_deref().is_some_and(|e| e.contains("不可达")),
            "失败必须静默落侧车 last_error：{:?}",
            st.last_error
        );
        assert!(
            st.last_push_date.is_empty(),
            "失败不得记「今日已推」，否则当日/次日不再自动补推（I2）：{:?}",
            st.last_push_date
        );
        assert!(auto_push_due(&vault), "失败后仍欠推");
        assert!(!err.contains("127.0.0.1"), "错误文案不得携带主机：{err}");
        assert!(!err.contains("/d"), "错误文案不得携带路径：{err}");
    }

    #[tokio::test]
    async fn retention_deletes_run_after_push() {
        // 推送成功后清扫照跑：窗口内非 keep 候选逐个 DELETE，404（远端本就没有）必须被容忍
        let today = format!("backup-{}.enc", utc_date_str(crate::vault::now_ts()));
        let log: std::sync::Arc<std::sync::Mutex<Vec<Vec<u8>>>> = Default::default();
        let (base, _h) = crate::webdav::fake_server(
            vec![
                ("MKCOL", "/d", 201, vec![]),
                ("PUT", leak(format!("/d/{today}")), 201, vec![]),
                ("DELETE", "/", 404, vec![]), // 全部清扫 DELETE 容忍为 404
            ],
            log.clone(),
        );
        let dir = env_with(&[(&today, b"SNAPSHOT")]);
        let vault = dir.path().join("vault.enc");

        push_latest(&vault, &cfg_for(&base)).await.unwrap();
        assert_eq!(log.lock().unwrap().len(), 1, "先 PUT 当日快照");
        let st = load_state(&vault);
        assert!(st.last_push_at > 0);
        assert_eq!(st.last_error, None, "404 容忍时清扫应视为成功");
    }

    #[tokio::test]
    async fn retention_sweep_spares_local_anchor_off_calendar() {
        // I1 端到端锁死：本地实际的周锚点（非日历周首）绝不被清扫——把锚点名布成
        // DELETE 500 陷阱，误扫即 last_error 非空；正确实现跳过 keep 名，清扫只落 404
        let now = crate::vault::now_ts();
        let today = format!("backup-{}.enc", utc_date_str(now));
        // 14..=20 之间必有恰一个日历周一；取其次日（周二）为本地实际锚点，周一缺席
        let m = (14..=20).find(|&age| iso_dow(now, age) == 0).expect("7 天里必有周一");
        let anchor = format!(
            "backup-{}.enc",
            utc_date_str((now.div_euclid(86_400) - (m - 1)) * 86_400)
        );
        let (base, _h) = crate::webdav::fake_server(
            vec![
                ("MKCOL", "/d", 201, vec![]),
                ("PUT", leak(format!("/d/{today}")), 201, vec![]),
                ("DELETE", leak(format!("/d/{anchor}")), 500, vec![]), // 陷阱：误扫锚点即暴露
                ("DELETE", "/", 404, vec![]),
            ],
            Default::default(),
        );
        let dir = env_with(&[(&today, b"SNAPSHOT"), (&anchor, b"WEEK-ANCHOR")]);
        let vault = dir.path().join("vault.enc");

        push_latest(&vault, &cfg_for(&base)).await.unwrap();
        let st = load_state(&vault);
        assert!(st.last_push_at > 0);
        assert_eq!(
            st.last_error, None,
            "本地实际锚点必须被 keep 豁免（陷阱不得被触发）"
        );
    }

    #[tokio::test]
    async fn retention_cleanup_failure_is_nonfatal_and_recorded() {
        // 清理 DELETE 失败（假服务器对未登记路由回 500）不改变推送 Ok（成败只由 PUT 决定），
        // 仅把失败计数落侧车 last_error，引导次日重试
        let today = format!("backup-{}.enc", utc_date_str(crate::vault::now_ts()));
        let (base, _h) = crate::webdav::fake_server(
            vec![
                ("MKCOL", "/d", 201, vec![]),
                ("PUT", leak(format!("/d/{today}")), 201, vec![]),
            ],
            Default::default(),
        );
        let dir = env_with(&[(&today, b"SNAPSHOT")]);
        let vault = dir.path().join("vault.enc");

        push_latest(&vault, &cfg_for(&base)).await.unwrap();
        let st = load_state(&vault);
        assert!(st.last_push_at > 0, "PUT 成功即记录推送时间");
        assert_eq!(
            st.last_push_date,
            utc_date_str(crate::vault::now_ts()),
            "推送成败只由 PUT 决定：清扫失败照样记「今日已推」"
        );
        let err = st.last_error.expect("清扫失败必须落 last_error");
        assert!(err.contains("远端清理"), "须指明清扫失败：{err}");
        assert!(err.contains("自动重试"), "须说明会自动重试（出窗前逐日）：{err}");
    }

    #[test]
    fn offsite_config_roundtrip_and_zeroize() {
        let cfg = OffsiteConfig {
            url: "https://nas:5006/cipher-backup".into(),
            username: "alice".into(),
            password: "WebDav-明文密码".into(),
            cert_pem: Some("-----BEGIN CERTIFICATE-----".into()),
        };
        // serde 往返
        let back: OffsiteConfig =
            serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
        assert_eq!(back.url, "https://nas:5006/cipher-backup");
        assert_eq!(back.username, "alice");
        assert_eq!(back.password, "WebDav-明文密码");
        assert_eq!(back.cert_pem.as_deref(), Some("-----BEGIN CERTIFICATE-----"));
        // 旧 JSON 无 cert_pem → None
        let no_cert: OffsiteConfig =
            serde_json::from_str(r#"{"url":"https://n/d","username":"u","password":"p"}"#).unwrap();
        assert!(no_cert.cert_pem.is_none());
        // zeroize 逐字段
        let mut z = cfg;
        z.zeroize();
        assert!(z.url.is_empty(), "url 须被擦除");
        assert!(z.username.is_empty(), "username 须被擦除");
        assert!(z.password.is_empty(), "password 须被擦除");
        assert!(z.cert_pem.is_none(), "cert_pem 须被清除");
        // Debug 脱敏：凭据结构体绝不随 {:?} 泄漏
        let d = format!(
            "{:?}",
            OffsiteConfig {
                url: "https://alice:S3cret@nas:5006/d".into(),
                username: "alice".into(),
                password: "pw-secret".into(),
                cert_pem: Some("PEM-BODY".into()),
            }
        );
        assert!(d.contains("nas:5006"), "host 可见便于排障：{d}");
        assert!(!d.contains("alice"), "{d}");
        assert!(!d.contains("S3cret"), "{d}");
        assert!(!d.contains("pw-secret"), "{d}");
        assert!(!d.contains("PEM-BODY"), "{d}");
    }
}
