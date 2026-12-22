//! The release a workspace's workers are brought to (`useWorkerRelease`, `workerUpdatesPressed.test.tsx`): its own, as it
//! says it, and from an older workspace, which names none, the newest published.

mod support;
#[path = "support/workers.rs"]
mod workers;

use althar_client::elsewhere::model::WorkerReleaseState;
use althar_contract::WorkspaceWorkers;
use althar_window::shared::computers::worker_release::WorkerRelease;
use serde_json::{Value, json};

use support::opened;
use workers::FakeWorkers;

fn workspace(release: Value, connected: bool) -> WorkspaceWorkers {
    let mut said = json!({
        "enabled": true,
        "workers": [{
            "workerId": "wrk_a", "connected": connected, "busy": false, "providers": [], "projects": [], "task": null,
        }],
    });
    if !release.is_null() {
        said["release"] = release;
    }
    serde_json::from_value(said).unwrap()
}

#[test]
fn is_the_workspaces_own_where_it_names_one_never_a_newer_one_published() {
    let (opened, host) = (opened(), FakeWorkers::new());
    let release = WorkerRelease::new(Some(host.clone()), &opened.scope);
    let named = workspace(json!("0.3.0"), true);
    assert_eq!(release.of(Some(&named)).as_deref(), Some("0.3.0"));
    opened.runtime.run();
    assert!(host.asked.borrow().is_empty());
}

#[test]
fn is_the_newest_published_for_an_older_workspace_asked_again_each_half_hour() {
    let (opened, host) = (opened(), FakeWorkers::new());
    let release = WorkerRelease::new(Some(host.clone()), &opened.scope);
    // None that runs, or says its release: nothing to bring anywhere.
    assert_eq!(release.of(Some(&workspace(Value::Null, false))), None);
    opened.runtime.run();
    assert!(host.asked.borrow().is_empty());

    let older = workspace(Value::Null, true);
    let ready = |version: &str| {
        Ok(WorkerReleaseState::Ready {
            version: version.to_owned(),
            base: "https://example.invalid".to_owned(),
        })
    };
    assert_eq!(release.of(Some(&older)), None, "before it is found out");
    opened.runtime.run();
    host.release.give(ready("0.4.0"));
    opened.runtime.run();
    assert_eq!(release.of(Some(&older)).as_deref(), Some("0.4.0"));
    assert_eq!(*host.asked.borrow(), ["release false"], "asked once");

    // One that can't be found out leaves what was.
    opened.runtime.adjust(30 * 60_000);
    host.release.give(Err("offline".to_owned()));
    opened.runtime.run();
    assert_eq!(release.of(Some(&older)).as_deref(), Some("0.4.0"));
    assert_eq!(host.asked.borrow().len(), 2);
}
