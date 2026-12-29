//! The connections a window keeps open to what a run on a worker serves, held to
//! packages/runtime/tests/api/workerWorkspace/workerPreviewSockets.test.ts.

use std::sync::Arc;
use std::time::Duration;

use althar_kit::background::{Background, Scope};
use althar_kit::clock::SystemClock;
use althar_rt_api::PreviewSockets;
use althar_wire::server::{Answered, Failure};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use futures_util::StreamExt as _;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _, DuplexStream, duplex};

const CHUNK: usize = 32 * 1024;

fn sockets() -> (PreviewSockets, Scope) {
    let scope = Scope::new();
    let background = Background::new(Arc::new(SystemClock));
    (PreviewSockets::new(background, scope.child()), scope)
}

/// A window of the workspace.
fn window(name: &str) -> Arc<str> {
    name.into()
}

async fn opened(sockets: &PreviewSockets, client: &Arc<str>) -> (String, DuplexStream) {
    let (here, there) = duplex(4 * CHUNK);
    let id = sockets.open(client, async { Ok(here) }).await.unwrap();
    assert!(id.starts_with("pvs_") && id.len() == 36, "{id}");
    (id, there)
}

fn is_unavailable<T: std::fmt::Debug>(answer: Answered<T>) -> bool {
    match answer {
        Err(Failure::Fail(error)) => {
            let error = serde_json::to_value(&error).unwrap();
            assert_eq!(error["code"]["what"], "preview");
            assert_eq!(
                error["message"],
                "This worker preview connection is unavailable."
            );
            error["reason"] == "NotFound"
        }
        other => panic!("{other:?}"),
    }
}

/// Whether the other end was let go of.
async fn let_go(mut there: DuplexStream) -> bool {
    let mut rest = Vec::new();
    there.read_to_end(&mut rest).await.is_ok()
}

#[tokio::test(start_paused = true)]
async fn one_nobody_reads_is_let_go_of() {
    let (sockets, _scope) = sockets();
    let client = window("one");
    let (id, there) = opened(&sockets, &client).await;
    tokio::time::sleep(Duration::from_secs(6)).await;
    assert!(let_go(there).await);
    assert!(is_unavailable(sockets.write(&client, &id, "YWJj").await));
}

#[tokio::test]
async fn has_one_reader_who_gets_all_that_comes_in_pieces() {
    let (sockets, _scope) = sockets();
    let client = window("one");
    let (id, mut there) = opened(&sockets, &client).await;
    // Another window's isn't its to read, write or end.
    let other = window("two");
    let mut read = Box::pin(sockets.read(&other, &id));
    assert!(is_unavailable(read.next().await.unwrap()));
    assert!(is_unavailable(sockets.write(&other, &id, "YWJj").await));
    sockets.end(&other, &id);

    let mut reader = Box::pin(sockets.read(&client, &id));
    let mut second = Box::pin(sockets.read(&client, &id));
    assert!(is_unavailable(second.next().await.unwrap()));
    let large: Vec<u8> = (0..CHUNK + 4).map(|at| at as u8).collect();
    there.write_all(&large).await.unwrap();
    there.shutdown().await.unwrap();
    let mut received = Vec::new();
    while let Some(pieces) = reader.next().await {
        for piece in pieces.unwrap() {
            let piece = STANDARD.decode(piece).unwrap();
            assert!(piece.len() <= CHUNK);
            received.extend(piece);
        }
    }
    assert_eq!(received, large);
    assert!(let_go(there).await);
    assert!(is_unavailable(sockets.write(&client, &id, "YWJj").await));
}

#[tokio::test]
async fn goes_with_its_reader_or_as_it_is_ended() {
    let (sockets, _scope) = sockets();
    let client = window("one");
    let (id, there) = opened(&sockets, &client).await;
    drop(Box::pin(sockets.read(&client, &id)));
    assert!(let_go(there).await);

    let (id, there) = opened(&sockets, &client).await;
    let mut reader = Box::pin(sockets.read(&client, &id));
    let (read, ()) = tokio::join!(reader.next(), async {
        tokio::task::yield_now().await;
        sockets.end(&client, &id);
    });
    assert!(is_unavailable(read.unwrap()));
    drop(reader);
    assert!(let_go(there).await);
}

#[tokio::test]
async fn takes_one_write_at_a_time_of_what_is_a_piece() {
    let (sockets, _scope) = sockets();
    let client = window("one");
    let (here, mut there) = duplex(2);
    let id = sockets.open(&client, async { Ok(here) }).await.unwrap();
    let _reader = Box::pin(sockets.read(&client, &id));
    let too_large = STANDARD.encode(vec![0; CHUNK + 1]);
    for data in ["", "YWJj!", "YWJ", "YWK=", &too_large] {
        assert!(
            is_unavailable(sockets.write(&client, &id, data).await),
            "{data}"
        );
    }
    let ((first, second), heard) = tokio::join!(
        async {
            tokio::join!(
                sockets.write(&client, &id, "YWJj"),
                sockets.write(&client, &id, "YWJj")
            )
        },
        async {
            tokio::task::yield_now().await;
            let mut heard = [0; 3];
            there.read_exact(&mut heard).await.unwrap();
            heard
        }
    );
    first.unwrap();
    assert!(is_unavailable(second));
    assert_eq!(&heard, b"abc");
    // One given up on part way is let go of.
    let given_up = tokio::time::timeout(
        Duration::from_millis(20),
        sockets.write(&client, &id, "YWJj"),
    );
    assert!(given_up.await.is_err());
    assert!(is_unavailable(sockets.write(&client, &id, "YWJj").await));
}

#[tokio::test]
async fn a_window_keeps_eight_those_it_opens_among_them_and_none_once_althar_stops() {
    let (sockets, scope) = sockets();
    let client = window("one");
    let mut kept = Vec::new();
    for _ in 0..7 {
        kept.push(opened(&sockets, &client).await);
    }
    let (connected, connecting) = tokio::sync::oneshot::channel();
    let connect = async { Ok(connecting.await.unwrap()) };
    let (late, ()) = tokio::join!(sockets.open(&client, connect), async {
        tokio::task::yield_now().await;
        let never = async { panic!("a ninth was opened") };
        assert!(is_unavailable(
            sockets.open::<DuplexStream>(&client, never).await
        ));
        // Another window has its own.
        opened(&sockets, &window("two")).await;
        let (here, there) = duplex(1);
        scope.close().await;
        connected.send(here).unwrap();
        assert!(let_go(there).await);
    });
    assert!(is_unavailable(late));
    let after = sockets.open(&client, async { Ok(duplex(1).0) });
    assert!(is_unavailable(after.await));
}
