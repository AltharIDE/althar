//! Google's revocation status list of Android's attestation keys (packages/runtime/src/api/clients/androidRevocations.ts;
//! developer.android.com/privacy-and-security/security-key-attestation, "Certificate revocation status list"): the serial
//! numbers of the certificates it no longer vouches for, revoked or suspended. It is read again only as an enrollment begins,
//! and none waits for it: the phone answers moments later, and is checked against the list read by then, or the last one read,
//! or none where none was ever read.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_kit::background::{Background, Scope};
use althar_kit::clock::SharedClock;
use althar_web::Web;
use futures_util::future::BoxFuture;
use reqwest::{Method, Request, Url, header};
use serde_json::Value;

const STATUS: &str = "https://android.googleapis.com/attestation/status";
/// How long a list read is kept as fresh: what its Cache-Control says (a day, now), between an hour and a day.
const LEAST: i64 = 60 * 60_000;
const MOST: i64 = 24 * 60 * 60_000;
/// Far more than the list is (190 KB, now): one larger is not Google's.
const LARGEST: usize = 16 * 1024 * 1024;
const WITHIN: Duration = Duration::from_secs(20);

/// The list as it came: its text, and what its Cache-Control says.
#[derive(Clone, Debug, Default)]
pub struct Listed {
    pub text: String,
    pub cache_control: Option<String>,
}

/// Reads the list, or says why it couldn't.
pub type ReadsList = Arc<dyn Fn() -> BoxFuture<'static, Result<Listed, String>> + Send + Sync>;

/// Google's own list, over the network.
pub fn from_google(web: Web) -> ReadsList {
    Arc::new(move || {
        let web = web.clone();
        Box::pin(async move {
            // The network's own time, which a clock moved by hand doesn't hold up.
            let read = tokio::time::timeout(WITHIN, asked(&web)).await;
            read.unwrap_or_else(|_| Err("it took too long".to_owned()))
        })
    })
}

async fn asked(web: &Web) -> Result<Listed, String> {
    let address = Url::parse(STATUS).map_err(|error| error.to_string())?;
    let sent = web.send(Request::new(Method::GET, address)).await;
    let mut answer = sent.map_err(|error| error.to_string())?;
    if !answer.status().is_success() {
        return Err(format!("it answered {}", answer.status().as_u16()));
    }
    let cache_control = answer.headers().get(header::CACHE_CONTROL);
    let cache_control = cache_control.and_then(|said| said.to_str().ok().map(str::to_owned));
    let mut text = Vec::new();
    while let Some(piece) =
        (answer.chunk().await).map_err(|error| error.without_url().to_string())?
    {
        text.extend_from_slice(&piece);
        if text.len() > LARGEST {
            return Err("it is too large".to_owned());
        }
    }
    Ok(Listed {
        text: String::from_utf8_lossy(&text).into_owned(),
        cache_control,
    })
}

/// The serial numbers a list names; none where it isn't one.
fn revoked_in(text: &str) -> Option<HashSet<String>> {
    let list: Value = serde_json::from_str(text).ok()?;
    let is_serial = |serial: &str| {
        !serial.is_empty()
            && serial
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    };
    // Every entry is one it doesn't vouch for, revoked or suspended: an entry of another status is kept as one too.
    let named = (list.get("entries")?.as_object()?.iter())
        .filter(|(serial, entry)| is_serial(serial) && entry.get("status").is_some());
    Some(named.map(|(serial, _)| serial.clone()).collect())
}

/// How long a list is fresh, as its Cache-Control says.
fn fresh_for(cache_control: Option<&str>) -> i64 {
    let age = cache_control.and_then(|said| {
        said.match_indices("max-age=").find_map(|(at, name)| {
            let said = &said[at + name.len()..];
            let digits = said.bytes().take_while(u8::is_ascii_digit).count();
            // One too large to hold is far more than it is kept for.
            (digits > 0).then(|| said[..digits].parse().unwrap_or(i64::MAX))
        })
    });
    age.map_or(MOST, |seconds| {
        seconds.saturating_mul(1000).clamp(LEAST, MOST)
    })
}

