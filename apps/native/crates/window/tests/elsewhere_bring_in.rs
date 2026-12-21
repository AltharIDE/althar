//! Bringing in other tools' work (docs/decisions/folders-and-runs.md, "Bringing in other tools' work"; the renderer's
//! `tests/renderer/features/elsewhere/bringIn.test.tsx`): what was found, as the kit's tiles show it, what a press takes
//! and brings in, what didn't come in said in the project's conversation, and a bringing in the runtime never got.
//!
//! Not ported: the rendered markup of the welcome's step (`StartView`: its heading "Already under way", its "Not now" and
//! "Make the project" buttons, the welcome going on to the next step), which stands on `features/start`. Its model's side
//! is ported as the three cases of "the welcome's step for what other tools left" below: what was looked at, taken and
//! sent, and what the window kept, which are what its markup showed.

mod support;

use std::collections::BTreeSet;

use althar_client::Failed;
use althar_contract::{ApiError, Elsewhere, ErrorCode, ErrorCodeNotFound, calls};
use althar_window::features::elsewhere::model::{At, ElsewhereModel, merged};
use althar_window::features::elsewhere::not_brought_in::{
    BringInOffer, Missed, NotBroughtInOf, Tried,
};
use althar_window::features::elsewhere::tiles::{Fact, Place, picked, picks_of, tiles_of};
use althar_window::features::elsewhere::unsent::{STORED, Unsent, UnsentBringIns, unsent_from};
use althar_window::features::elsewhere::unsent_bring_in::UnsentBringIn;
use althar_window::state::Saved;
use althar_words::words;
use jiff::Timestamp;
use serde_json::{Value, json};
use support::opened;

fn now() -> Timestamp {
    "2026-11-17T12:00:00Z".parse().unwrap()
}

const LIMA: &str = "worktree:/h/conductor/workspaces/kestrel/lima";

fn found() -> Elsewhere {
    serde_json::from_value(json!({
        "worktrees": [
            {
                "key": LIMA, "tool": "conductor", "repositoryId": "b1", "repository": "kestrel",
                "path": "/Users/ada/conductor/workspaces/kestrel/lima", "branch": "feature/lima", "name": "lima",
                "uncommitted": 3, "unpushed": 2, "ahead": 2,
                "pullRequest": { "number": 812, "url": "https://github.com/acme/kestrel/pull/812" },
                "archived": false, "lastAt": "2026-11-17T10:00:00.000Z", "conversations": ["claude_code:s2"],
                "taskId": null,
            },
            {
                "key": "worktree:/h/orca/workspaces/kestrel/fix", "tool": "orca", "repositoryId": "b1",
                "repository": "kestrel", "path": "/Users/ada/orca/workspaces/kestrel/fix", "branch": null,
                "name": "Flaky login test", "uncommitted": 0, "unpushed": 0, "ahead": 0, "pullRequest": null,
                "archived": true, "lastAt": "2026-11-10T10:00:00.000Z", "conversations": [], "taskId": null,
            },
            {
                "key": "worktree:/h/.t3/worktrees/kestrel/t3", "tool": "t_three_code", "repositoryId": "b1",
                "repository": "kestrel", "path": "/Users/ada/.t3/worktrees/kestrel/t3", "branch": "t3/1a2b",
                "name": "Dark mode", "uncommitted": 0, "unpushed": null, "ahead": 1, "pullRequest": null,
                "archived": false, "lastAt": null, "conversations": [], "taskId": "task_brought",
            },
        ],
        "setups": [
            {
                "key": "setup:conductor:/m", "tool": "conductor", "repositoryId": "b1", "repository": "kestrel",
                "file": "conductor.json", "commands": ["bun install"], "copy": [], "current": false,
            },
            {
                "key": "setup:orca:/m", "tool": "orca", "repositoryId": "b1", "repository": "kestrel",
                "file": "orca.yaml", "commands": ["pnpm i\npnpm build"], "copy": [], "current": false,
            },
            {
                "key": "setup:t_three_code:/m", "tool": "t_three_code", "repositoryId": "b1",
                "repository": "kestrel", "file": "t3.json", "commands": ["bun install"], "copy": [], "current": true,
            },
        ],
        "conversations": [
            {
                "key": "claude_code:s1", "agent": "claude_code", "title": "Gyroscope fixture",
                "startedAt": "2026-11-17T11:00:00.000Z", "lastAt": "2026-11-17T11:30:00.000Z", "prompts": 4,
                "worktree": null, "taskId": null,
            },
            {
                "key": "claude_code:s2", "agent": "claude_code", "title": "Lima export",
                "startedAt": "2026-11-17T09:00:00.000Z", "lastAt": null, "prompts": null, "worktree": LIMA,
                "taskId": null,
            },
            {
                "key": "codex:t1", "agent": "codex", "title": "Rename to compass",
                "startedAt": "2026-11-12T10:00:00.000Z", "lastAt": "2026-11-12T10:10:00.000Z", "prompts": null,
                "worktree": null, "taskId": "task_x",
            },
        ],
    }))
    .unwrap()
}

