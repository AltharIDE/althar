//! The client against a real workspace: the profile in `ALTHAR_SPIKE_PROFILE`, whose Althar is running. Ignored unless
//! asked for, as nothing here starts one:
//!
//!   ALTHAR_SPIKE_PROFILE=/path/to/profile cargo test --release -p althar-contract --test live -- --ignored --nocapture

use std::path::PathBuf;
use std::time::Duration;

use althar_contract::*;
use futures_lite::FutureExt as _;
use futures_lite::future::block_on;

fn profile() -> PathBuf {
    PathBuf::from(
        std::env::var("ALTHAR_SPIKE_PROFILE")
            .expect("ALTHAR_SPIKE_PROFILE names a running workspace's profile"),
    )
}

fn connect() -> Client {
    block_on(Client::connect_local(&profile(), None, |driver| {
        driver.run_on_thread("althar-live-connection").unwrap();
    }))
    .unwrap()
}

#[test]
#[ignore = "needs a running workspace, named by ALTHAR_SPIKE_PROFILE"]
fn reads_what_a_running_workspace_is_and_a_thread_of_it() {
    let client = connect();
    let info = client.info().unwrap();
    eprintln!(
        "{} at API {}, {} logs",
        info.identity.workspace_id,
        info.api_version,
        info.positions.logs.len()
    );
    let again = block_on(client.get_connection_info()).unwrap();
    assert_eq!(again.identity, info.identity);

    // A thread: one named by ALTHAR_SPIKE_THREAD, else the first of the home's tasks that has one.
    let thread_id = std::env::var("ALTHAR_SPIKE_THREAD").ok().or_else(|| {
        let home = block_on(client.get_home(GetHomePayload::default())).ok()?;
        let value = serde_json::to_value(&home).ok()?;
        find_thread(&value)
    });
    let Some(thread_id) = thread_id else {
        eprintln!("no thread to read: set ALTHAR_SPIKE_THREAD");
        return;
    };
    let thread = block_on(client.get_thread(GetThreadPayload {
        thread_id: thread_id.clone(),
        limit: Some(100),
        ..Default::default()
    }))
    .unwrap();
    let unknown = thread
        .items
        .iter()
        .filter(|item| matches!(item, ThreadItem::Unknown(_)))
        .count();
    eprintln!(
        "{thread_id}: {} items ({unknown} of kinds this client doesn't know), earlier: {}",
        thread.items.len(),
        thread.earlier
    );
    assert_eq!(thread.thread_id, thread_id);
}

#[test]
#[ignore = "needs a running workspace, named by ALTHAR_SPIKE_PROFILE"]
fn hears_what_happens_now_and_stops() {
    let client = connect();
    let mut live = client.watch_live(WatchLivePayload::default());
    // A quiet workspace may say nothing for a while: a chunk, or a second of nothing, are both fine.
    let heard = block_on(async { Some(live.next_chunk().await) }.or(async {
        async_io::Timer::after(Duration::from_secs(1)).await;
        None
    }));
    eprintln!("heard: {heard:?}");
    drop(live);
    assert!(block_on(client.status(StatusPayload::default())).is_ok());
}

/// The first `threadId` anywhere in an answer.
fn find_thread(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::Object(fields) => fields
            .get("threadId")
            .and_then(|id| id.as_str().map(str::to_owned))
            .or_else(|| fields.values().find_map(find_thread)),
        serde_json::Value::Array(items) => items.iter().find_map(find_thread),
        _ => None,
    }
}
