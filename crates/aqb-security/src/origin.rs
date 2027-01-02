//! Same-origin validation and explicit CORS allowlist parsing.

use thiserror::Error;
use url::Url;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum OriginError {
    #[error("invalid allowed origin: {0}")]
    Invalid(String),
    #[error("wildcard origins are not allowed")]
    Wildcard,
}

/// Normalize a single origin to `scheme://host[:port]`, rejecting paths, userinfo,
/// query strings and fragments.
pub fn normalize_origin(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('*') {
        return None;
    }
    let url = Url::parse(trimmed).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    if !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    if url.query().is_some() || url.fragment().is_some() {
        return None;
    }
    if url.path() != "/" && !url.path().is_empty() {
        return None;
    }
    Some(url.origin().ascii_serialization())
}

pub fn validate_allowed_origins(values: &[String]) -> Result<Vec<String>, OriginError> {
    let mut origins = Vec::new();
    for value in values {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.contains('*') {
            return Err(OriginError::Wildcard);
        }
        let normalized =
            normalize_origin(trimmed).ok_or_else(|| OriginError::Invalid(trimmed.to_owned()))?;
        if !origins.contains(&normalized) {
            origins.push(normalized);
        }
    }
    Ok(origins)
}

fn host_url(host: &str) -> Option<Url> {
    let candidate = host.trim();
    if candidate.is_empty()
        || candidate.contains('/')
        || candidate.contains('@')
        || candidate.contains('\\')
        || candidate.contains('?')
        || candidate.contains('#')
    {
        return None;
    }
    let url = Url::parse(&format!("http://{candidate}")).ok()?;
    if url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    Some(url)
}

fn host_origin(host: &str) -> Option<String> {
    Some(host_url(host)?.origin().ascii_serialization())
}

/// Return true when a Host header names a loopback host (`localhost`, a
/// loopback IPv4 address or `::1`), optionally with a port.
pub fn host_is_loopback(host: &str) -> bool {
    let Some(url) = host_url(host) else {
        return false;
    };
    match url.host() {
        Some(url::Host::Domain(domain)) => domain.eq_ignore_ascii_case("localhost"),
        Some(url::Host::Ipv4(address)) => address.is_loopback(),
        Some(url::Host::Ipv6(address)) => address.is_loopback(),
        _ => false,
    }
}

/// Return true when a Host header matches the host (and port) of one of the
/// explicitly configured allowed origins.
pub fn host_matches_allowed_origin(host: &str, allowed_origins: &[String]) -> bool {
    let Some(origin) = host_origin(host) else {
        return false;
    };
    allowed_origins
        .iter()
        .any(|allowed| normalize_origin(allowed).as_deref() == Some(origin.as_str()))
}

/// Return true when the `Origin` is same-origin with `host` or exactly matches
/// one of the explicitly configured origins.
pub fn is_origin_allowed(origin: &str, host: Option<&str>, allowed_origins: &[String]) -> bool {
    let Some(normalized) = normalize_origin(origin) else {
        return false;
    };
    if allowed_origins
        .iter()
        .any(|allowed| normalize_origin(allowed).as_deref() == Some(normalized.as_str()))
    {
        return true;
    }
    host.and_then(host_origin).as_deref() == Some(normalized.as_str())
}
