//! The admin port, private to the operator: `/metrics` in Prometheus's text format, `/healthz` while the process
//! runs, and `/readyz` while it takes new connections, which fails the moment it starts to drain.

use std::{convert::Infallible, sync::Arc, time::Duration};

use bytes::Bytes;
use http::{Method, Request, Response, StatusCode, header};
use http_body_util::Full;
use hyper::{body::Incoming, service::service_fn};
use hyper_util::rt::TokioIo;
use tokio::{net::TcpListener, sync::Semaphore};
use tracing::warn;

use crate::node::Node;

/// Admin connections served at once.
const MAX_CONNECTIONS: usize = 64;
/// The longest an admin connection is held.
const CONNECTION_TIME: Duration = Duration::from_secs(30);

/// Serves the admin port until the node stops.
pub async fn serve(node: Arc<Node>, listener: TcpListener) {
    let open = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    loop {
        let accepted = tokio::select! {
            accepted = listener.accept() => accepted,
            () = node.stop.cancelled() => return,
        };
        let socket = match accepted {
            Ok((socket, _)) => socket,
            Err(error) => {
                warn!(%error, "accepting an admin connection failed");
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        let Ok(permit) = open.clone().try_acquire_owned() else {
            continue;
        };
        let node = node.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let service = service_fn(move |request| {
                let node = node.clone();
                async move { Ok::<_, Infallible>(answer(&node, &request)) }
            });
            let connection = hyper::server::conn::http1::Builder::new()
                .keep_alive(true)
                .serve_connection(TokioIo::new(socket), service);
            let _ = tokio::time::timeout(CONNECTION_TIME, connection).await;
        });
    }
}

fn answer(node: &Node, request: &Request<Incoming>) -> Response<Full<Bytes>> {
    let text = |status: StatusCode, body: String| {
        Response::builder()
            .status(status)
            .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
            .body(Full::new(Bytes::from(body)))
            .unwrap_or_default()
    };
    if request.method() != Method::GET {
        return text(StatusCode::METHOD_NOT_ALLOWED, "GET only\n".to_owned());
    }
    match request.uri().path() {
        "/metrics" => {
            let response = text(StatusCode::OK, node.render_metrics());
            let (mut parts, body) = response.into_parts();
            if let Ok(kind) = "text/plain; version=0.0.4; charset=utf-8".parse() {
                parts.headers.insert(header::CONTENT_TYPE, kind);
            }
            Response::from_parts(parts, body)
        }
        "/healthz" => text(StatusCode::OK, "ok\n".to_owned()),
        "/readyz" if node.lifecycle.ready() => text(StatusCode::OK, "ready\n".to_owned()),
        "/readyz" => text(StatusCode::SERVICE_UNAVAILABLE, "draining\n".to_owned()),
        _ => text(StatusCode::NOT_FOUND, "not found\n".to_owned()),
    }
}
