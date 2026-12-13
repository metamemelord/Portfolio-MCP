use std::sync::Arc;

use axum::{Router, middleware};
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
};

use super::mcp::PortfolioServer;
use crate::pkg::utils::logging::{Logger, log_request};

pub fn router(server: PortfolioServer, config: StreamableHttpServerConfig) -> Router {
    let config = config
        .with_legacy_session_mode(server.contact_enabled())
        .with_json_response(true)
        .enforce_origin_validation();
    let service = StreamableHttpService::new(
        move || Ok(server.clone()),
        LocalSessionManager::default().into(),
        config,
    );
    Router::new()
        .route_service("/", service)
        .route_layer(middleware::from_fn_with_state(
            Arc::new(Logger::from_env()),
            log_request,
        ))
}
