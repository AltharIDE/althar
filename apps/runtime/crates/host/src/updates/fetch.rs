//! Getting a release (apps/host/src/updates/network.ts): over HTTPS alone, no more of it than it is known to be, and tried
//! again where what failed may pass. What failed is said in a line its operator reads, and in full in the journal.

use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::Path;
use std::time::Duration;

use althar_rt_reach::encoded::hex;
use althar_web::{Unanswered, Web, Why as NoAnswer};
use futures_util::StreamExt as _;
use futures_util::future::BoxFuture;
use futures_util::stream::{BoxStream, unfold};
use reqwest::header::{ACCEPT_ENCODING, CONTENT_LENGTH, LOCATION, USER_AGENT};
use reqwest::{Method, Request, Url};
use sha2::{Digest as _, Sha256};

use super::release::{Archive, MAX_ARCHIVE_BYTES, https_url};
use crate::config::error::{Code, HostError, Hosted};

/// How often an answer that sends elsewhere is followed.
const FOLLOWED: usize = 5;
/// How long between tries: three in all.
const AGAIN: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(4)];
/// How long a try at a manifest may take.
const MANIFEST_WITHIN: Duration = Duration::from_secs(30);
const KEPT: &str = "The installed release is unchanged.";

/// What an address answered.
pub struct Answer {
    pub status: u16,
    /// Where it sends on to.
    pub location: Option<String>,
    /// How long it says its body is, as it says it.
    pub length: Option<String>,
    /// How many requests it says are left to this computer.
    pub left: Option<String>,
    pub body: BoxStream<'static, Result<Vec<u8>, Unanswered>>,
}

/// Asks for a public file, with nobody's sign-in, and follows nothing: the network, or a test's.
pub trait Fetches: Send + Sync {
    fn get(&self, url: Url) -> BoxFuture<'_, Result<Answer, Unanswered>>;
}

impl Fetches for Web {
    fn get(&self, url: Url) -> BoxFuture<'_, Result<Answer, Unanswered>> {
        let mut request = Request::new(Method::GET, url);
        let headers = [
            (ACCEPT_ENCODING, "identity"),
            (USER_AGENT, "Althar-host-updater/1"),
        ];
        for (name, value) in headers {
            let value = reqwest::header::HeaderValue::from_static(value);
            request.headers_mut().insert(name, value);
        }
        Box::pin(async move {
            let answer = self.try_send(request).await?;
            let header = |name: &str| {
                let value = answer.headers().get(name)?;
                Some(String::from_utf8_lossy(value.as_bytes()).into_owned())
            };
            Ok(Answer {
                status: answer.status().as_u16(),
                location: header(LOCATION.as_str()),
                length: header(CONTENT_LENGTH.as_str()),
                left: header("x-ratelimit-remaining"),
                body: Box::pin(unfold(Some(answer), async |answer| {
                    let mut answer = answer?;
                    match answer.chunk().await {
                        Ok(Some(piece)) => Some((Ok(piece.to_vec()), Some(answer))),
                        Ok(None) => None,
                        Err(error) => Some((Err(error.into()), None)),
                    }
                })),
            })
        })
    }
}

/// Why a try didn't come through.
#[derive(Clone, Copy)]
enum Why {
    Lookup,
    Connect,
    Slow,
    Partway,
    Unexpected,
    Status(u16),
    Limited,
}

struct Failed {
    why: Why,
    host: String,
    /// What failed exactly, for the journal.
    raw: String,
}

impl Failed {
    fn new(why: Why, host: &str, raw: impl Into<String>) -> Self {
        Self {
            why,
            host: host.to_owned(),
            raw: raw.into(),
        }
    }

    /// As the network said it; `started` once something of it came.
    fn of(error: Unanswered, host: &str, started: bool) -> Self {
        let why = match (error.why, started) {
            (NoAnswer::Lookup, _) => Why::Lookup,
            (NoAnswer::Slow, _) => Why::Slow,
            (NoAnswer::Connect, true) => Why::Partway,
            (NoAnswer::Connect, false) => Why::Connect,
        };
        Self::new(why, host, error.said)
    }

    /// A lookup, a connection, a slow answer or a server's own trouble may pass.
    fn may_pass(&self) -> bool {
        match self.why {
            Why::Lookup | Why::Connect | Why::Slow => true,
            Why::Status(status) => status >= 500,
            Why::Partway | Why::Unexpected | Why::Limited => false,
        }
    }

