use utoipa::openapi::{Info, OpenApi, Paths};
use utoipa_axum::router::OpenApiRouter;

use super::router::api_routes;

pub fn openapi() -> OpenApi {
    let info = Info::new("Adminer Instrument", env!("CARGO_PKG_VERSION"));
    OpenApiRouter::<()>::with_openapi(OpenApi::new(info, Paths::new()))
        .nest("/api", api_routes())
        .into_openapi()
}
