use aqb_application::Application;
use aqb_common::HealthStatus;
use aqb_desktop_lib::commands::{health_for, info_for};

#[test]
fn desktop_command_payloads_come_from_the_shared_application() {
    let application = Application::new();

    assert_eq!(info_for(&application), application.info());
    let health = health_for(&application);
    assert_eq!(health, application.health());
    assert_eq!(health.status, HealthStatus::Ok);
}
