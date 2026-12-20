//! Length-prefixed frames on a byte stream, as `@althar/transport-node`'s `streamPort` writes them: four bytes of length,
//! big-endian, then the body, the wire's JSON. A frame is never empty, and never longer than the side reading it allows.

use std::io;

use futures_lite::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// The longest frame after a connection is signed in: the API's largest message, a message's images, with room for the
/// wire's own.
pub const MAX_FRAME: usize = 96 * 1024 * 1024;
/// The longest frame while a connection says who it is, before anything says it may send more.
pub const AUTH_FRAME_LIMIT: usize = 16 * 1024;
/// Frames shorter than this go out in one write, with their length.
const ONE_WRITE: usize = 64 * 1024;

/// Reads the next frame, of at most `limit` bytes: `None` where the stream ended between frames.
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
    // One allocation, whatever pieces the peer sends it in.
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
