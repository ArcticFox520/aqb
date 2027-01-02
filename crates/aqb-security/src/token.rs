//! Per-instance LAN bearer token generation, validation and secure file storage.

use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;

use thiserror::Error;

pub const MIN_TOKEN_LENGTH: usize = 32;
const TOKEN_FILE_NAME: &str = "lan.token";

#[derive(Debug, Error, PartialEq, Eq)]
pub enum TokenError {
    #[error("LAN token is missing or does not meet the minimum length and entropy requirements")]
    Invalid,
    #[error("LAN token file could not be read or written")]
    Io,
}

/// Generate a 256-bit random token encoded as lowercase hex.
pub fn generate_token() -> Result<String, TokenError> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| TokenError::Io)?;
    Ok(hex::encode(bytes))
}

/// Validate token length, absence of whitespace, and minimal character variety.
pub fn validate_token(token: &str) -> bool {
    let trimmed = token.trim();
    if trimmed.len() < MIN_TOKEN_LENGTH || trimmed.chars().any(char::is_whitespace) {
        return false;
    }
    let mut distinct = std::collections::HashSet::new();
    for character in trimmed.chars() {
        distinct.insert(character);
    }
    distinct.len() >= 8
}

/// Constant-time string comparison for bearer token validation.
pub fn constant_time_eq(left: &str, right: &str) -> bool {
    let left = left.as_bytes();
    let right = right.as_bytes();
    let mut difference = left.len() ^ right.len();
    let max = left.len().max(right.len());
    for index in 0..max {
        let a = left.get(index).copied().unwrap_or(0);
        let b = right.get(index).copied().unwrap_or(0);
        difference |= usize::from(a ^ b);
    }
    difference == 0
}

pub fn load_token(path: &Path) -> Result<String, TokenError> {
    let mut file = OpenOptions::new()
        .read(true)
        .open(path)
        .map_err(|_| TokenError::Io)?;
    let mut content = String::new();
    file.read_to_string(&mut content)
        .map_err(|_| TokenError::Io)?;
    let token = content.trim().to_owned();
    if !validate_token(&token) {
        return Err(TokenError::Invalid);
    }
    Ok(token)
}

/// Read the existing token or create a new 256-bit token with 0600 permissions.
pub fn load_or_create_token(path: &Path) -> Result<String, TokenError> {
    if path.exists() {
        return load_token(path);
    }
    let token = generate_token()?;
    write_token(path, &token)?;
    Ok(token)
}

pub fn write_token(path: &Path, token: &str) -> Result<(), TokenError> {
    if !validate_token(token) {
        return Err(TokenError::Invalid);
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|_| TokenError::Io)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
        }
    }
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path).map_err(|_| TokenError::Io)?;
    file.write_all(token.as_bytes())
        .and_then(|_| file.write_all(b"\n"))
        .and_then(|_| file.sync_all())
        .map_err(|_| TokenError::Io)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).map_err(|_| TokenError::Io)?;
    }
    Ok(())
}

/// Generate and persist a replacement token.
pub fn rotate_token(path: &Path) -> Result<String, TokenError> {
    let token = generate_token()?;
    write_token(path, &token)?;
    Ok(token)
}

/// Preferred token file name under the instance secrets directory.
pub fn token_filename() -> &'static str {
    TOKEN_FILE_NAME
}
