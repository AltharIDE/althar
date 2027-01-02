//! The person's MCP servers, as the model uses them: each is started or reached as the session starts, its tools offered
//! under names of Althar's, and closed with the session. A server that can't be used fails the session's start.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use althar_kit::background::{Background, Scope, Work};
use reqwest::header::{HeaderName, HeaderValue};
use rmcp::model::{
    CallToolRequestParams, CancelledNotificationParam, ClientConfig, ClientRequest, ContentBlock,
    ErrorData, Implementation, PaginatedRequestParams, ProtocolVersion, Request,
    RequestOptionalParam, ServerResult,
};
use rmcp::service::{
    ClientInitializeError, Peer, PeerRequestOptions, RoleClient, RunningServiceCancellationToken,
    ServiceError, serve_client,
};
use rmcp::transport::async_rw::AsyncRwTransport;
use rmcp::transport::streamable_http_client::{
    StreamableHttpClientTransportConfig, StreamableHttpError,
};
use rmcp::transport::{DynamicTransportError, StreamableHttpClientTransport};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::super::Failed;
use super::child::Child;
use super::server_http::ServerWeb;
use super::{Bench, Does, Image, Kind, Output, Tool, bounded};
use crate::json::{Fields, stringify, text};
use crate::processes::sha256;
use crate::registry::LaunchSpec;
use crate::system::Variables;
use althar_web::{NoReply, Web, header_value};

/// How long a server has for one answer.
const ANSWERS_WITHIN: Duration = Duration::from_secs(60);

/// How long a server that is told to drop something has to read it.
const DROPS_WITHIN: Duration = Duration::from_secs(1);

/// The longest message of a server's that is read, in bytes.
const LONGEST: usize = 4_000_000;

/// The largest image a tool may answer with, in base64, and how many.
const IMAGE: usize = 28_000_000;
const IMAGES: usize = 4;

/// Headers the protocol says itself, whatever a server's own settings say.
const OWN_HEADERS: [&str; 3] = ["accept", "mcp-session-id", "last-event-id"];

fn closed() -> Failed {
    Failed::new("MCP error -32000: Connection closed")
}

fn too_late() -> Failed {
    Failed::new("MCP error -32001: Request timed out")
}

fn unreadable() -> Failed {
    Failed::new("The MCP server’s answer couldn’t be read.")
}

fn said(error: &ErrorData) -> Failed {
    Failed(format!("MCP error {}: {}", error.code.0, error.message))
}

