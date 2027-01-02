//! The person's servers over HTTP, as `rmcp` asks for them: by the person's proxy, never past it; followed only within
//! the server's own origin, so what signs a request in goes nowhere else; and with no error that says an address, which
//! can hold a key. A session isn't deleted as it ends, as the TypeScript's client leaves it to the server.

use std::collections::HashMap;
use std::sync::Arc;

use futures_util::StreamExt as _;
use futures_util::stream::BoxStream;
use reqwest::header::{HeaderName, HeaderValue};
use rmcp::model::ClientJsonRpcMessage;
use rmcp::transport::streamable_http_client::{
    SseError, StreamableHttpClient, StreamableHttpError, StreamableHttpPostResponse,
    StreamableHttpResponseLimits,
};
use sse_stream::Sse;

use althar_web::{NoReply, Web};

type Headers = HashMap<HeaderName, HeaderValue>;
type Refused = StreamableHttpError<NoReply>;
type Events = BoxStream<'static, Result<Sse, SseError>>;

/// What asks a server.
#[derive(Clone)]
pub(super) struct ServerWeb(pub Web);

/// The same failure, without what the network's own says.
fn quiet(error: StreamableHttpError<reqwest::Error>) -> Refused {
    use StreamableHttpError as E;
    match error {
        E::Client(_) => E::Client(NoReply),
        E::Sse(error) => E::Sse(quiet_event(error)),
        E::Io(error) => E::Io(error),
        E::HttpStatus(error) => E::HttpStatus(error),
        E::UnexpectedEndOfStream => E::UnexpectedEndOfStream,
        // `HTTP 418 I'm a teapot: …`: what follows is the server's page.
        E::UnexpectedServerResponse(said) => {
            let status = said.split_once(": ").map_or(&*said, |(status, _)| status);
            E::UnexpectedServerResponse(status.to_owned().into())
        }
        E::ResponseBodyTooLarge { max_size } => E::ResponseBodyTooLarge { max_size },
        E::UnexpectedContentType(kind) => E::UnexpectedContentType(kind),
        E::ServerDoesNotSupportSse => E::ServerDoesNotSupportSse,
        E::ServerDoesNotSupportDeleteSession => E::ServerDoesNotSupportDeleteSession,
        E::TokioJoinError(error) => E::TokioJoinError(error),
        E::Deserialize(error) => E::Deserialize(error),
        E::TransportChannelClosed => E::TransportChannelClosed,
        E::MissingSessionIdInResponse => E::MissingSessionIdInResponse,
        E::AuthRequired(error) => E::AuthRequired(error),
        E::InsufficientScope(error) => E::InsufficientScope(error),
        E::ReservedHeaderConflict(name) => E::ReservedHeaderConflict(name),
        E::SessionExpired => E::SessionExpired,
        E::SessionRecoveryTimeout => E::SessionRecoveryTimeout,
        E::ReinitializationFailed(error) => E::ReinitializationFailed(error),
        E::ControlRequestTimeout => E::ControlRequestTimeout,
        _ => E::Client(NoReply),
    }
}

fn quiet_event(error: SseError) -> SseError {
    match error {
        SseError::Body(_) => SseError::Body(Box::new(NoReply)),
        error => error,
    }
}

fn quiet_events(events: Events) -> Events {
    events.map(|event| event.map_err(quiet_event)).boxed()
}

impl ServerWeb {
    async fn client(&self, uri: &str) -> Result<reqwest::Client, Refused> {
        let client = self.0.client_within_origin(uri).await;
        client.map_err(StreamableHttpError::Client)
    }
}

impl StreamableHttpClient for ServerWeb {
    type Error = NoReply;

    async fn post_message(
        &self,
        uri: Arc<str>,
        message: ClientJsonRpcMessage,
        session: Option<Arc<str>>,
        auth: Option<String>,
        headers: Headers,
    ) -> Result<StreamableHttpPostResponse, Refused> {
        let limits = StreamableHttpResponseLimits::default();
        self.post_message_with_response_limits(uri, message, session, auth, headers, limits)
            .await
    }

    async fn post_message_with_response_limits(
        &self,
        uri: Arc<str>,
        message: ClientJsonRpcMessage,
        session: Option<Arc<str>>,
        auth: Option<String>,
        headers: Headers,
        limits: StreamableHttpResponseLimits,
    ) -> Result<StreamableHttpPostResponse, Refused> {
        let client = self.client(&uri).await?;
        let answer = client
            .post_message_with_response_limits(uri, message, session, auth, headers, limits)
            .await;
        Ok(match answer.map_err(quiet)? {
            StreamableHttpPostResponse::Sse(events, session) => {
                StreamableHttpPostResponse::Sse(quiet_events(events), session)
            }
            answer => answer,
        })
    }

    async fn delete_session(
        &self,
        _uri: Arc<str>,
        _session: Arc<str>,
        _auth: Option<String>,
        _headers: Headers,
    ) -> Result<(), Refused> {
        Ok(())
    }

    async fn get_stream(
        &self,
        uri: Arc<str>,
        session: Option<Arc<str>>,
        last_event: Option<String>,
        auth: Option<String>,
        headers: Headers,
    ) -> Result<Events, Refused> {
        let client = self.client(&uri).await?;
        let events = client
            .get_stream(uri, session, last_event, auth, headers)
            .await;
        events.map(quiet_events).map_err(quiet)
    }
}