    fn said(&self) -> String {
        let host = &self.host;
        match self.why {
            Why::Lookup => format!("DNS didn’t answer for {host}. {KEPT}"),
            Why::Connect => format!("Couldn’t connect to {host}. {KEPT}"),
            Why::Slow => format!("{host} took too long to answer. {KEPT}"),
            Why::Partway => format!("The download from {host} stopped partway. {KEPT}"),
            Why::Limited => format!(
                "{host} is limiting requests from this computer. Try again in an hour. {KEPT}"
            ),
            Why::Status(status) => format!("{host} answered with HTTP {status}. {KEPT}"),
            Why::Unexpected => {
                format!("What {host} sent isn’t an update this host takes. {KEPT}")
            }
        }
    }
}

/// What stopped a try: the network, or what was done with what came.
enum Stopped {
    Network(Failed),
    Here(HostError),
}

impl From<Failed> for Stopped {
    fn from(failed: Failed) -> Self {
        Self::Network(failed)
    }
}

/// An address's host, with its port where that isn't its scheme's own.
fn host_of(url: &Url) -> String {
    let host = url.host_str().unwrap_or_default();
    match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    }
}

/// What an address answers, sent on from one HTTPS address to another where it says so; and whose answer it is.
async fn answer(url: &str, fetches: &dyn Fetches) -> Result<(Answer, String), Stopped> {
    let mut at = https_url(url).map_err(Stopped::Here)?;
    for _ in 0..=FOLLOWED {
        let host = host_of(&at);
        let got = fetches.get(at.clone()).await;
        let got = got.map_err(|error| Failed::of(error, &host, false))?;
        if matches!(got.status, 301 | 302 | 303 | 307 | 308) {
            let Some(next) = got.location else {
                let raw = format!("HTTP {} without a location", got.status);
                return Err(Failed::new(Why::Unexpected, &host, raw).into());
            };
            let joined = at.join(&next).ok();
            at = joined
                .and_then(|next| https_url(next.as_str()).ok())
                .ok_or_else(|| {
                    let next: String = next.chars().take(200).collect();
                    let raw = format!("redirected to a non-HTTPS address: {next}");
                    Failed::new(Why::Unexpected, &host, raw)
                })?;
            continue;
        }
        if !(200..300).contains(&got.status) {
            let limited =
                got.status == 429 || (got.status == 403 && got.left.as_deref() == Some("0"));
            let why = if limited {
                Why::Limited
            } else {
                Why::Status(got.status)
            };
            let status = reqwest::StatusCode::from_u16(got.status).ok();
            let named = status.and_then(|status| status.canonical_reason());
            let named = named.map_or_else(String::new, |named| format!(" {named}"));
            let raw = format!("HTTP {}{named} from {at}", got.status);
            return Err(Failed::new(why, &host, raw).into());
        }
        return Ok((got, host));
    }
    Err(Failed::new(Why::Unexpected, &host_of(&at), "more than 5 redirects").into())
}

/// One try: what comes given to `takes` as it does, and never more than `most` of it.
async fn bounded(
    url: &str,
    most: u64,
    fetches: &dyn Fetches,
    started: &mut bool,
    takes: &mut (dyn FnMut(&[u8]) -> Hosted<()> + Send),
) -> Result<u64, Stopped> {
    let (mut got, host) = answer(url, fetches).await?;
    let unexpected = |raw: String| Failed::new(Why::Unexpected, &host, raw);
    let declared = match &got.length {
        None => None,
        Some(length) => {
            let digits = !length.is_empty() && length.bytes().all(|byte| byte.is_ascii_digit());
            let number = length.parse::<u64>().ok().filter(|_| digits);
            let length: String = length.chars().take(40).collect();
            let raw = || unexpected(format!("content-length {length} over {most}"));
            Some(number.filter(|number| *number <= most).ok_or_else(raw)?)
        }
    };
    let mut received = 0;
    while let Some(piece) = got.body.next().await {
        let piece = piece.map_err(|error| Failed::of(error, &host, true))?;
        received += piece.len() as u64;
        if received > most {
            return Err(unexpected(format!("more than {most} bytes")).into());
        }
        *started = true;
        takes(&piece).map_err(Stopped::Here)?;
    }
    if let Some(declared) = declared.filter(|declared| *declared != received) {
        let raw = format!("received {received} of {declared} bytes");
        return Err(Failed::new(Why::Partway, &host, raw).into());
    }
    Ok(received)
}

