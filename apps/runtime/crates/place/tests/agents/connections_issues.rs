//! The person's issues for a project, from every tracker it draws on (packages/runtime/tests/connections/issues/
//! issues.test.ts and workspaces.test.ts, what each says of `mine`): newest first, a code host's for the project's own
//! repository alone, and one tracker that can't answer leaving the others'.

use std::sync::Arc;
use std::time::Duration;

use althar_connectors::errors::Reason;
use althar_connectors::model::{
    Account, ChangeEdit, IssueQuery, LineComment, NewChange, NewReview, Product, Reply,
    ReviewEvent, Workspace,
};
use althar_connectors::products::{Adapter, info_of};
use althar_connectors::testing::{
    FakeFailure, FakeIssue, FakeService, FakeServiceOptions, by_token,
};
use althar_rt_place::connections::{Connectors, FoundIssues, Next, Offered, Pasted, Within};
use althar_web::Secret;
use serde_json::{Value, json};

use crate::connections::{Case, by};
use crate::support::PERSON;

const PROJECT: &str = "proj_00000000000000000000000000000001";
const THREAD: &str = "thr_00000000000000000000000000000001";

/// GitHub's repository kestrel/api with an issue, and two workspaces of Linear's, each with its own.
struct Services {
    github: Arc<FakeService>,
    linear: Arc<FakeService>,
    fnt: Arc<FakeService>,
}

fn workspace(key: &str) -> FakeServiceOptions {
    FakeServiceOptions {
        account: Some(Account {
            id: "u-1".to_owned(),
            login: "you".to_owned(),
            name: None,
            workspace: Some(Workspace {
                key: key.to_owned(),
                name: key.to_owned(),
            }),
        }),
        ..FakeServiceOptions::of(Product::Linear)
    }
}

fn issue(service: &FakeService, reference: &str, updated: &str) {
    service.add_issue_with(FakeIssue::new(reference, reference), |issue| {
        issue.updated_at = updated.to_owned();
    });
}

impl Services {
    fn new() -> Self {
        let fake = |options| Arc::new(FakeService::new(options));
        let these = Self {
            github: fake(FakeServiceOptions::of(Product::GitHub)),
            linear: fake(workspace("meridian")),
            fnt: fake(workspace("fnt")),
        };
        these.github.add_repository(&["kestrel", "api"]);
        these.github.add_repository(&["kestrel", "web"]);
        issue(&these.github, "kestrel/api#12", "2026-11-01T10:00:00.000Z");
        issue(&these.github, "kestrel/web#1", "2026-11-01T18:00:00.000Z");
        issue(&these.linear, "MER-231", "2026-11-01T11:00:00.000Z");
        issue(&these.fnt, "FNT-12", "2026-11-01T12:00:00.000Z");
        these
    }

    fn offered(&self, connectors: &mut Connectors) {
        let github = self.github.clone();
        let linear = by_token(
            ("made-up-meridian", self.linear.clone()),
            vec![("made-up-fnt", self.fnt.clone())],
        );
        let hosts = Offered {
            make: Some(Arc::new(move |_| github.adapter())),
            access: None,
            ..Offered::from(info_of(Product::GitHub))
        };
        let tracks = Offered {
            make: Some(Arc::new(move |options| Adapter {
                host: None,
                tracker: Some(Arc::new(linear.tracker(options.credentials))),
            })),
            access: None,
            ..Offered::from(info_of(Product::Linear))
        };
        connectors.products = vec![hosts, tracks];
    }
}