fn set(keys: &[&str]) -> BTreeSet<String> {
    keys.iter().map(|key| (*key).to_owned()).collect()
}

// What other tools left, as tiles.

#[test]
fn has_a_tile_for_each_tool_with_anything_new_in_order_and_leaves_out_what_came_in_already() {
    let tiles = tiles_of(&found(), now());
    let ids: Vec<Value> = tiles
        .iter()
        .map(|tile| serde_json::to_value(tile.id).unwrap())
        .collect();
    assert_eq!(
        ids,
        [json!("conductor"), json!("orca"), json!("claude_code")]
    );
    let conductor = &tiles[0];
    assert_eq!(conductor.size, "1 worktree");
    let groups: Vec<(&str, Vec<&str>)> = conductor
        .groups
        .iter()
        .map(|group| {
            (
                group.title,
                group.items.iter().map(|item| item.key.as_str()).collect(),
            )
        })
        .collect();
    assert_eq!(
        groups,
        [
            ("Worktrees", vec![LIMA]),
            ("Setup", vec!["setup:conductor:/m"]),
            ("Conversations", vec![]),
        ]
    );
    assert_eq!(conductor.groups[0].items[0].at.as_deref(), Some("2h ago"));
    // Its most pressing fact is its pull request.
    assert_eq!(conductor.fact, Some(Fact::PullRequest(812)));
    assert_eq!(
        conductor.groups[0].items[0].facts,
        [
            Fact::PullRequest(812),
            Fact::Text("3 files not committed".into()),
            Fact::Unpushed("2 not pushed".into()),
        ]
    );
    // Orca's is detached, archived there, and its setup comes with its tile; T3 Code's setup is the repository's
    // already.
    assert_eq!(tiles[1].groups[1].items[0].title, "Orca’s setup");
    assert!(matches!(
        &tiles[1].groups[0].items[0].place,
        Place::Worktree { branch, .. } if branch == "detached"
    ));
    // An agent's tile counts its conversations, the newest first, one that ran in a worktree saying which.
    let claude = &tiles[2];
    assert_eq!(claude.size, "2 conversations");
    let said: Vec<(&str, &Place)> = claude.groups[2]
        .items
        .iter()
        .map(|item| (item.title.as_str(), &item.place))
        .collect();
    assert_eq!(
        said,
        [
            ("Gyroscope fixture", &Place::Text("4 prompts".into())),
            ("Lima export", &Place::Text("in lima".into())),
        ]
    );
}

