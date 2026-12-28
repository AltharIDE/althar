//! A sign-in's own way out, on macOS: a proxy on this computer that an agent's login reaches its provider through,
//! finding each host's address itself (`names`).
//!
//! Codex's login finishes by sending the browser's code to its provider, and gives that ten seconds. On a Mac whose own
//! resolver stalls on a name, that lookup alone outlasts it. The agent itself is unchanged: it honours HTTPS_PROXY. What
//! goes through is tunnelled: Althar sees which host, never what is said to it.
//!
//! None where the person already goes through a proxy of their own, in the environment or the Mac's network settings:
//! theirs stands.

use std::convert::Infallible;
use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use althar_kit::background::{Background, Scope};
use althar_kit::js::patterns;
use althar_kit::machine::spawner::{Command, Spawner};
use http_body_util::{Either, Empty};
use hyper::body::{Bytes, Incoming};
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode, Uri};
use hyper_util::rt::TokioIo;
use tokio::net::{TcpListener, TcpStream};

use super::names::{Resolve, SYSTEM_AFTER, ask_system, race};
use super::nameservers::ask_nameservers;
use crate::registry::{Agent, InAppKind};
use crate::system::{System, Variables};

patterns! {
    BY_SETTINGS = new(r"\b(HTTPEnable|HTTPSEnable|SOCKSEnable|ProxyAutoConfigEnable|ProxyAutoDiscoveryEnable)\s*:\s*1\b");
}

/// What sends HTTP through a proxy, in an environment.
const PROXY_VARIABLES: [&str; 6] = [
    "HTTPS_PROXY",
    "https_proxy",
    "HTTP_PROXY",
    "http_proxy",
    "ALL_PROXY",
    "all_proxy",
];

/// How long each of a host's addresses is tried before the next is, as Node's `autoSelectFamily` gives each.
const EACH_WITHIN: Duration = Duration::from_millis(250);

/// A proxy of a sign-in's own. Let go of, it closes, and what goes through it is cut off.
pub struct SignInProxy {
    env: Variables,
    _open: Scope,
}

impl SignInProxy {
    /// The variables that send the agent through it.
    pub fn env(&self) -> &Variables {
        &self.env
    }
}

/// Whether an environment already sends HTTP through a proxy.
fn by_environment(env: &Variables) -> bool {
    let said = |name: &&str| !althar_kit::js::trim(env.get(name).unwrap_or_default()).is_empty();
    PROXY_VARIABLES.iter().any(said)
}

/// Whether macOS's network settings send HTTP through a proxy, or a script that picks one, as `scutil --proxy` says.
/// Unread is taken for a proxy: the person's own way out stands where Althar can't tell.
async fn by_settings(spawner: &dyn Spawner) -> bool {
    const SAYS_WITHIN: Duration = Duration::from_secs(5);
    let command = Command::new("/usr/sbin/scutil").args(["--proxy"]);
    let started = spawner.start(command.with_env_of_this_process());
    let stopper = started.stopper();
    let Ok(ended) = tokio::time::timeout(SAYS_WITHIN, started.ended()).await else {
        stopper.stop();
        return true;
    };
    ended.code != Some(0) || BY_SETTINGS.test(&ended.stdout)
}

/// Whether an agent's sign-in needs a way out of its own, but for what the Mac's settings say: Codex's login on macOS,
/// with no proxy in its environment.
fn may_need_one(agent: &Agent) -> bool {
    let in_app = agent.sign_in.in_app.as_ref();
    in_app.is_some_and(|in_app| in_app.kind == InAppKind::CodexAppServer)
        && agent.computer().system == System::MacOs
        && !by_environment(&agent.computer().env)
}

/// The proxy an agent's sign-in goes out through, where it needs one. None elsewhere, or where it couldn't be opened: the
/// login then goes out as it always did.
pub async fn open_sign_in_proxy(
    agent: &Agent,
    background: &Background,
    spawner: &dyn Spawner,
) -> Option<SignInProxy> {
    if !may_need_one(agent) || by_settings(spawner).await {
        return None;
    }
    let resolve = race(ask_nameservers(), ask_system(), SYSTEM_AFTER);
    opened(background, resolve).await.ok()
}

