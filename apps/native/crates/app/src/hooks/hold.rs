//! What the window sends the runtime, held as a runtime too busy to answer would leave it, until a spec lets it go
//! (e2e/support.ts, `holdRuntime`): what the runtime sends still arrives.

use std::io;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::task::{Context, Poll};

use futures_lite::{AsyncWrite, AsyncWriteExt as _};

static HOLDING: AtomicBool = AtomicBool::new(false);
/// The one call held, by its name; none, and all that is sent is.
static ONLY: Mutex<Option<String>> = Mutex::new(None);
/// Each connection's writer, to send what it held once let go.
static WRITERS: Mutex<Vec<Weak<dyn LetsGo>>> = Mutex::new(Vec::new());

fn held<T: ?Sized>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

trait LetsGo: Send + Sync {
    fn let_go(&self) -> io::Result<()>;
}

struct Kept<W> {
    writer: W,
    held: Vec<u8>,
}

impl<W: AsyncWrite + Unpin + Send> LetsGo for Mutex<Kept<W>> {
    fn let_go(&self) -> io::Result<()> {
        let mut kept = held(self);
        let sends = std::mem::take(&mut kept.held);
        async_io::block_on(async {
            kept.writer.write_all(&sends).await?;
            kept.writer.flush().await
        })
    }
}

/// The window's end of its connection, which keeps what is written while it is held.
pub struct Holds<W>(Arc<Mutex<Kept<W>>>);

impl<W: AsyncWrite + Unpin + Send + 'static> Holds<W> {
    pub fn over(writer: W) -> Holds<W> {
        let kept = Arc::new(Mutex::new(Kept {
            writer,
            held: Vec::new(),
        }));
        let lets_go: Weak<dyn LetsGo> = Arc::downgrade(&(kept.clone() as Arc<dyn LetsGo>));
        let mut writers = held(&WRITERS);
        writers.retain(|one| one.strong_count() > 0);
        writers.push(lets_go);
        Holds(kept)
    }
}

impl<W: AsyncWrite + Unpin> AsyncWrite for Holds<W> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        let mut kept = held(&self.0);
        if HOLDING.load(Ordering::SeqCst) && held_back(bytes) {
            kept.held.extend_from_slice(bytes);
            return Poll::Ready(Ok(bytes.len()));
        }
        Pin::new(&mut kept.writer).poll_write(cx, bytes)
    }
    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut held(&self.0).writer).poll_flush(cx)
    }
    fn poll_close(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut held(&self.0).writer).poll_close(cx)
    }
}

/// Whether what is written is held: all of it, or a message (a short one is written whole) that names the one call held.
fn held_back(bytes: &[u8]) -> bool {
    held(&ONLY)
        .as_ref()
        .is_none_or(|only| String::from_utf8_lossy(bytes).contains(&format!("\"{only}\"")))
}

/// Holds what the window sends from now on, or only its calls named `only`.
pub fn hold(only: Option<String>) {
    *held(&ONLY) = only;
    HOLDING.store(true, Ordering::SeqCst);
}

/// Sends what was held, in its order, and holds nothing more.
pub fn let_go() -> io::Result<()> {
    // Each writer's own lock keeps what is written meanwhile behind what it held.
    let writers: Vec<_> = held(&WRITERS).iter().filter_map(Weak::upgrade).collect();
    for writer in &writers {
        writer.let_go()?;
    }
    HOLDING.store(false, Ordering::SeqCst);
    // What came between the two.
    for writer in &writers {
        writer.let_go()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Default)]
    struct Sink(Arc<Mutex<Vec<u8>>>);

    impl AsyncWrite for Sink {
        fn poll_write(
            self: Pin<&mut Self>,
            _: &mut Context<'_>,
            bytes: &[u8],
        ) -> Poll<io::Result<usize>> {
            held(&self.0).extend_from_slice(bytes);
            Poll::Ready(Ok(bytes.len()))
        }
        fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
            Poll::Ready(Ok(()))
        }
        fn poll_close(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
            Poll::Ready(Ok(()))
        }
    }

    #[test]
    fn keeps_what_is_written_while_it_holds_and_sends_it_in_order_once_let_go() {
        let sink = Sink::default();
        let mut holds = Holds::over(sink.clone());
        let said = |sink: &Sink| String::from_utf8(held(&sink.0).clone()).unwrap();
        async_io::block_on(holds.write_all(b"one ")).unwrap();
        hold(None);
        async_io::block_on(holds.write_all(b"two ")).unwrap();
        async_io::block_on(holds.write_all(b"three ")).unwrap();
        assert_eq!(said(&sink), "one ");
        let_go().unwrap();
        async_io::block_on(holds.write_all(b"four")).unwrap();
        assert_eq!(said(&sink), "one two three four");
        // One call alone: the rest goes on.
        hold(Some("TryAgain".to_owned()));
        async_io::block_on(holds.write_all(br#"["TryAgain"]"#)).unwrap();
        async_io::block_on(holds.write_all(b" five ")).unwrap();
        assert_eq!(said(&sink), "one two three four five ");
        let_go().unwrap();
        assert!(said(&sink).ends_with(r#"["TryAgain"]"#));
    }
}
