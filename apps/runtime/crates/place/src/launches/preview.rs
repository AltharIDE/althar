//! What a run on a worker serves there, read through the worker (packages/runtime/src/workspace/workers/workerPreviewHttp.ts,
//! and the previews of launches.ts): a page at a time, or a connection the window's own page keeps open.
//!
//! The run's port on the worker's loopback is all that is reached, never an address of the page's choosing: a path is only a
//! path, and a page that sends elsewhere isn't followed. A page's cookies stay on the worker, and one is held to a size. Where
//! a run says it answers isn't the window's to open, so what it is told is the preview's own address.

use std::pin::Pin;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use althar_kit::errors::LaunchRefusedWhy;
use althar_kit::js;
use althar_rt_store::ActError;
use althar_wire::generated::WorkerPreviewResponse;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use futures_util::future::BoxFuture;
use http_body_util::{BodyExt as _, Empty, LengthLimitError, Limited};
use hyper::body::Bytes;
use hyper::header::{
    ACCEPT_ENCODING, CONNECTION, CONTENT_ENCODING, CONTENT_TYPE, HOST, HeaderValue, LOCATION,
};
use hyper::{Method, Request, Response};
use hyper_util::rt::TokioIo;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use url::Url;

use super::Launches;
use super::places::{Facts, refused, refused_with};

/// How much of a page is read at most.
const MOST: usize = 8 * 1024 * 1024;
/// How much its headers are.
const MOST_HEADERS: usize = 16 * 1024;
const MOST_TYPE: usize = 512;
const MOST_PLACE: usize = 8_192;
/// How long a page is given.
const WITHIN: Duration = Duration::from_secs(20);
/// How many a run is asked for at once, its open connections among them.
const AT_ONCE: usize = 3;

/// A connection, both ways.
pub trait Duplex: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Duplex for T {}

/// Opens a connection to a port of a worker's loopback, where one of its runs answers. Dropped, it is given up.
pub trait OpensPreview: Send + Sync {
    fn open(&self, port: u16) -> BoxFuture<'static, std::io::Result<Box<dyn Duplex>>>;
}

/// How a run on a worker is read, for as long as it goes. Cloning it shares it.
#[derive(Clone)]
pub(super) struct Preview {
    pub open: Arc<dyn OpensPreview>,
    /// The port it answers on there, once it says.
    pub port: Arc<OnceLock<u16>>,
    pub requests: Arc<Semaphore>,
}

impl Preview {
    #[expect(
        dead_code,
        reason = "a run on a worker, which comes with workers, has one"
    )]
    pub fn new(open: Arc<dyn OpensPreview>) -> Self {
        Self {
            open,
            port: Arc::default(),
            requests: Arc::new(Semaphore::new(AT_ONCE)),
        }
    }
}

/// A page asked for.
#[derive(Clone, Debug)]
pub struct PageAsked {
    pub path: String,
    /// Its headers alone.
    pub head: bool,
}