struct Held {
    serials: HashSet<String>,
    read_at: i64,
    until: i64,
}

#[derive(Default)]
struct Kept {
    held: Option<Held>,
    reading: bool,
}

struct Shared {
    reads: ReadsList,
    clock: SharedClock,
    background: Background,
    scope: Scope,
    kept: Mutex<Kept>,
}

/// The list as last read. Cloning it shares it.
#[derive(Clone)]
pub struct Revocations(Arc<Shared>);

/// Which of a chain's serial numbers the list names, and when it was read, where it was.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub revoked: Vec<String>,
    pub read_at: Option<i64>,
}

/// Read no more, however the reading ended.
struct Reading(Revocations);

impl Drop for Reading {
    fn drop(&mut self) {
        self.0.kept().reading = false;
    }
}

impl Revocations {
    pub fn new(reads: ReadsList, background: &Background, scope: Scope) -> Self {
        Self(Arc::new(Shared {
            reads,
            clock: background.clock().clone(),
            background: background.clone(),
            scope,
            kept: Mutex::default(),
        }))
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        // Each change of it is whole before the lock is let go of.
        self.0.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reads the list again where it is old, in the background: an enrollment is coming.
    pub fn freshen(&self) {
        let now = self.0.clock.now_millis();
        {
            let mut kept = self.kept();
            if kept.reading || kept.held.as_ref().is_some_and(|held| now < held.until) {
                return;
            }
            kept.reading = true;
        }
        let reading = Reading(self.clone());
        let background = &self.0.background;
        background.fork("AndroidRevocations.read", &self.0.scope, async move {
            if let Err(why) = reading.0.read().await {
                tracing::warn!(
                    why,
                    "Could not read Google’s attestation revocation list; going on with the last read"
                );
            }
        });
    }

    async fn read(&self) -> Result<(), String> {
        let Listed {
            text,
            cache_control,
        } = (self.0.reads)().await?;
        let serials = revoked_in(&text).ok_or("it is not one")?;
        let read_at = self.0.clock.now_millis();
        tracing::info!(
            revoked = serials.len(),
            "Read Google’s attestation revocation list"
        );
        self.kept().held = Some(Held {
            serials,
            read_at,
            until: read_at + fresh_for(cache_control.as_deref()),
        });
        Ok(())
    }

    /// Which of these serial numbers the list read last names.
    pub fn revoked(&self, serials: &[String]) -> Found {
        let kept = self.kept();
        let Some(held) = &kept.held else {
            return Found::default();
        };
        let named = serials
            .iter()
            .filter(|serial| held.serials.contains(*serial));
        Found {
            revoked: named.cloned().collect(),
            read_at: Some(held.read_at),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_names_serials_whatever_it_says_of_them() {
        let list = r#"{"entries":{"0a":{"status":"REVOKED"},"b1":{"status":null},"0B":{"status":"REVOKED"},"c":{},"d":null,"e":7}}"#;
        let named = revoked_in(list).unwrap();
        assert_eq!(named, HashSet::from(["0a".to_owned(), "b1".to_owned()]));
        for not in ["", "null", "{}", r#"{"entries":[]}"#, r#"{"entries":null}"#] {
            assert_eq!(revoked_in(not), None, "{not}");
        }
    }

    #[test]
    fn a_list_is_fresh_between_an_hour_and_a_day() {
        for (said, kept) in [
            (None, MOST),
            (Some("no-store"), MOST),
            (Some("public, max-age=7200"), 7_200_000),
            (Some("max-age=0"), LEAST),
            (Some("max-age=, max-age=99999999999999999999"), MOST),
        ] {
            assert_eq!(fresh_for(said), kept, "{said:?}");
        }
    }
}
