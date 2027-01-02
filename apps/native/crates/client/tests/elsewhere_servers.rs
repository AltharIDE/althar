//! This computer's MCP servers, added to a workspace by the shell itself (Electron's
//! apps/desktop/tests/main/workspaces/workspaceServers.test.ts): a window is told each one's name and the variables it
//! reads, never what its settings write out; the person is asked in the system's words; and each is added through a
//! connection of its own, saying in the workspace's words what it didn't take. The workspace's end is played here.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use althar_client::elsewhere::cancel::Cancel;
use althar_client::elsewhere::model::ServerHere;
use althar_client::elsewhere::servers::{
    ADD, ADD_WITHIN, AddWithin, Adder, Signal, add_through, add_to, ask_dialog, ask_text,
    own_skills_in, shown_of, variables_of, workspace_silent, workspace_silent_on,
};
use althar_contract::{NewServer, SyncedAgent};
use althar_store::testing::TestRuntime;
use futures_lite::future::BoxedLocal;
use serde_json::json;

fn map(pairs: &[(&str, &str)]) -> Option<BTreeMap<String, String>> {
    Some(
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    )
}

fn github() -> NewServer {
    NewServer {
        name: "github".into(),
        command: Some("npx".into()),
        args: Some(vec!["-y".into(), "@github/github-mcp-server".into()]),
        env: map(&[
            ("GITHUB_TOKEN", "${GITHUB_TOKEN}"),
            ("MODE", "written-out-secret"),
        ]),
        ..Default::default()
    }
}

fn docs() -> NewServer {
    NewServer {
        name: "docs".into(),
        url: Some("https://docs.example.com/mcp".into()),
        headers: map(&[("Authorization", "Bearer {env:DOCS_TOKEN}")]),
        ..Default::default()
    }
}

fn plain(name: &str) -> NewServer {
    NewServer {
        name: name.into(),
        command: Some("x".into()),
        ..Default::default()
    }
}

/// A workspace taking servers, refusing one whose name it has; or, `silent`, never answering.
struct There {
    has: Vec<String>,
    silent: bool,
    added: RefCell<Vec<(String, Vec<SyncedAgent>)>>,
}

impl There {
    fn new(has: &[&str], silent: bool) -> Rc<There> {
        Rc::new(There {
            has: has.iter().map(|name| name.to_string()).collect(),
            silent,
            added: RefCell::new(Vec::new()),
        })
    }

    fn names(&self) -> Vec<String> {
        self.added.borrow().iter().map(|(n, _)| n.clone()).collect()
    }
}

impl Adder for There {
    fn add_server(
        &self,
        server: NewServer,
        agents: Vec<SyncedAgent>,
    ) -> BoxedLocal<Result<(), String>> {
        let refused = self.has.contains(&server.name);
        let silent = self.silent;
        if silent || !refused {
            self.added.borrow_mut().push((server.name.clone(), agents));
        }
        Box::pin(async move {
            if silent {
                std::future::pending::<()>().await;
            }
            if refused {
                return Err(format!(
                    "Claude Code already has a server named {}.",
                    server.name
                ));
            }
            Ok(())
        })
    }
}

#[test]
fn tells_a_window_each_ones_name_and_the_variables_it_reads_and_nothing_its_settings_write_out() {
    assert_eq!(variables_of(&github()), ["GITHUB_TOKEN"]);
    assert_eq!(variables_of(&docs()), ["DOCS_TOKEN"]);
    assert!(variables_of(&plain("plain")).is_empty());
    // A variable in what it runs, or in its address, is one the workspace needs set too.
    let paid = NewServer {
        name: "paid".into(),
        command: Some("npx".into()),
        args: Some(vec![
            "paid-mcp".into(),
            "--api-key".into(),
            "${PAID_KEY}".into(),
        ]),
        ..Default::default()
    };
    assert_eq!(variables_of(&paid), ["PAID_KEY"]);
    let maps = NewServer {
        name: "maps".into(),
        url: Some("https://maps.example/mcp?key={env:MAPS_KEY}&team=${TEAM}".into()),
        ..Default::default()
    };
    assert_eq!(variables_of(&maps), ["MAPS_KEY", "TEAM"]);
    let shown = shown_of(&[github(), docs()]);
    assert_eq!(
        shown,
        vec![
            ServerHere {
                name: "github".into(),
                reads: vec!["GITHUB_TOKEN".into()]
            },
            ServerHere {
                name: "docs".into(),
                reads: vec!["DOCS_TOKEN".into()]
            },
        ]
    );
    assert!(
        !serde_json::to_string(&shown)
            .unwrap()
            .contains("written-out-secret")
    );
}

#[test]
fn asks_the_person_in_plain_words_saying_what_their_settings_write_out_goes_too() {
    let asked = ask_text(&["github"], "studio");
    assert_eq!(asked.message, "Add github to studio?");
    assert_eq!(
        asked.detail,
        "It goes into studio’s agents’ settings as your agents keep it here, with any tokens written out in its settings."
    );
    assert_eq!(
        (asked.add.as_str(), asked.cancel.as_str()),
        ("Add", "Cancel")
    );
    assert_eq!(
        ask_text(&["github", "docs"], "studio").message,
        "Add 2 MCP servers to studio?"
    );
    // Cancel is the dialog's default, and what closing it says: only a press on Add sends them.
    let asked = ask_dialog(&["github"], "studio");
    assert_eq!(
        [
            &asked.buttons[ADD],
            &asked.buttons[asked.default_id],
            &asked.buttons[asked.cancel_id]
        ],
        ["Add", "Cancel", "Cancel"]
    );
    assert_ne!(asked.default_id, ADD);
}