/// A project whose one repository has these remotes.
fn project(remotes: Value) -> Value {
    json!({ "seed": [
        format!("INSERT INTO projects (id, name, slug, created_by_actor_id, created_at) VALUES ('{PROJECT}', 'Kestrel', 'kestrel', 'act_00000000000000000000000000000001', '2026-11-01T09:00:00.000Z')"),
        format!("INSERT INTO repository_bindings (id, project_id, slug, role, display_name, remote_fingerprints, created_at)
          VALUES ('repo_00000000000000000000000000000001', '{PROJECT}', 'api', 'main', 'api', '{remotes}', '2026-11-01T09:00:00.000Z')"),
    ] })
}

/// Connects one, a moment after the one before.
async fn connect(case: &Case, product: Product, token: &str) -> String {
    case.ground.clock.advance(Duration::from_millis(1)).await;
    let pasted = Pasted {
        product,
        web_url: None,
        user: None,
        key: None,
        token: Secret::new(token),
        connection_id: None,
    };
    let made = case.connections.connect_token(pasted, by()).await;
    made.unwrap().id
}

async fn keys(case: &Case, bound: Option<&str>) -> Vec<String> {
    let issues = case.connections.my_issues(PROJECT, bound).await.unwrap();
    issues.into_iter().map(|(_, issue)| issue.key).collect()
}

#[tokio::test]
async fn are_newest_first_from_every_tracker_and_the_projects_own_repository() {
    let services = Services::new();
    let given = project(json!(["git@github.com:kestrel/api.git"]));
    let case = Case::with(&given, |all| services.offered(all)).await;
    assert!(keys(&case, None).await.is_empty());
    connect(&case, Product::GitHub, "made-up").await;
    let linear = connect(&case, Product::Linear, "made-up-meridian").await;
    connect(&case, Product::Linear, "made-up-fnt").await;
    assert_eq!(keys(&case, None).await, ["FNT-12", "MER-231", "#12"]);
    // Bound to one, it lists that one's, beside its own repository's.
    assert_eq!(keys(&case, Some(&linear)).await, ["MER-231", "#12"]);
    // Of two changed at once, the one listed later first.
    issue(&services.fnt, "FNT-13", "2026-11-01T11:00:00.000Z");
    let all = ["FNT-12", "FNT-13", "MER-231", "#12"];
    assert_eq!(keys(&case, None).await, all);
    // One that can't answer leaves the others' listed.
    let failure = FakeFailure::default();
    services
        .linear
        .fail_next("mine", Reason::Unreachable, failure);
    assert_eq!(keys(&case, None).await, ["FNT-12", "FNT-13", "#12"]);
}

#[tokio::test]
async fn are_none_of_a_code_hosts_other_repositories_for_a_project_on_no_code_host() {
    let services = Services::new();
    let case = Case::with(&project(json!([])), |all| services.offered(all)).await;
    connect(&case, Product::GitHub, "made-up").await;
    connect(&case, Product::Linear, "made-up-meridian").await;
    assert_eq!(keys(&case, None).await, ["MER-231"]);
    assert!(!services.github.calls().contains(&"mine".to_owned()));
}

#[tokio::test]
async fn a_search_goes_on_in_the_middle_of_a_page_its_limit_cut() {
    let services = Services::new();
    // Of two workspaces, in turns: FNT-12 at noon and MER-231 an hour before are there already.
    issue(&services.linear, "MER-1", "2026-11-01T08:00:00.000Z");
    issue(&services.fnt, "FNT-1", "2026-11-01T09:00:00.000Z");
    let case = Case::with(&project(json!([])), |all| services.offered(all)).await;
    connect(&case, Product::Linear, "made-up-meridian").await;
    connect(&case, Product::Linear, "made-up-fnt").await;
    let query = |limit: usize| -> IssueQuery {
        serde_json::from_value(json!({ "state": "all", "limit": limit })).unwrap()
    };
    let keys = |found: &FoundIssues| -> Vec<String> {
        let each = found.issues.iter().map(|(_, issue)| issue.key.clone());
        each.collect()
    };
    let find = |query, from| {
        let connections = &case.connections;
        async move {
            let found = connections.find_issues(PROJECT, None, &query, from);
            found.await.unwrap()
        }
    };

    let first = find(query(3), None).await;
    assert_eq!(keys(&first), ["FNT-12", "MER-231", "FNT-1"]);
    // Read on as an agent gives it back.
    let cursor = first.next.unwrap().cursor();
    let rest = find(query(3), Some(Next::read(&cursor).unwrap())).await;
    assert_eq!(keys(&rest), ["MER-1"]);
    assert!(rest.next.is_none());
    // One at a time, each once.
    let (mut all, mut from) = (Vec::new(), None);
    loop {
        let found = find(query(1), from).await;
        all.extend(keys(&found));
        from = found.next;
        if from.is_none() {
            break;
        }
    }
    assert_eq!(all, ["FNT-12", "MER-231", "FNT-1", "MER-1"]);
    // None that no search gave.
    for none in ["not one of its own", "bm90IGpzb24", "eyJhIjp7ImF0IjoxfX0"] {
        assert!(Next::read(none).is_none(), "{none}");
    }

    // Those asked for by their keys are in the order asked.
    let within = Within {
        keys: Some(["MER-1", "FNT-12"].map(str::to_owned).to_vec()),
        ..Within::default()
    };
    let one = query(1);
    let asked = (case.connections).search_issues(PROJECT, None, (&one, &within), None);
    assert_eq!(keys(&asked.await.unwrap()), ["MER-1", "FNT-12"]);
}

/// A message of the person's in the project's coordinator thread, and what it says beside it.
fn message(n: u8, body: &str) -> Vec<String> {
    let (id, content) = (
        format!("{n:032}"),
        json!({ "text": body, "sender": "window" }),
    );
    vec![
        format!(
            "INSERT INTO user_inputs (id, project_id, thread_id, sequence, author_actor_id, command_id, body, disposition, state, accepted_at)
          VALUES ('input_{id}', '{PROJECT}', '{THREAD}', {n}, '{PERSON}', 'cmd_{id}', '{body}', 'after_current', 'queued', '2026-11-01T09:00:00.000Z')"
        ),
        format!(
            "INSERT INTO thread_items (id, project_id, thread_id, sequence, kind, content, user_input_id, created_at)
          VALUES ('item_{id}', '{PROJECT}', '{THREAD}', {n}, 'user_message', '{content}', 'input_{id}', '2026-11-01T09:00:00.000Z')"
        ),
    ]
}

#[tokio::test]
async fn unfurl_where_their_link_was_pasted_and_so_does_a_change() {
    let services = Services::new();
    let mut given = project(json!([]));
    let seed = given["seed"].as_array_mut().unwrap();
    seed.push(json!(format!(
        "INSERT INTO threads (id, project_id, kind, owner_actor_id, created_at)
      VALUES ('{THREAD}', '{PROJECT}', 'coordinator', '{PERSON}', '2026-11-01T09:00:00.000Z')"
    )));
    let said = "Compare https://github.com/kestrel/api/pull/1 with https://github.com/kestrel/api/pull/9, and https://github.com/kestrel/api/issues/12, not https://example.com/x";
    let messages = [
        message(1, said),
        message(2, "Only https://example.com/x here."),
    ];
    seed.extend(messages.concat().into_iter().map(Value::from));
    let case = Case::with(&given, |all| services.offered(all)).await;
    connect(&case, Product::GitHub, "made-up").await;
    let host = services.github.adapter().host.unwrap();
    let repository = host
        .repository(&["kestrel".to_owned(), "api".to_owned()])
        .await
        .unwrap();
    let change = NewChange {
        title: "Draft one".to_owned(),
        source: "a".to_owned(),
        target: "main".to_owned(),
        draft: true,
        body: String::new(),
        from: None,
    };
    host.open_change(&repository, &change).await.unwrap();
    for n in 1..=3 {
        case.connections.unfurl_input(&format!("cmd_{n:032}"));
    }
    case.ground.base.background.settled().await;
    let kept = case
        .ground
        .rows("SELECT content FROM thread_items ORDER BY sequence")
        .await;
    let read = |row: &Value| serde_json::from_str(row[0].as_str().unwrap()).unwrap();
    let kept: Vec<Value> = kept.as_array().unwrap().iter().map(read).collect();
    assert_eq!(
        kept[0],
        json!({ "text": said, "sender": "window", "links": [
            { "kind": "change", "product": "github", "key": "PR #1", "title": "Draft one",
              "url": "https://github.com/kestrel/api/pull/1", "pasted": "https://github.com/kestrel/api/pull/1",
              "state": "draft", "repository": "kestrel/api" },
            { "kind": "issue", "product": "github", "key": "#12", "title": "kestrel/api#12", "url": kept[0]["links"][1]["url"],
              "pasted": "https://github.com/kestrel/api/issues/12", "status": kept[0]["links"][1]["status"],
              "priority": null, "container": kept[0]["links"][1]["container"] },
        ] })
    );
    // Links nothing connected opens stay as they are.
    assert_eq!(
        kept[1],
        json!({ "text": "Only https://example.com/x here.", "sender": "window" })
    );
}

#[tokio::test]
async fn a_host_hears_nothing_of_althar_s_that_looks_like_a_credential_and_a_person_s_words_as_they_are()
 {
    let services = Services::new();
    let case = Case::with(&project(json!([])), |all| services.offered(all)).await;
    let id = connect(&case, Product::GitHub, "made-up").await;
    let host = case
        .connections
        .adapters(&id)
        .await
        .unwrap()
        .1
        .host
        .unwrap();
    let repository = ["kestrel".to_owned(), "api".to_owned()];
    let repository = host.repository(&repository).await.unwrap();
    let secret = format!("sk-{}", "words-4-".repeat(3));
    let change = NewChange {
        title: format!("Send {secret}"),
        source: "a".to_owned(),
        target: "main".to_owned(),
        draft: false,
        body: format!("Sends {secret}."),
        from: None,
    };
    let opened = host.open_change(&repository, &change).await.unwrap();
    assert_eq!(
        [opened.title.as_str(), &opened.body],
        ["Send [REDACTED]", "Sends [REDACTED]."]
    );
    // What a person added stays as they wrote it.
    let theirs = format!("Dana: with {secret}.");
    let n = opened.number.0 as u64;
    let body = format!("{}\n\n{theirs}", opened.body);
    services.github.edit_by_hand(n, None, Some(&body));
    let read = host
        .change(&repository, opened.number, false)
        .await
        .unwrap();
    let edit = ChangeEdit {
        title: Some(format!("Send no {secret}")),
        body: Some(format!("No {secret}.\n\n{theirs}")),
        ..ChangeEdit::default()
    };
    let edited = host.edit_change(&repository, &read, &edit).await.unwrap();
    assert_eq!(edited.title, "Send no [REDACTED]");
    assert_eq!(edited.body, format!("No [REDACTED].\n\n{theirs}"));
    let reply = Reply {
        body: format!("Not {secret}."),
        thread_id: None,
    };
    let said = host.reply(&repository, read.number, &reply).await.unwrap();
    assert_eq!(said.body, "Not [REDACTED].");
    let anew = format!("Nor {secret}.");
    let anew = host.edit_comment(&repository, read.number, &said.id, &anew);
    assert_eq!(anew.unwrap().await.unwrap().body, "Nor [REDACTED].");
    // A review an agent wrote, and one a person had before them.
    let comment = LineComment {
        path: "a.ts".to_owned(),
        line: 1,
        body: secret.clone(),
    };
    let mut review = NewReview {
        event: ReviewEvent::Comment,
        body: secret.clone(),
        commit: None,
        comments: vec![comment],
        typed: false,
    };
    for typed in [false, true] {
        review.typed = typed;
        let posted = host.post_review(&repository, read.number, &review).await;
        posted.unwrap();
    }
    let posted = services.github.reviews_posted();
    let said = posted
        .iter()
        .map(|one| [&one.review.body, &one.review.comments[0].body]);
    let hidden = "[REDACTED]".to_owned();
    assert_eq!(
        said.collect::<Vec<_>>(),
        [[&hidden, &hidden], [&secret, &secret]]
    );
}
