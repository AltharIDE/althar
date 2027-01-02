//! What downloading asks of the network: an address, and its answer's body as it comes. A release is a file the public may
//! have, so nothing the person is signed in with goes with it, and an answer that sends elsewhere is followed.

use std::time::Duration;

use althar_kit::clock::SharedClock;
use althar_web::Web;
use futures_util::future::BoxFuture;
use futures_util::stream::{BoxStream, unfold};
use reqwest::header::{HeaderName, HeaderValue, LOCATION};
use reqwest::{Method, Request, Url};

/// How often an answer that sends elsewhere is followed, as `fetch` does.
const FOLLOWED: usize = 20;

/// What the network answered.
pub struct Answer {
    /// Its status.
    pub status: u16,
    /// How long its body is, where it says.
    pub length: Option<u64>,
    /// Its body, piece by piece; what stopped it, where something did.
    pub body: BoxStream<'static, Result<Vec<u8>, String>>,
}

impl Answer {
    /// Whether it is what was asked for.
    pub fn is_ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// Asks for public files: the network, or a test's.
pub trait Downloads: Send + Sync {
    /// Asks for one. Let go of, or its body, nothing more of it comes.
    fn get<'a>(
        &'a self,
        url: &'a str,
        headers: &'a [(&'static str, &'static str)],
    ) -> BoxFuture<'a, Result<Answer, String>>;
}

/// Whether an answer from `from` may send on to `to`: never from an address nothing between can change to one it can.
fn may_follow(from: &Url, to: &Url) -> bool {
    to.scheme() == "https" || (to.scheme() == "http" && from.scheme() == "http")
}

impl Downloads for Web {
    fn get<'a>(
        &'a self,
        url: &'a str,
        headers: &'a [(&'static str, &'static str)],
    ) -> BoxFuture<'a, Result<Answer, String>> {
        Box::pin(async move {
            let mut at = Url::parse(url).map_err(|_| "its address isn't one".to_owned())?;
            for _ in 0..=FOLLOWED {
                let mut request = Request::new(Method::GET, at.clone());
                for (name, value) in headers {
                    let name = HeaderName::from_static(name);
                    let value = HeaderValue::from_static(value);
                    request.headers_mut().insert(name, value);
                }
                let answer = self
                    .send(request)
                    .await
                    .map_err(|error| error.to_string())?;
                let status = answer.status().as_u16();
                let sent_on = matches!(status, 301 | 302 | 303 | 307 | 308);
                let next = answer.headers().get(LOCATION).filter(|_| sent_on);
                let Some(next) = next else {
                    return Ok(Answer {
                        status,
                        length: answer.content_length(),
                        body: body_of(answer),
                    });
                };
                let next = next.to_str().ok().and_then(|next| at.join(next).ok());
                at = next
                    .filter(|next| may_follow(&at, next))
                    .ok_or("it was sent on to an address that can't be followed")?;
            }
            Err("it was sent on too often".to_owned())
        })
    }
}

fn body_of(answer: reqwest::Response) -> BoxStream<'static, Result<Vec<u8>, String>> {
    let pieces = unfold(Some(answer), |answer| async move {
        let mut answer = answer?;
        match answer.chunk().await {
            Ok(Some(piece)) => Some((Ok(piece.to_vec()), Some(answer))),
            Ok(None) => None,
            // Said without its address: a release's is signed for a while.
            Err(error) => Some((Err(error.without_url().to_string()), None)),
        }
    });
    Box::pin(pieces)
}

/// What `work` came to within `bound` of the runtime's clock; none where it took longer, and is let go of.
pub(crate) async fn within<T>(
    clock: &SharedClock,
    bound: Duration,
    work: impl Future<Output = T>,
) -> Option<T> {
    tokio::select! {
        done = work => Some(done),
        () = clock.sleep(bound) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_an_answer_only_to_where_nothing_between_can_change_it() {
        let url = |text: &str| Url::parse(text).unwrap();
        let secure = url("https://github.com/a");
        assert!(may_follow(&secure, &url("https://objects.example/a")));
        assert!(!may_follow(&secure, &url("http://github.com/a")));
        assert!(!may_follow(
            &url("http://127.0.0.1/a"),
            &url("file:///etc/passwd")
        ));
        assert!(may_follow(
            &url("http://127.0.0.1/a"),
            &url("http://127.0.0.1/b")
        ));
    }
}
