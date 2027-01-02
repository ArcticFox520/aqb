use std::path::PathBuf;

use aqb_infrastructure::{ConfigError, ServerConfig};

#[test]
fn defaults_bind_loopback_on_the_new_instance_port() {
    let config = ServerConfig::from_source(|_| None).expect("defaults should be valid");

    assert_eq!(config.host, "127.0.0.1");
    assert_eq!(config.port, 8787);
    assert_eq!(
        config.data_dir.file_name().and_then(|name| name.to_str()),
        Some("aqb-next")
    );
}

#[test]
fn reads_only_the_new_configuration_namespace() {
    let config = ServerConfig::from_source(|key| match key {
        "AQB_NEXT_HOST" => Some("127.0.0.1".to_owned()),
        "AQB_NEXT_PORT" => Some("9001".to_owned()),
        "AQB_NEXT_DATA_DIR" => Some("/tmp/aqb-next-test".to_owned()),
        "AQB_HOST" | "AQB_PORT" | "AQB_DATA_DIR" => {
            panic!("legacy AQB_* configuration must not be read")
        }
        _ => None,
    })
    .expect("explicit loopback configuration should be valid");

    assert_eq!(config.port, 9001);
    assert_eq!(config.data_dir, PathBuf::from("/tmp/aqb-next-test"));
}

#[test]
fn rejects_non_loopback_hosts_until_lan_access_control_exists() {
    let error =
        ServerConfig::from_source(|key| (key == "AQB_NEXT_HOST").then(|| "0.0.0.0".to_owned()))
            .expect_err("LAN binding must be rejected");

    assert!(matches!(error, ConfigError::InvalidHost(_)));
}

#[test]
fn rejects_invalid_ports() {
    let error =
        ServerConfig::from_source(|key| (key == "AQB_NEXT_PORT").then(|| "not-a-port".to_owned()))
            .expect_err("invalid ports must fail");

    assert!(matches!(error, ConfigError::InvalidPort(_)));
}

#[test]
fn parses_explicit_lan_configuration_and_redacts_the_token() {
    let token = aqb_security::generate_token().expect("token");
    let config = ServerConfig::from_source(|key| match key {
        "AQB_NEXT_HOST" => Some("0.0.0.0".to_owned()),
        "AQB_NEXT_LAN_ENABLED" => Some("true".to_owned()),
        "AQB_NEXT_LAN_TOKEN" => Some(token.clone()),
        "AQB_NEXT_ALLOWED_ORIGINS" => Some("http://localhost:5173,".to_owned()),
        "AQB_NEXT_LAN_CIDRS" => Some("192.168.0.0/16,fd00::/8".to_owned()),
        "AQB_NEXT_RATE_LIMIT_PER_MINUTE" => Some("60".to_owned()),
        _ => None,
    })
    .expect("explicit LAN config");

    assert!(config.lan_enabled);
    assert_eq!(config.lan_token.as_deref(), Some(token.as_str()));
    assert_eq!(
        config.allowed_origins,
        vec!["http://localhost:5173".to_owned()]
    );
    assert_eq!(
        config.lan_cidrs,
        vec!["192.168.0.0/16".to_owned(), "fd00::/8".to_owned()]
    );
    assert_eq!(config.rate_limit_per_minute, 60);
    assert!(config.socket_addr().is_ok());
    let debug = format!("{config:?}");
    assert!(!debug.contains(&token));
    assert!(debug.contains("<redacted>"));
}

#[test]
fn rejects_unsafe_or_invalid_lan_configuration() {
    assert!(ServerConfig::from_source(|key| match key {
        "AQB_NEXT_HOST" => Some("0.0.0.0".to_owned()),
        "AQB_NEXT_LAN_ENABLED" => Some("yes".to_owned()),
        _ => None,
    })
    .is_ok());
    assert!(matches!(
        ServerConfig::from_source(|key| match key {
            "AQB_NEXT_LAN_ENABLED" => Some("maybe".to_owned()),
            _ => None,
        }),
        Err(ConfigError::InvalidBoolean(_, _))
    ));
    assert!(matches!(
        ServerConfig::from_source(|key| match key {
            "AQB_NEXT_LAN_TOKEN" => Some("too-short".to_owned()),
            _ => None,
        }),
        Err(ConfigError::InvalidLanToken)
    ));
    assert!(matches!(
        ServerConfig::from_source(|key| match key {
            "AQB_NEXT_ALLOWED_ORIGINS" => Some("*".to_owned()),
            _ => None,
        }),
        Err(ConfigError::InvalidOrigin(_))
    ));
    assert!(matches!(
        ServerConfig::from_source(|key| match key {
            "AQB_NEXT_LAN_CIDRS" => Some("10.0.0.0/99".to_owned()),
            _ => None,
        }),
        Err(ConfigError::InvalidCidr(_))
    ));
    assert!(matches!(
        ServerConfig::from_source(|key| match key {
            "AQB_NEXT_RATE_LIMIT_PER_MINUTE" => Some("not-a-number".to_owned()),
            _ => None,
        }),
        Err(ConfigError::InvalidRateLimit(_))
    ));
    assert!(matches!(
        ServerConfig::from_source(|key| match key {
            "AQB_NEXT_WEB_DIR" => Some("/definitely/not/a/existing/web-dir".to_owned()),
            _ => None,
        }),
        Err(ConfigError::InvalidWebDir(_))
    ));
}

#[test]
fn accepts_existing_web_directory_and_default_lan_cidrs() {
    let temp = tempfile::tempdir().expect("tempdir");
    let web = temp.path().join("web");
    std::fs::create_dir_all(&web).expect("web dir");
    let config = ServerConfig::from_source(|key| match key {
        "AQB_NEXT_WEB_DIR" => Some(web.to_string_lossy().to_string()),
        _ => None,
    })
    .expect("web config");
    assert_eq!(config.web_dir.as_deref(), Some(web.as_path()));
    assert!(!config.lan_enabled);
    assert!(config.lan_cidrs.contains(&"192.168.0.0/16".to_owned()));
    assert!(config.allowed_origins.is_empty());
    assert_eq!(config.rate_limit_per_minute, 300);
}
