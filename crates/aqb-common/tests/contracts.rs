use aqb_common::{AppError, AppInfo, CommandError, ErrorCode};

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

#[test]
fn command_error_converts_app_errors_and_serializes_stable_codes() {
    let error = CommandError::from(AppError::new(ErrorCode::Conflict, "记录已被更新"));

    assert_eq!(error.code, 40901);
    assert_eq!(error.message, "记录已被更新");
    let serialized = serde_json::to_value(&error).expect("serialize command error");
    assert_eq!(serialized["code"], 40901);
    assert_eq!(serialized["message"], "记录已被更新");
}
