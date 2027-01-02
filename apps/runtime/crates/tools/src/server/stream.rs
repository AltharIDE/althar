//! An answer's body: a text whole, or server-sent events, each message as its request is answered, with a comment now
//! and then so nothing between the two takes a long call for a dead connection.

use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use bytes::Bytes;
use futures_util::StreamExt;
use futures_util::stream::BoxStream;
use hyper::body::{Body, Frame, SizeHint};
use tokio::sync::mpsc;
use tokio::time::{Instant, Interval, MissedTickBehavior, interval_at};
use tokio_util::sync::{CancellationToken, DropGuard};

use super::rpc::Id;

/// How often a stream with nothing to say says so.
const EVERY: Duration = Duration::from_secs(15);

fn alive() -> Interval {
    let mut alive = interval_at(Instant::now() + EVERY, EVERY);
    alive.set_missed_tick_behavior(MissedTickBehavior::Delay);
    alive
}

/// An answer passed on whose own server left it unfinished: its connection is cut, so nobody takes it for the whole.
#[derive(Clone, Copy, Debug, thiserror::Error)]
#[error("The answer was cut off.")]
pub(super) struct Cut;

pub(super) enum Answered {
    /// All of it, or nothing.
    Whole(Option<Bytes>),
    /// Each message as it comes, until the last.
    Events {
        messages: mpsc::UnboundedReceiver<String>,
        alive: Interval,
        /// Dropped with the body, as it ends or its client leaves: what waits on that hears it.
        _left: Option<DropGuard>,
        /// On a stream nothing is ever said on, what keeps it open.
        _open: Option<mpsc::UnboundedSender<String>>,
    },
    /// Another server's, as it comes.
    Passed(BoxStream<'static, Result<Bytes, Cut>>),
}

impl Answered {
    /// A stream, what its messages are said through, and what is cancelled once nobody reads it.
    pub(super) fn events() -> (Self, mpsc::UnboundedSender<String>, CancellationToken) {
        let (say, messages) = mpsc::unbounded_channel();
        let left = CancellationToken::new();
        let events = Self::Events {
            messages,
            alive: alive(),
            _left: Some(left.clone().drop_guard()),
            _open: None,
        };
        (events, say, left)
    }

    /// A stream a client listens on for what the server has to say by itself, which is nothing.
    pub(super) fn listening() -> Self {
        let (say, messages) = mpsc::unbounded_channel();
        Self::Events {
            messages,
            alive: alive(),
            _left: None,
            _open: Some(say),
        }
    }
}

impl Body for Answered {
    type Data = Bytes;
    type Error = Cut;

    fn poll_frame(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Cut>>> {
        let said = |text: String| Poll::Ready(Some(Ok(Frame::data(Bytes::from(text)))));
        match self.get_mut() {
            Self::Whole(body) => Poll::Ready(body.take().map(|body| Ok(Frame::data(body)))),
            Self::Passed(body) => {
                let next = body.poll_next_unpin(context);
                next.map(|next| next.map(|next| next.map(Frame::data)))
            }
            Self::Events {
                messages, alive, ..
            } => match messages.poll_recv(context) {
                Poll::Ready(Some(message)) => said(format!("event: message\ndata: {message}\n\n")),
                Poll::Ready(None) => Poll::Ready(None),
                Poll::Pending => match alive.poll_tick(context) {
                    Poll::Ready(_) => said(": keepalive\n\n".to_owned()),
                    Poll::Pending => Poll::Pending,
                },
            },
        }
    }

    fn is_end_stream(&self) -> bool {
        matches!(self, Self::Whole(None))
    }

    fn size_hint(&self) -> SizeHint {
        match self {
            Self::Whole(body) => {
                SizeHint::with_exact(body.as_ref().map_or(0, |body| body.len() as u64))
            }
            Self::Events { .. } | Self::Passed(_) => SizeHint::default(),
        }
    }
}

/// One POST's stream, as its requests are answered: closed once each has been, by its id.
pub(super) struct Replies(Mutex<Open>);

struct Open {
    /// None once it is closed: what is answered then goes nowhere.
    say: Option<mpsc::UnboundedSender<String>>,
    /// The ids still to be answered, each once however many requests carry it.
    waited: Vec<Id>,
}

impl Replies {
    pub(super) fn to(
        say: mpsc::UnboundedSender<String>,
        ids: impl Iterator<Item = Id>,
    ) -> Arc<Self> {
        let mut waited: Vec<Id> = Vec::new();
        for id in ids {
            if !waited.contains(&id) {
                waited.push(id);
            }
        }
        Arc::new(Self(Mutex::new(Open {
            say: Some(say),
            waited,
        })))
    }

    /// Answers a request, and closes the stream with the last of them.
    pub(super) fn answer(&self, id: &Id, message: String) {
        let mut open = (self.0.lock()).unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(say) = &open.say else {
            return;
        };
        // Its client may have left: a call goes on to its end all the same.
        let _ = say.send(message);
        open.waited.retain(|waited| waited != id);
        if open.waited.is_empty() {
            open.say = None;
        }
    }
}