/// Writes what failed exactly to the updater's journal, without what an address asks with.
fn journal(url: &str, raw: &str) {
    let url = url.split('?').next().unwrap_or_default();
    let _ = writeln!(std::io::stderr(), "Host update: {url}: {raw}");
}

/// Tries up to three times, while what failed may pass and nothing of it was kept yet, each try `within` its own time.
async fn tried(
    url: &str,
    most: u64,
    within: Duration,
    fetches: &dyn Fetches,
    takes: &mut (dyn FnMut(&[u8]) -> Hosted<()> + Send),
) -> Hosted<u64> {
    let mut waits = AGAIN.iter();
    loop {
        let mut started = false;
        let attempt = bounded(url, most, fetches, &mut started, takes);
        let failed = match tokio::time::timeout(within, attempt).await {
            Ok(Ok(received)) => return Ok(received),
            Ok(Err(Stopped::Here(error))) => return Err(error),
            Ok(Err(Stopped::Network(failed))) => failed,
            Err(_) => {
                let host = Url::parse(url).map(|url| host_of(&url)).unwrap_or_default();
                Failed::new(Why::Slow, &host, "it took too long")
            }
        };
        let again = waits.next().filter(|_| failed.may_pass() && !started);
        let trying = if again.is_some() {
            "; trying again"
        } else {
            ""
        };
        journal(url, &format!("{}{trying}", failed.raw));
        let Some(again) = again else {
            return Err(HostError::new(Code::UpdateUnavailable, failed.said()));
        };
        tokio::time::sleep(*again).await;
    }
}

/// What an address holds, of `most` bytes at most.
pub async fn update_bytes(url: &str, most: u64, fetches: &dyn Fetches) -> Hosted<Vec<u8>> {
    let mut held = Vec::new();
    let mut takes = |piece: &[u8]| {
        held.extend_from_slice(piece);
        Ok(())
    };
    tried(url, most, MANIFEST_WITHIN, fetches, &mut takes).await?;
    Ok(held)
}

/// How long one try at an archive may take: three minutes, or as long as it takes at 128 KiB a second where that is longer.
pub fn download_time(bytes: u64) -> Duration {
    Duration::from_secs(bytes.div_ceil(131_072).max(180))
}

fn unsaved(url: &str, error: &std::io::Error) -> HostError {
    journal(url, &error.to_string());
    HostError::new(
        Code::UpdateUnavailable,
        format!("The release couldn’t be saved on this computer. {KEPT}"),
    )
}

/// Gets a release's archive into a new file of this account's alone, as it comes; gone again where it isn't the one its
/// manifest names. Nothing that is there is ever written over. `progress` hears how many bytes came so far.
pub async fn download_release(
    archive: &Archive,
    to: &Path,
    fetches: &dyn Fetches,
    progress: &mut (dyn FnMut(u64) + Send),
) -> Hosted<()> {
    let url = &archive.url;
    if archive.bytes < 1 || archive.bytes > MAX_ARCHIVE_BYTES {
        let words = format!("The release is larger than a host update may be. {KEPT}");
        return Err(HostError::new(Code::UpdateUnavailable, words));
    }
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(to).map_err(|error| unsaved(url, &error))?;
    // Gone again, however this ends, until it is whole.
    let mut partly = Partly(Some(to));
    let mut sum = Sha256::new();
    let mut so_far = 0;
    let mut takes = |piece: &[u8]| {
        sum.update(piece);
        file.write_all(piece)
            .map_err(|error| unsaved(url, &error))?;
        so_far += piece.len() as u64;
        progress(so_far);
        Ok(())
    };
    let within = download_time(archive.bytes);
    let received = tried(url, archive.bytes, within, fetches, &mut takes).await?;
    let sum = hex(&sum.finalize());
    if received != archive.bytes || sum != archive.sha256 {
        return Err(HostError::new(
            Code::ReleaseRejected,
            "The downloaded host release does not match its authenticated digest and size. It will not be installed.",
        ));
    }
    file.sync_all().map_err(|error| unsaved(url, &error))?;
    partly.0 = None;
    Ok(())
}

struct Partly<'a>(Option<&'a Path>);

impl Drop for Partly<'_> {
    fn drop(&mut self) {
        if let Some(path) = self.0 {
            let _ = std::fs::remove_file(path);
        }
    }
}
