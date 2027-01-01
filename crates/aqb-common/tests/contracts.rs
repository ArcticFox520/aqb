use aqb_common::{AppError, AppInfo, ErrorCode};

#[test]
fn app_info_uses_the_workspace_version() {
    let info = AppInfo::current();

    assert_eq!(info.name, "AQB Next");
    assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
}

#[test]
fn error_code_values_are_stable_api_contracts() {
    assert_eq!(ErrorCode::Success.as_i32(), 0);
    assert_eq!(ErrorCode::NotFound.as_i32(), 40401);
    assert_eq!(ErrorCode::MethodNotAllowed.as_i32(), 40501);
    assert_eq!(ErrorCode::Internal.as_i32(), 50001);
}

#[test]
fn app_error_displays_its_message() {
    let error = AppError::new(ErrorCode::NotFound, "resource not found");

    assert_eq!(error.code, ErrorCode::NotFound);
    assert_eq!(error.to_string(), "resource not found");
}