#[test]
fn adds_each_through_its_own_connection_to_the_workspace_and_says_in_the_workspaces_words_what_it_didnt_take()
 {
    let runtime = TestRuntime::new();
    let there = There::new(&["docs"], false);
    let failed = runtime.finish({
        let (there, rt) = (there.clone(), runtime.runtime());
        async move {
            add_through(
                &*there,
                &rt,
                &[github(), docs()],
                &[SyncedAgent::Claude, SyncedAgent::Codex],
                &Signal::new(),
                ADD_WITHIN.each,
            )
            .await
        }
    });
    assert_eq!(failed, ["Claude Code already has a server named docs."]);
    assert_eq!(
        *there.added.borrow(),
        vec![(
            "github".to_owned(),
            vec![SyncedAgent::Claude, SyncedAgent::Codex]
        )]
    );
}

#[test]
fn gives_up_on_a_workspace_that_never_answers_says_the_one_it_was_at_may_have_been_added_and_sends_it_nothing_more()
 {
    let runtime = TestRuntime::new();
    let there = There::new(&[], true);
    let adding = runtime.start({
        let (there, rt) = (there.clone(), runtime.runtime());
        async move {
            add_through(
                &*there,
                &rt,
                &[github(), docs()],
                &[SyncedAgent::Claude],
                &Signal::new(),
                50,
            )
            .await
        }
    });
    runtime.run();
    runtime.adjust(50);
    let failed = adding.take();
    assert_eq!(failed, [workspace_silent_on("github")]);
    assert!(failed[0].contains("may have been added or not"));
    assert_eq!(there.names(), ["github"]);
}

#[test]
fn gives_up_quietly_where_the_person_pressed_add_again_the_new_press_says_what_came_of_it() {
    let runtime = TestRuntime::new();
    let there = There::new(&[], true);
    let first = Signal::new();
    let adding = runtime.start({
        let (there, rt, first) = (there.clone(), runtime.runtime(), first.clone());
        async move {
            add_through(
                &*there,
                &rt,
                &[github(), docs()],
                &[SyncedAgent::Claude],
                &first,
                60_000,
            )
            .await
        }
    });
    runtime.run();
    runtime.adjust(20);
    first.abort_pressed_again();
    runtime.run();
    assert!(adding.take().is_empty());
    let opening = Signal::new();
    let opened = runtime.start({
        let (rt, opening) = (runtime.runtime(), opening.clone());
        async move {
            add_to(
                |_| Box::pin(std::future::pending()),
                &rt,
                &[github()],
                &[SyncedAgent::Claude],
                &opening,
                AddWithin {
                    open: 60_000,
                    each: 60_000,
                },
            )
            .await
        }
    });
    runtime.run();
    opening.abort_pressed_again();
    runtime.run();
    assert!(opened.take().is_empty());
}

#[test]
fn gives_up_on_a_connection_to_the_workspace_that_never_opens_within_its_limit_or_as_its_window_goes()
 {
    let runtime = TestRuntime::new();
    let never = |_: Cancel| -> BoxedLocal<Result<Rc<dyn Adder>, String>> {
        Box::pin(std::future::pending())
    };
    let within = AddWithin { open: 50, each: 50 };
    let waiting = runtime.start({
        let rt = runtime.runtime();
        async move {
            add_to(
                never,
                &rt,
                &[github()],
                &[SyncedAgent::Claude],
                &Signal::new(),
                within,
            )
            .await
        }
    });
    runtime.run();
    runtime.adjust(50);
    assert_eq!(waiting.take(), [workspace_silent()]);
    let window = Signal::new();
    let asked = runtime.start({
        let (rt, window) = (runtime.runtime(), window.clone());
        async move {
            add_to(
                never,
                &rt,
                &[github()],
                &[SyncedAgent::Claude],
                &window,
                AddWithin {
                    open: 60_000,
                    each: 60_000,
                },
            )
            .await
        }
    });
    runtime.run();
    window.abort();
    runtime.run();
    assert_eq!(asked.take(), [workspace_silent()]);
    // One that can't open says why, in its own words.
    let refused = |_: Cancel| -> BoxedLocal<Result<Rc<dyn Adder>, String>> {
        Box::pin(async { Err("Reconnect to the workspace to open its preview.".to_owned()) })
    };
    let said = runtime.finish({
        let rt = runtime.runtime();
        async move {
            add_to(
                refused,
                &rt,
                &[github()],
                &[SyncedAgent::Claude],
                &Signal::new(),
                ADD_WITHIN,
            )
            .await
        }
    });
    assert_eq!(said, ["Reconnect to the workspace to open its preview."]);
}

fn skill() -> serde_json::Value {
    json!({
        "name": "pdf", "repo": "anthropics/skills", "subpath": "skills/pdf",
        "sha": "a".repeat(40), "treeHash": "c".repeat(64),
    })
}

#[test]
fn reach_the_window_only_as_the_runtime_says_them_and_none_where_the_list_is_anything_else() {
    let own = own_skills_in(&json!([skill()])).unwrap();
    assert_eq!(own.len(), 1);
    assert_eq!(serde_json::to_value(&own[0]).unwrap(), skill());
    assert_eq!(own_skills_in(&json!([])), Some(vec![]));
    let with = |key: &str, value: serde_json::Value| {
        let mut changed = skill();
        changed[key] = value;
        json!([changed])
    };
    let mut missing = skill();
    missing.as_object_mut().unwrap().remove("treeHash");
    for malformed in [
        json!(null),
        json!("pdf"),
        json!({ "skills": [skill()] }),
        with("sha", json!("main")),
        json!([missing]),
        with("repo", json!("https://evil.example/x")),
        json!([skill(), { "name": "<img src=x>" }]),
    ] {
        assert!(own_skills_in(&malformed).is_none(), "{malformed}");
    }
}
