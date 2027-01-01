use axum::Router;

use crate::ApiState;

mod generations;
mod providers;

pub(crate) fn router() -> Router<ApiState> {
    providers::router().merge(generations::router())
}

pub(crate) fn openapi() -> utoipa::openapi::OpenApi {
    let mut document = providers::openapi();
    document.merge(generations::openapi());
    document
}
