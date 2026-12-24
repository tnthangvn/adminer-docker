use ig_core::ErrorCode;

use crate::engine::config::ServerConfig;

pub fn run(config: &ServerConfig, code: &str) -> Result<String, ErrorCode> {
    match &config.launch_code {
        Some(launch_code) if launch_code.redeem(code) => Ok(config.token.clone()),
        _ => Err(ErrorCode::TokenRequired),
    }
}
