//! The branch a project's new tasks work toward (`shared/repositories/useWorkToward.ts`, which has no test of its own):
//! shown at once while it is on its way, the repositories read again either way, and a refusal said where it was picked.

mod support;

use althar_window::shared::repositories::work_toward::WorkToward;
use serde_json::json;

use support::opened;

#[test]
fn shows_the_branch_picked_at_once_and_the_one_kept_once_it_is_kept() {
    let opened = opened();
    opened.calls.hold("SetRepository");
    opened.calls.accept("SetRepository");
    opened.calls.answer("GetRepositories", |_| Ok(json!([])));
    let model = WorkToward::new(opened.workspace.clone(), &opened.scope, "proj_1");
    assert_eq!(model.shown("repo_1", Some("main")).as_deref(), Some("main"));
    model.change("repo_1", Some("release"));
    assert_eq!(
        model.shown("repo_1", Some("main")).as_deref(),
        Some("release"),
        "in the frame it is picked"
    );
    model.change("repo_2", None);
    assert_eq!(
        model.shown("repo_2", Some("main")),
        None,
        "the default is picked, which is none"
    );
    opened.runtime.run();
    assert_eq!(opened.calls.made_of("SetRepository").len(), 2);
    assert_eq!(
        opened.calls.made_of("SetRepository")[0]["workToward"],
        "release"
    );
    assert_eq!(
        opened.calls.made_of("SetRepository")[0]["repositoryId"],
        "repo_1"
    );
    assert_eq!(
        model.shown("repo_1", Some("main")).as_deref(),
        Some("release"),
        "held until the runtime has answered"
    );
    while opened.calls.let_go("SetRepository") {
        opened.runtime.run();
    }
    assert_eq!(
        model.shown("repo_1", Some("main")).as_deref(),
        Some("main"),
        "what is kept shows again"
    );
    assert_eq!(model.failed(), None);
    assert_eq!(
        opened.calls.made_of("GetRepositories").len(),
        2,
        "the repositories are read again either way"
    );
}

#[test]
fn says_why_a_branch_didnt_hold_and_makes_a_branch_the_remote_hasnt_first() {
    let opened = opened();
    opened
        .calls
        .answer("CreateBranch", |_| Ok(json!("feature")));
    opened.calls.refuse(
        "SetRepository",
        althar_contract::ErrorCode::NotFound(althar_contract::ErrorCodeNotFound::default()),
    );
    opened.calls.answer("GetRepositories", |_| Ok(json!([])));
    let model = WorkToward::new(opened.workspace.clone(), &opened.scope, "proj_1");
    model.create("repo_1", "feature");
    opened.runtime.run();
    assert_eq!(opened.calls.made_of("CreateBranch")[0]["branch"], "feature");
    assert_eq!(
        opened.calls.made_of("SetRepository")[0]["workToward"],
        "feature"
    );
    let failed = model.failed().unwrap();
    assert_eq!(failed.repository_id, "repo_1");
    assert!(!failed.message.is_empty());
    assert_eq!(
        model.shown("repo_1", Some("main")).as_deref(),
        Some("main"),
        "back as it was"
    );
    model.change("repo_1", Some("main"));
    assert_eq!(
        model.failed(),
        None,
        "a new change says nothing of the last"
    );
}
