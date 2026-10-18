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
    /// Load the stable key, or publish a new 0600 key file. Hard links publish
    /// atomically; filesystems without them use exclusive creation and sync.
    pub fn new(directory: impl AsRef<Path>) -> Result<Self> {
        Self::new_with_link(directory.as_ref(), |source, target| {
            fs::hard_link(source, target)
        })
    }

    fn new_with_link(
        directory: &Path,
        hard_link: impl FnOnce(&Path, &Path) -> std::io::Result<()>,
    ) -> Result<Self> {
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
                    match hard_link(&temporary, &path) {
                        Ok(()) => Ok(()),
                        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
                        Err(e)
                            if matches!(
                                e.kind(),
                                std::io::ErrorKind::Unsupported
                                    | std::io::ErrorKind::PermissionDenied
                            ) =>
                        {
                            match options.open(&path) {
                                Ok(mut file) => {
                                    file.write_all(&key)?;
                                    file.sync_all()
                                }
                                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
                                Err(e) => Err(e),
                            }
                        }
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

#[cfg(test)]
mod tests {
    use super::*;

    // 08 ENCRYPTION_KEYS: first start also works on filesystems without hard links.
    #[test]
    fn key_creation_without_hard_links() {
        for kind in [
            std::io::ErrorKind::Unsupported,
            std::io::ErrorKind::PermissionDenied,
        ] {
            let dir = tempfile::tempdir().unwrap();
            let encryptor = Encryptor::new_with_link(dir.path(), |_, _| Err(kind.into())).unwrap();
            let path = dir.path().join("lingarr.key");
            assert_eq!(fs::read(&path).unwrap().len(), 32);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                assert_eq!(
                    fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                    0o600
                );
            }
            let value = encryptor.encrypt("secret").unwrap();
            assert_eq!(
                Encryptor::new(dir.path())
                    .unwrap()
                    .decrypt("api_key", &value)
                    .as_deref(),
                Some("secret")
            );
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        }
    }
}
