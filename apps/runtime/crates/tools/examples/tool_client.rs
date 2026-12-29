//! The MCP client of its own Rust SDK, as an agent written on it connects, for a test in TypeScript to hold what it hears
//! of the tool server in either language to be one thing (packages/runtime/tests/agents/tools/toolClients.test.ts). It
//! does what each line of its input asks, one JSON object a line, and answers each with a line.

use std::collections::HashMap;
use std::error::Error;
use std::io::Write;

use rmcp::model::{CallToolRequest, CallToolRequestParams, ClientRequest, ProtocolVersion};
use rmcp::service::{
    ClientLifecycleMode, ClientServiceExt, PeerRequestOptions, RequestHandle, RunningService,
};
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use rmcp::{RoleClient, ServiceError};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};

type Running = RunningService<RoleClient, ()>;

/// What came of something asked: what was heard, or the client's own words for why nothing was.
fn heard<T: Serialize, E: std::fmt::Display>(came: Result<T, E>) -> Value {
    match came {
        Ok(heard) => json!({ "heard": heard }),
        Err(error) => json!({ "failed": error.to_string() }),
    }
}

async fn connect(asked: &Value) -> Result<Running, Box<dyn Error>> {
    let text = |key: &str| asked[key].as_str().unwrap_or_default().to_owned();
    let authorization = text("authorization");
    let token = authorization.trim_start_matches("Bearer ").to_owned();
    let config = StreamableHttpClientTransportConfig::with_uri(text("url")).auth_header(token);
    let transport = StreamableHttpClientTransport::from_config(config);
    // As it begins by itself, or asking first whether the server speaks the protocol's later way.
    let begins = if asked["looks"] == true {
        ClientLifecycleMode::Auto {
            preferred_versions: vec![ProtocolVersion::LATEST],
            legacy_version: None,
        }
    } else {
        ClientLifecycleMode::Initialize
    };
    Ok(().serve_with_lifecycle(transport, begins).await?)
}

fn params(asked: &Value) -> CallToolRequestParams {
    let name = asked["tool"].as_str().unwrap_or_default().to_owned();
    let input = asked["input"].as_object().cloned();
    CallToolRequestParams::new(name).with_arguments(input.unwrap_or_default())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    // Built beside the agents' client, `reqwest` has TLS with no provider of its own, and wants one though none is spoken here.
    let _ = rustls::crypto::ring::default_provider().install_default();
    let mut clients: HashMap<String, Running> = HashMap::new();
    let mut calls: HashMap<String, RequestHandle<RoleClient>> = HashMap::new();
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    while let Some(line) = lines.next_line().await? {
        let asked: Value = serde_json::from_str(&line)?;
        let name = asked["client"].as_str().unwrap_or_default().to_owned();
        let call = asked["call"].as_str().unwrap_or_default().to_owned();
        let said = match (asked["do"].as_str(), clients.get(&name)) {
            (Some("connect"), _) => match connect(&asked).await {
                Ok(client) => {
                    let server = client.peer_info();
                    clients.insert(name, client);
                    json!({ "heard": server.as_deref() })
                }
                Err(error) => json!({ "failed": error.to_string() }),
            },
            (Some("list"), Some(client)) => heard(client.list_all_tools().await),
            (Some("call"), Some(client)) => heard(client.call_tool(params(&asked)).await),
            (Some("begin"), Some(client)) => {
                let request = ClientRequest::CallToolRequest(CallToolRequest::new(params(&asked)));
                let options = PeerRequestOptions::no_options();
                match client.send_cancellable_request(request, options).await {
                    Ok(begun) => {
                        calls.insert(call, begun);
                        json!({ "heard": "begun" })
                    }
                    Err(error) => json!({ "failed": error.to_string() }),
                }
            }
            (Some("finish"), _) => match calls.remove(&call) {
                Some(begun) => heard(begun.await_response().await),
                None => json!({ "failed": "no such call" }),
            },
            (Some("cancel"), _) => match calls.remove(&call) {
                Some(begun) => heard::<_, ServiceError>(begun.cancel(None).await),
                None => json!({ "failed": "no such call" }),
            },
            (Some("leave"), _) => {
                if let Some(client) = clients.remove(&name) {
                    client.cancel().await?;
                }
                json!({ "heard": "left" })
            }
            _ => json!({ "failed": "nothing is known of that" }),
        };
        let mut out = std::io::stdout().lock();
        writeln!(out, "{said}")?;
        out.flush()?;
    }
    Ok(())
}
