use aqb_application::Application;
use aqb_common::HealthStatus;

#[test]
fn application_exposes_info_and_healthy_version() {
    let application = Application::new();
    let info = application.info();
    let health = application.health();

    assert_eq!(info.name, "AQB Next");
    assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
    assert_eq!(health.status, HealthStatus::Ok);
    assert_eq!(health.version, info.version);
}
