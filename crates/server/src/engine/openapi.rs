use utoipa::openapi::{Info, OpenApi, Paths};
use utoipa_axum::router::OpenApiRouter;

use super::router::{api_routes, open_routes, password_routes};

pub fn openapi() -> OpenApi {
    let info = Info::new("Adminer Instrument", env!("CARGO_PKG_VERSION"));
    let open = OpenApiRouter::new().nest("/api", open_routes().merge(password_routes()));
    OpenApiRouter::with_openapi(OpenApi::new(info, Paths::new()))
        .nest("/api", api_routes())
        .into_openapi()
        .merge_from(open.into_openapi())
}
