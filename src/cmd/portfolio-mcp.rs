use std::{env, error::Error, io, net::SocketAddr};

use portfolio_mcp::pkg::io::{
    external::portfolio_api::{PortfolioApi, portfolio_api_url},
    http,
    mcp::PortfolioServer,
};
use rmcp::{
    ServiceExt,
    transport::{stdio, streamable_http_server::StreamableHttpServerConfig},
};
use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args().skip(1);
    let stdio_mode = match (args.next().as_deref(), args.next()) {
        (None, None) => false,
        (Some("--stdio"), None) => true,
        (Some("--help" | "-h"), None) => {
            println!("Usage: portfolio-mcp [--stdio]");
            return Ok(());
        }
        _ => return Err(io::Error::other("Usage: portfolio-mcp [--stdio]").into()),
    };

    let server = PortfolioServer::new(PortfolioApi::new(&portfolio_api_url())?);
    let server = if matches!(
        env::var("MCP_ENABLE_CONTACT").as_deref(),
        Ok("true") | Err(env::VarError::NotPresent)
    ) {
        server.with_contact_enabled()
    } else {
        server
    };
    if stdio_mode {
        server.serve(stdio()).await?.waiting().await?;
        return Ok(());
    }

    let port = env::var("MCP_SERVER_PORT")
        .map_err(|_| io::Error::other("Set MCP_SERVER_PORT to run the HTTP server."))?;
    let addr: SocketAddr = format!("0.0.0.0:{port}").parse()?;
    let listener = TcpListener::bind(addr).await?;
    let mut config = StreamableHttpServerConfig::default();
    if let Ok(hosts) = env::var("MCP_ALLOWED_HOSTS") {
        let hosts: Vec<_> = hosts
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if !hosts.is_empty() {
            config = config.with_allowed_hosts(hosts);
        }
    }
    if let Ok(origins) = env::var("MCP_ALLOWED_ORIGINS") {
        config = config
            .with_allowed_origins(origins.split(',').map(str::trim).filter(|s| !s.is_empty()));
    }

    eprintln!("MCP listening at http://{}", listener.local_addr()?);
    axum::serve(
        listener,
        http::router(server, config).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async {
        let _ = tokio::signal::ctrl_c().await;
    })
    .await?;
    Ok(())
}
