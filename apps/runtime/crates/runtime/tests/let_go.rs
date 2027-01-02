//! A runtime that was stopped lets go of its profile: another, in this process or not, opens it at once.

use std::path::Path;

use althar_record::{OpenError, Options, Store};
use althar_runtime::agents::AgentsGiven;
use althar_runtime::environment::Environment;
use althar_runtime::ground::Ground;
use althar_runtime::within::Within;

async fn started(root: &Path) -> Within {
    let at = |name: &str| root.join(name);
    // No agent of this computer's is found, and none of its settings read.
    let none = |name: &str| (name == "ALTHAR_AGENT_HOME").then(|| at("home").into_os_string());
    let (agents, proxies) = (AgentsGiven::read(none), althar_web::Proxies::none());
    let environment =
        Environment::of_command_line(at("profile"), at("worktrees"), agents, proxies, |_| None);
    let ground = Ground::computer();
    ground.connectivity.set(false);
    let within = Within::start(&environment, ground, std::future::pending());
    Box::pin(within).await.unwrap().unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_profile_is_free_once_its_runtime_was_stopped() {
    let root = tempfile::tempdir().unwrap();
    let within = started(root.path()).await;
    let database = root.path().join("profile").join("althar.sqlite");
    let other = || Store::open(Options::file(&database));
    assert!(matches!(other(), Err(OpenError::DatabaseInUse { .. })));
    within.stop().await;
    drop(other().unwrap());
    // And another runtime of this very process.
    started(root.path()).await.stop().await;
    drop(other().unwrap());
}
