use aqb_application::content::ContentError;
use aqb_application::repositories::RepositoryError;
use aqb_common::{AppError, ErrorCode};
use aqb_domain::content::ValidationError;

#[test]
fn content_errors_map_to_stable_error_codes() {
    let cases = [
        (
            ContentError::Validation("校验失败".to_owned()),
            ErrorCode::Validation,
        ),
        (
            ContentError::NotFound("不存在".to_owned()),
            ErrorCode::NotFound,
        ),
        (
            ContentError::Conflict("冲突".to_owned()),
            ErrorCode::Conflict,
        ),
        (ContentError::Unavailable, ErrorCode::Unavailable),
        (
            ContentError::Repository(RepositoryError::Backend("db".to_owned())),
            ErrorCode::Internal,
        ),
        (
            ContentError::Internal("boom".to_owned()),
            ErrorCode::Internal,
        ),
    ];

    for (content_error, expected_code) in cases {
        let app_error: AppError = content_error.into();
        assert_eq!(app_error.code, expected_code);
        assert!(!app_error.message.is_empty());
    }
}

#[test]
fn repository_errors_map_into_content_errors() {
    assert!(matches!(
        ContentError::from(RepositoryError::NotFound("missing".to_owned())),
        ContentError::NotFound(message) if message == "missing"
    ));
    assert!(matches!(
        ContentError::from(RepositoryError::Conflict("stale".to_owned())),
        ContentError::Conflict(message) if message == "stale"
    ));
    assert!(matches!(
        ContentError::from(RepositoryError::InvalidData("bad".to_owned())),
        ContentError::Validation(message) if message == "bad"
    ));
    assert!(matches!(
        ContentError::from(RepositoryError::Backend("offline".to_owned())),
        ContentError::Internal(message) if message == "offline"
    ));
}

#[test]
fn domain_validation_errors_become_content_validation_errors() {
    let content_error = ContentError::from(ValidationError::new("名称不能为空"));
    assert!(matches!(
        content_error,
        ContentError::Validation(message) if message == "名称不能为空"
    ));
}
