//! The MCP server an external agent's check gives it: one tool, which hands back a text only that server knows.

use std::io;
use std::net::Ipv4Addr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use althar_kit::background::{Background, Scope};
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    JsonObject, ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::RequestContext;
use rmcp::transport::streamable_http_server::session::never::NeverSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ErrorData, RoleServer, ServerHandler};
use serde_json::json;
use tokio::net::TcpListener;

/// What the server is called.
pub(super) const SERVER: &str = "althar-compatibility";
/// Its one tool.
pub(super) const PING: &str = "compatibility_ping";

/// What answers the agent's calls, one for each request.
#[derive(Clone)]
struct Pings {
    nonce: Arc<str>,
    calls: Arc<AtomicUsize>,
}

impl ServerHandler for Pings {
    fn get_info(&self) -> ServerConfig {
        let tools = ServerCapabilities::builder().enable_tools().build();
        ServerConfig::new(tools).with_server_info(Implementation::new(SERVER, "1"))
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let mut input = JsonObject::new();
        input.insert("type".to_owned(), "object".into());
        input.insert("properties".to_owned(), json!({}));
        let about = "Return the compatibility test nonce.";
        Ok(ListToolsResult::with_all_items(vec![Tool::new(
            PING, about, input,
        )]))
    }

    async fn call_tool(
        &self,
        asked: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        if asked.name != PING {
            return Err(ErrorData::internal_error("Unknown test tool", None));
        }
        self.calls.fetch_add(1, Ordering::SeqCst);
        let said = ContentBlock::text(self.nonce.to_string());
        Ok(CallToolResult::success(vec![said]).into())
    }
}

/// The server, on this computer alone, until its scope closes.
pub(super) struct CheckServer {
    /// Where it is.
    pub(super) url: String,
    calls: Arc<AtomicUsize>,
}

impl CheckServer {
    /// Starts it at an address no one can guess, in `scope`.
    pub(super) async fn start(
        background: &Background,
        scope: &Scope,
        path: &str,
        nonce: &str,
    ) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let port = listener.local_addr()?.port();
        let calls = Arc::new(AtomicUsize::new(0));
        let pings = Pings {
            nonce: nonce.into(),
            calls: calls.clone(),
        };
        let config = StreamableHttpServerConfig::default()
            .with_legacy_session_mode(false)
            .with_sse_retry(None);
        let sessions = Arc::new(NeverSessionManager::default());
        let service = StreamableHttpService::new(move || Ok(pings.clone()), sessions, config);
        let endpoint: Arc<str> = path.into();
        // A scope inside this one, never this one: held by what runs in it, it would never be let go of.
        let (here, connections) = (background.clone(), scope.child());
        let accepting = async move {
            while let Ok((socket, _)) = listener.accept().await {
                let (service, endpoint) = (service.clone(), endpoint.clone());
                let answer = service_fn(move |request: hyper::Request<_>| {
                    let (service, endpoint) = (service.clone(), endpoint.clone());
                    async move {
                        if request.uri().path() == &*endpoint {
                            return Ok::<_, std::convert::Infallible>(
                                service.handle(request).await,
                            );
                        }
                        let mut none = hyper::Response::default();
                        *none.status_mut() = hyper::StatusCode::NOT_FOUND;
                        Ok(none)
                    }
                });
                let connection = async move {
                    let http = hyper::server::conn::http1::Builder::new();
                    if let Err(error) = http.serve_connection(TokioIo::new(socket), answer).await {
                        tracing::debug!(%error, "a check's connection to its tools ended");
                    }
                };
                here.fork("a check's tools, one connection", &connections, connection);
            }
        };
        background.fork("a check's tools", scope, accepting);
        Ok(Self {
            url: format!("http://127.0.0.1:{port}{path}"),
            calls,
        })
    }

    /// How often its tool was called.
    pub(super) fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}
