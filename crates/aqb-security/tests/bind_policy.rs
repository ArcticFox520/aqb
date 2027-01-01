use std::net::{IpAddr, Ipv4Addr};

use aqb_security::{BindError, BindPolicy};

#[test]
fn default_policy_accepts_ipv4_loopback() {
    let address = BindPolicy::default()
        .validate("127.0.0.1")
        .expect("loopback should be allowed");

    assert_eq!(address, IpAddr::V4(Ipv4Addr::LOCALHOST));
}

#[test]
fn default_policy_accepts_ipv6_loopback() {
    let address = BindPolicy::default()
        .validate("::1")
        .expect("IPv6 loopback should be allowed");

    assert!(address.is_loopback());
}

#[test]
fn default_policy_rejects_private_lan_addresses() {
    let error = BindPolicy::default()
        .validate("192.168.1.20")
        .expect_err("LAN binding must stay disabled in Phase 1");

    assert!(matches!(error, BindError::LanDisabled(_)));
}

#[test]
fn policy_rejects_invalid_host_text() {
    let error = BindPolicy::default()
        .validate("not-an-ip")
        .expect_err("host text must be a valid IP address");

    assert!(matches!(error, BindError::InvalidHost(_)));
}
