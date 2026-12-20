//! What the runtime says needs the person, heard over a connection of the app's own with the same versioned API as any
//! other client (apps/desktop/src/main/runtimeProcess/runtimeAttention.ts): its `WatchAttention`, as the `internal`
//! role, on the pipe the shell holds. One for each runtime that starts; it ends as the runtime does. An event of a kind
//! this app doesn't know, as a newer runtime could send, is passed over.

use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::time::Duration;

use althar_contract::{Client, Connection, Handshake, HeardAttention};

use crate::runtime::{Role, Runtime};

/// How long the connection waits for a runtime to be running.
const WAIT: Duration = Duration::from_secs(30);

/// Hearing the runtime's attention: it stops as this is dropped.
pub struct Watching {
    stream: UnixStream,
}

impl Drop for Watching {
    fn drop(&mut self) {
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

/// Hears what the running runtime says needs the person, on a thread of its own: each event to `heard`, and why it
/// stopped hearing to `failed`, unless it stopped because it was dropped or the runtime went.
pub fn watch_runtime_attention(
    runtime: &Runtime,
    heard: impl Fn(HeardAttention) + Send + 'static,
    failed: impl Fn(String) + Send + 'static,
) -> std::io::Result<Watching> {
    let stream = runtime.connect(Role::Internal, WAIT)?;
    let kept = stream.try_clone()?;
    std::thread::Builder::new()
        .name("althar-attention".into())
        .spawn(move || {
            let read = async_io::block_on(async move {
                let (reader, writer) = futures_lite::io::split(async_io::Async::new(stream)?);
                let (connection, driver, _) = Connection::open(reader, writer, Handshake::Trusted)
                    .await
                    .map_err(|error| std::io::Error::other(error.message))?;
                driver.run_on_thread("althar-attention-connection")?;
                let client = Client::unchecked(connection);
                let mut attention = client.watch_attention();
                while let Some(chunk) = attention.next_chunk().await {
                    match chunk {
                        Ok(events) => {
                            for event in events {
                                if !matches!(event, HeardAttention::Unknown(_)) {
                                    heard(event);
                                }
                            }
                        }
                        Err(error) => return Err(std::io::Error::other(error.message)),
                    }
                }
                Ok::<(), std::io::Error>(())
            });
            if let Err(error) = read {
                failed(error.to_string());
            }
        })?;
    Ok(Watching { stream: kept })
}
