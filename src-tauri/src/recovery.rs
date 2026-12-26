//! 紧急恢复码：主密码遗忘时的最后防线。
//! 独立存储于 vault 同目录的 recovery_codes.json（存盐+哈希，明文仅生成时展示一次），
//! 因此主密码遗忘、vault 无法解密时仍可凭恢复码校验身份并重置主密码。
//! 恢复流程：输入任一未用过的恢复码 + 新主密码 → 校验通过 → 新主密码重加密保险库，并消费该码（一次性）。

use argon2::password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use crate::vault::RecoveryCode;
use rand::RngCore;
use sha2::{Digest, Sha256};
use std::path::Path;

/// 恢复码字符集：去易混字符（I/O/0/1）
const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const CODE_LEN: usize = 16;
/// 单批生成数量
pub const CODE_COUNT: usize = 10;

/// 恢复码 Argon2id 参数。较 vault KDF（64 MiB）略低：
/// ① 恢复码本身有 2^80 熵，KDF 是纵深防御而非主要防线；
/// ② 单批生成 10 个码要串行跑 10 次，内存/耗时需可接受。
const ARGON2_MEM_KIB: u32 = 32 * 1024; // 32 MiB
const ARGON2_TIME_COST: u32 = 3;
const ARGON2_PARALLELISM: u32 = 1;

const FILE_NAME: &str = "recovery_codes.json";

pub fn codes_path(vault_path: &Path) -> std::path::PathBuf {
    vault_path
        .parent()
        .map(|p| p.join(FILE_NAME))
        .unwrap_or_else(|| std::path::PathBuf::from(FILE_NAME))
}

/// 盐 + 恢复码 → SHA-256 哈希（hex）
pub fn hash_code(code: &str, salt: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(salt.as_bytes());
    hasher.update(code.as_bytes());
    let digest = hasher.finalize();
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// 盐 + 恢复码 → Argon2id PHC 哈希字符串（盐内嵌于 PHC，非对称防离线爆破）。
fn hash_code_argon2id(code: &str) -> Result<String, String> {
    let salt = SaltString::generate(&mut OsRng);
    let params = argon2::Params::new(ARGON2_MEM_KIB, ARGON2_TIME_COST, ARGON2_PARALLELISM, None)
        .map_err(|e| format!("恢复码 Argon2id 参数无效: {e}"))?;
    let argon = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    argon
        .hash_password(code.as_bytes(), &salt)
        .map(|ph| ph.to_string())
        .map_err(|e| format!("恢复码 Argon2id 哈希失败: {e}"))
}

/// 校验恢复码是否匹配记录（按 algo 路由哈希算法）。
/// Argon2id 验证使用 PHC 内嵌参数（password-hash blanket impl 以 hash 自带参数重算），
/// 因此参数常量变更不影响已签发码的校验；未知 algo 一律拒绝（防御性）。
fn matches(code: &str, rc: &RecoveryCode) -> bool {
    match rc.algo.as_deref() {
        None | Some("") => hash_code(code, &rc.salt) == rc.hash, // 遗留 SHA-256
        Some("argon2id") => {
            let Ok(phc) = PasswordHash::new(&rc.hash) else {
                return false;
            };
            argon2::Argon2::default()
                .verify_password(code.as_bytes(), &phc)
                .is_ok()
        }
        _ => false,
    }
}

/// 加载恢复码。区分「不存在」（空列表）与「损坏」（返回错误并提示），不再静默吞错。
fn load(path: &Path) -> Result<Vec<RecoveryCode>, String> {
    match std::fs::read_to_string(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("读取恢复码文件失败: {e}")),
        Ok(s) => serde_json::from_str::<Vec<RecoveryCode>>(&s)
            .map_err(|e| format!("恢复码文件损坏，无法解析: {e}")),
    }
}

/// 原子 + 0600 + fsync 写恢复码文件（崩溃半写不再产生可误导的残缺文件）。
fn save(path: &Path, codes: &[RecoveryCode]) -> Result<(), String> {
    let json = serde_json::to_string(codes).map_err(|e| e.to_string())?;
    crate::secfs::write_atomic_secure(path, json.as_bytes())
}

