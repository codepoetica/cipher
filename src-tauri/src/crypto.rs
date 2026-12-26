use aes_gcm::aead::{Aead, KeyInit, OsRng};
use aes_gcm::{Aes256Gcm, Nonce};
use argon2::{Algorithm, Argon2, Params, Version};
use rand::RngCore;
use thiserror::Error;
use zeroize::Zeroize;

pub const VAULT_MAGIC: [u8; 4] = *b"PV1\0";
pub const FORMAT_VERSION: u8 = 1;
pub const SALT_LEN: usize = 16;
pub const NONCE_LEN: usize = 12;
pub const KEY_LEN: usize = 32;

#[derive(Debug, Error)]
pub enum CryptoError {
    #[error("保险库文件格式无效")]
    InvalidFormat,
    #[error("密码错误或文件损坏")]
    WrongPassword,
    #[error("文件读写错误: {0}")]
    Io(#[from] std::io::Error),
    #[error("密钥派生失败: {0}")]
    Argon2(String),
    #[error("加解密失败: {0}")]
    Cipher(String),
}

fn derive_key(password: &str, salt: &[u8]) -> Result<[u8; KEY_LEN], CryptoError> {
    let params = Params::new(64 * 1024, 3, 1, Some(KEY_LEN))
        .map_err(|e| CryptoError::Argon2(e.to_string()))?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = [0u8; KEY_LEN];
    argon
        .hash_password_into(password.as_bytes(), salt, &mut key)
        .map_err(|e| CryptoError::Argon2(e.to_string()))?;
    Ok(key)
}

pub fn encrypt_vault(plaintext: &[u8], password: &str) -> Result<Vec<u8>, CryptoError> {
    let mut salt = [0u8; SALT_LEN];
    OsRng.fill_bytes(&mut salt);
    let mut key = derive_key(password, &salt)?;
    let cipher = Aes256Gcm::new_from_slice(&key)
        .map_err(|e| CryptoError::Cipher(e.to_string()))?;
    let mut nonce_bytes = [0u8; NONCE_LEN];
    OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(nonce, plaintext)
        .map_err(|e| CryptoError::Cipher(e.to_string()))?;
    key.zeroize();

    let mut out = Vec::with_capacity(4 + 1 + SALT_LEN + NONCE_LEN + ciphertext.len());
    out.extend_from_slice(&VAULT_MAGIC);
    out.push(FORMAT_VERSION);
    out.extend_from_slice(&salt);
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

pub fn decrypt_vault(bytes: &[u8], password: &str) -> Result<Vec<u8>, CryptoError> {
    let header = 4 + 1 + SALT_LEN + NONCE_LEN;
    if bytes.len() < header {
        return Err(CryptoError::InvalidFormat);
    }
    if &bytes[0..4] != &VAULT_MAGIC || bytes[4] != FORMAT_VERSION {
        return Err(CryptoError::InvalidFormat);
    }
    let salt = &bytes[5..5 + SALT_LEN];
    let nonce_bytes = &bytes[5 + SALT_LEN..5 + SALT_LEN + NONCE_LEN];
    let ciphertext = &bytes[header..];
    let mut key = derive_key(password, salt)?;
    let cipher = Aes256Gcm::new_from_slice(&key)
        .map_err(|e| CryptoError::Cipher(e.to_string()))?;
    let nonce = Nonce::from_slice(nonce_bytes);
    let result = cipher.decrypt(nonce, ciphertext);
    key.zeroize();
    result.map_err(|_| CryptoError::WrongPassword)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let data = b"hello vault";
        let enc = encrypt_vault(data, "master-password").unwrap();
        let dec = decrypt_vault(&enc, "master-password").unwrap();
        assert_eq!(dec, data);
    }

    #[test]
    fn wrong_password_fails() {
        let enc = encrypt_vault(b"secret", "right").unwrap();
        assert!(decrypt_vault(&enc, "wrong").is_err());
    }

    #[test]
    fn tampered_ciphertext_detected() {
        let mut enc = encrypt_vault(b"secret", "pw").unwrap();
        let last = enc.len() - 1;
        enc[last] ^= 0x01;
        assert!(matches!(
            decrypt_vault(&enc, "pw"),
            Err(CryptoError::WrongPassword)
        ));
    }

    #[test]
    fn bad_header_rejected() {
        assert!(matches!(
            decrypt_vault(b"garbage", "pw"),
            Err(CryptoError::InvalidFormat)
        ));
    }

    #[test]
    fn header_format_correct() {
        let enc = encrypt_vault(b"abc", "pw").unwrap();
        assert_eq!(&enc[0..4], &VAULT_MAGIC);
        assert_eq!(enc[4], FORMAT_VERSION);
        assert_eq!(enc.len(), 4 + 1 + SALT_LEN + NONCE_LEN + 16 + 3);
    }
}