/// Why a page couldn't be read: only for the log, as its window is told that nothing answered.
#[derive(Debug, thiserror::Error)]
pub enum Unread {
    #[error("Choose a path in this worker preview.")]
    Path,
    #[error("The preview sent an unsupported response.")]
    Unsupported,
    #[error("This preview response is too large.")]
    TooLarge,
    #[error("Nothing answered in time.")]
    Late,
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Http(#[from] hyper::Error),
    #[error(transparent)]
    Asked(#[from] hyper::http::Error),
}

/// The port a server of a run's says it answers on, where it is one of its own computer's loopback.
pub fn preview_port(address: &str) -> Option<u16> {
    let url = Url::parse(address).ok()?;
    port_of(&url)
}

fn port_of(url: &Url) -> Option<u16> {
    let loopback = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    (url.scheme() == "http" && loopback).then(|| url.port().unwrap_or(80))
}

/// Where a preview is, as its window opens it.
pub(super) fn preview_address(project_id: &str, launch_id: &str) -> String {
    format!("althar-preview://{launch_id}.{project_id}/")
}

/// Reads a page a run on a worker serves, over a connection opened for it alone.
pub async fn read_page(
    open: &dyn OpensPreview,
    port: u16,
    asked: &PageAsked,
) -> Result<WorkerPreviewResponse, Unread> {
    let path = &asked.path;
    let is_path = path.starts_with('/') && !path.starts_with("//") && !path.contains(['#', '\\']);
    if !is_path || path.chars().any(js::is_space) {
        return Err(Unread::Path);
    }
    let reading = async {
        let host = match port {
            80 => "127.0.0.1".to_owned(),
            port => format!("127.0.0.1:{port}"),
        };
        let method = if asked.head {
            Method::HEAD
        } else {
            Method::GET
        };
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header(HOST, host)
            .header(ACCEPT_ENCODING, "identity")
            .header(CONNECTION, "close")
            .body(Empty::<Bytes>::new())?;
        let socket = TokioIo::new(open.open(port).await?);
        let (mut sender, connection) = hyper::client::conn::http1::Builder::new()
            .max_buf_size(MOST_HEADERS)
            .handshake(socket)
            .await?;
        let mut page = std::pin::pin!(async {
            let response = sender.send_request(request).await?;
            page_of(response, port).await
        });
        // The connection is what moves the page along; over first, it has given all it had.
        tokio::select! {
            page = &mut page => return page,
            _ = connection => {}
        }
        page.await
    };
    match tokio::time::timeout(WITHIN, reading).await {
        Ok(page) => page,
        Err(_) => Err(Unread::Late),
    }
}

/// A header as text, each byte a character, as Node reads one.
fn text_of(header: &HeaderValue) -> String {
    header
        .as_bytes()
        .iter()
        .map(|byte| char::from(*byte))
        .collect()
}

async fn page_of(
    response: Response<hyper::body::Incoming>,
    port: u16,
) -> Result<WorkerPreviewResponse, Unread> {
    let status = response.status().as_u16();
    let headers = response.headers();
    let content_type =
        (headers.get(CONTENT_TYPE)).map_or_else(|| "application/octet-stream".to_owned(), text_of);
    let location = match headers.get(LOCATION).map(text_of) {
        None => None,
        Some(to) => Some(within(&to, port).ok_or(Unread::Unsupported)?),
    };
    let mut encodings = headers.get_all(CONTENT_ENCODING).iter();
    let encoded = encodings.any(|one| one.as_bytes() != b"identity");
    if !(200..=599).contains(&status) || js::length(&content_type) > MOST_TYPE || encoded {
        return Err(Unread::Unsupported);
    }
    let body = Limited::new(response.into_body(), MOST).collect().await;
    let body = body.map_err(|error| match error.downcast::<hyper::Error>() {
        Ok(error) => Unread::Http(*error),
        Err(error) if error.is::<LengthLimitError>() => Unread::TooLarge,
        Err(error) => Unread::Io(std::io::Error::other(error)),
    })?;
    Ok(WorkerPreviewResponse {
        status: status.into(),
        content_type,
        location,
        body_base64: STANDARD.encode(body.to_bytes()),
        extra: Default::default(),
    })
}

/// Where a page sends its reader, as a path of the same server; none where that is anywhere else.
fn within(to: &str, port: u16) -> Option<String> {
    let from = Url::parse(&format!("http://127.0.0.1:{port}")).ok()?;
    let to = from.join(to).ok()?;
    let signs_in = !to.username().is_empty() || to.password().is_some_and(|word| !word.is_empty());
    if port_of(&to) != Some(port) || signs_in {
        return None;
    }
    let mut path = to.path().to_owned();
    let parts = [('?', to.query()), ('#', to.fragment())];
    for (mark, part) in parts {
        if let Some(part) = part.filter(|part| !part.is_empty()) {
            path.push(mark);
            path.push_str(part);
        }
    }
    (js::length(&path) <= MOST_PLACE).then_some(path)
}

/// A connection to what a run on a worker serves, one of those it is asked for at once until it is dropped.
pub struct PreviewSocket {
    socket: Box<dyn Duplex>,
    _one_of: OwnedSemaphorePermit,
}

impl AsyncRead for PreviewSocket {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
        into: &mut ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        Pin::new(&mut self.socket).poll_read(context, into)
    }
}

impl AsyncWrite for PreviewSocket {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
        data: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        Pin::new(&mut self.socket).poll_write(context, data)
    }

    fn poll_flush(
        mut self: Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        Pin::new(&mut self.socket).poll_flush(context)
    }

    fn poll_shutdown(
        mut self: Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        Pin::new(&mut self.socket).poll_shutdown(context)
    }
}

/// The run is going, but nothing of it answered on its port on the worker: it hasn't started listening, or listens elsewhere.
fn unreached(port: u16) -> ActError {
    let facts = Facts {
        port: Some(port.into()),
        ..Default::default()
    };
    refused_with(LaunchRefusedWhy::PreviewUnreached, facts)
}

impl Launches {
    /// The preview of a run on a worker that goes and says where it answers.
    fn preview_of(&self, project_id: &str, id: &str) -> Result<(Preview, u16), ActError> {
        let launch = self.0.runs.get(id);
        let going = launch.filter(|launch| {
            let now = launch.now();
            launch.project_id == project_id && now.ended.is_none() && !now.stopped
        });
        let found = going.as_ref().and_then(|launch| {
            let preview = launch.preview.as_ref()?;
            let port = *preview.port.get()?;
            Some((preview.clone(), port))
        });
        found.ok_or_else(|| refused(LaunchRefusedWhy::PreviewStopped))
    }

    /// Reads a page of what a run on a worker serves.
    pub async fn preview(
        &self,
        (project_id, id): (&str, &str),
        asked: PageAsked,
    ) -> Result<WorkerPreviewResponse, ActError> {
        let (preview, port) = self.preview_of(project_id, id)?;
        // Never closed: it is waited for as long as it takes.
        let _one_of = preview.requests.acquire_owned().await;
        read_page(preview.open.as_ref(), port, &asked)
            .await
            .map_err(|error| {
                tracing::debug!(%error, port, "Could not read a worker’s preview");
                unreached(port)
            })
    }

    /// Opens a connection to what a run on a worker serves, as a page of it keeps one open.
    pub async fn preview_socket(
        &self,
        (project_id, id): (&str, &str),
    ) -> Result<PreviewSocket, ActError> {
        let (preview, port) = self.preview_of(project_id, id)?;
        let one_of = preview.requests.acquire_owned().await;
        let one_of = one_of.map_err(|_| refused(LaunchRefusedWhy::PreviewStopped))?;
        let socket = preview.open.open(port).await.map_err(|_| unreached(port))?;
        Ok(PreviewSocket {
            socket,
            _one_of: one_of,
        })
    }
}
