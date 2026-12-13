use std::{
    env,
    error::Error,
    net::SocketAddr,
    sync::Arc,
    time::{Duration, Instant},
};

use axiom_rs::{
    Client as AxiomClient,
    datasets::{ContentEncoding, ContentType},
};
use axum::{
    extract::{ConnectInfo, Request, State},
    middleware::Next,
    response::Response,
};
use chrono::Utc;
use reqwest::{Client, Url, header::CONTENT_TYPE};
use serde_json::{Value, json};

#[derive(Clone)]
pub struct Logger {
    axiom: Option<Arc<AxiomLogger>>,
}

struct AxiomLogger {
    client: AxiomIngest,
    dataset: String,
}

enum AxiomIngest {
    Events(AxiomClient),
    Otlp {
        client: Client,
        endpoint: Url,
        token: String,
    },
}

impl AxiomLogger {
    fn new(token: String, dataset: String, endpoint: Option<Url>) -> Result<Self, Box<dyn Error>> {
        let client = match endpoint {
            Some(endpoint) if is_otlp_logs_path(endpoint.path()) => AxiomIngest::Otlp {
                client: Client::builder()
                    .timeout(Duration::from_secs(10))
                    .redirect(reqwest::redirect::Policy::none())
                    .build()?,
                endpoint,
                token,
            },
            endpoint => {
                let mut builder = AxiomClient::builder().with_token(token);
                if let Some(endpoint) = endpoint {
                    builder = builder.with_edge_url(endpoint.to_string());
                }
                AxiomIngest::Events(builder.build()?)
            }
        };
        Ok(Self { client, dataset })
    }

    async fn ingest(&self, event: Value) -> Result<(), Box<dyn Error + Send + Sync>> {
        match &self.client {
            AxiomIngest::Events(client) => {
                let payload = serde_json::to_vec(&[event])?;
                let status = client
                    .ingest_bytes(
                        &self.dataset,
                        payload,
                        ContentType::Json,
                        ContentEncoding::Identity,
                    )
                    .await?;
                if status.failed > 0 {
                    return Err(format!("Axiom rejected {} log event(s)", status.failed).into());
                }
            }
            AxiomIngest::Otlp {
                client,
                endpoint,
                token,
            } => {
                let mut request = client
                    .post(endpoint.clone())
                    .bearer_auth(token)
                    .header(CONTENT_TYPE, "application/json")
                    .body(otlp_log_payload(&event).to_string());
                if endpoint.path().trim_end_matches('/') == "/v1/logs" {
                    request = request.header("X-Axiom-Dataset", &self.dataset);
                }
                let response = request.send().await?;
                if !response.status().is_success() {
                    return Err(
                        format!("Axiom OTLP endpoint returned HTTP {}", response.status()).into(),
                    );
                }
            }
        }
        Ok(())
    }
}

