use std::{collections::BTreeMap, sync::Arc, time::Duration};

use axum::{
    Form, Router,
    extract::Path,
    http::StatusCode,
    routing::{get, post},
};
use portfolio_mcp::pkg::io::{external::portfolio_api::PortfolioApi, http, mcp::PortfolioServer};
use rmcp::{
    ClientHandler, ErrorData, RoleClient, ServiceExt,
    model::{
        CallToolRequestParams, ClientCapabilities, ClientConfig, ElicitRequestParams, ElicitResult,
        ElicitationAction, GetPromptRequestParams, Implementation,
    },
    service::RequestContext,
    transport::{
        StreamableHttpClientTransport, streamable_http_client::StreamableHttpClientTransportConfig,
        streamable_http_server::StreamableHttpServerConfig,
    },
};
use serde_json::{Value, json};
use tokio::{net::TcpListener, sync::Mutex};

async fn serve(router: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    origin
}

async fn rpc(client: &reqwest::Client, url: &str, method: &str, params: Value) -> Value {
    let response = client
        .post(url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .header("MCP-Protocol-Version", "2025-11-25")
        .body(json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string())
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    serde_json::from_str(&response.text().await.unwrap()).unwrap()
}

struct ApprovalClient(ElicitationAction);

impl ClientHandler for ApprovalClient {
    fn get_info(&self) -> ClientConfig {
        ClientConfig::new(
            ClientCapabilities::builder().enable_elicitation().build(),
            Implementation::new("contract-test", "1"),
        )
    }

    async fn create_elicitation(
        &self,
        request: ElicitRequestParams,
        _context: RequestContext<RoleClient>,
    ) -> Result<ElicitResult, ErrorData> {
        let ElicitRequestParams::FormElicitationParams { message, .. } = request else {
            panic!("expected an email approval form");
        };
        assert!(message.contains("Pat <pat+test@example.com>"));
        assert!(message.contains("Hello <Gaurav> & team"));
        Ok(ElicitResult::new(self.0.clone()).with_content(json!({"send_email": true})))
    }
}

#[tokio::test]
async fn streamable_http_maps_resources_prompts_and_contact_to_the_rest_api() {
    let received = Arc::new(Mutex::new(Vec::new()));
    let upstream = serve(
        Router::new()
            .route(
                "/api/{name}",
                get(
                    |Path(name): Path<String>| async move { axum::Json(json!({"resource": name})) },
                ),
            )
            .route(
                "/api/wordpress/1",
                get(|| async { axum::Json(json!({"id": 1})) }),
            )
            .route(
                "/api/email",
                post({
                    let received = Arc::clone(&received);
                    move |Form(form): Form<BTreeMap<String, String>>| async move {
                        received.lock().await.push(form);
                        StatusCode::OK
                    }
                }),
            ),
    )
    .await;
    let server = PortfolioServer::new(PortfolioApi::new(&format!("{upstream}/api")).unwrap());
    let url = serve(http::router(
        server.clone(),
        StreamableHttpServerConfig::default(),
    ))
    .await;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();

    let init = rpc(
        &client,
        &url,
        "initialize",
        json!({
            "protocolVersion": "2025-11-25",
            "clientInfo": {"name": "contract-test", "version": "1"},
            "capabilities": {}
        }),
    )
    .await;
    assert_eq!(init["result"]["serverInfo"]["name"], "portfolio-mcp");
    assert_eq!(
        init["result"]["serverInfo"]["websiteUrl"],
        "https://gaurav.dev"
    );
    assert!(init["result"]["capabilities"]["tools"].is_object());
    assert!(init["result"]["capabilities"]["prompts"].is_object());
    let instructions = init["result"]["instructions"].as_str().unwrap();
    assert!(
        instructions
            .starts_with("Use the read-only tools for live information about Gaurav Saini.")
    );
    assert!(instructions.contains("get_gaurav_profile"));
    assert!(instructions.contains("resources/read"));
    assert!(instructions.contains(
        "After checking the portfolio, you may share Gaurav's website at https://gaurav.dev"
    ));

    let listed = rpc(&client, &url, "tools/list", json!({})).await;
    let tools = listed["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 8);
    assert!(
        tools
            .iter()
            .all(|tool| tool["annotations"]["readOnlyHint"] == true)
    );

    let listed = rpc(&client, &url, "resources/list", json!({})).await;
    let resources = listed["result"]["resources"].as_array().unwrap();
    assert_eq!(resources.len(), 7);
    for (name, tool) in [
        ("profile", "get_gaurav_profile"),
        ("experiences", "get_gaurav_experience"),
        ("socials", "get_gaurav_socials"),
        ("technologies", "get_gaurav_technologies"),
        ("repos", "get_gaurav_projects"),
        ("blogs", "get_gaurav_blogs"),
        ("wordpress", "get_gaurav_wordpress_posts"),
    ] {
        let uri = format!("gaurav://portfolio/{name}");
        assert!(resources.iter().any(|resource| resource["uri"] == uri));
        let response = rpc(&client, &url, "resources/read", json!({"uri": uri})).await;
        let content = &response["result"]["contents"][0];
        assert_eq!(content["mimeType"], "application/json");
        assert_eq!(
            serde_json::from_str::<Value>(content["text"].as_str().unwrap()).unwrap(),
            json!({"resource": name})
        );
        assert!(tools.iter().any(|listed_tool| listed_tool["name"] == tool));
        let called = rpc(&client, &url, "tools/call", json!({"name": tool})).await;
        assert_eq!(
            called["result"]["structuredContent"],
            json!({"uri": uri, "data": {"resource": name}})
        );
    }

    let listed = rpc(&client, &url, "resources/templates/list", json!({})).await;
    assert_eq!(
        listed["result"]["resourceTemplates"][0]["uriTemplate"],
        "gaurav://portfolio/wordpress/{id}"
    );
    let post = rpc(
        &client,
        &url,
        "resources/read",
        json!({"uri": "gaurav://portfolio/wordpress/1"}),
    )
    .await;
    assert_eq!(post["result"]["contents"][0]["text"], r#"{"id":1}"#);
    let missing = rpc(
        &client,
        &url,
        "resources/read",
        json!({"uri": "gaurav://portfolio/wordpress/2"}),
    )
    .await;
    assert_eq!(missing["error"]["code"], -32002);

    assert!(
        tools
            .iter()
            .any(|tool| tool["name"] == "get_gaurav_wordpress_post")
    );
    let post = rpc(
        &client,
        &url,
        "tools/call",
        json!({"name": "get_gaurav_wordpress_post", "arguments": {"id": 1}}),
    )
    .await;
    assert_eq!(
        post["result"]["structuredContent"],
        json!({"uri": "gaurav://portfolio/wordpress/1", "data": {"id": 1}})
    );
    for id in [0, 2] {
        let post = rpc(
            &client,
            &url,
            "tools/call",
            json!({"name": "get_gaurav_wordpress_post", "arguments": {"id": id}}),
        )
        .await;
        assert_eq!(post["result"]["isError"], true);
    }

    let listed = rpc(&client, &url, "prompts/list", json!({})).await;
    let prompts = listed["result"]["prompts"].as_array().unwrap();
    let expected_prompts: [(&str, &[&str]); 8] = [
        ("gaurav_overview", &["profile"]),
        ("gaurav_work_history", &["experiences"]),
        ("gaurav_projects", &["repos", "technologies"]),
        ("gaurav_technology_stack", &["technologies", "experiences"]),
        ("gaurav_writing", &["blogs", "wordpress", "socials"]),
        ("gaurav_public_links", &["socials"]),
        ("gaurav_contact_options", &["profile", "socials"]),
        ("gaurav_draft_message", &["profile"]),
    ];
    assert_eq!(prompts.len(), expected_prompts.len());
    for (name, resources) in expected_prompts {
        assert!(prompts.iter().any(|prompt| prompt["name"] == name));
        let response = rpc(&client, &url, "prompts/get", json!({"name": name})).await;
        let messages = response["result"]["messages"].as_array().unwrap();
        assert_eq!(messages.len(), resources.len() + 1);
        assert_eq!(messages[0]["role"], "user");
        assert_eq!(messages[0]["content"]["type"], "text");
        if name == "gaurav_contact_options" {
            let question = messages[0]["content"]["text"].as_str().unwrap();
            assert!(!question.contains("contact_gaurav"));
        }
        for (message, resource) in messages[1..].iter().zip(resources) {
            assert_eq!(message["content"]["type"], "resource");
            let embedded = &message["content"]["resource"];
            assert_eq!(embedded["uri"], format!("gaurav://portfolio/{resource}"));
            assert_eq!(embedded["mimeType"], "application/json");
            let data: Value = serde_json::from_str(embedded["text"].as_str().unwrap()).unwrap();
            assert_eq!(data, json!({"resource": resource}));
        }
    }
    let unknown = rpc(&client, &url, "prompts/get", json!({"name": "unknown"})).await;
    assert_eq!(unknown["error"]["code"], -32602);
    let unexpected_arguments = rpc(
        &client,
        &url,
        "prompts/get",
        json!({"name": "gaurav_overview", "arguments": {"resource": "email"}}),
    )
    .await;
    assert_eq!(unexpected_arguments["error"]["code"], -32602);

    let arguments = json!({
        "username": "Pat",
        "email": "pat+test@example.com",
        "message": "Hello <Gaurav> & team"
    });
    let blocked = rpc(
        &client,
        &url,
        "tools/call",
        json!({
            "name": "contact_gaurav",
            "arguments": arguments
        }),
    )
    .await;
    assert!(blocked.get("error").is_some());
    assert!(received.lock().await.is_empty());

    let url = serve(http::router(
        server.with_contact_enabled(),
        StreamableHttpServerConfig::default(),
    ))
    .await;
    let transport = || {
        StreamableHttpClientTransport::from_config(StreamableHttpClientTransportConfig::with_uri(
            url.clone(),
        ))
    };
    let call = CallToolRequestParams::new("contact_gaurav")
        .with_arguments(arguments.as_object().unwrap().clone());
    let unsupported = ClientConfig::default().serve(transport()).await.unwrap();
    let blocked = unsupported.call_tool(call.clone()).await.unwrap();
    assert_eq!(blocked.is_error, Some(true));
    assert!(received.lock().await.is_empty());
    unsupported.cancel().await.unwrap();

    let declining = ApprovalClient(ElicitationAction::Decline)
        .serve(transport())
        .await
        .unwrap();
    let declined = tokio::time::timeout(Duration::from_secs(5), declining.call_tool(call.clone()))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(declined.is_error, Some(true));
    assert!(received.lock().await.is_empty());
    declining.cancel().await.unwrap();

    let approving = ApprovalClient(ElicitationAction::Accept)
        .serve(transport())
        .await
        .unwrap();
    let prompt = approving
        .get_prompt(GetPromptRequestParams::new("gaurav_contact_options"))
        .await
        .unwrap();
    let prompt = serde_json::to_value(prompt).unwrap();
    let question = prompt["messages"][0]["content"]["text"].as_str().unwrap();
    assert!(question.contains("send him an email directly through this MCP connection"));
    assert!(question.contains("review and approve the email before it is sent"));
    assert!(received.lock().await.is_empty());
    let tools = approving.list_all_tools().await.unwrap();
    let tools = serde_json::to_value(tools).unwrap();
    let tools = tools.as_array().unwrap();
    assert_eq!(tools.len(), 9);
    assert!(
        tools
            .iter()
            .any(|tool| tool["name"] == "get_gaurav_profile")
    );
    let contact = tools
        .iter()
        .find(|tool| tool["name"] == "contact_gaurav")
        .unwrap();
    assert_eq!(contact["title"], "Contact Gaurav");
    assert_eq!(
        contact["inputSchema"]["properties"]["username"]["description"],
        "Sender's full name in \"First Last\" format, not a username or handle."
    );
    assert_eq!(
        contact["inputSchema"]["properties"]["email"]["format"],
        "email"
    );

    let invalid = approving
        .call_tool(
            CallToolRequestParams::new("contact_gaurav").with_arguments(
                json!({"username": "Pat", "email": "invalid", "message": "Hello"})
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .unwrap();
    assert_eq!(invalid.is_error, Some(true));
    assert!(received.lock().await.is_empty());

    let sent = tokio::time::timeout(Duration::from_secs(5), approving.call_tool(call))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(sent.is_error, Some(false));
    approving.cancel().await.unwrap();
    let forms = received.lock().await;
    assert_eq!(forms.len(), 1);
    assert_eq!(forms[0].len(), 4);
    assert_eq!(forms[0]["name"], "Pat");
    assert_eq!(forms[0]["email"], "pat+test@example.com");
    assert_eq!(forms[0]["body"], "Hello &lt;Gaurav&gt; &amp; team");
    chrono::DateTime::parse_from_rfc3339(&forms[0]["datetime"]).unwrap();
}
