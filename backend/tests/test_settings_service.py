import pytest

from app.core.errors import RequestValidationFailed
from app.services.settings_service import get_settings_map, update_settings


def test_defaults_and_update(session):
    settings_map = get_settings_map(session)
    assert settings_map["security.upload_max_file_mb"] == 100
    assert settings_map["stats.timezone"] == "Asia/Shanghai"

    updated = update_settings(
        session,
        {"security.upload_max_file_mb": 50, "review.include_exams": True},
    )
    assert updated["security.upload_max_file_mb"] == 50
    assert updated["review.include_exams"] is True
    assert get_settings_map(session)["security.upload_max_file_mb"] == 50


def test_rejects_unknown_key_and_bad_values(session):
    with pytest.raises(RequestValidationFailed):
        update_settings(session, {"not.a.key": 1})
    with pytest.raises(RequestValidationFailed):
        update_settings(session, {"security.allowed_cidrs": ["not-a-cidr"]})
    with pytest.raises(RequestValidationFailed):
        update_settings(session, {"stats.timezone": "Mars/Phobos"})
    with pytest.raises(RequestValidationFailed):
        update_settings(session, {"stats.subjective_correct_ratio": 2})
    with pytest.raises(RequestValidationFailed):
        update_settings(session, {"security.upload_max_file_mb": "100"})


def test_invalid_update_does_not_change_existing_value(session):
    before = get_settings_map(session)["security.upload_max_file_mb"]
    with pytest.raises(RequestValidationFailed):
        update_settings(session, {"security.upload_max_file_mb": 0})
    assert get_settings_map(session)["security.upload_max_file_mb"] == before


def test_updates_are_validated_as_a_batch(session):
    with pytest.raises(RequestValidationFailed):
        update_settings(
            session,
            {"security.upload_max_file_mb": 50, "app.theme_default": "neon"},
        )
    assert get_settings_map(session)["security.upload_max_file_mb"] == 100
