use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use aqb_security::{
    constant_time_eq, generate_token, is_loopback, is_origin_allowed, load_or_create_token,
    load_token, normalize_ip, normalize_origin, rotate_token, validate_allowed_origins,
    validate_token, BindPolicy, Cidr, CidrSet, OriginError, RateLimitOutcome, RateLimiter,
    TokenError,
};
use tempfile::tempdir;

#[test]
fn token_generation_validation_and_storage_are_fail_closed() {
    let token = generate_token().expect("token");
    assert_eq!(token.len(), 64);
    assert!(validate_token(&token));
    assert!(validate_token(
        &"aB3dE5gH7jK9mN1pQ3sT5vW7yZ9bC1eF".repeat(2)
    ));
    assert!(!validate_token("short"));
    assert!(!validate_token(&"a".repeat(64)));
    assert!(!validate_token(&format!("{token} trailing")));
    assert!(constant_time_eq(&token, &token));
    assert!(!constant_time_eq(&token, &format!("{token}x")));

    let temp = tempdir().expect("tempdir");
    let path = temp.path().join("secrets").join("lan.token");
    let created = load_or_create_token(&path).expect("create token");
    assert!(validate_token(&created));
    assert_eq!(load_token(&path).expect("load token"), created);
    assert_eq!(load_or_create_token(&path).expect("reuse token"), created);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let file_mode = std::fs::metadata(&path)
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777;
        let dir_mode = std::fs::metadata(path.parent().expect("parent"))
            .expect("dir metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(file_mode, 0o600);
        assert_eq!(dir_mode, 0o700);
    }
    let rotated = rotate_token(&path).expect("rotate");
    assert_ne!(rotated, created);
    assert_eq!(load_token(&path).expect("reload"), rotated);

    std::fs::write(&path, "too-short").expect("write invalid");
    assert_eq!(load_token(&path), Err(TokenError::Invalid));
}

#[test]
fn cidr_parsing_and_default_lan_allowlist_cover_ipv4_and_ipv6() {
    let private = Cidr::parse("192.168.1.0/24").expect("cidr");
    assert!(private.contains(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 42))));
    assert!(!private.contains(IpAddr::V4(Ipv4Addr::new(192, 168, 2, 42))));
    let ula = Cidr::parse("fc00::/7").expect("ula");
    assert!(ula.contains(IpAddr::V6("fd12::1".parse::<Ipv6Addr>().expect("v6"))));
    assert!(!ula.contains(IpAddr::V6("2001:db8::1".parse::<Ipv6Addr>().expect("v6"))));
    assert!(Cidr::parse("10.0.0.0/33").is_err());
    assert!(Cidr::parse("not-a-cidr").is_err());

    let defaults = CidrSet::default_lan();
    assert!(defaults.contains(IpAddr::V4(Ipv4Addr::LOCALHOST)));
    assert!(defaults.contains(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 5))));
    assert!(defaults.contains(IpAddr::V4(Ipv4Addr::new(172, 16, 5, 5))));
    assert!(defaults.contains(IpAddr::V4(Ipv4Addr::new(192, 168, 5, 5))));
    assert!(defaults.contains(IpAddr::V6("::1".parse().expect("v6"))));
    assert!(defaults.contains(IpAddr::V6("fd00::1".parse().expect("v6"))));
    assert!(!defaults.contains(IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8))));
    assert!(!defaults.contains(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 1))));
    assert!(is_loopback(IpAddr::V6(
        "::ffff:127.0.0.1".parse().expect("mapped")
    )));
    assert!(normalize_ip(IpAddr::V6("::ffff:127.0.0.1".parse().expect("mapped"))).is_loopback());
}

#[test]
fn origin_policy_allows_same_origin_and_explicit_allowlist_only() {
    assert_eq!(
        normalize_origin("HTTP://Example.COM:80/").as_deref(),
        Some("http://example.com")
    );
    assert!(normalize_origin("http://example.com/path").is_none());
    assert!(normalize_origin("http://example.com?q=1").is_none());
    assert!(normalize_origin("*").is_none());

    let allowed =
        validate_allowed_origins(&["http://localhost:5173/".to_owned()]).expect("allowed origins");
    assert_eq!(allowed, vec!["http://localhost:5173".to_owned()]);
    assert_eq!(
        validate_allowed_origins(&["*".to_owned()]),
        Err(OriginError::Wildcard)
    );
    assert!(validate_allowed_origins(&["not a url".to_owned()]).is_err());

    assert!(is_origin_allowed(
        "http://127.0.0.1:8787",
        Some("127.0.0.1:8787"),
        &allowed
    ));
    assert!(is_origin_allowed(
        "http://localhost:5173",
        Some("127.0.0.1:8787"),
        &allowed
    ));
    assert!(!is_origin_allowed(
        "http://evil.example",
        Some("127.0.0.1:8787"),
        &allowed
    ));
    assert!(!is_origin_allowed("http://evil.example", None, &allowed));
}

#[test]
fn rate_limiter_enforces_per_peer_windows() {
    let limiter = RateLimiter::new(2, Duration::from_millis(30));
    let peer = IpAddr::V4(Ipv4Addr::LOCALHOST);
    assert!(matches!(
        limiter.check(peer),
        RateLimitOutcome::Allowed { .. }
    ));
    assert!(matches!(
        limiter.check(peer),
        RateLimitOutcome::Allowed { .. }
    ));
    assert!(matches!(
        limiter.check(peer),
        RateLimitOutcome::Limited {
            retry_after_seconds: 1
        }
    ));
    assert!(matches!(
        limiter.check(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 2))),
        RateLimitOutcome::Allowed { .. }
    ));
    std::thread::sleep(Duration::from_millis(40));
    assert!(matches!(
        limiter.check(peer),
        RateLimitOutcome::Allowed { .. }
    ));
    let unlimited = RateLimiter::new(0, Duration::from_secs(60));
    for _ in 0..100 {
        assert!(matches!(
            unlimited.check(peer),
            RateLimitOutcome::Allowed { .. }
        ));
    }
}

#[test]
fn bind_policy_requires_explicit_lan_opt_in() {
    assert!(BindPolicy::default().validate("0.0.0.0").is_err());
    assert!(BindPolicy::loopback_only().validate("127.0.0.1").is_ok());
    assert!(BindPolicy::lan().validate("0.0.0.0").is_ok());
    assert!(BindPolicy::lan().validate("not-an-ip").is_err());
}
