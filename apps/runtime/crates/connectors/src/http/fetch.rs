//! What goes over the network and what comes back: the one door every call of this crate leaves by, `Fetch`, which the
//! network itself stands behind (`web`), or a test's stand-in.

use std::fmt;

use bytes::Bytes;
use futures_util::StreamExt as _;
use futures_util::future::BoxFuture;
use futures_util::stream::{self, BoxStream};

use crate::secret::Secret;

/// The header that signs a request in.
pub const AUTHORIZATION: &str = "authorization";

/// Headers, by their names in small letters. Printed, they are their names alone.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Headers(Vec<(String, String)>);

impl fmt::Debug for Headers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list()
            .entries(self.0.iter().map(|(name, _)| name))
            .finish()
    }
}

impl Headers {
    /// None yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets one, in place of what it was, where it was.
    pub fn set(&mut self, name: &str, value: impl Into<String>) {
        let name = name.to_ascii_lowercase();
        match self.0.iter_mut().find(|(one, _)| *one == name) {
            Some(there) => there.1 = value.into(),
            None => self.0.push((name, value.into())),
        }
    }

    /// Adds one, beside any of its name.
    pub fn add(&mut self, name: &str, value: impl Into<String>) {
        self.0.push((name.to_ascii_lowercase(), value.into()));
    }

    /// Its value: all of them, a comma between, where it was sent more than once.
    pub fn get(&self, name: &str) -> Option<String> {
        let mut values = self.0.iter().filter(|(one, _)| one == name);
        let mut said = values.next()?.1.clone();
        for (_, more) in values {
            said.push_str(", ");
            said.push_str(more);
        }
        Some(said)
    }

    /// Whether it is there.
    pub fn has(&self, name: &str) -> bool {
        self.0.iter().any(|(one, _)| one == name)
    }

    /// Each, in order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
    }

    /// Takes every one out but these.
    pub fn keep(&mut self, names: &[&str]) {
        self.0.retain(|(name, _)| names.contains(&name.as_str()));
    }
}

impl<N: AsRef<str>, V: Into<String>> FromIterator<(N, V)> for Headers {
    fn from_iter<I: IntoIterator<Item = (N, V)>>(headers: I) -> Self {
        let mut all = Self::new();
        for (name, value) in headers {
            all.add(name.as_ref(), value);
        }
        all
    }
}

/// What a redirect does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Redirects {
    /// It is followed, signed in only while it stays where it was asked (`Web`).
    #[default]
    Follow,
    /// It is answered as itself.
    Manual,
}

/// A request. Printed, it says where it goes and never what it carries.
#[derive(Clone)]
pub struct Request {
    /// GET, POST and the like.
    pub method: String,
    /// Where it goes.
    pub url: String,
    /// What signs it in, apart from the rest, so nothing sends it on by going over the headers.
    pub authorization: Option<Secret>,
    /// Its other headers.
    pub headers: Headers,
    /// Its body.
    pub body: Option<Bytes>,
    /// What a redirect of it does.
    pub redirects: Redirects,
}

impl fmt::Debug for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // An address's query can name what a person looks for, and a storage's is its key.
        let address = self.url.split(['?', '#']).next().unwrap_or_default();
        f.debug_struct("Request")
            .field("method", &self.method)
            .field("url", &address)
            .field("headers", &self.headers)
            .finish_non_exhaustive()
    }
}

/// No answer, or one cut off. Its words are this crate's own, never an error of the network's, which can name what was sent.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct NoReply(pub &'static str);

/// Nothing answered.
pub const UNANSWERED: NoReply = NoReply("TypeError: fetch failed");

/// An answer that stopped before its end.
pub const CUT_OFF: NoReply = NoReply("TypeError: terminated");

/// An answer once its head has come.
pub struct Response {
    /// Its status.
    pub status: u16,
    /// Its headers.
    pub headers: Headers,
    /// Its body, as it comes.
    pub body: BoxStream<'static, Result<Bytes, NoReply>>,
}

impl Response {
    /// An answer that is all there.
    pub fn whole(status: u16, headers: Headers, body: impl Into<Bytes>) -> Self {
        let body: Bytes = body.into();
        let pieces = (!body.is_empty()).then_some(Ok(body));
        Self {
            status,
            headers,
            body: stream::iter(pieces).boxed(),
        }
    }

    /// Its body, to a limit: none where it is longer.
    pub async fn read(mut self, limit: usize) -> Result<Option<Vec<u8>>, NoReply> {
        let mut all = Vec::new();
        while let Some(piece) = self.body.next().await {
            let piece = piece?;
            if all.len() + piece.len() > limit {
                return Ok(None);
            }
            all.extend_from_slice(&piece);
        }
        Ok(Some(all))
    }
}

/// The way to the network. A call let go of is stopped, wherever it is.
pub trait Fetch: Send + Sync {
    /// Sends a request, and gives its answer once its head has come, whatever its status.
    fn fetch(&self, request: Request) -> BoxFuture<'_, Result<Response, NoReply>>;
}

/// Bytes as `TextDecoder` reads them: what isn't UTF-8 as the replacement character, and no mark of the byte order.
pub fn decoded(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    String::from_utf8_lossy(bytes).into_owned()
}
