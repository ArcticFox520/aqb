//! IPv4/IPv6 CIDR parsing and allowlist membership checks.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use thiserror::Error;

pub const DEFAULT_LAN_CIDRS: &[&str] = &[
    "127.0.0.0/8",
    "::1/128",
    "10.0.0.0/8",
    "172.16.0.0/12",
    "192.168.0.0/16",
    "fc00::/7",
];

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum CidrError {
    #[error("invalid CIDR: {0}")]
    Invalid(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Network {
    V4 { network: Ipv4Addr, prefix: u8 },
    V6 { network: Ipv6Addr, prefix: u8 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cidr {
    network: Network,
}

pub fn normalize_ip(address: IpAddr) -> IpAddr {
    match address {
        IpAddr::V6(address) => address
            .to_ipv4_mapped()
            .map(IpAddr::V4)
            .unwrap_or(IpAddr::V6(address)),
        other => other,
    }
}

pub fn is_loopback(address: IpAddr) -> bool {
    normalize_ip(address).is_loopback()
}

impl Cidr {
    pub fn parse(raw: &str) -> Result<Self, CidrError> {
        let trimmed = raw.trim();
        let (address, prefix) = trimmed
            .split_once('/')
            .ok_or_else(|| CidrError::Invalid(raw.to_owned()))?;
        let address = address
            .parse::<IpAddr>()
            .map_err(|_| CidrError::Invalid(raw.to_owned()))?;
        let prefix = prefix
            .parse::<u8>()
            .map_err(|_| CidrError::Invalid(raw.to_owned()))?;
        match address {
            IpAddr::V4(address) => {
                if prefix > 32 {
                    return Err(CidrError::Invalid(raw.to_owned()));
                }
                let value = u32::from(address);
                let mask = if prefix == 0 {
                    0
                } else {
                    u32::MAX << (32 - prefix)
                };
                Ok(Self {
                    network: Network::V4 {
                        network: Ipv4Addr::from(value & mask),
                        prefix,
                    },
                })
            }
            IpAddr::V6(address) => {
                if prefix > 128 {
                    return Err(CidrError::Invalid(raw.to_owned()));
                }
                let value = u128::from(address);
                let mask = if prefix == 0 {
                    0
                } else {
                    u128::MAX << (128 - prefix)
                };
                Ok(Self {
                    network: Network::V6 {
                        network: Ipv6Addr::from(value & mask),
                        prefix,
                    },
                })
            }
        }
    }

    pub fn contains(&self, address: IpAddr) -> bool {
        let address = normalize_ip(address);
        match (&self.network, address) {
            (Network::V4 { network, prefix }, IpAddr::V4(address)) => {
                let mask = if *prefix == 0 {
                    0
                } else {
                    u32::MAX << (32 - *prefix)
                };
                u32::from(address) & mask == u32::from(*network)
            }
            (Network::V6 { network, prefix }, IpAddr::V6(address)) => {
                let mask = if *prefix == 0 {
                    0
                } else {
                    u128::MAX << (128 - *prefix)
                };
                u128::from(address) & mask == u128::from(*network)
            }
            (Network::V6 { network, prefix }, IpAddr::V4(address)) => {
                let mapped = address.to_ipv6_mapped();
                let mask = if *prefix == 0 {
                    0
                } else {
                    u128::MAX << (128 - *prefix)
                };
                u128::from(mapped) & mask == u128::from(*network)
            }
            (Network::V4 { .. }, IpAddr::V6(_)) => false,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CidrSet {
    cidrs: Vec<Cidr>,
}

impl CidrSet {
    pub fn parse(values: &[String]) -> Result<Self, CidrError> {
        let mut cidrs = Vec::with_capacity(values.len());
        for value in values {
            cidrs.push(Cidr::parse(value)?);
        }
        Ok(Self { cidrs })
    }

    pub fn default_lan() -> Self {
        Self {
            cidrs: DEFAULT_LAN_CIDRS
                .iter()
                .map(|value| Cidr::parse(value).expect("built-in CIDR is valid"))
                .collect(),
        }
    }

    pub fn contains(&self, address: IpAddr) -> bool {
        self.cidrs.iter().any(|cidr| cidr.contains(address))
    }

    pub fn is_empty(&self) -> bool {
        self.cidrs.is_empty()
    }

    pub fn len(&self) -> usize {
        self.cidrs.len()
    }
}