/// 校验恢复码是否存在且未使用（不消费）。供「先落盘后烧码」流程使用。
pub fn verify(vault_path: &Path, code: &str) -> Result<bool, String> {
    let codes = load(&codes_path(vault_path))?;
    Ok(codes.iter().any(|c| matches(code, c)))
}

/// 生成一批恢复码并持久化，返回明文（仅此一次展示）
pub fn generate_and_save(vault_path: &Path) -> Result<Vec<String>, String> {
    let path = codes_path(vault_path);
    if load(&path)?.len() >= CODE_COUNT {
        return Err(format!(
            "已有 {} 个未使用的恢复码，请先作废再生成新码",
            CODE_COUNT
        )
        .into());
    }
    let mut existing = load(&path)?;
    let mut plain = Vec::with_capacity(CODE_COUNT);
    for _ in 0..CODE_COUNT {
        let mut raw = [0u8; CODE_LEN];
        rand::rngs::OsRng.fill_bytes(&mut raw);
        let code: String = raw.iter().map(|b| ALPHABET[(b % 32) as usize] as char).collect();
        plain.push(code.clone());
        existing.push(RecoveryCode {
            salt: String::new(), // Argon2id 盐内嵌于 PHC，不再单独存
            hash: hash_code_argon2id(&code)?,
            created_at: crate::vault::now_ts(),
            algo: Some("argon2id".to_string()),
        });
    }
    save(&path, &existing)?;
    Ok(plain)
}

/// 剩余未使用的恢复码数量；文件损坏时报错而非静默归零。
pub fn remaining(vault_path: &Path) -> Result<usize, String> {
    Ok(load(&codes_path(vault_path))?.len())
}

/// 校验并消费一个恢复码；成功返回 true 并删除该码
pub fn consume(vault_path: &Path, code: &str) -> Result<bool, String> {
    let path = codes_path(vault_path);
    let mut codes = load(&path)?;
    let pos = codes.iter().position(|c| matches(code, c));
    match pos {
        Some(i) => {
            codes.remove(i);
            save(&path, &codes)?;
            Ok(true)
        }
        None => Ok(false),
    }
}