#[test]
fn takes_one_setup_for_a_repository_and_counts_what_the_picks_bring_in() {
    let found = found();
    let one = picked(&found, &set(&[]), &["setup:conductor:/m"], true);
    let other = picked(&found, &one, &["setup:orca:/m", LIMA], true);
    assert_eq!(other, set(&["setup:orca:/m", LIMA]));
    let picks = picks_of(&found, &other);
    assert_eq!(picks.worktrees, [LIMA]);
    assert_eq!(picks.setups, ["setup:orca:/m"]);
    assert!(picks.conversations.is_empty());
    assert_eq!(
        picked(&found, &other, &["setup:orca:/m"], false),
        set(&[LIMA])
    );
    let text = words().app.connections.elsewhere;
    assert_eq!(
        text.bring(1.0, 1.0, 2.0).as_deref(),
        Some("Bring in 1 worktree, 1 setup and 2 conversations")
    );
    assert_eq!(
        text.bring(0.0, 0.0, 1.0).as_deref(),
        Some("Bring in 1 conversation")
    );
    assert_eq!(text.bring(0.0, 0.0, 0.0), None);
    assert_eq!(
        text.and_then("Bring in 1 worktree"),
        "Then bring in 1 worktree."
    );
}

#[test]
fn reads_several_folders_as_one_each_thing_once() {
    let all = found();
    let first = Elsewhere {
        worktrees: all.worktrees[..1].to_vec(),
        setups: vec![],
        conversations: all.conversations.clone(),
        ..Default::default()
    };
    let both = merged(&[all, first]);
    assert_eq!(both.worktrees.len(), 3);
    assert_eq!(both.conversations.len(), 3);
}

// The welcome's step for what other tools left: its model's side.

fn model_of(opened: &support::Opened, saved: &Saved, at: Option<At>) -> ElsewhereModel {
    ElsewhereModel::new(
        opened.workspace.clone(),
        UnsentBringIns::new(saved.clone()),
        at,
        &opened.scope,
    )
}

#[test]
fn comes_after_the_project_with_nothing_taken_and_brings_in_what_a_press_took_as_the_welcome_goes_on()
 {
    let opened = opened();
    opened.calls.answer_with::<calls::LookElsewhere>(found());
    opened.calls.answer_with::<calls::BringIn>(json!({
        "tasks": ["t1"], "asides": [], "setups": 1, "histories": 0, "failed": [],
    }));
    let saved = Saved::in_memory();
    let model = model_of(&opened, &saved, Some(At::Project("p1".into())));
    assert!(model.found().is_none(), "not read yet: nothing");
    opened.runtime.run();
    assert_eq!(
        opened.calls.made_of("LookElsewhere"),
        [json!({ "projectId": "p1" })]
    );
    // Nothing taken: there is nothing to go on.
    assert!(model.picked().is_empty());
    assert_eq!(model.go(), None);
    assert_eq!(model.tiles_at(now()).len(), 3);
    model.on_pick(&[LIMA, "setup:conductor:/m"], true);
    assert_eq!(
        model.go().as_deref(),
        Some("Bring in 1 worktree and 1 setup")
    );
    let brought = model.bring("p1", vec![]);
    assert!(opened.runtime.finish(brought).is_some());
    assert_eq!(
        opened
            .calls
            .made_of("BringIn")
            .iter()
            .map(without_command)
            .collect::<Vec<_>>(),
        [json!({
            "projectId": "p1",
            "worktrees": [LIMA],
            "setups": ["setup:conductor:/m"],
            "conversations": [],
            "steps": [],
        })]
    );
    assert_eq!(saved.get(STORED), None, "it went: nothing is kept");
}

fn without_command(payload: &Value) -> Value {
    let mut payload = payload.clone();
    payload.as_object_mut().unwrap().remove("commandId");
    payload
}

