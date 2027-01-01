//! The server agents reach Althar's tools through, over MCP's streamable HTTP on this computer alone (`ToolServer`,
//! packages/runtime/src/agents/tools/toolServer.ts). Every session has an address and a token of its own, which says who
//! is calling: each request stands alone, with no session id of the protocol's, and is answered over server-sent events.
//!
//! What goes over HTTP is written here rather than by `rmcp`'s own server, whose answers differ from the ones agents'
//! clients hear today (it has no GET stream without sessions, words its refusals another way, speaks a later version, and
//! stops a call whose client leaves): `edge` is HTTP, `rpc` and `params` the messages, `calls` what they ask for.

mod calls;
mod edge;
mod grants;
mod mounts;
mod params;
mod rpc;
mod stream;

use std::convert::Infallible;
use std::io;
use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::Duration;

use althar_kit::background::{Background, Scope};
use althar_rules::json::Json;
use althar_web::Web;
use futures_util::future::BoxFuture;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::net::{TcpListener, TcpStream};

use crate::access::{Access, Turn};
use crate::failure::Failure;
use crate::guards::Situation;
use crate::registry::Registry;

use grants::{Grant, Grants};
pub use grants::{Granted, Prepare};
use mounts::Mount;

/// How long a request's head may take to come, on a connection new or kept: an agent's next call can come minutes after
/// its last, once a model has thought it through, and a connection closed just as it is sent is an error to the agent.
const HEAD_WITHIN: Duration = Duration::from_secs(601);

/// What the runtime knows and does for a call, beside the tool's own part.
pub trait Host: Send + Sync + 'static {
    /// What a tool the person asks for answers: what it would do, on their word.
    type Action: Send + 'static;

    /// The turn a session is in now.
    fn turn<'a>(&'a self, access: &'a Access) -> BoxFuture<'a, Result<Turn, Failure>>;

    /// What a session is at now, as far as it says which tools it may call.
    fn situation<'a>(&'a self, access: &'a Access) -> BoxFuture<'a, Result<Situation, Failure>>;

    /// Does what the person asked for, once it is authorized, and keeps a receipt of it (`Errands.execute`).
    fn execute<'a>(
        &'a self,
        tool: &'a str,
        access: &'a Access,
        action: Self::Action,
    ) -> BoxFuture<'a, Result<String, Failure>>;

    /// Told of each call once it is over, before its agent hears the answer, for the thread to keep it.
    fn called<'a>(&'a self, called: &'a Called) -> BoxFuture<'a, ()>;
}

/// A call that is over, as a thread keeps it: some agents make it inside a tool of their own, which names none of this.
#[derive(Clone, Debug)]
pub struct Called {
    /// Whose it was, as its session was let in.
    pub access: Access,
    /// The tool's name.
    pub tool: String,
    /// What the agent sent: nothing of it, for a tool whose input is private.
    pub input: Json,
    /// What the agent was told, where it failed.
    pub error: Option<String>,
}

/// What every request is answered from.
struct Shared<H: Host> {
    host: H,
    registry: Registry<H::Action>,
    grants: Arc<Grants<Grant>>,
    mounts: Arc<Grants<Mount>>,
    background: Background,
    /// Where the calls run: past the connection each came on, and until the server ends.
    calls: Scope,
}

/// The server, until its scope closes: then it takes nothing more, each connection is cut, and a call still under way is
/// stopped and waited for.
pub struct ToolServer {
    grants: Arc<Grants<Grant>>,
    mounts: Arc<Grants<Mount>>,
    port: u16,
}

impl ToolServer {
    /// Starts it on a port of its own, in `scope`.
    pub async fn start<H: Host>(
        background: &Background,
        scope: &Scope,
        registry: Registry<H::Action>,
        host: H,
    ) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let port = listener.local_addr()?.port();
        let grants = Arc::new(Grants::default());
        let mounts = Arc::new(Grants::default());
        let shared = Arc::new(Shared {
            host,
            registry,
            grants: grants.clone(),
            mounts: mounts.clone(),
            background: background.clone(),
            calls: scope.child(),
        });
        let connections = scope.child();
        let here = background.clone();
        background.run("the agents' tools", scope, |looping| async move {
            loop {
                match listener.accept().await {
                    Ok((socket, _)) => {
                        let answered = serve(shared.clone(), socket);
                        here.run("an agent's connection to its tools", &connections, |_| {
                            answered
                        });
                    }
                    // Out of files, or a client gone before it was let in: the next may do.
                    Err(error) => {
                        tracing::warn!(%error, "An agent couldn't be let in to its tools");
                        looping.sleep(Duration::from_millis(100)).await;
                    }
                }
            }
        });
        Ok(Self {
            grants,
            mounts,
            port,
        })
    }

    /// The port it is on.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Lets a session in, until what it is given is dropped. `prepare` is waited for before each of its calls.
    pub fn grant(
        &self,
        access: Access,
        prepare: Option<Prepare>,
    ) -> Result<Granted, getrandom::Error> {
        let url = format!("http://127.0.0.1:{}/mcp", self.port);
        Grants::add(&self.grants, url, Grant { access, prepare })
    }

    /// A way for an agent on a worker, whose own computer reaches this server at `port`, to one of the person's MCP
    /// servers at an address: the agent gets a token of its own, and what signs the person in stays here. Until what is
    /// given is dropped, which cuts what is under way too; none where the address or its headers can't be asked.
    pub fn mount(
        &self,
        web: &Web,
        address: &str,
        headers: impl IntoIterator<Item = (String, String)>,
        port: u16,
    ) -> Result<Option<Granted>, getrandom::Error> {
        let mount = Mount::to(web, address, headers).filter(|_| port != 0);
        let url = format!("http://127.0.0.1:{port}{}", mounts::PATH);
        let mounted = mount.map(|mount| Grants::add(&self.mounts, url, mount));
        mounted.transpose()
    }
}

/// Answers one connection's requests, until it closes.
async fn serve<H: Host>(shared: Arc<Shared<H>>, socket: TcpStream) {
    let answers = service_fn(move |request| {
        let shared = shared.clone();
        async move { Ok::<_, Infallible>(edge::respond(&shared, request).await) }
    });
    // An answer is a few small writes, each to go as it is written.
    let _ = socket.set_nodelay(true);
    let connection = http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(HEAD_WITHIN)
        .serve_connection(TokioIo::new(socket), answers);
    if let Err(error) = connection.await {
        tracing::debug!(%error, "an agent's connection to its tools ended");
    }
}
