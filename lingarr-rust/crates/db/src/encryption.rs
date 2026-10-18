//! AES-256-GCM settings envelope (07 §Behaviours; 09 decision 5).
use aes_gcm::{Aes256Gcm, KeyInit, Nonce, aead::Aead};
use base64::{Engine, prelude::BASE64_STANDARD};
use lingarr_core::error::{LingarrError, Result};
use rand::{TryRng, rngs::SysRng};
use std::{fs, io::Write, path::Path};

#[derive(Clone)]
pub struct Encryptor {
    cipher: Aes256Gcm,
}

fn random_bytes(bytes: &mut [u8]) -> Result<()> {
    SysRng
        .try_fill_bytes(bytes)
        .map_err(|e| LingarrError::Io(std::io::Error::other(e)))
}

impl Encryptor {
    /// Load the stable key, or atomically publish a new 0600 key file. Concurrent
    /// initializers see either no key or the complete key, never a partial write.
    pub fn new(directory: impl AsRef<Path>) -> Result<Self> {
        let directory = directory.as_ref();
        fs::create_dir_all(directory)?;
        let path = directory.join("lingarr.key");
        let key = match fs::read(&path) {
            Ok(key) => key,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let mut key = [0; 32];
                random_bytes(&mut key)?;
                let temporary =
                    directory.join(format!(".lingarr-{:032x}.key", rand::random::<u128>()));
                let mut options = fs::OpenOptions::new();
                options.write(true).create_new(true);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    options.mode(0o600);
                }
                let result = (|| -> std::io::Result<()> {
                    let mut file = options.open(&temporary)?;
                    file.write_all(&key)?;
                    file.sync_all()?;
                    match fs::hard_link(&temporary, &path) {
                        Ok(()) => Ok(()),
                        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
                        Err(e) => Err(e),
                    }
                })();
                let _ = fs::remove_file(&temporary);
                result?;
                fs::read(&path)?
            }
            Err(e) => return Err(e.into()),
        };
        let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| {
            LingarrError::InvalidInput("lingarr.key must contain exactly 32 bytes".into())
        })?;
        Ok(Self { cipher })
    }

    pub fn encrypt(&self, value: &str) -> Result<String> {
        if value.is_empty() {
            return Ok(String::new());
        }
        let mut nonce = [0; 12];
        random_bytes(&mut nonce)?;
        let ciphertext = self
            .cipher
            .encrypt(&Nonce::from(nonce), value.as_bytes())
            .map_err(|_| LingarrError::Internal("Settings encryption failed".into()))?;
        let mut envelope = nonce.to_vec();
        envelope.extend(ciphertext);
        Ok(format!("v1:{}", BASE64_STANDARD.encode(envelope)))
    }

    /// A corrupt or wrong-key envelope never leaks its ciphertext. The caller
    /// converts None into the core SettingsStore contract's empty string.
    pub fn decrypt(&self, key: &str, value: &str) -> Option<String> {
        if value.is_empty() {
            return Some(String::new());
        }
        let result = (|| {
            let envelope = BASE64_STANDARD.decode(value.strip_prefix("v1:")?).ok()?;
            if envelope.len() < 12 + 16 {
                return None;
            }
            let plaintext = self
                .cipher
                .decrypt(&Nonce::try_from(&envelope[..12]).ok()?, &envelope[12..])
                .ok()?;
            String::from_utf8(plaintext).ok()
        })();
        if result.is_none() {
            tracing::warn!(
                setting_key = key,
                "Unable to decrypt setting; treating it as empty"
            );
        }
        result
    }
}
