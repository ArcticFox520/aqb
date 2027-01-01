use axum::Router;

use crate::ApiState;

mod generations;
mod providers;

pub(crate) fn router() -> Router<ApiState> {
    providers::router().merge(generations::router())
}