#[test]
fn goes_on_at_once_though_bringing_in_is_refused_leaving_the_projects_conversation_to_say_so() {
    let opened = opened();
    opened.calls.answer_with::<calls::LookElsewhere>(found());
    // As the runtime gone would refuse it.
    opened.calls.answer("BringIn", |_| {
        Err(Failed::unsent(ApiError::connection_closed()))
    });
    let saved = Saved::in_memory();
    let model = model_of(&opened, &saved, Some(At::Project("p1".into())));
    opened.runtime.run();
    model.on_pick(&[LIMA, "setup:conductor:/m"], true);
    let brought = model.bring("p1", vec![]);
    // Refused, and caught: it never fails.
    assert!(opened.runtime.finish(brought).is_none());
    assert_eq!(opened.calls.made_of("BringIn").len(), 1);
    // The runtime never got it, so the window keeps what was picked, for the project's conversation to say with Try
    // again.
    let kept = UnsentBringIns::new(saved).of("p1").expect("kept");
    assert!(kept.names.contains(&"lima".to_owned()));
    assert_eq!(kept.worktrees, [LIMA]);
    assert_eq!(kept.setups, ["setup:conductor:/m"]);
    assert_eq!(kept.why, words().app.shared.client.no_answer);
}

#[test]
fn isnt_a_step_where_other_tools_left_nothing() {
    let opened = opened();
    opened
        .calls
        .answer_with::<calls::LookElsewhere>(Elsewhere::default());
    let model = model_of(&opened, &Saved::in_memory(), None);
    let read = model.load("p1");
    opened.runtime.finish(read);
    assert_eq!(
        opened.calls.made_of("LookElsewhere"),
        [json!({ "projectId": "p1" })]
    );
    // Straight on: no tile, and nothing to bring in.
    assert!(model.tiles_at(now()).is_empty());
    assert_eq!(model.go(), None);
}

// What didn't come in, in the project's conversation.

fn offer() -> BringInOffer {
    BringInOffer {
        project_id: "p1".into(),
        missed: vec![
            Missed {
                name: "lima".into(),
                why: "Its branch is “Checkout retry”’s already.".into(),
            },
            Missed {
                name: "“Codex conversation”".into(),
                why: "Nothing was said in it.".into(),
            },
        ],
        worktrees: vec![LIMA.into()],
        setups: vec![],
        conversations: vec![],
    }
}

fn brought() -> Value {
    json!({ "tasks": ["t1"], "asides": [], "setups": 0, "histories": 0, "failed": [] })
}

#[test]
fn says_each_by_name_and_why_and_try_again_brings_in_again_what_another_try_could_said_under_way_at_once()
 {
    let opened = opened();
    opened.calls.hold("BringIn");
    opened.calls.answer("BringIn", |_| Ok(brought()));
    let model = NotBroughtInOf::new(opened.workspace.clone(), offer(), &opened.scope);
    assert_eq!(model.missed().len(), 2);
    assert_eq!(model.missed()[1].why, "Nothing was said in it.");
    assert!(model.can_try_again());
    model.try_again();
    assert_eq!(model.tried(), Some(Tried::Trying), "said under way at once");
    opened.runtime.run();
    assert_eq!(
        opened
            .calls
            .made_of("BringIn")
            .iter()
            .map(without_command)
            .collect::<Vec<_>>(),
        [json!({
            "projectId": "p1",
            "worktrees": [LIMA],
            "setups": [],
            "conversations": [],
            "steps": [],
        })]
    );
    assert!(opened.calls.let_go("BringIn"));
    opened.runtime.run();
    assert_eq!(model.tried(), Some(Tried::Tried));
}

#[test]
fn stands_again_with_why_where_trying_again_was_refused() {
    let opened = opened();
    opened.calls.answer("BringIn", |_| {
        Err(Failed::unsent(ApiError::connection_closed()))
    });
    let model = NotBroughtInOf::new(opened.workspace.clone(), offer(), &opened.scope);
    model.try_again();
    opened.runtime.run();
    assert_eq!(
        model.error().as_deref(),
        Some(words().app.shared.client.no_answer)
    );
    assert_eq!(model.tried(), None);
    assert!(model.can_try_again(), "Try again stands");
}