/// 删除全部恢复码（用户主动作废）
pub fn clear(vault_path: &Path) -> Result<(), String> {
    let path = codes_path(vault_path);
    if path.exists() {
        std::fs::remove_file(&path).map_err(|e| format!("删除恢复码文件失败: {e}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_vault_path() -> (tempfile::TempDir, std::path::PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let vp = d.path().join("vault.enc");
        (d, vp)
    }

    #[test]
    fn codes_are_unique_and_well_formed() {
        let (_d, vp) = temp_vault_path();
        let plain = generate_and_save(&vp).unwrap();
        assert_eq!(plain.len(), CODE_COUNT);
        let mut set = std::collections::HashSet::new();
        for c in &plain {
            assert_eq!(c.len(), CODE_LEN);
            assert!(c.chars().all(|ch| !matches!(ch, 'I' | 'O' | '0' | '1')));
            assert!(set.insert(c.clone()));
        }
    }

    #[test]
    fn consume_is_one_time_and_wrong_code_rejected() {
        let (_d, vp) = temp_vault_path();
        let plain = generate_and_save(&vp).unwrap();
        assert_eq!(remaining(&vp).unwrap(), CODE_COUNT);
        assert!(!consume(&vp, "AAAAAAAAAAAAAAAA").unwrap());
        assert!(consume(&vp, &plain[0]).unwrap());
        assert_eq!(remaining(&vp).unwrap(), CODE_COUNT - 1);
        // 已消费的码再试无效
        assert!(!consume(&vp, &plain[0]).unwrap());
        // 其余码仍可用
        assert!(consume(&vp, &plain[1]).unwrap());
    }

    #[test]
    fn clear_removes_all() {
        let (_d, vp) = temp_vault_path();
        generate_and_save(&vp).unwrap();
        clear(&vp).unwrap();
        assert_eq!(remaining(&vp).unwrap(), 0);
    }

    #[test]
    fn corrupt_file_reports_error_not_zero() {
        let (_d, vp) = temp_vault_path();
        let p = codes_path(&vp);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, "not-json{{{").unwrap();
        assert!(remaining(&vp).is_err(), "损坏文件必须报错而非静默归零");
    }

    #[test]
    fn verify_checks_without_consuming() {
        let (_d, vp) = temp_vault_path();
        let plain = generate_and_save(&vp).unwrap();
        assert!(verify(&vp, &plain[0]).unwrap());
        assert!(!verify(&vp, "AAAAAAAAAAAAAAAA").unwrap());
        consume(&vp, &plain[0]).unwrap();
        assert!(!verify(&vp, &plain[0]).unwrap(), "消费后 verify 应为 false");
    }

    #[test]
    fn new_codes_are_argon2id_phc() {
        let (_d, vp) = temp_vault_path();
        let plain = generate_and_save(&vp).unwrap();
        let codes = load(&codes_path(&vp)).unwrap();
        assert_eq!(codes.len(), plain.len());
        for c in &codes {
            assert_eq!(c.algo.as_deref(), Some("argon2id"));
            assert!(c.hash.starts_with("$argon2id$"), "hash 应为 Argon2id PHC 字符串");
            assert!(c.salt.is_empty(), "Argon2id 盐内嵌于 PHC");
        }
        // 新码可验证、可消费（回归 matches 的 argon2id 分支）
        assert!(verify(&vp, &plain[0]).unwrap());
        assert!(consume(&vp, &plain[0]).unwrap());
    }

    #[test]
    fn legacy_sha256_codes_still_verify() {
        let (_d, vp) = temp_vault_path();
        // 构造一个遗留格式（无 algo）记录写入文件，验证 SHA-256 路径仍工作
        let legacy = RecoveryCode {
            salt: "aabbcc".into(),
            hash: hash_code("MYCODE", "aabbcc"),
            created_at: 0,
            algo: None,
        };
        let p = codes_path(&vp);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, serde_json::to_string(&vec![legacy]).unwrap()).unwrap();
        assert!(verify(&vp, "MYCODE").unwrap());
        assert!(!verify(&vp, "WRONG").unwrap());
        assert!(consume(&vp, "MYCODE").unwrap());
    }

    #[test]
    fn legacy_file_without_algo_field_deserializes() {
        // 旧版 JSON（无 algo 字段）→ None → 走 SHA-256
        let json = r#"[{"salt":"aabbcc","hash":"<任意值>","created_at":0}]"#;
        let codes: Vec<RecoveryCode> = serde_json::from_str(json).unwrap();
        assert_eq!(codes.len(), 1);
        assert_eq!(codes[0].algo, None);
    }

    #[test]
    fn mixed_algo_codes_verify_independently() {
        let (_d, vp) = temp_vault_path();
        let mut codes = vec![
            RecoveryCode { salt: "s1".into(), hash: hash_code("LEGACY1", "s1"), created_at: 0, algo: None },
            RecoveryCode {
                salt: String::new(),
                hash: hash_code_argon2id("ARGON2-1").unwrap(),
                created_at: 0,
                algo: Some("argon2id".into()),
            },
        ];
        let p = codes_path(&vp);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, serde_json::to_string(&codes).unwrap()).unwrap();
        assert!(verify(&vp, "LEGACY1").unwrap());
        assert!(verify(&vp, "ARGON2-1").unwrap());
        assert!(!verify(&vp, "NOPE").unwrap());
        assert!(consume(&vp, "LEGACY1").unwrap());
        codes = load(&p).unwrap();
        assert_eq!(codes.len(), 1, "仅消费 legacy 那条");
        assert!(verify(&vp, "ARGON2-1").unwrap());
    }

    #[test]
    fn unknown_algo_rejected_and_empty_string_routes_legacy() {
        // 未知算法一律拒绝（防御性 fail-closed）
        let unknown = RecoveryCode {
            salt: "s".into(),
            hash: hash_code("X", "s"),
            created_at: 0,
            algo: Some("sha256".into()),
        };
        assert!(!matches("X", &unknown));
        // 空串 algo 视为遗留 SHA-256（与 None 等价）
        let empty = RecoveryCode {
            salt: "s".into(),
            hash: hash_code("Y", "s"),
            created_at: 0,
            algo: Some("".into()),
        };
        assert!(matches("Y", &empty));
        assert!(!matches("WRONG", &empty));
    }
}
