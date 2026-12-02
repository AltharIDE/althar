//! Large transfers through a node: tens of megabytes both ways at once, intact; a side that stops reading holds
//! the other back rather than filling the node; and the throughput limit holding a stream to its rate.

mod common;

use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use common::*;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    sync::Notify,
    time::Instant,
};

fn bundle() -> Option<Vec<u8>> {
    Some(signed_bundle(|_| {}))
}

/// Bytes no shorter run repeats in, so a dropped or duplicated chunk shows.
fn pattern(length: usize) -> Vec<u8> {
    (0..length)
        .map(|index| (index % 251) as u8 ^ (index / 65_536) as u8)
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn tens_of_megabytes_cross_both_ways_at_once_intact() {
    const LENGTH: usize = 32 << 20;
    let world = World::new();
    let node = world.start(NodeOptions::named("eu-1"), bind(false).await, bundle());
    let _home = linked(&world, &node, HomeOptions::default()).await;
    let Ok(stream) = client(&world, node.public, &home_name("eu"), &[b"h2"], None).await else {
        panic!("a client reaches the home");
    };
    let (mut reader, mut writer) = tokio::io::split(stream);
    let sending = tokio::spawn(async move {
        let data = pattern(LENGTH);
        let sent = writer.write_all(&data).await.is_ok() && writer.flush().await.is_ok();
        (sent, writer)
    });
    let mut echoed = Vec::with_capacity(LENGTH);
    let read = tokio::time::timeout(Duration::from_secs(120), async {
        let mut buffer = vec![0u8; 256 * 1024];
        while echoed.len() < LENGTH {
            match reader.read(&mut buffer).await {
                Ok(0) | Err(_) => break,
                Ok(count) => echoed.extend_from_slice(&buffer[..count]),
            }
        }
    })
    .await;
    assert!(read.is_ok(), "the echo arrives in time");
    let Ok((true, _writer)) = sending.await else {
        panic!("everything was sent");
    };
    assert_eq!(echoed.len(), LENGTH);
    assert!(
        echoed == pattern(LENGTH),
        "the echo is the bytes sent, in order"
    );
    assert!(
        eventually(Duration::from_secs(5), || async {
            node.metric("althar_relay_stream_bytes_total{direction=\"to_client\"}")
                .await
                >= Some(LENGTH as f64)
        })
        .await
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_home_that_stops_reading_holds_its_client_back() {
    const LENGTH: usize = 64 << 20;
    let world = World::new();
    let node = world.start(NodeOptions::named("eu-1"), bind(false).await, bundle());
    let signal = Arc::new(Notify::new());
    let options = HomeOptions {
        app: App::EchoAfter(signal.clone()),
        ..HomeOptions::default()
    };
    let _home = linked(&world, &node, options).await;
    let Ok(stream) = client(&world, node.public, &home_name("eu"), &[b"h2"], None).await else {
        panic!("a client reaches the home");
    };
    let (mut reader, mut writer) = tokio::io::split(stream);
    let written = Arc::new(AtomicUsize::new(0));
    let counted = written.clone();
    let sending = tokio::spawn(async move {
        let chunk = vec![3u8; 64 * 1024];
        for _ in 0..LENGTH / chunk.len() {
            if writer.write_all(&chunk).await.is_err() {
                return false;
            }
            counted.fetch_add(chunk.len(), Ordering::Relaxed);
        }
        writer.flush().await.is_ok()
    });
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let held = written.load(Ordering::Relaxed);
    // Socket buffers, the stream's 1 MiB window and a chunk in flight; nowhere near everything.
    assert!(
        held > 0 && held < 24 << 20,
        "{held} bytes went out while the home wasn't reading"
    );
    signal.notify_one();
    let mut received = 0;
    let mut buffer = vec![0u8; 256 * 1024];
    let read = tokio::time::timeout(Duration::from_secs(120), async {
        while received < LENGTH {
            match reader.read(&mut buffer).await {
                Ok(0) | Err(_) => break,
                Ok(count) => received += count,
            }
        }
    })
    .await;
    assert!(read.is_ok());
    assert_eq!(received, LENGTH);
    assert!(matches!(sending.await, Ok(true)));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_client_that_stops_reading_holds_its_home_back() {
    const LENGTH: usize = 64 << 20;
    let world = World::new();
    let node = world.start(NodeOptions::named("eu-1"), bind(false).await, bundle());
    let sent = Arc::new(AtomicUsize::new(0));
    let options = HomeOptions {
        app: App::Send(LENGTH, sent.clone()),
        ..HomeOptions::default()
    };
    let _home = linked(&world, &node, options).await;
    let Ok(mut stream) = client(&world, node.public, &home_name("eu"), &[b"h2"], None).await else {
        panic!("a client reaches the home");
    };
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let held = sent.load(Ordering::Relaxed);
    assert!(
        held > 0 && held < 24 << 20,
        "{held} bytes went out while the client wasn't reading"
    );
    let mut received = 0;
    let mut buffer = vec![0u8; 256 * 1024];
    let read = tokio::time::timeout(Duration::from_secs(120), async {
        loop {
            match stream.read(&mut buffer).await {
                Ok(0) | Err(_) => break,
                Ok(count) => received += count,
            }
        }
    })
    .await;
    assert!(read.is_ok());
    assert_eq!(received, LENGTH);
}

#[tokio::test]
async fn a_stream_is_held_to_its_throughput_limit() {
    const LENGTH: usize = 4_000_000;
    let world = World::new();
    let mut options = NodeOptions::named("eu-1");
    options.limits = "stream_bytes_per_second = 2000000".into();
    let node = world.start(options, bind(false).await, bundle());
    let home = HomeOptions {
        app: App::Send(LENGTH, Arc::new(AtomicUsize::new(0))),
        ..HomeOptions::default()
    };
    let _home = linked(&world, &node, home).await;
    let Ok(mut stream) = client(&world, node.public, &home_name("eu"), &[b"h2"], None).await else {
        panic!("a client reaches the home");
    };
    let started = Instant::now();
    let mut received = Vec::new();
    let read =
        tokio::time::timeout(Duration::from_secs(30), stream.read_to_end(&mut received)).await;
    assert!(matches!(read, Ok(Ok(_))), "{read:?}");
    assert!(received.len() >= LENGTH);
    // Four megabytes at two a second, less the first quarter-second's burst.
    let took = started.elapsed();
    assert!(
        took >= Duration::from_millis(1600) && took < Duration::from_secs(10),
        "{took:?}"
    );
}
