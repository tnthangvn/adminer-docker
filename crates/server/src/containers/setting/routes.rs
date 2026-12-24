use axum::Json;
use serde::Serialize;
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};

use super::actions::get_health;
use crate::{containers::connection::registry::Registry, engine::error::ErrorBody};

#[derive(Serialize, ToSchema)]
pub struct Health {
    pub version: String,
}

pub fn router() -> OpenApiRouter<Registry> {
    OpenApiRouter::new().routes(routes!(health))
}

#[utoipa::path(
    get,
    path = "/health",
    operation_id = "getHealth",
    tag = "Setting",
    responses(
        (status = 200, description = "App is running", body = Health),
        (status = 401, description = "Access token missing or wrong", body = ErrorBody),
        (status = 403, description = "Host or origin not allowed", body = ErrorBody),
    )
)]
async fn health() -> Json<Health> {
    Json(get_health::run())
}
