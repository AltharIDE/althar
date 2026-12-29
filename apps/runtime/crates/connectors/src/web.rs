//! The network itself (`althar_web`) behind the crate's one door, `Fetch`. What a request carries, a token among it, is in
//! none of its errors.
//!
//! A redirect is followed here, by hand: what signs a request in goes only to the place it was for, and what a request
//! sends goes nowhere it wasn't sent.

use althar_web::{Web, within_origin};
use bytes::Bytes;
use futures_util::future::BoxFuture;
use futures_util::{StreamExt as _, TryStreamExt as _};
use reqwest::Method;
use reqwest::header::{self, HeaderName, HeaderValue};
use url::Url;

use crate::http::{
    CUT_OFF, Fetch, Headers, NoReply, REDIRECTS_FOLLOWED, Redirects, Request, Response, UNANSWERED,
    redirects,
};

/// The headers that say nothing of the account or the service, which go on with a request that leaves it.
const EVERYWHERE: &[&str] = &["user-agent", "accept"];

/// Sends a request once, whatever it is answered.
async fn once(web: &Web, request: &Request, url: &Url) -> Result<reqwest::Response, NoReply> {
    let method = Method::from_bytes(request.method.as_bytes()).map_err(|_| UNANSWERED)?;
    let mut sent = reqwest::Request::new(method, url.clone());
    for (name, value) in request.headers.iter() {
        let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| UNANSWERED)?;
        sent.headers_mut().insert(name, header_value(value)?);
    }
    if let Some(authorization) = &request.authorization {
        let mut value = header_value(authorization.told())?;
        value.set_sensitive(true);
        sent.headers_mut().insert(header::AUTHORIZATION, value);
    }
    *sent.body_mut() = request.body.clone().map(reqwest::Body::from);
    web.send(sent).await.map_err(|_| UNANSWERED)
}

async fn asked(web: &Web, mut request: Request) -> Result<Response, NoReply> {
    let mut at = Url::parse(&request.url).map_err(|_| UNANSWERED)?;
    for hop in 0.. {
        let answer = once(web, &request, &at).await?;
        let next = match request.redirects {
            Redirects::Manual => None,
            Redirects::Follow => next(&mut request, &at, &answer),
        };
        match next {
            None => return Ok(said(answer)),
            Some(_) if hop == REDIRECTS_FOLLOWED => break,
            Some(next) => at = next,
        }
    }
    Err(UNANSWERED)
}

impl Fetch for Web {
    fn fetch(&self, request: Request) -> BoxFuture<'_, Result<Response, NoReply>> {
        Box::pin(asked(self, request))
    }
}

/// Where an answer sends a request on to, and the request made what goes there: none where it stops here. One that leaves the
/// place it was for goes without what signs it in and without the service's own headers, and one that would take a body
/// along doesn't go at all.
fn next(request: &mut Request, at: &Url, answer: &reqwest::Response) -> Option<Url> {
    let status = answer.status().as_u16();
    if !redirects(status) {
        return None;
    }
    let location = answer.headers().get(header::LOCATION)?.to_str().ok()?;
    let to = at.join(location).ok()?;
    if !matches!(to.scheme(), "http" | "https") {
        return None;
    }
    let read = matches!(request.method.as_str(), "GET" | "HEAD");
    let becomes_a_read = !read && (status == 303 || (request.method == "POST" && status < 303));
    let within = within_origin(at, &to);
    if !within && !becomes_a_read && request.body.is_some() {
        return None;
    }
    if becomes_a_read {
        request.method = "GET".to_owned();
        request.body = None;
    }
    if !within {
        request.authorization = None;
        request.headers.keep(EVERYWHERE);
    }
    Some(to)
}

/// An answer, its body as it comes.
fn said(answer: reqwest::Response) -> Response {
    let mut headers = Headers::new();
    for (name, value) in answer.headers() {
        // As `fetch` reads one: each byte a character.
        let value: String = value
            .as_bytes()
            .iter()
            .map(|byte| char::from(*byte))
            .collect();
        headers.add(name.as_str(), value);
    }
    Response {
        status: answer.status().as_u16(),
        headers,
        body: answer.bytes_stream().map_err(|_| CUT_OFF).boxed(),
    }
}

/// A header's value, without the space around it, as `fetch` takes one; what can't be one sends no request.
fn header_value(text: &str) -> Result<HeaderValue, NoReply> {
    let text = text.trim_matches([' ', '\t', '\r', '\n']);
    HeaderValue::from_maybe_shared(Bytes::copy_from_slice(text.as_bytes())).map_err(|_| UNANSWERED)
}