#[test]
fn offers_nothing_to_try_again_where_no_other_try_could_bring_it_in() {
    let opened = opened();
    let model = NotBroughtInOf::new(
        opened.workspace.clone(),
        BringInOffer {
            worktrees: vec![],
            ..offer()
        },
        &opened.scope,
    );
    assert!(!model.can_try_again());
}

// A bringing in the runtime never got, in the project's conversation.

fn kept() -> Unsent {
    Unsent {
        project_id: "p1".into(),
        names: vec!["lima".into(), "Conductor’s setup for kestrel".into()],
        worktrees: vec![LIMA.into()],
        setups: vec!["setup:conductor:kestrel".into()],
        conversations: vec![],
        why: "Althar's runtime didn't answer. If it keeps happening, restart Althar.".into(),
    }
}

#[test]
fn says_what_was_picked_and_why_it_didnt_go_and_goes_once_try_again_goes_through() {
    let opened = opened();
    let saved = Saved::in_memory();
    let store = UnsentBringIns::new(saved);
    store.keep(kept());
    opened.calls.hold("BringIn");
    opened.calls.answer("BringIn", |_| Ok(brought()));
    let model = UnsentBringIn::new(opened.workspace.clone(), store.clone(), "p1", &opened.scope);
    assert_eq!(model.title(), "Nothing picked from other tools came in");
    let shown = model.kept().expect("kept");
    assert_eq!(shown.names[0], "lima");
    assert!(model.error().unwrap().contains("runtime didn't answer"));
    model.try_again();
    assert!(model.trying(), "said under way at once");
    assert_eq!(model.error(), None);
    opened.runtime.run();
    assert_eq!(
        opened
            .calls
            .made_of("BringIn")
            .iter()
            .map(without_command)
            .collect::<Vec<_>>(),
        [json!({
            "projectId": "p1",
            "worktrees": [LIMA],
            "setups": ["setup:conductor:kestrel"],
            "conversations": [],
            "steps": [],
        })]
    );
    assert!(opened.calls.let_go("BringIn"));
    opened.runtime.run();
    assert!(model.kept().is_none());
    assert!(!model.trying());
    assert_eq!(store.of("p1"), None);
}

#[test]
fn stands_with_why_where_another_try_doesnt_go_either_and_is_kept_past_the_screen() {
    let opened = opened();
    let store = UnsentBringIns::new(Saved::in_memory());
    store.keep(kept());
    let refused = ErrorCode::NotFound(ErrorCodeNotFound::default());
    let why = Failed::of(ApiError::coded(refused.clone(), "Not now.")).words();
    opened.calls.refuse("BringIn", refused);
    let model = UnsentBringIn::new(opened.workspace.clone(), store.clone(), "p1", &opened.scope);
    model.try_again();
    opened.runtime.run();
    assert_eq!(model.error().as_deref(), Some(why.as_str()));
    assert!(model.kept().is_some(), "Try again stands");
    let raw = serde_json::to_string(&json!({ "p1": store.of("p1") })).unwrap();
    let mut expected = kept();
    expected.why = why;
    assert_eq!(
        unsent_from(Some(&raw)).into_iter().collect::<Vec<_>>(),
        [("p1".to_owned(), expected)]
    );
}

#[test]
fn says_nothing_for_another_project_or_where_nothing_was_kept() {
    let opened = opened();
    let store = UnsentBringIns::new(Saved::in_memory());
    store.keep(kept());
    let model = UnsentBringIn::new(opened.workspace.clone(), store.clone(), "p2", &opened.scope);
    assert!(model.kept().is_none());
    assert_eq!(model.error(), None);
    store.drop_of("p1");
    assert_eq!(store.of("p1"), None);
    assert!(unsent_from(Some("not json")).is_empty());
}
