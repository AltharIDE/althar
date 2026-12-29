//! GitHub as Althar asks it for a skill: its REST API and its raw file host, with no token, so files come from the raw
//! host, which GitHub doesn't count against the API's hourly allowance.

use althar_web::{Web, header_value, within_origin};
use reqwest::header::{ACCEPT, LOCATION};
use reqwest::{Method, Request, Response, Url};
use serde::de::DeserializeOwned;

use crate::errors::{SkillError, refused};

/// As much as is read of an answer that isn't a file: a large repository's whole tree is a few megabytes.
const MOST: usize = 32 * 1024 * 1024;

/// How many redirects are followed: GitHub sends a renamed repository's on to where it is now.
const REDIRECTS: usize = 5;

const JSON: &str = "application/vnd.github+json";

const MISSING: &str = "not found (or private, which Althar does not install from yet)";

/// GitHub, and where it is.
#[derive(Clone)]
pub struct GitHub {
    web: Web,
    api: String,
    raw: String,
}

/// A path as it is said to a person: without what it asks.
fn said(path: &str) -> &str {
    path.split('?').next().unwrap_or(path)
}

pub(super) fn missing(what: &str) -> SkillError {
    refused(format!("GitHub {what}: {MISSING}"))
}

impl GitHub {
    pub fn new(web: Web) -> Self {
        Self::at(
            web,
            "https://api.github.com",
            "https://raw.githubusercontent.com",
        )
    }

    /// One whose two hosts are elsewhere, as a test's are.
    pub fn at(web: Web, api: impl Into<String>, raw: impl Into<String>) -> Self {
        Self {
            web,
            api: api.into(),
            raw: raw.into(),
        }
    }

    /// The answer to an address, wherever on its own host it is sent on to: none where it can't be reached.
    async fn sent(&self, address: &str, accept: &str) -> Option<Response> {
        let mut at = Url::parse(address).ok()?;
        for _ in 0..=REDIRECTS {
            let mut request = Request::new(Method::GET, at.clone());
            let headers = request.headers_mut();
            headers.insert(ACCEPT, header_value(accept).ok()?);
            headers.insert("x-github-api-version", header_value("2022-11-28").ok()?);
            let answer = self.web.send(request).await.ok()?;
            let on = answer.headers().get(LOCATION);
            let on = on.filter(|_| matches!(answer.status().as_u16(), 301 | 302 | 303 | 307 | 308));
            let Some(on) = on else {
                return Some(answer);
            };
            let on = at.join(on.to_str().ok()?).ok()?;
            if !within_origin(&at, &on) {
                return None;
            }
            at = on;
        }
        None
    }

    /// A response, or none where GitHub has nothing there: no such repository, path, or commit for a ref.
    async fn attempt(
        &self,
        base: &str,
        path: &str,
        accept: &str,
    ) -> Result<Option<Response>, SkillError> {
        let Some(answer) = self.sent(&format!("{base}{path}"), accept).await else {
            let why = "Althar couldn't reach it (fetch failed)";
            return Err(refused(format!("GitHub {}: {why}", said(path))));
        };
        let what = match answer.status().as_u16() {
            404 | 422 => return Ok(None),
            200..=299 => return Ok(Some(answer)),
            403 | 429 => "GitHub is asking Althar to slow down; try again in a while".to_owned(),
            status => format!("HTTP {status}"),
        };
        Err(refused(format!("GitHub {}: {what}", said(path))))
    }

    /// An answer's body, no longer than `most`: one that is, is let go of.
    async fn body(mut answer: Response, path: &str, most: usize) -> Result<Vec<u8>, SkillError> {
        let mut body = Vec::new();
        let gone = |why: &str| refused(format!("GitHub {}: {why}", said(path)));
        while let Some(part) =
            (answer.chunk().await).map_err(|_| gone("the answer didn't arrive (terminated)"))?
        {
            if body.len() + part.len() > most {
                return Err(gone(&format!("an answer larger than {most} bytes")));
            }
            body.extend_from_slice(&part);
        }
        Ok(body)
    }

    /// What the API says at a path, as JSON, where it has something there.
    pub(super) async fn json<T: DeserializeOwned>(
        &self,
        path: &str,
    ) -> Result<Option<T>, SkillError> {
        let Some(answer) = self.attempt(&self.api, path, JSON).await? else {
            return Ok(None);
        };
        let body = Self::body(answer, path, MOST).await?;
        serde_json::from_slice(&body).map(Some).map_err(|error| {
            let why = format!("an answer Althar couldn't read ({error})");
            refused(format!("GitHub {}: {why}", said(path)))
        })
    }

    /// The commit the API names at a path, as it says it, where it names one.
    pub(super) async fn commit(&self, path: &str) -> Result<Option<String>, SkillError> {
        let accept = "application/vnd.github.sha";
        let Some(answer) = self.attempt(&self.api, path, accept).await? else {
            return Ok(None);
        };
        let body = Self::body(answer, path, MOST).await?;
        Ok(Some(String::from_utf8_lossy(&body).into_owned()))
    }

    /// A file from the raw host.
    pub(super) async fn file(&self, path: &str, most: usize) -> Result<Vec<u8>, SkillError> {
        let answer = self.attempt(&self.raw, path, "*/*").await?;
        let answer = answer.ok_or_else(|| missing(said(path)))?;
        Self::body(answer, path, most).await
    }
}
