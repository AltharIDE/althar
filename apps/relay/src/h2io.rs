//! One HTTP/2 stream as a byte pipe: what it receives as something to read, what it sends as something to write.
//! Every relayed connection runs through these, on a link or between nodes.
//!
//! Flow control holds both ways. A read gives its bytes' window back only once they've been taken, so a peer can
//! have no more in flight than the stream's window; a write waits for window before it sends, so nothing piles up
//! in memory behind a slow peer. A write side dropped before it finished resets the stream (`CANCEL`), so a pipe
//! that fails never looks like one that ended cleanly.

use std::{
    io,
    pin::Pin,
    task::{Context, Poll, ready},
};

use bytes::Bytes;
use h2::{Reason, RecvStream, SendStream};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

/// The most sent as one write: one DATA frame's worth at HTTP/2's default frame size.
const MAX_WRITE: usize = 16 * 1024;

/// What a stream receives, as something to read.
#[derive(Debug)]
pub struct H2Reader {
    recv: RecvStream,
    pending: Bytes,
}

impl H2Reader {
    /// Reads from `recv`.
    pub fn new(recv: RecvStream) -> Self {
        Self {
            recv,
            pending: Bytes::new(),
        }
    }
}

/// An HTTP/2 error as an I/O error: a reset reads as the connection reset, so a cancelled stream is never taken
/// for one that ended.
pub fn io_error(error: h2::Error) -> io::Error {
    if error.is_io() {
        return error
            .into_io()
            .unwrap_or_else(|| io::Error::other("HTTP/2 I/O error"));
    }
    if error.is_reset() || error.is_go_away() {
        return io::Error::new(io::ErrorKind::ConnectionReset, error);
    }
    io::Error::other(error)
}

impl AsyncRead for H2Reader {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = &mut *self;
        while this.pending.is_empty() {
            match ready!(this.recv.poll_data(context)) {
                // END_STREAM: the other side is done sending.
                None => return Poll::Ready(Ok(())),
                // An empty DATA frame carries nothing; read on.
                Some(Ok(data)) => this.pending = data,
                Some(Err(error)) => return Poll::Ready(Err(io_error(error))),
            }
        }
        let count = this.pending.len().min(buffer.remaining());
        buffer.put_slice(&this.pending.split_to(count));
        // Only now may the peer send these bytes' worth again. A failure here means the stream is already gone,
        // which the next read reports.
        let _ = this.recv.flow_control().release_capacity(count);
        Poll::Ready(Ok(()))
    }
}

/// What a stream sends, as something to write.
#[derive(Debug)]
pub struct H2Writer {
    send: SendStream<Bytes>,
    finished: bool,
}

impl H2Writer {
    /// Writes to `send`.
    pub fn new(send: SendStream<Bytes>) -> Self {
        Self {
            send,
            finished: false,
        }
    }

    /// Resets the stream with `CANCEL`, unless it already ended.
    pub fn abort(&mut self) {
        if !self.finished {
            self.finished = true;
            self.send.send_reset(Reason::CANCEL);
        }
    }
}

impl AsyncWrite for H2Writer {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &[u8],
    ) -> Poll<io::Result<usize>> {
        if buffer.is_empty() {
            return Poll::Ready(Ok(0));
        }
        if self.finished {
            return Poll::Ready(Err(io::ErrorKind::BrokenPipe.into()));
        }
        let want = buffer.len().min(MAX_WRITE);
        self.send.reserve_capacity(want);
        let available = match self.send.capacity() {
            0 => match ready!(self.send.poll_capacity(context)) {
                Some(Ok(available)) => available,
                Some(Err(error)) => return Poll::Ready(Err(io_error(error))),
                // The stream can send no more: it was reset, or the connection went away.
                None => return Poll::Ready(Err(io::ErrorKind::BrokenPipe.into())),
            },
            available => available,
        };
        let count = available.min(want);
        self.send
            .send_data(Bytes::copy_from_slice(&buffer[..count]), false)
            .map_err(io_error)?;
        Poll::Ready(Ok(count))
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        // The connection's own task writes what was sent; there is nothing held here.
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        if !self.finished {
            self.finished = true;
            self.send.send_data(Bytes::new(), true).map_err(io_error)?;
        }
        Poll::Ready(Ok(()))
    }
}

