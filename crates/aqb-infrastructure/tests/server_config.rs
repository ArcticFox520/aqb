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
