//! A stream's chunks, as a caller takes them: each it takes is acknowledged, which lets the workspace send the next, and
//! dropping it stops the stream there.

use std::pin::Pin;
use std::task::{Context, Poll};

use futures_lite::Stream;

use crate::ApiError;
use crate::transport::StreamChunks;

/// A stream's chunks, each the values the workspace sent together, until it ends or fails. Dropping it stops the stream.
#[must_use = "a stream runs until it's dropped"]
pub struct Subscription<T> {
    state: State<T>,
}

enum State<T> {
    Live {
        chunks: StreamChunks<T>,
        ended: bool,
    },
    Refused(Option<Box<ApiError>>),
}

impl<T> Subscription<T> {
    pub(crate) fn live(chunks: StreamChunks<T>) -> Self {
        Subscription {
            state: State::Live {
                chunks,
                ended: false,
            },
        }
    }

    /// A stream refused before it started: it fails with the refusal, then ends.
    pub fn refused(error: Box<ApiError>) -> Self {
        Subscription {
            state: State::Refused(Some(error)),
        }
    }

    /// The next chunk; `None` once the stream has ended.
    pub async fn next_chunk(&mut self) -> Option<Result<Vec<T>, Box<ApiError>>> {
        std::future::poll_fn(|context| self.poll_chunk(context)).await
    }

    fn poll_chunk(
        &mut self,
        context: &mut Context<'_>,
    ) -> Poll<Option<Result<Vec<T>, Box<ApiError>>>> {
        match &mut self.state {
            State::Live { chunks, ended } => {
                if *ended {
                    return Poll::Ready(None);
                }
                let polled = chunks.poll_chunk(context);
                if let Poll::Ready(None) = polled {
                    *ended = true;
                }
                polled
            }
            State::Refused(error) => Poll::Ready(error.take().map(Err)),
        }
    }
}

impl<T> Stream for Subscription<T> {
    type Item = Result<Vec<T>, Box<ApiError>>;

    fn poll_next(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.get_mut().poll_chunk(context)
    }
}

impl<T> Drop for Subscription<T> {
    fn drop(&mut self) {
        if let State::Live {
            chunks,
            ended: false,
        } = &mut self.state
        {
            chunks.stop();
        }
    }
}
