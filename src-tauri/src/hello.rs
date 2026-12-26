//! Windows Hello 生物解锁（密钥包装模型，1Password 同款）：
//! - 启用时生成随机 wrap key：主密码用 wrap key 加密存 wrap_key.enc（防离线拆包），
//!   wrap key 明文存入系统凭据管理器（keyring，受 Windows 账户/DPAPI 保护，绑定本机登录会话）。
//! - 解锁时先经 UserConsentVerifier（Windows 原生确认框：生物识别或 PIN）验证真人，
//!   通过后从 keyring 取 wrap key → 解密 wrap_key.enc 得主密码 → 正常解锁保险库。
//! 攻击模型：偷走磁盘文件（vault.enc + wrap_key.enc）无 wrap key 打不开；登录了本账户还需真人验证。

use crate::crypto;
use std::path::Path;

const KEYRING_SERVICE: &str = "com.local.passwordvault";
const KEYRING_USER: &str = "wrap-key";
const WRAP_KEY_FILE: &str = "wrap_key.enc";
const WRAP_KEY_LEN: usize = 32;

/// wrap_key.enc 路径（与 vault.enc 同目录）
pub fn wrap_key_path(vault_path: &Path) -> std::path::PathBuf {
    vault_path
        .parent()
        .map(|p| p.join(WRAP_KEY_FILE))
        .unwrap_or_else(|| std::path::PathBuf::from(WRAP_KEY_FILE))
}

fn to_hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn from_hex(s: &str) -> Result<Vec<u8>, String> {
    if s.len() % 2 != 0 {
        return Err("凭据格式错误".into());
    }
    (0..s.len())
        .step_by(2)
        .map(|i| {
            u8::from_str_radix(&s[i..i + 2], 16).map_err(|_| "凭据格式错误".to_string())
        })
        .collect()
}

fn save_wrap_key(vault_path: &Path, wrap_key: &[u8]) -> Result<(), String> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER)
        .map_err(|e| format!("凭据管理器不可用: {e}"))?;
    entry
        .set_password(&to_hex(wrap_key))
        .map_err(|e| format!("写入凭据管理器失败: {e}"))?;
    let _ = std::fs::create_dir_all(
        vault_path
            .parent()
            .ok_or_else(|| "无法定位数据目录".to_string())?,
    );
    Ok(())
}

fn load_wrap_key() -> Result<Vec<u8>, String> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER)
        .map_err(|e| format!("凭据管理器不可用: {e}"))?;
    let pw = entry
        .get_password()
        .map_err(|e| format!("未找到本机凭据: {e}"))?;
    from_hex(&pw)
}

fn delete_wrap_key() -> Result<(), String> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER)
        .map_err(|e| format!("凭据管理器不可用: {e}"))?;
    entry
        .delete_credential()
        .map_err(|e| format!("删除凭据失败: {e}"))
}

/// 启用：生成 wrap key，wrap key 加密主密码存盘，wrap key 入凭据管理器。
pub fn enable(vault_path: &Path, master_password: &str) -> Result<(), String> {
    if wrap_key_path(vault_path).exists() {
        return Err("Windows Hello 解锁已启用".into());
    }
    let mut wrap = vec![0u8; WRAP_KEY_LEN];
    use rand::RngCore;
    rand::rngs::OsRng.fill_bytes(&mut wrap);
    // wrap key（hex 形式）加密主密码（AES-GCM 认证加密，天然防篡改）
    let blob =
        crypto::encrypt_vault(master_password.as_bytes(), &to_hex(&wrap)).map_err(|e| e.to_string())?;
    save_wrap_key(vault_path, &wrap)?;
    crate::secfs::write_atomic_secure(&wrap_key_path(vault_path), &blob)
        .map_err(|e| format!("写入 wrap_key 失败: {e}"))?;
    Ok(())
}

/// 是否已启用（wrap_key.enc 存在且凭据可读）。
pub fn enabled(vault_path: &Path) -> bool {
    if !wrap_key_path(vault_path).exists() {
        return false;
    }
    load_wrap_key().is_ok()
}

/// 关闭：删除凭据与 wrap_key.enc。
pub fn disable(vault_path: &Path) -> Result<(), String> {
    delete_wrap_key()?;
    let p = wrap_key_path(vault_path);
    if p.exists() {
        std::fs::remove_file(&p).map_err(|e| format!("删除 wrap_key 失败: {e}"))?;
    }
    Ok(())
}

/// 生物验证 + 取回主密码（不触碰保险库状态，由调用方解锁）。
pub fn recover_master_password(vault_path: &Path, message: &str) -> Result<String, String> {
    crate::platform::biometrics::verify(message)?;
    let wrap = load_wrap_key()?;
    let blob =
        std::fs::read(wrap_key_path(vault_path)).map_err(|e| format!("读取 wrap_key 失败: {e}"))?;
    let plain =
        crypto::decrypt_vault(&blob, &to_hex(&wrap)).map_err(|_| "wrap_key 校验失败，请重新在主密码设置中启用".to_string())?;
    String::from_utf8(plain).map_err(|_| "主密码数据损坏".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    #[test]
    fn wrap_key_path_is_next_to_vault() {
        let d = temp_dir();
        let vp = d.path().join("vault.enc");
        assert_eq!(wrap_key_path(&vp), d.path().join(WRAP_KEY_FILE));
    }

    #[test]
    fn wrap_encrypt_decrypt_roundtrip() {
        // 直接验证 wrap key（hex 形式）加密/解密主密码的核心逻辑（不依赖 keyring/UI）
        let master = "S3cret-Master!";
        let wrap: Vec<u8> = (0..32u8).collect();
        let blob = crypto::encrypt_vault(master.as_bytes(), &to_hex(&wrap)).unwrap();
        let plain = crypto::decrypt_vault(&blob, &to_hex(&wrap)).unwrap();
        assert_eq!(String::from_utf8(plain).unwrap(), master);
    }

    #[test]
    fn wrap_with_wrong_key_fails() {
        let master = "S3cret-Master!";
        let wrap: Vec<u8> = (0..32u8).collect();
        let wrong: Vec<u8> = (1..33u8).collect();
        let blob = crypto::encrypt_vault(master.as_bytes(), &to_hex(&wrap)).unwrap();
        assert!(crypto::decrypt_vault(&blob, &to_hex(&wrong)).is_err());
    }

    #[test]
    fn hex_roundtrip() {
        let raw: Vec<u8> = (0..255u8).step_by(7).collect();
        assert_eq!(from_hex(&to_hex(&raw)).unwrap(), raw);
        assert!(from_hex("abc").is_err());
        assert!(from_hex("zz").is_err());
    }
}