/// Why a request over HTTP failed: by its status, never what its page said.
fn over_http(error: &DynamicTransportError) -> Failed {
    let error: &(dyn std::error::Error + 'static) = &*error.error;
    let refused = |status: &str| Failed(format!("The MCP server refused this request ({status})."));
    match error.downcast_ref::<StreamableHttpError<NoReply>>() {
        Some(StreamableHttpError::Client(_)) => Failed::new("fetch failed"),
        Some(StreamableHttpError::HttpStatus(error)) => refused(&format!("HTTP {}", error.status)),
        Some(StreamableHttpError::UnexpectedServerResponse(said)) if said.starts_with("HTTP ") => {
            refused(said)
        }
        Some(StreamableHttpError::AuthRequired(_)) => refused("HTTP 401"),
        Some(StreamableHttpError::InsufficientScope(_)) => refused("HTTP 403"),
        Some(StreamableHttpError::SessionExpired) => refused("HTTP 404"),
        Some(StreamableHttpError::ReinitializationFailed(error)) => said(error),
        Some(_) => unreadable(),
        None => closed(),
    }
}

fn failed(error: &ServiceError) -> Failed {
    match error {
        ServiceError::McpError(error) => said(error),
        ServiceError::TransportSend(error) => over_http(error),
        ServiceError::TransportClosed | ServiceError::Cancelled { .. } => closed(),
        ServiceError::Timeout { .. } => too_late(),
        ServiceError::ResponseTooLarge { .. } => {
            Failed::new("MCP response exceeded the message limit.")
        }
        _ => unreadable(),
    }
}

fn not_begun(error: &ClientInitializeError) -> Failed {
    match error {
        ClientInitializeError::JsonRpcError(error) => said(error),
        ClientInitializeError::TransportError { error, .. } => over_http(error),
        ClientInitializeError::ConnectionClosed(_) | ClientInitializeError::Cancelled => closed(),
        _ => unreadable(),
    }
}

/// Asks a server something. Told to stop, or answered too late, the server is told to drop it.
async fn ask(
    peer: &Peer<RoleClient>,
    request: ClientRequest,
    signal: &CancellationToken,
) -> Result<ServerResult, Failed> {
    let options = PeerRequestOptions::no_options();
    let mut asked = None;
    let answered = async {
        let handle = peer.send_cancellable_request(request, options).await?;
        asked = Some(handle.id.clone());
        handle.await_response().await
    };
    let why = tokio::select! {
        biased;
        () = signal.cancelled() => Failed::new("The turn was stopped."),
        answer = answered => return answer.map_err(|error| failed(&error)),
        () = tokio::time::sleep(ANSWERS_WITHIN) => too_late(),
    };
    if let Some(id) = asked {
        let dropped = CancelledNotificationParam::new(Some(id), Some(why.0.clone()));
        let _ = tokio::time::timeout(DROPS_WITHIN, peer.notify_cancelled(dropped)).await;
    }
    Err(why)
}

/// One of a server's tools.
pub(super) struct ServerTool {
    peer: Peer<RoleClient>,
    name: String,
}

impl ServerTool {
    pub async fn call(&self, input: &Fields, signal: &CancellationToken) -> Result<Output, Failed> {
        let params = CallToolRequestParams::new(self.name.clone()).with_arguments(input.clone());
        let request = ClientRequest::CallToolRequest(Request::new(params));
        let ServerResult::CallToolResult(result) = ask(&self.peer, request, signal).await? else {
            return Err(unreadable());
        };
        let mut said = Vec::new();
        let mut images = Vec::new();
        for part in result.content {
            match part {
                ContentBlock::Text(part) => said.push(part.text),
                ContentBlock::Image(part) => {
                    if part.data.len() > IMAGE || images.len() >= IMAGES {
                        let why = "This tool returned too many or oversized images.";
                        return Err(Failed::new(why));
                    }
                    images.push(Image {
                        data: part.data,
                        mime_type: part.mime_type,
                    });
                }
                part => said.push(stringify(&serde_json::to_value(part).unwrap_or_default())),
            }
        }
        if let Some(structured) = &result.structured_content {
            said.push(stringify(structured));
        }
        let text = bounded(said.join("\n"));
        if result.is_error == Some(true) {
            return Err(if text.is_empty() {
                Failed::new("The MCP tool reported a failure.")
            } else {
                Failed(text)
            });
        }
        Ok(Output {
            text,
            images,
            terminal: None,
        })
    }
}

/// A server in use.
struct Running {
    over: RunningServiceCancellationToken,
    work: Work<()>,
}

/// The servers of a session.
#[derive(Default)]
pub(in crate::native) struct Servers(Mutex<Vec<Running>>);

impl Servers {
    fn keep(&self, one: Running) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(one);
    }

    /// Closes them all, and waits for what each was run by to have stopped.
    pub async fn close(&self) {
        let running = std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner));
        let works = running.into_iter().map(|one| {
            one.over.cancel();
            one.work
        });
        for work in works.collect::<Vec<_>>() {
            work.join().await;
        }
    }
}

/// A server as the session's start names it.
enum Named {
    Stdio(LaunchSpec),
    Http {
        url: String,
        headers: HashMap<HeaderName, HeaderValue>,
    },
}

/// A list of names and values.
fn pairs(list: Option<&Value>) -> impl Iterator<Item = (&str, &str)> {
    let list = list.and_then(Value::as_array).into_iter().flatten();
    list.filter_map(|one| {
        let one = one.as_object();
        Some((text(one, "name")?, text(one, "value")?))
    })
}

impl Named {
    fn of(server: &Value, bench: &Bench) -> Result<Self, Failed> {
        let fields = server.as_object();
        let name = text(fields, "name").unwrap_or_default();
        match text(fields, "type") {
            None | Some("stdio") => {}
            Some("http") => {
                let url = text(fields, "url").unwrap_or_default();
                reqwest::Url::parse(url).map_err(|_| Failed::new("Invalid URL"))?;
                let mut headers = HashMap::new();
                for (header, value) in pairs(server.get("headers")) {
                    // Says which, never what: it is what signs in to the server.
                    let unusable = || {
                        Failed(format!(
                            "The header {header} of the MCP server {name} can’t be sent."
                        ))
                    };
                    let named = HeaderName::try_from(header).map_err(|_| unusable())?;
                    let mut value = header_value(value).map_err(|_| unusable())?;
                    value.set_sensitive(true);
                    if !OWN_HEADERS.contains(&named.as_str()) {
                        headers.insert(named, value);
                    }
                }
                let url = url.to_owned();
                return Ok(Self::Http { url, headers });
            }
            Some(_) => {
                return Err(Failed::new(
                    "This MCP server needs an HTTP or stdio transport.",
                ));
            }
        }
        let args = server.get("args").and_then(Value::as_array).into_iter();
        let args = args.flatten().filter_map(Value::as_str);
        let mut spec = LaunchSpec::new(text(fields, "command").unwrap_or_default(), args);
        let mut env = Variables::none();
        for (name, value) in pairs(server.get("env")) {
            env.set(name, value);
        }
        // Its own alone, and what says whose work it is: nothing else the agent's commands are given.
        for name in ["ALTHAR_WORK", "ALTHAR_WORKER"] {
            if let Some(value) = bench.env.said(name) {
                env.set(name, value);
            }
        }
        spec.env = env;
        Ok(Self::Stdio(spec))
    }
}

