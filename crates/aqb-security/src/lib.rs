//! Network access policy. Phase 1 allows loopback only until LAN pairing exists.

use std::fmt;
use std::net::IpAddr;

use thiserror::Error;

/// Errors produced while validating a server bind address.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum BindError {
    #[error("host must be a valid IP address: {0}")]
    InvalidHost(String),
    #[error("non-loopback binding is disabled until LAN access control exists: {0}")]
    LanDisabled(IpAddr),
}

/// Access policy for the phase in which LAN pairing/token support is not built yet.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BindPolicy {
    allow_lan: bool,
}

impl BindPolicy {
    /// Default Phase 1 policy: only loopback addresses are accepted.
    pub fn loopback_only() -> Self {
        Self { allow_lan: false }
    }

    /// Validate the configured bind host.
    ///
    /// LAN binding is intentionally unusable in Phase 1. Phase 6 will add an
    /// explicit paired/LAN policy; until then a non-loopback address is rejected.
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
