//! A stream as it is read, watched for the relay saying it is going away: HTTP/2's GOAWAY, which `h2` acts on and never tells
//! of. Only each frame's head is looked at, its kind and its length.

use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::Notify;

/// What an HTTP/2 client sends before its first frame.
const PREFACE: usize = 24;
const HEAD: usize = 9;
const GOAWAY: u8 = 7;

/// Follows the frames in a stream's bytes, however they are split.
struct Frames {
    /// Bytes still to pass over: the preface, then each frame's body.
    skip: usize,
    head: [u8; HEAD],
    have: usize,
}

impl Frames {
    /// Whether one of these bytes ends the head of a GOAWAY.
    fn going_away(&mut self, mut bytes: &[u8]) -> bool {
        let mut going = false;
        while !bytes.is_empty() {
            if self.skip > 0 {
                let passed = self.skip.min(bytes.len());
                self.skip -= passed;
                bytes = &bytes[passed..];
                continue;
            }
            let taken = (HEAD - self.have).min(bytes.len());
            self.head[self.have..self.have + taken].copy_from_slice(&bytes[..taken]);
            self.have += taken;
            bytes = &bytes[taken..];
            if self.have == HEAD {
                self.have = 0;
                let [a, b, c, kind, ..] = self.head;
                self.skip = u32::from_be_bytes([0, a, b, c]) as usize;
                going |= kind == GOAWAY;
            }
        }
        going
    }
}

/// A connection the relay's frames come on.
pub struct Watched<S> {
    inner: S,
    frames: Frames,
    going_away: Arc<Notify>,
}

impl<S> Watched<S> {
    /// `going_away` is told once the relay says it is.
    pub fn new(inner: S, going_away: Arc<Notify>) -> Self {
        let frames = Frames {
            skip: PREFACE,
            head: [0; HEAD],
            have: 0,
        };
        Self {
            inner,
            frames,
            going_away,
        }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Watched<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buffer.filled().len();
        let read = Pin::new(&mut self.inner).poll_read(context, buffer);
        if self.frames.going_away(&buffer.filled()[before..]) {
            self.going_away.notify_one();
        }
        read
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Watched<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(context, buffer)
    }

    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(context)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(context)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hears_a_goaway_however_the_bytes_are_split() {
        let mut said = vec![b'P'; PREFACE];
        // A body of sevens is no head.
        said.extend([0, 0, 12, 0, 0, 0, 0, 0, 1]);
        said.extend([GOAWAY; 12]);
        let quiet = said.len();
        said.extend([0, 0, 8, GOAWAY, 0, 0, 0, 0, 0]);
        said.extend([0; 8]);
        for size in [1, 2, 7, 64] {
            let mut watched = Watched::new((), Arc::default());
            let mut heard = Vec::new();
            for (at, piece) in said.chunks(size).enumerate() {
                if watched.frames.going_away(piece) {
                    heard.push(at * size + piece.len());
                }
            }
            assert_eq!(heard.len(), 1, "{size}");
            assert!(heard[0] > quiet && heard[0] >= quiet + HEAD, "{size}");
        }
    }
}
