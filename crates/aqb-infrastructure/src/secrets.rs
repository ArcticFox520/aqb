//! Master-key backed secret encryption for provider tokens and similar data.
//!
//! The key never leaves `secrets/master.key`; tokens use a versioned
//! `v1:<base64(nonce || ciphertext)>` format with ChaCha20-Poly1305
//! authenticated encryption.

use std::fs;
use std::io::{self, Write};
use std::path::Path;

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use chacha20poly1305::aead::{Aead, AeadCore, KeyInit, OsRng};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use thiserror::Error;

use crate::paths::DataPaths;

const TOKEN_VERSION: &str = "v1:";
const KEY_LENGTH: usize = 32;
const NONCE_LENGTH: usize = 12;

#[derive(Debug, Error)]
pub enum SecretError {
    #[error("secret store I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("master key is malformed")]
    InvalidKey,
    #[error("token is missing the v1 prefix")]
    UnsupportedVersion,
    #[error("token is not valid base64")]
    InvalidEncoding,
    #[error("token is truncated")]
    TruncatedToken,
    #[error("value could not be encrypted")]
    Encrypt,
    #[error("token could not be decrypted")]
    Decrypt,
    #[error("decrypted value is not valid UTF-8")]
    InvalidUtf8,
}

/// Holds the master cipher. The key is not exposed or logged.
pub struct SecretStore {
    cipher: ChaCha20Poly1305,
}

impl std::fmt::Debug for SecretStore {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("SecretStore { cipher: <redacted> }")
    }
}

impl SecretStore {
    /// Load `secrets/master.key`, generating it on first use with mode 0600.
    pub fn open(paths: &DataPaths) -> Result<Self, SecretError> {
        paths.ensure()?;
        harden_permissions(paths)?;
        let key_path = paths.master_key_path();
        let key_bytes = match load_key(&key_path)? {
            Some(key) => key,
            None => generate_key(&key_path)?,
        };
        let key = Key::from_slice(&key_bytes);
        Ok(Self {
            cipher: ChaCha20Poly1305::new(key),
        })
    }

    /// Encrypt plaintext to a versioned token. A fresh nonce is used each
    /// call, so equal plaintexts produce different tokens.
    pub fn encrypt(&self, plaintext: &str) -> Result<String, SecretError> {
        let nonce = ChaCha20Poly1305::generate_nonce(&mut OsRng);
        let ciphertext = self
            .cipher
            .encrypt(&nonce, plaintext.as_bytes())
            .map_err(|_| SecretError::Encrypt)?;
        let mut payload = Vec::with_capacity(NONCE_LENGTH + ciphertext.len());
        payload.extend_from_slice(&nonce);
        payload.extend_from_slice(&ciphertext);
        Ok(format!("{TOKEN_VERSION}{}", STANDARD.encode(payload)))
    }

    /// Decrypt a versioned token, rejecting tampering and wrong keys.
    pub fn decrypt(&self, token: &str) -> Result<String, SecretError> {
        let encoded = token
            .strip_prefix(TOKEN_VERSION)
            .ok_or(SecretError::UnsupportedVersion)?;
        let payload = STANDARD
            .decode(encoded)
            .map_err(|_| SecretError::InvalidEncoding)?;
        if payload.len() < NONCE_LENGTH {
            return Err(SecretError::TruncatedToken);
        }
        let (nonce_bytes, ciphertext) = payload.split_at(NONCE_LENGTH);
        let nonce = Nonce::from_slice(nonce_bytes);
        let plaintext = self
            .cipher
            .decrypt(nonce, ciphertext)
            .map_err(|_| SecretError::Decrypt)?;
        String::from_utf8(plaintext).map_err(|_| SecretError::InvalidUtf8)
    }
}

fn load_key(path: &Path) -> Result<Option<Vec<u8>>, SecretError> {
    match std::fs::read_to_string(path) {
        Ok(contents) => {
            let decoded = STANDARD
                .decode(contents.trim())
                .map_err(|_| SecretError::InvalidKey)?;
            if decoded.len() != KEY_LENGTH {
                return Err(SecretError::InvalidKey);
            }
            Ok(Some(decoded))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(SecretError::Io(error)),
    }
}

/// Publish a fully written and synced temporary file without replacing an
/// existing key. Readers therefore never observe a partially written key.
fn generate_key(path: &Path) -> Result<Vec<u8>, SecretError> {
    let key = ChaCha20Poly1305::generate_key(&mut OsRng);
    let encoded = STANDARD.encode(key.as_slice());
    let directory = path.parent().ok_or(SecretError::InvalidKey)?;
    let mut temporary = tempfile::Builder::new()
        .prefix(".master-key-")
        .tempfile_in(directory)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        temporary
            .as_file()
            .set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    {
        let file = temporary.as_file_mut();
        file.write_all(encoded.as_bytes())?;
        file.write_all(b"\n")?;
        file.sync_all()?;
    }
    match temporary.persist_noclobber(path) {
        Ok(_persisted) => {
            sync_directory(directory)?;
            Ok(key.as_slice().to_vec())
        }
        Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => {
            load_key(path)?.ok_or(SecretError::InvalidKey)
        }
        Err(error) => Err(SecretError::Io(error.error)),
    }
}

fn harden_permissions(paths: &DataPaths) -> Result<(), SecretError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(paths.secrets_dir(), fs::Permissions::from_mode(0o700))?;
        let key_path = paths.master_key_path();
        if key_path.exists() {
            fs::set_permissions(&key_path, fs::Permissions::from_mode(0o600))?;
        }
    }
    #[cfg(not(unix))]
    {
        let _ = paths;
    }
    Ok(())
}

fn sync_directory(directory: &Path) -> Result<(), SecretError> {
    #[cfg(unix)]
    {
        fs::File::open(directory)?.sync_all()?;
    }
    #[cfg(not(unix))]
    {
        let _ = directory;
    }
    Ok(())
}