/// Opens the proxy, on this computer only, its addresses found by `resolve`.
async fn opened(background: &Background, resolve: Resolve) -> std::io::Result<SignInProxy> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let url = format!("http://{}", listener.local_addr()?);
    // The agent's own listener for the browser's return, and anything else on this computer, stays direct.
    let direct = "localhost,127.0.0.1,::1";
    let env = [
        ("HTTPS_PROXY", url.as_str()),
        ("https_proxy", &url),
        ("HTTP_PROXY", &url),
        ("http_proxy", &url),
        ("NO_PROXY", direct),
        ("no_proxy", direct),
    ];
    let scope = Scope::new();
    let through = Through {
        background: background.clone(),
        connections: std::sync::Arc::new(scope.child()),
        resolve,
    };
    let taking = async move {
        loop {
            match listener.accept().await {
                Ok((client, _)) => through.take(client),
                // None to spare just now.
                Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
            }
        }
    };
    background.fork("a sign-in's way out", &scope, taking);
    Ok(SignInProxy {
        env: Variables::from_iter(env),
        _open: scope,
    })
}

type Answer = Response<Either<Incoming, Empty<Bytes>>>;

fn says(status: StatusCode) -> Answer {
    let mut answer = Response::new(Either::Right(Empty::new()));
    *answer.status_mut() = status;
    answer
}

#[derive(Clone)]
struct Through {
    background: Background,
    connections: std::sync::Arc<Scope>,
    resolve: Resolve,
}

impl Through {
    fn fork(&self, work: impl Future<Output = ()> + Send + 'static) {
        let name = "what goes out through a sign-in's proxy";
        self.background.fork(name, &self.connections, work);
    }

    fn take(&self, client: TcpStream) {
        let own = self.clone();
        let answer = move |request| {
            let own = own.clone();
            async move { Ok::<_, Infallible>(own.answer(request).await) }
        };
        let connection = hyper::server::conn::http1::Builder::new()
            .preserve_header_case(true)
            .serve_connection(TokioIo::new(client), service_fn(answer))
            .with_upgrades();
        self.fork(async move {
            let _ = connection.await;
        });
    }

    async fn answer(&self, request: Request<Incoming>) -> Answer {
        let tunnel = request.method() == Method::CONNECT;
        let uri = request.uri();
        // Plain HTTP comes by its whole address, as a proxy is sent it.
        let port = uri.port_u16().or((!tunnel).then_some(80));
        let (Some(host), Some(port @ 1..)) = (uri.host(), port) else {
            return says(StatusCode::BAD_REQUEST);
        };
        let host = host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .to_owned();
        let Some(onward) = self.connected(host, port).await else {
            return says(StatusCode::BAD_GATEWAY);
        };
        if tunnel {
            self.tunnelled(request, onward);
            return says(StatusCode::OK);
        }
        let sent = self.forwarded(request, onward).await;
        sent.map_or_else(
            || says(StatusCode::BAD_GATEWAY),
            |said| said.map(Either::Left),
        )
    }

    /// Connects to a host by the first of its addresses that answers.
    async fn connected(&self, host: String, port: u16) -> Option<TcpStream> {
        let addresses = match host.parse::<IpAddr>() {
            Ok(address) => vec![address],
            Err(_) => (self.resolve)(host).await,
        };
        let (last, others) = addresses.split_last()?;
        for address in others {
            let one = TcpStream::connect((*address, port));
            if let Ok(Ok(onward)) = tokio::time::timeout(EACH_WITHIN, one).await {
                return Some(onward);
            }
        }
        TcpStream::connect((*last, port)).await.ok()
    }

    /// Carries what goes each way until both are over.
    fn tunnelled(&self, request: Request<Incoming>, mut onward: TcpStream) {
        self.fork(async move {
            let Ok(client) = hyper::upgrade::on(request).await else {
                return;
            };
            let mut client = TokioIo::new(client);
            let _ = tokio::io::copy_bidirectional(&mut client, &mut onward).await;
        });
    }

    /// Sends a plain request on, by its path alone, and gives its answer.
    async fn forwarded(
        &self,
        mut request: Request<Incoming>,
        onward: TcpStream,
    ) -> Option<Response<Incoming>> {
        let path = request.uri().path_and_query();
        let path = path.map_or("/", |path| path.as_str()).parse::<Uri>();
        *request.uri_mut() = path.ok()?;
        let (mut sender, connection) = hyper::client::conn::http1::Builder::new()
            .preserve_header_case(true)
            .handshake(TokioIo::new(onward))
            .await
            .ok()?;
        self.fork(async move {
            let _ = connection.await;
        });
        sender.send_request(request).await.ok()
    }
}

#[cfg(test)]
mod tests;
