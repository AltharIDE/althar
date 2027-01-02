//! Length-prefixed frames on a byte stream, as `@althar/transport-node`'s `streamPort` reads and writes them: four bytes
//! of length, big-endian, then the body, the wire's JSON. A frame is never empty, and never longer than the side reading
//! it allows: a connection that sends one is closed, as `streamPort` closes it.

use std::io;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// The longest frame after a connection has said who it is: the API's largest message, a message's images, with room
/// for the wire's own (`MAX_SOCKET_FRAME`).
pub const MAX_FRAME: usize = 96 * 1024 * 1024;
/// The longest frame while a connection says who it is, before anything says it may send more (`AUTH_FRAME_LIMIT`).
pub const AUTH_FRAME_LIMIT: usize = 16 * 1024;
/// Frames shorter than this go out in one write, with their length.
const ONE_WRITE: usize = 64 * 1024;

/// Reads the next frame, of at most `limit` bytes: `None` where the stream ended between frames.
///
/// Not cancel-safe: a frame half read is lost if the future is dropped, so a connection reads its frames in one future
/// that lives as long as it does.
pub async fn read_frame<R: AsyncRead + Unpin>(
    reader: &mut R,
    limit: usize,
) -> io::Result<Option<Vec<u8>>> {
    let mut length = [0u8; 4];
    let mut have = 0;
    while have < length.len() {
        let read = reader.read(&mut length[have..]).await?;
        if read == 0 {
            return if have == 0 {
                Ok(None)
            } else {
                Err(io::ErrorKind::UnexpectedEof.into())
            };
        }
        have += read;
    }
    let length = u32::from_be_bytes(length) as usize;
    if length == 0 || length > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("a frame of {length} bytes, past {limit}"),
        ));
    }
    // One allocation, however many pieces the peer sends it in.
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body).await?;
    Ok(Some(body))
}

/// Writes a frame, and flushes it.
pub async fn write_frame<W: AsyncWrite + Unpin>(writer: &mut W, body: &[u8]) -> io::Result<()> {
    let length = u32::try_from(body.len())
        .ok()
        .filter(|length| *length > 0)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "a frame that can't be sent"))?;
    if body.len() < ONE_WRITE {
        let mut frame = Vec::with_capacity(body.len() + 4);
        frame.extend_from_slice(&length.to_be_bytes());
        frame.extend_from_slice(body);
        writer.write_all(&frame).await?;
    } else {
        writer.write_all(&length.to_be_bytes()).await?;
        writer.write_all(body).await?;
    }
    writer.flush().await
}

/// A connection's frames as they come, each a message's wire JSON: `None` once no more will.
#[allow(async_fn_in_trait)] // Each is used at a type the caller names, which says whether its future may be sent.
pub trait Incoming {
    async fn next(&mut self) -> io::Result<Option<Vec<u8>>>;
}

/// The way a connection's frames go out.
#[allow(async_fn_in_trait)] // As `Incoming`.
pub trait Outgoing {
    async fn send(&mut self, body: Vec<u8>) -> io::Result<()>;
    /// Nothing more goes: said to the other side where there is a way to.
    async fn close(&mut self);
}

/// The frames of a stream that is one connection's own.
pub struct Frames<R>(pub R);

impl<R: AsyncRead + Unpin> Incoming for Frames<R> {
    async fn next(&mut self) -> io::Result<Option<Vec<u8>>> {
        read_frame(&mut self.0, MAX_FRAME).await
    }
}

/// The frames out on a stream that is one connection's own.
pub struct FramesOut<W>(pub W);

impl<W: AsyncWrite + Unpin> Outgoing for FramesOut<W> {
    async fn send(&mut self, body: Vec<u8>) -> io::Result<()> {
        write_frame(&mut self.0, &body).await
    }

    async fn close(&mut self) {
        let _ = self.0.shutdown().await;
    }
}
