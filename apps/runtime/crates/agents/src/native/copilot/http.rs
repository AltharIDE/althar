//! Copilot over the network: the account's credential on each request, and nowhere else. It goes only to an address of
//! Copilot's own, and what is sent with it is in no error.

use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt as _;
use futures_util::future::BoxFuture;
use reqwest::header::{self, HeaderName, HeaderValue};
use reqwest::{Method, Request, Url};

use super::super::{Failed, Initiator};
use super::{CopilotInput, CopilotResponse, CopilotSend};
use crate::secret::Secret;
use crate::web::{NoReply, Web, bearer, header_value};

/// How long an answer's head has to come.
const ANSWERS_WITHIN: Duration = Duration::from_secs(45);

/// An account's way in to Copilot, as it stands now.
#[derive(Clone, Debug)]
pub struct Credential {
    /// The host it was signed in at.
    pub host: String,
    /// Where its Copilot is.
    pub api: String,
    /// Its token.
    pub token: Secret,
}

/// Keeps an account's credential and renews it: the runtime, in its store of secrets.
pub trait KeepsCredential: Send + Sync {
    /// It, good for a while yet.
    fn current(&self) -> BoxFuture<'static, Result<Credential, Failed>>;
}

/// The address of an account's Copilot, where it is one of Copilot's own: a credential goes nowhere else.
pub fn copilot_api(host: &str, endpoint: Option<&str>) -> Option<String> {
    let usual = match host {
        "github.com" => "https://api.githubcopilot.com".to_owned(),
        host => format!("https://copilot-api.{host}"),
    };
    let url = Url::parse(endpoint.unwrap_or(&usual)).ok()?;
    let name = url.host_str()?;
    let plain = url.scheme() == "https"
        && url.username().is_empty()
        && url.password().unwrap_or_default().is_empty()
        && url.port().is_none()
        && url.path() == "/"
        && url.query().unwrap_or_default().is_empty()
        && url.fragment().unwrap_or_default().is_empty();
    let owned = name.ends_with(".githubcopilot.com")
        || (host != "github.com" && name == format!("copilot-api.{host}"));
    (plain && owned).then(|| format!("https://{name}"))
}

/// Sends an account's requests over the network.
pub struct HttpCopilot {
    web: Web,
    version: String,
    credential: Arc<dyn KeepsCredential>,
}

impl HttpCopilot {
    /// Requests of this account's, from this version of Althar.
    pub fn new(web: &Web, version: &str, credential: Arc<dyn KeepsCredential>) -> Self {
        Self {
            web: web.clone(),
            version: version.to_owned(),
            credential,
        }
    }
}

fn request(
    path: &str,
    input: CopilotInput,
    version: &str,
    credential: &Credential,
) -> Result<Request, NoReply> {
    let api = copilot_api(&credential.host, Some(&credential.api)).ok_or(NoReply)?;
    let url = Url::parse(&format!("{api}{path}")).map_err(|_| NoReply)?;
    let method = match input.body {
        None => Method::GET,
        Some(_) => Method::POST,
    };
    let mut request = Request::new(method, url);
    let kind = if input.compaction {
        "conversation-compaction"
    } else {
        "conversation-agent"
    };
    let initiator = match input.initiator {
        Some(Initiator::User) => "user",
        Some(Initiator::Agent) | None => "agent",
    };
    let headers = request.headers_mut();
    let mut say = |name: &'static str, value: &'static str| {
        headers.insert(
            HeaderName::from_static(name),
            HeaderValue::from_static(value),
        );
    };
    say("accept", "application/json");
    say("content-type", "application/json");
    say("x-github-api-version", "2026-08-01");
    say("openai-intent", "conversation-edits");
    say("x-interaction-type", kind);
    say("x-initiator", initiator);
    if input.vision {
        say("copilot-vision-request", "true");
    }
    if path == "/v1/messages" {
        say("anthropic-version", "2023-06-01");
    }
    if let Some(session) = input.session_id.filter(|session| !session.is_empty()) {
        let name = HeaderName::from_static("x-interaction-id");
        headers.insert(name, header_value(&session)?);
    }
    headers.insert(
        header::USER_AGENT,
        header_value(&format!("Althar/{version}"))?,
    );
    headers.insert(header::AUTHORIZATION, bearer(&credential.token)?);
    *request.body_mut() = input.body.map(Into::into);
    Ok(request)
}

impl CopilotSend for HttpCopilot {
    fn send(
        &self,
        path: &'static str,
        input: CopilotInput,
    ) -> BoxFuture<'static, Result<CopilotResponse, Failed>> {
        let (web, version) = (self.web.clone(), self.version.clone());
        let credential = self.credential.current();
        Box::pin(async move {
            let credential = credential.await?;
            let sent = async {
                let request = request(path, input, &version, &credential)?;
                web.send(request).await
            };
            let answer = tokio::time::timeout(ANSWERS_WITHIN, sent).await;
            let answer = answer
                .map_err(|_| Failed::new(super::TOO_LATE))?
                .map_err(|NoReply| {
                    Failed::new(
                        "GitHub Copilot could not be reached. Check your connection and try again.",
                    )
                })?;
            let kind = answer.headers().get(header::CONTENT_TYPE);
            let kind = kind.map(|kind| String::from_utf8_lossy(kind.as_bytes()).into_owned());
            let status = answer.status().as_u16();
            // As `fetch` gives an answer whose status has no body.
            let body = (!matches!(status, 204 | 205 | 304)).then(|| {
                let chunks = answer.bytes_stream();
                chunks.map(|chunk| chunk.map_err(|_| NoReply)).boxed()
            });
            Ok(CopilotResponse {
                status,
                content_type: kind,
                body,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::copilot_api;

    #[test]
    fn a_credential_goes_to_copilots_own_addresses_alone() {
        let api = |endpoint| copilot_api("github.com", Some(endpoint));
        assert_eq!(
            copilot_api("github.com", None).as_deref(),
            Some("https://api.githubcopilot.com")
        );
        assert_eq!(
            api("https://api.business.githubcopilot.com/").as_deref(),
            Some("https://api.business.githubcopilot.com")
        );
        for wrong in [
            "http://api.githubcopilot.com",
            "https://githubcopilot.com",
            "https://api.githubcopilot.com.example.test",
            "https://api.githubcopilot.com:8443",
            "https://someone@api.githubcopilot.com",
            "https://api.githubcopilot.com/elsewhere",
            "https://api.githubcopilot.com/?to=elsewhere",
            "https://api.githubcopilot.com/#elsewhere",
            "https://copilot-api.work.example",
            "nowhere",
        ] {
            assert_eq!(api(wrong), None, "{wrong}");
        }
        assert_eq!(
            copilot_api("work.example", Some("https://copilot-api.work.example")).as_deref(),
            Some("https://copilot-api.work.example")
        );
    }
}