impl Drop for H2Writer {
    fn drop(&mut self) {
        self.abort();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use http::{Method, Request, Response, StatusCode};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// A pipe's two ends, each a reader and a writer.
    pub(crate) type Ends = ((H2Reader, H2Writer), (H2Reader, H2Writer));

    /// One CONNECT stream between an HTTP/2 client and server over an in-memory pipe, both connections driven by
    /// tasks of their own: the client's reader and writer, and the server's.
    pub(crate) async fn stream(window: u32) -> Ends {
        let (client_io, server_io) = tokio::io::duplex(64 * 1024);
        let server = tokio::spawn(async move {
            h2::server::Builder::new()
                .initial_window_size(window)
                .initial_connection_window_size(window)
                .handshake::<_, Bytes>(server_io)
                .await
        });
        let Ok((sender, connection)) = h2::client::Builder::new()
            .initial_window_size(window)
            .initial_connection_window_size(window)
            .handshake::<_, Bytes>(client_io)
            .await
        else {
            panic!("client handshake");
        };
        tokio::spawn(connection);
        let Ok(Ok(mut server)) = server.await else {
            panic!("server handshake");
        };
        let Ok(mut sender) = sender.ready().await else {
            panic!("ready to send");
        };
        let request = Request::builder()
            .method(Method::CONNECT)
            .uri("h-0f3a9c2e5b7d4e8a9c217d4e5f6a8b90.eu.althar-relay.net:443")
            .body(())
            .unwrap_or_default();
        let Ok((response, client_send)) = sender.send_request(request, false) else {
            panic!("send a request");
        };
        let Some(Ok((request, mut respond))) = server.accept().await else {
            panic!("accept a request");
        };
        let Ok(server_send) = respond.send_response(Response::new(()), false) else {
            panic!("respond");
        };
        let server_recv = request.into_body();
        tokio::spawn(async move { while server.accept().await.is_some() {} });
        let Ok(response) = response.await else {
            panic!("a response");
        };
        assert_eq!(response.status(), StatusCode::OK);
        (
            (
                H2Reader::new(response.into_body()),
                H2Writer::new(client_send),
            ),
            (H2Reader::new(server_recv), H2Writer::new(server_send)),
        )
    }

    #[tokio::test]
    async fn carries_bytes_both_ways_within_the_window_and_ends_cleanly() {
        let ((mut client_read, mut client_write), (mut server_read, mut server_write)) =
            stream(65_535).await;
        // Four windows' worth one way: it only gets through if reading gives the window back.
        let sent: Vec<u8> = (0..262_144u32).map(|index| (index % 251) as u8).collect();
        let expected = sent.clone();
        let writer = tokio::spawn(async move {
            let written = client_write.write_all(&sent).await;
            let shut = client_write.shutdown().await;
            (written.is_ok() && shut.is_ok(), client_write)
        });
        let mut received = Vec::new();
        assert!(server_read.read_to_end(&mut received).await.is_ok());
        assert_eq!(received, expected);
        let Ok((true, _client_write)) = writer.await else {
            panic!("the client wrote everything");
        };
        assert!(server_write.write_all(b"and back").await.is_ok());
        assert!(server_write.shutdown().await.is_ok());
        let mut back = Vec::new();
        assert!(client_read.read_to_end(&mut back).await.is_ok());
        assert_eq!(back, b"and back");
        // Writing after the end is refused.
        assert!(server_write.write_all(b"more").await.is_err());
    }

    #[tokio::test]
    async fn a_writer_dropped_unfinished_resets_the_stream() {
        let ((_client_read, client_write), (mut server_read, _server_write)) = stream(65_535).await;
        drop(client_write);
        let mut received = Vec::new();
        let result = server_read.read_to_end(&mut received).await;
        assert_eq!(
            result.err().map(|error| error.kind()),
            Some(io::ErrorKind::ConnectionReset)
        );
    }

    #[tokio::test]
    async fn a_write_waits_for_window_and_fails_once_the_peer_resets() {
        let ((_client_read, mut client_write), (server_read, server_write)) = stream(65_535).await;
        // Nobody reads: the first window goes out, then writing waits.
        let blocked = tokio::time::timeout(
            std::time::Duration::from_millis(200),
            client_write.write_all(&[7u8; 200_000]),
        )
        .await;
        assert!(blocked.is_err());
        drop(server_read);
        drop(server_write);
        let failed = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            client_write.write_all(&[7u8; 200_000]),
        )
        .await;
        assert!(matches!(failed, Ok(Err(_))), "{failed:?}");
    }
}
