use crate::containers::setting::routes::Health;

pub fn run() -> Health {
    Health {
        version: env!("CARGO_PKG_VERSION").to_owned(),
    }
}
