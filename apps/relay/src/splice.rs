//! Joining a client's connection to its home's stream (PROTOCOL.md §4): the bytes the node already read go first,
//! then everything both ways until both sides are done.
//!
//! Each direction ends on its own: the end of one side's bytes half-closes the other (TCP `FIN`, HTTP/2
//! `END_STREAM`), and the other direction carries on. Any failure, a stream with no bytes either way for the idle
//! time, or the node closing, aborts both sides at once (TCP `RST`, HTTP/2 `RST_STREAM` `CANCEL`), so neither side
//! takes a cut-off connection for a finished one. Nothing is inspected or kept: bytes are only counted.

use std::{
    io,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::tcp::OwnedWriteHalf,
    time::Instant,
};
use tokio_util::sync::CancellationToken;

use crate::{h2io::H2Writer, limits::Throughput, metrics::Counter};

/// How much is read at once from either side.
const CHUNK: usize = 16 * 1024;

/// What a write side does when the splice is abandoned.
pub trait Abort {
    /// Ends the connection so the other end sees it was cut off, not finished.
    fn abort(&mut self);
}

impl Abort for OwnedWriteHalf {
    fn abort(&mut self) {
        // Closing with no linger sends RST. If it can't be set, the close is an ordinary FIN; TLS on top still
        // tells the client the connection was cut short.
        let _ = self.as_ref().set_zero_linger();
    }
}

impl Abort for H2Writer {
    fn abort(&mut self) {
        H2Writer::abort(self);
    }
}

/// A stream's limits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The most bytes a second in each direction.
    pub bytes_per_second: u64,
    /// How long a stream may go with no bytes either way.
    pub idle: Duration,
}

/// Which side of a splice something happened on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// The client's connection.
    Client,
    /// The home's stream.
    Home,
}

/// How a splice ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Ending {
    /// Both directions finished.
    Closed,
    /// No bytes either way for the idle time.
    Idle,
    /// The node, or the link, closed it.
    Cancelled,
    /// A side failed.
    Failed {
        /// Which side.
        side: Side,
        /// How.
        kind: io::ErrorKind,
    },
}

/// What a splice carried, and how it ended.
#[derive(Debug, PartialEq, Eq)]
pub struct Spliced {
    /// Bytes from the client to the home, the first bytes included.
    pub to_home: u64,
    /// Bytes from the home to the client.
    pub to_client: u64,
    /// How it ended.
    pub ending: Ending,
}

/// The counters a splice adds its bytes to as they pass.
#[derive(Clone, Copy, Debug)]
pub struct Meters<'a> {
    /// Bytes to the home.
    pub to_home: &'a Counter,
    /// Bytes to the client.
    pub to_client: &'a Counter,
}

/// When either direction last moved a byte, in milliseconds since the splice began.
struct Activity {
    start: Instant,
    last: AtomicU64,
}

impl Activity {
    fn touch(&self) {
        let elapsed = u64::try_from(self.start.elapsed().as_millis()).unwrap_or(u64::MAX);
        self.last.store(elapsed, Ordering::Relaxed);
    }

    /// Resolves once nothing has moved for `idle`.
    async fn idle(&self, idle: Duration) {
        loop {
            let last = self.start + Duration::from_millis(self.last.load(Ordering::Relaxed));
            let deadline = last + idle;
            if Instant::now() >= deadline {
                return;
            }
            tokio::time::sleep_until(deadline).await;
        }
    }
}

/// One direction: `first`, then whatever `from` sends, into `to`, ending `to` when `from` ends.
#[allow(clippy::too_many_arguments)]
async fn pump<R, W>(
    from: &mut R,
    to: &mut W,
    first: &[u8],
    limit: &mut Throughput,
    activity: &Activity,
    meter: &Counter,
    total: &AtomicU64,
    sides: (Side, Side),
) -> Result<(), (Side, io::Error)>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let (reading, writing) = sides;
    if !first.is_empty() {
        limit.take(first.len()).await;
        to.write_all(first)
            .await
            .map_err(|error| (writing, error))?;
        meter.add(first.len() as u64);
        total.fetch_add(first.len() as u64, Ordering::Relaxed);
        activity.touch();
    }
    let mut buffer = vec![0u8; CHUNK];
    loop {
        let count = from
            .read(&mut buffer)
            .await
            .map_err(|error| (reading, error))?;
        if count == 0 {
            return to.shutdown().await.map_err(|error| (writing, error));
        }
        activity.touch();
        limit.take(count).await;
        to.write_all(&buffer[..count])
            .await
            .map_err(|error| (writing, error))?;
        meter.add(count as u64);
        total.fetch_add(count as u64, Ordering::Relaxed);
        activity.touch();
    }
}