/// Where servers are run and reached.
pub(in crate::native) struct Reach<'a> {
    pub bench: &'a Bench,
    pub web: &'a Web,
    pub background: &'a Background,
    pub scope: &'a Scope,
}

impl Reach<'_> {
    /// Starts one, or reaches it, and says who answers.
    async fn begin(&self, named: Named, servers: &Servers) -> Result<Peer<RoleClient>, Failed> {
        let client = ClientConfig::new(
            rmcp::model::ClientCapabilities::default(),
            Implementation::new("Althar", "1"),
        )
        // As the TypeScript's client speaks it.
        .with_protocol_version(ProtocolVersion::V_2025_11_25);
        let mut child: Option<Child> = None;
        let begun = match named {
            Named::Stdio(spec) => {
                let mut started = self.bench.start(&spec).await?;
                let stdio = started.owned.take_stdio();
                child = Some(started);
                let Some((stdin, stdout)) = stdio else {
                    return Err(closed());
                };
                let transport =
                    AsyncRwTransport::new_client(stdout, stdin).with_max_line_length(LONGEST);
                tokio::time::timeout(ANSWERS_WITHIN, serve_client(client, transport)).await
            }
            Named::Http { url, headers } => {
                let mut config = StreamableHttpClientTransportConfig::with_uri(url);
                config.custom_headers = headers;
                let web = ServerWeb(self.web.clone());
                let transport = StreamableHttpClientTransport::with_client(web, config);
                tokio::time::timeout(ANSWERS_WITHIN, serve_client(client, transport)).await
            }
        };
        let service = match begun {
            Ok(Ok(service)) => service,
            begun => {
                if let Some(child) = child {
                    child.stop().await;
                }
                return Err(match begun {
                    Ok(Err(error)) => not_begun(&error),
                    _ => too_late(),
                });
            }
        };
        let peer = service.peer().clone();
        let over = service.cancellation_token();
        let running = async move {
            // Over once it is closed, or its server has gone.
            let _ = service.waiting().await;
            if let Some(child) = child {
                child.stop().await;
            }
        };
        let work = self
            .background
            .run("a server of the person's", self.scope, |_| running);
        servers.keep(Running { over, work });
        Ok(peer)
    }

    async fn offered(
        &self,
        given: &Value,
        servers: &Servers,
        signal: &CancellationToken,
    ) -> Result<Vec<Tool>, Failed> {
        let given = given.as_array().map(Vec::as_slice).unwrap_or_default();
        let named = given.iter().map(|one| {
            let name = text(one.as_object(), "name").unwrap_or_default();
            Ok((name, Named::of(one, self.bench)?))
        });
        // Each is read before any is started.
        let named = named.collect::<Result<Vec<_>, Failed>>()?;
        let mut tools = Vec::new();
        for (server, named) in named {
            if signal.is_cancelled() {
                return Err(closed());
            }
            let peer = self.begin(named, servers).await?;
            let mut cursor = None;
            loop {
                let params = PaginatedRequestParams::default().with_cursor(cursor);
                let request =
                    ClientRequest::ListToolsRequest(RequestOptionalParam::with_param(params));
                let ServerResult::ListToolsResult(page) = ask(&peer, request, signal).await? else {
                    return Err(unreadable());
                };
                let page_tools = page.tools.into_iter();
                tools.extend(page_tools.map(|tool| {
                    let name = tool.name.into_owned();
                    let known = sha256(&format!("{server}\0{name}"));
                    let reads = tool
                        .annotations
                        .as_ref()
                        .and_then(|said| said.read_only_hint);
                    let description = tool.description;
                    Tool {
                        name: format!("mcp__{server}__{name}"),
                        model_name: Some(format!("mcp_{}", known.get(..32).unwrap_or(&known))),
                        description: description.map_or_else(|| name.clone(), Into::into),
                        input_schema: Value::Object((*tool.input_schema).clone()),
                        kind: Kind::Other,
                        writes: reads != Some(true),
                        does: Does::Asks(ServerTool {
                            peer: peer.clone(),
                            name,
                        }),
                    }
                }));
                cursor = page.next_cursor;
                if cursor.is_none() {
                    break;
                }
            }
        }
        Ok(tools)
    }
}

/// Starts or reaches every server, and gives what they offer. Where one can't be used, or it is told to stop, none is
/// left running.
pub(in crate::native) async fn start_servers(
    reach: Reach<'_>,
    given: &Value,
    signal: &CancellationToken,
) -> Result<(Vec<Tool>, Servers), Failed> {
    let servers = Servers::default();
    match reach.offered(given, &servers, signal).await {
        Ok(tools) => Ok((tools, servers)),
        Err(error) => {
            servers.close().await;
            Err(error)
        }
    }
}
