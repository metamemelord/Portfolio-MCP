use std::{env, net::SocketAddr, sync::Arc, time::Instant};

use axiom_rs::Client as AxiomClient;
use axum::{
    extract::{ConnectInfo, Request, State},
    middleware::Next,
    response::Response,
};
use chrono::Utc;
use serde_json::{Value, json};

#[derive(Clone)]
pub struct Logger {
    axiom: Option<AxiomLogger>,
}

#[derive(Clone)]
struct AxiomLogger {
    client: AxiomClient,
    dataset: String,
}

impl Logger {
    pub fn from_env() -> Self {
        match axiom_from_env() {
            Ok(axiom) => Self { axiom },
            Err(error) => {
                eprintln!("Axiom logging disabled: {error}");
                Self { axiom: None }
            }
        }
    }

    pub fn log(&self, event: Value) {
        println!(
            "{}",
            serde_json::to_string(&event).unwrap_or_else(|_| event.to_string())
        );

        if let Some(axiom) = &self.axiom {
            let client = axiom.client.clone();
            let dataset = axiom.dataset.clone();
            tokio::spawn(async move {
                if let Err(error) = client.ingest(dataset, [event]).await {
                    eprintln!("Axiom ingest failed: {error}");
                }
            });
        }
    }

    pub fn log_http_request(
        &self,
        method: &str,
        uri: &str,
        status: u16,
        latency_ms: f64,
        remote_ip: Option<&str>,
    ) {
        self.log(http_request_event(
            method, uri, status, latency_ms, remote_ip,
        ));
    }
}

fn axiom_from_env() -> Result<Option<AxiomLogger>, axiom_rs::Error> {
    let token = clean_env_value(env::var("AXIOM_LOG_INGEST_TOKEN").unwrap_or_default());
    if token.trim().is_empty() {
        return Ok(None);
    }

    let dataset = clean_env_value(env::var("AXIOM_LOG_INGEST_LOGSPACE").unwrap_or_default());
    if dataset.trim().is_empty() {
        eprintln!("Axiom logging disabled: AXIOM_LOG_INGEST_LOGSPACE is missing");
        return Ok(None);
    }

    let mut builder = AxiomClient::builder().with_token(token);
    if let Ok(edge_url) = env::var("AXIOM_LOG_INGEST_URL") {
        let edge_url = clean_env_value(edge_url);
        if !edge_url.is_empty() {
            builder = builder.with_edge_url(edge_url);
        }
    }

    Ok(Some(AxiomLogger {
        client: builder.build()?,
        dataset: dataset.trim().to_owned(),
    }))
}

fn clean_env_value(value: String) -> String {
    let value = value.trim();
    if value.len() >= 2
        && ((value.starts_with('"') && value.ends_with('"'))
            || (value.starts_with('\'') && value.ends_with('\'')))
    {
        value[1..value.len() - 1].trim().to_owned()
    } else {
        value.to_owned()
    }
}

pub async fn log_request(
    State(logger): State<Arc<Logger>>,
    request: Request,
    next: Next,
) -> Response {
    let method = request.method().to_string();
    let uri = request.uri().to_string();
    let remote_ip = request
        .headers()
        .get("x-forwarded-for")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(',').next())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            request
                .extensions()
                .get::<ConnectInfo<SocketAddr>>()
                .map(|connect_info| connect_info.0.ip().to_string())
        });
    let started = Instant::now();
    let response = next.run(request).await;
    let latency_ms = started.elapsed().as_secs_f64() * 1000.0;
    logger.log_http_request(
        &method,
        &uri,
        response.status().as_u16(),
        latency_ms,
        remote_ip.as_deref(),
    );

    response
}

fn http_request_event(
    method: &str,
    uri: &str,
    status: u16,
    latency_ms: f64,
    remote_ip: Option<&str>,
) -> Value {
    let body = format!(
        "[AXUM] {method} {uri} | {status} | {latency_ms:.3}ms | {}",
        remote_ip.unwrap_or("unknown")
    );
    json!({
        "attributes": {
            "source": "axum",
            "method": method,
            "uri": uri,
            "status": status,
            "latency_ms": latency_ms,
            "remote_ip": remote_ip
        },
        "body": body,
        "observed_time": Utc::now().to_rfc3339(),
        "scope": {
            "name": env!("CARGO_PKG_NAME")
        },
        "service": {
            "name": env!("CARGO_PKG_NAME")
        }
    })
}

#[cfg(test)]
mod tests {
    use super::http_request_event;

    #[test]
    fn formats_axiom_http_event() {
        let event = http_request_event("GET", "/", 200, 12.345, Some("203.0.113.10"));
        assert_eq!(event["attributes"]["source"], "axum");
        assert_eq!(event["scope"]["name"], "portfolio-mcp");
        assert_eq!(event["service"]["name"], "portfolio-mcp");
        assert_eq!(event["attributes"]["method"], "GET");
        assert_eq!(event["attributes"]["status"], 200);
    }
}