/// Joins a client to its home: `first` (what the node already read from the client) to the home, then both ways
/// until both are done, a side fails, the stream idles, or `cancel` fires.
#[allow(clippy::too_many_arguments)]
pub async fn splice<CR, CW, HR, HW>(
    mut client_read: CR,
    mut client_write: CW,
    mut home_read: HR,
    mut home_write: HW,
    first: &[u8],
    limits: Limits,
    meters: Meters<'_>,
    cancel: &CancellationToken,
) -> Spliced
where
    CR: AsyncRead + Unpin,
    CW: AsyncWrite + Abort + Unpin,
    HR: AsyncRead + Unpin,
    HW: AsyncWrite + Abort + Unpin,
{
    let activity = Activity {
        start: Instant::now(),
        last: AtomicU64::new(0),
    };
    let (to_home, to_client) = (AtomicU64::new(0), AtomicU64::new(0));
    let mut up_limit = Throughput::new(limits.bytes_per_second);
    let mut down_limit = Throughput::new(limits.bytes_per_second);
    let ending = {
        let up = pump(
            &mut client_read,
            &mut home_write,
            first,
            &mut up_limit,
            &activity,
            meters.to_home,
            &to_home,
            (Side::Client, Side::Home),
        );
        let down = pump(
            &mut home_read,
            &mut client_write,
            &[],
            &mut down_limit,
            &activity,
            meters.to_client,
            &to_client,
            (Side::Home, Side::Client),
        );
        tokio::pin!(up, down);
        let (mut up_done, mut down_done) = (false, false);
        loop {
            tokio::select! {
                result = &mut up, if !up_done => match result {
                    Ok(()) => up_done = true,
                    Err((side, error)) => break Ending::Failed { side, kind: error.kind() },
                },
                result = &mut down, if !down_done => match result {
                    Ok(()) => down_done = true,
                    Err((side, error)) => break Ending::Failed { side, kind: error.kind() },
                },
                () = activity.idle(limits.idle) => break Ending::Idle,
                () = cancel.cancelled() => break Ending::Cancelled,
            }
            if up_done && down_done {
                break Ending::Closed;
            }
        }
    };
    if ending != Ending::Closed {
        client_write.abort();
        home_write.abort();
    }
    Spliced {
        to_home: to_home.load(Ordering::Relaxed),
        to_client: to_client.load(Ordering::Relaxed),
        ending,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::h2io::{H2Reader, tests::stream};
    use tokio::io::{DuplexStream, ReadHalf, WriteHalf};

    /// A write side for in-memory tests, which records being aborted.
    struct Recorded {
        inner: WriteHalf<DuplexStream>,
        aborted: std::sync::Arc<std::sync::atomic::AtomicBool>,
    }

    impl Abort for Recorded {
        fn abort(&mut self) {
            self.aborted.store(true, Ordering::Relaxed);
        }
    }

    impl AsyncWrite for Recorded {
        fn poll_write(
            mut self: std::pin::Pin<&mut Self>,
            context: &mut std::task::Context<'_>,
            buffer: &[u8],
        ) -> std::task::Poll<io::Result<usize>> {
            std::pin::Pin::new(&mut self.inner).poll_write(context, buffer)
        }
        fn poll_flush(
            mut self: std::pin::Pin<&mut Self>,
            context: &mut std::task::Context<'_>,
        ) -> std::task::Poll<io::Result<()>> {
            std::pin::Pin::new(&mut self.inner).poll_flush(context)
        }
        fn poll_shutdown(
            mut self: std::pin::Pin<&mut Self>,
            context: &mut std::task::Context<'_>,
        ) -> std::task::Poll<io::Result<()>> {
            std::pin::Pin::new(&mut self.inner).poll_shutdown(context)
        }
    }

    /// One end of an in-memory client connection: the far end for the test, and the splice's read and write sides.
    fn client() -> (
        DuplexStream,
        ReadHalf<DuplexStream>,
        Recorded,
        std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) {
        let (far, near) = tokio::io::duplex(64 * 1024);
        let (read, write) = tokio::io::split(near);
        let aborted = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let recorded = Recorded {
            inner: write,
            aborted: aborted.clone(),
        };
        (far, read, recorded, aborted)
    }

    const FAST: Limits = Limits {
        bytes_per_second: 1 << 40,
        idle: Duration::from_secs(900),
    };

    struct Meter {
        to_home: Counter,
        to_client: Counter,
    }

    impl Meter {
        fn new() -> Self {
            Self {
                to_home: Counter::default(),
                to_client: Counter::default(),
            }
        }
        fn meters(&self) -> Meters<'_> {
            Meters {
                to_home: &self.to_home,
                to_client: &self.to_client,
            }
        }
    }

    #[tokio::test]
    async fn carries_the_first_bytes_then_both_ways_and_half_closes_each_on_its_own() {
        let ((home_read, home_write), (mut far_home_read, mut far_home_write)) =
            stream(1 << 20).await;
        let (mut far_client, client_read, client_write, aborted) = client();
        let meter = std::sync::Arc::new(Meter::new());
        let cancel = CancellationToken::new();
        let splice_meter = meter.clone();
        let task = tokio::spawn(async move {
            splice(
                client_read,
                client_write,
                home_read,
                home_write,
                b"hello",
                FAST,
                splice_meter.meters(),
                &cancel,
            )
            .await
        });
        // The client sends, then half-closes; the home still answers after that.
        assert!(far_client.write_all(b", home").await.is_ok());
        assert!(far_client.shutdown().await.is_ok());
        let mut at_home = Vec::new();
        assert!(far_home_read.read_to_end(&mut at_home).await.is_ok());
        assert_eq!(at_home, b"hello, home");
        assert!(far_home_write.write_all(b"hello, client").await.is_ok());
        assert!(far_home_write.shutdown().await.is_ok());
        let mut at_client = Vec::new();
        assert!(far_client.read_to_end(&mut at_client).await.is_ok());
        assert_eq!(at_client, b"hello, client");
        let Ok(spliced) = task.await else {
            panic!("the splice ends");
        };
        assert_eq!(
            spliced,
            Spliced {
                to_home: 11,
                to_client: 13,
                ending: Ending::Closed
            }
        );
        assert_eq!((meter.to_home.get(), meter.to_client.get()), (11, 13));
        assert!(!aborted.load(Ordering::Relaxed));
    }

    #[tokio::test]
    async fn a_reset_from_the_home_aborts_the_client() {
        let ((home_read, home_write), (_far_home_read, mut far_home_write)) = stream(1 << 20).await;
        let (_far_client, client_read, client_write, aborted) = client();
        let meter = Meter::new();
        let cancel = CancellationToken::new();
        far_home_write.abort();
        let spliced = splice(
            client_read,
            client_write,
            home_read,
            home_write,
            b"",
            FAST,
            meter.meters(),
            &cancel,
        )
        .await;
        assert_eq!(
            spliced.ending,
            Ending::Failed {
                side: Side::Home,
                kind: io::ErrorKind::ConnectionReset
            }
        );
        assert!(aborted.load(Ordering::Relaxed));
    }

    #[tokio::test]
    async fn a_client_that_vanishes_ends_the_homes_stream() {
        let ((home_read, home_write), (_far_home_read, mut far_home_write)) = stream(1 << 20).await;
        let (far_client, client_read, client_write, aborted) = client();
        let meter = std::sync::Arc::new(Meter::new());
        let splice_meter = meter.clone();
        let cancel = CancellationToken::new();
        let task = tokio::spawn(async move {
            splice(
                client_read,
                client_write,
                home_read,
                home_write,
                b"",
                FAST,
                splice_meter.meters(),
                &cancel,
            )
            .await
        });
        // The home keeps sending; the client goes away.
        let home = tokio::spawn(async move {
            loop {
                if far_home_write.write_all(&[0u8; CHUNK]).await.is_err() {
                    return true;
                }
            }
        });
        drop(far_client);
        let Ok(Ok(spliced)) = tokio::time::timeout(Duration::from_secs(5), task).await else {
            panic!("the splice ends");
        };
        assert!(
            matches!(
                spliced.ending,
                Ending::Failed {
                    side: Side::Client,
                    ..
                }
            ),
            "{spliced:?}"
        );
        assert!(aborted.load(Ordering::Relaxed));
        // The home hears that its stream is gone.
        let ended = tokio::time::timeout(Duration::from_secs(5), home).await;
        assert!(matches!(ended, Ok(Ok(true))), "{ended:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn closes_a_stream_with_no_bytes_either_way() {
        let (_far_client, client_read, client_write, aborted) = client();
        let (_far_home, home) = tokio::io::duplex(1024);
        let (home_read, home_write) = tokio::io::split(home);
        let home_aborted = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let home_write = Recorded {
            inner: home_write,
            aborted: home_aborted.clone(),
        };
        let meter = Meter::new();
        let cancel = CancellationToken::new();
        let start = Instant::now();
        let limits = Limits {
            bytes_per_second: 1 << 20,
            idle: Duration::from_secs(900),
        };
        let spliced = splice(
            client_read,
            client_write,
            home_read,
            home_write,
            b"",
            limits,
            meter.meters(),
            &cancel,
        )
        .await;
        assert_eq!(spliced.ending, Ending::Idle);
        assert!(Instant::now() - start >= Duration::from_secs(900));
        assert!(aborted.load(Ordering::Relaxed) && home_aborted.load(Ordering::Relaxed));
    }

    #[tokio::test(start_paused = true)]
    async fn activity_keeps_a_stream_open_past_the_idle_time() {
        let (mut far_client, client_read, client_write, _aborted) = client();
        let (mut far_home, home) = tokio::io::duplex(1024);
        let (home_read, home_write) = tokio::io::split(home);
        let home_write = Recorded {
            inner: home_write,
            aborted: Default::default(),
        };
        let cancel = CancellationToken::new();
        let stop = cancel.clone();
        let limits = Limits {
            bytes_per_second: 1 << 20,
            idle: Duration::from_secs(60),
        };
        let task = tokio::spawn(async move {
            let meter = Meter::new();
            splice(
                client_read,
                client_write,
                home_read,
                home_write,
                b"",
                limits,
                meter.meters(),
                &cancel,
            )
            .await
        });
        for _ in 0..5 {
            tokio::time::sleep(Duration::from_secs(50)).await;
            assert!(far_client.write_all(b"ping").await.is_ok());
            let mut echo = [0u8; 4];
            assert!(far_home.read_exact(&mut echo).await.is_ok());
        }
        stop.cancel();
        let Ok(spliced) = task.await else {
            panic!("the splice ends");
        };
        assert_eq!(spliced.ending, Ending::Cancelled);
        assert_eq!(spliced.to_home, 20);
    }

    #[tokio::test(start_paused = true)]
    async fn holds_each_direction_to_the_throughput_limit() {
        let (mut far_client, client_read, client_write, _aborted) = client();
        let (mut far_home, home) = tokio::io::duplex(1 << 20);
        let (home_read, home_write) = tokio::io::split(home);
        let home_write = Recorded {
            inner: home_write,
            aborted: Default::default(),
        };
        let limits = Limits {
            bytes_per_second: 1_000_000,
            idle: Duration::from_secs(900),
        };
        tokio::spawn(async move {
            let meter = Meter::new();
            let cancel = CancellationToken::new();
            splice(
                client_read,
                client_write,
                home_read,
                home_write,
                b"",
                limits,
                meter.meters(),
                &cancel,
            )
            .await
        });
        let start = Instant::now();
        let writer = tokio::spawn(async move {
            let _ = far_client.write_all(&vec![1u8; 3_000_000]).await;
            far_client
        });
        let mut received = vec![0u8; 3_000_000];
        assert!(far_home.read_exact(&mut received).await.is_ok());
        let took = Instant::now() - start;
        // Three megabytes at one a second, less the first burst.
        assert!(
            took >= Duration::from_millis(2_800) && took <= Duration::from_millis(3_100),
            "{took:?}"
        );
        let _ = writer.await;
    }

    #[test]
    fn a_reader_of_a_stream_is_an_async_read() {
        fn readable<T: AsyncRead + Unpin>() {}
        readable::<H2Reader>();
    }
}