impl Logger {
    pub fn from_env() -> Self {
        match axiom_from_env() {
            Ok(axiom) => Self {
                axiom: axiom.map(Arc::new),
            },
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
            let axiom = Arc::clone(axiom);
            tokio::spawn(async move {
                if let Err(error) = axiom.ingest(event).await {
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

fn axiom_from_env() -> Result<Option<AxiomLogger>, Box<dyn Error>> {
    let token = clean_env_value(env::var("AXIOM_LOG_INGEST_TOKEN").unwrap_or_default());
    if token.trim().is_empty() {
        return Ok(None);
    }

    let dataset = clean_env_value(env::var("AXIOM_LOG_INGEST_LOGSPACE").unwrap_or_default());
    if dataset.trim().is_empty() {
        eprintln!("Axiom logging disabled: AXIOM_LOG_INGEST_LOGSPACE is missing");
        return Ok(None);
    }

    let endpoint = clean_env_value(env::var("AXIOM_LOG_INGEST_URL").unwrap_or_default());
    let endpoint = (!endpoint.is_empty())
        .then(|| Url::parse(&endpoint))
        .transpose()?;
    Ok(Some(AxiomLogger::new(token, dataset, endpoint)?))
}

fn is_otlp_logs_path(path: &str) -> bool {
    let path = path.trim_end_matches('/');
    path == "/v1/logs"
        || path
            .strip_prefix("/v1/ingest/")
            .and_then(|path| path.strip_suffix("/logs"))
            .is_some_and(|dataset| !dataset.is_empty() && !dataset.contains('/'))
}

fn otlp_log_payload(event: &Value) -> Value {
    let attributes: Vec<Value> = event["attributes"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(key, value)| {
            let value = match value {
                Value::String(text) => json!({"stringValue": text}),
                Value::Number(number) if number.is_i64() => json!({"intValue": number.to_string()}),
                Value::Number(number) => json!({"doubleValue": number}),
                _ => return None,
            };
            Some(json!({"key": key, "value": value}))
        })
        .collect();
    let observed_time = event["observed_time"]
        .as_str()
        .and_then(|time| chrono::DateTime::parse_from_rfc3339(time).ok())
        .and_then(|time| time.timestamp_nanos_opt())
        .unwrap_or_default();
    json!({
        "resourceLogs": [{
            "resource": {"attributes": [{
                "key": "service.name",
                "value": {"stringValue": event["service"]["name"]}
            }]},
            "scopeLogs": [{
                "scope": event["scope"],
                "logRecords": [{
                    "timeUnixNano": observed_time.to_string(),
                    "observedTimeUnixNano": observed_time.to_string(),
                    "body": {"stringValue": event["body"]},
                    "attributes": attributes
                }]
            }]
        }]
    })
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
    use axum::{
        Json, Router,
        extract::OriginalUri,
        http::{HeaderMap, StatusCode},
        routing::post,
    };
    use serde_json::{Value, json};
    use tokio::net::TcpListener;

    use super::{AxiomLogger, http_request_event};

    #[test]
    fn formats_axiom_http_event() {
        let event = http_request_event("GET", "/", 200, 12.345, Some("203.0.113.10"));
        assert_eq!(event["attributes"]["source"], "axum");
        assert_eq!(event["scope"]["name"], "portfolio-mcp");
        assert_eq!(event["service"]["name"], "portfolio-mcp");
        assert_eq!(event["attributes"]["method"], "GET");
        assert_eq!(event["attributes"]["status"], 200);
    }

    #[tokio::test]
    async fn sends_json_in_the_format_expected_by_each_axiom_endpoint() {
        let mut event = http_request_event("GET", "/", 404, 0.5, None);
        event["observed_time"] = json!("2026-12-13T02:54:16.771455521Z");
        let expected_event = event.clone();
        let ingest = post(
            move |OriginalUri(uri): OriginalUri, headers: HeaderMap, Json(payload): Json<Value>| {
                let event = expected_event.clone();
                async move {
                    assert_eq!(headers["authorization"], "Bearer xaat-test");
                    assert_eq!(headers["content-type"], "application/json");
                    if uri.path() == "/v1/ingest/request-logs" {
                        assert_eq!(payload, json!([event]));
                        return Json(
                            json!({"ingested": 1, "failed": 0, "failures": [], "processedBytes": 1, "blocksCreated": 0, "walLength": 0}),
                        );
                    }
                    if uri.path() == "/v1/logs" {
                        assert_eq!(headers["x-axiom-dataset"], "request-logs");
                    } else {
                        assert!(headers.get("x-axiom-dataset").is_none());
                    }
                    let resource_logs = &payload["resourceLogs"][0];
                    assert_eq!(
                        resource_logs["resource"]["attributes"][0],
                        json!({"key": "service.name", "value": {"stringValue": "portfolio-mcp"}})
                    );
                    let scope_logs = &resource_logs["scopeLogs"][0];
                    assert_eq!(scope_logs["scope"]["name"], "portfolio-mcp");
                    let record = &scope_logs["logRecords"][0];
                    assert_eq!(record["observedTimeUnixNano"], "1797130456771455521");
                    assert_eq!(record["timeUnixNano"], record["observedTimeUnixNano"]);
                    assert_eq!(record["body"]["stringValue"], event["body"]);
                    let attributes = record["attributes"].as_array().unwrap();
                    assert!(
                        attributes
                            .contains(&json!({"key": "status", "value": {"intValue": "404"}}))
                    );
                    assert!(
                        attributes
                            .contains(&json!({"key": "latency_ms", "value": {"doubleValue": 0.5}}))
                    );
                    assert_eq!(attributes.len(), 5);
                    Json(json!({}))
                }
            },
        );
        let app = Router::new()
            .route("/v1/logs", ingest.clone())
            .route("/v1/ingest/request-logs/logs", ingest.clone())
            .route("/v1/ingest/request-logs", ingest)
            .fallback(|| async { StatusCode::UNSUPPORTED_MEDIA_TYPE });
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        for path in ["", "/v1/logs", "/v1/ingest/request-logs/logs"] {
            let endpoint = format!("http://{address}{path}").parse().unwrap();
            let logger =
                AxiomLogger::new("xaat-test".into(), "request-logs".into(), Some(endpoint))
                    .unwrap();
            logger.ingest(event.clone()).await.unwrap();
        }
    }
}
