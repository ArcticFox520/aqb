//! Network access policy, LAN token helpers, origin checks and rate limiting.

pub mod cidr;
pub mod origin;
pub mod rate_limit;
pub mod token;

pub use cidr::{is_loopback, normalize_ip, Cidr, CidrError, CidrSet, DEFAULT_LAN_CIDRS};
pub use origin::{
    host_is_loopback, host_matches_allowed_origin, is_origin_allowed, normalize_origin,
    validate_allowed_origins, OriginError,
};
pub use rate_limit::{RateLimitOutcome, RateLimiter};
pub use token::{
    constant_time_eq, generate_token, load_or_create_token, load_token, rotate_token,
    token_filename, validate_token, write_token, TokenError, MIN_TOKEN_LENGTH,
};

use std::fmt;
use std::net::IpAddr;

use thiserror::Error;

/// Errors produced while validating a server bind address.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum BindError {
    #[error("host must be a valid IP address: {0}")]
    InvalidHost(String),
    #[error("non-loopback binding requires explicit LAN enablement: {0}")]
    LanDisabled(IpAddr),
}

/// Access policy for the loopback-only default or explicit LAN binding.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BindPolicy {
    allow_lan: bool,
}

impl BindPolicy {
    /// Default policy: only loopback addresses are accepted.
    pub fn loopback_only() -> Self {
        Self { allow_lan: false }
    }

    /// Explicit opt-in policy for validated LAN binds.
    pub fn lan() -> Self {
        Self { allow_lan: true }
    }

    pub fn with_lan(allow_lan: bool) -> Self {
        Self { allow_lan }
    }

    pub fn allows_lan(&self) -> bool {
        self.allow_lan
    }

    /// Validate the configured bind host against the selected policy.
    pub fn validate(&self, host: &str) -> Result<IpAddr, BindError> {
        let address = host
            .parse::<IpAddr>()
            .map_err(|_| BindError::InvalidHost(host.to_owned()))?;
        if address.is_loopback() || self.allow_lan {
            Ok(address)
        } else {
            Err(BindError::LanDisabled(address))
        }
    }
}

impl fmt::Display for BindPolicy {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.allow_lan {
            formatter.write_str("loopback-or-LAN")
        } else {
            formatter.write_str("loopback-only")
        }
    }
}
