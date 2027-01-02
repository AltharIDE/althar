//! What an agent does of a connected service past what Althar models of it, where its own API answers: here Linear's, by its
//! real client. That a service's own API out of reach is said so, and what is refused before it is asked, is held to the
//! TypeScript's by the harness's scenarios (packages/runtime-conformance/scenarios/integrations.ts).

#[path = "../../store/tests/support/mod.rs"]
mod support;

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use althar_connectors::code_hosts::branch_copy::{CopyMerge, CopyMerged, MergeInCopy};
use althar_connectors::http::{Fetch, Headers, NoReply, Request, Response};
use althar_connectors::model::Product;
use althar_connectors::products::info_of;
use althar_connectors::testing::{FakePullRequest, FakeService, FakeServiceOptions};
use althar_git::environment::Environment;
use althar_git::{Git, Parts as GitParts};
use althar_kit::background::AfterOpen;
use althar_kit::machine::spawner::Lanes;
use althar_record::json::Json;
use althar_rt_place::agents::Agents;
use althar_rt_place::connections::{
    self, Apps, CliTokens, CliTool, CliUnanswered, Connections, Connectors, Offered,
};
use althar_rt_place::going::NothingGoes;
use althar_rt_place::secrets::{InMemory, Secrets as _};
use althar_rt_sessions::input::files::SentFiles;
use althar_rt_store::follow_ups::FollowUps;
use althar_rt_store::{Instance, Reads};
use althar_rt_workflow::changes::lead::{Idle, Lead, Told};
use althar_rt_workflow::drafts::{self, Drafts};
use althar_rt_workflow::errands::Errands;
use althar_rt_workflow::errands::tools::ErrandTools;
use althar_rt_workflow::failed::Failed;
use althar_rt_workflow::integrations::{self, IntegrationTools};
use althar_tools::access::Access;
use althar_tools::catalog::Role;
use althar_tools::failure::{Failure, Fault};
use althar_tools::registry::{Answer, Call};
use althar_web::Secret;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};

use support::home::{Home, PERSON, PROJECT, SESSION};

const AT: &str = "2026-11-02T08:00:00.000Z";
const SYSTEM: &str = "act_00000000000000000000000000000002";
const DEVICE: &str = "dev_00000000000000000000000000000001";
const LAUNCH: &str = "rt_00000000000000000000000000000001";
const COORDINATOR: &str = "thr_00000000000000000000000000000001";
const MESSAGE: &str = "input_00000000000000000000000000000001";
const TURN: &str = "turn_00000000000000000000000000000001";
const CONNECTION: &str = "conn_00000000000000000000000000000001";
/// What reads as a credential by its header's name, and is none.
const SECRET: &str = "Authorization: Basic made-up-for-a-test";

/// Linear, answering what it is asked in the order given; none is an answer lost on its way.
#[derive(Clone, Default)]
struct Linear(Arc<Mutex<Played>>);

#[derive(Default)]
struct Played {
    answers: VecDeque<Option<Value>>,
    asked: Vec<Value>,
}

impl Linear {
    fn answers(&self, answers: impl IntoIterator<Item = Option<Value>>) {
        self.0.lock().unwrap().answers.extend(answers);
    }

    /// What it was asked since this was last asked, all it was to answer having been.
    fn asked(&self) -> Vec<Value> {
        let mut played = self.0.lock().unwrap();
        assert!(played.answers.is_empty(), "it wasn't asked all of it");
        std::mem::take(&mut played.asked)
    }
}

impl Fetch for Linear {
    fn fetch(&self, request: Request) -> BoxFuture<'_, Result<Response, NoReply>> {
        let mut played = self.0.lock().unwrap();
        let body = request.body.expect("Linear is only asked by its GraphQL");
        let body: Value = serde_json::from_slice(&body).unwrap();
        let answer = played.answers.pop_front();
        played.asked.push(body);
        let answer = answer.expect("nothing more was to be asked");
        Box::pin(async move {
            let answer = answer.ok_or(NoReply("Error: the line went dead"))?;
            let data = json!({ "data": answer }).to_string();
            Ok(Response::whole(200, Headers::default(), data))
        })
    }
}

struct Nothing;

impl CliTokens for Nothing {
    fn token<'a>(
        &'a self,
        _: CliTool,
        _: &'a str,
    ) -> BoxFuture<'a, Result<Option<Secret>, CliUnanswered>> {
        Box::pin(async { Ok(None) })
    }
}

impl MergeInCopy for Nothing {
    fn merge(&self, _: CopyMerge) -> BoxFuture<'_, CopyMerged> {
        Box::pin(async { CopyMerged::Refused("no copies here".to_owned()) })
    }
}

impl Lead for Nothing {
    fn hears(&self) -> bool {
        false
    }

    fn running(&self, _: &str) -> bool {
        false
    }

    fn tell(&self, _: Told) -> BoxFuture<'_, Result<String, Failed>> {
        Box::pin(async { Ok(String::new()) })
    }

    fn start_last(&self, _: String) -> BoxFuture<'_, Result<bool, Failed>> {
        Box::pin(async { Ok(false) })
    }

    fn until_idle(&self, _: String, _: std::time::Duration) -> BoxFuture<'_, Idle> {
        Box::pin(async { Idle::Idle })
    }
}

/// A coordinator in a turn the person's message began, with a Linear workspace connected.
struct Stage {
    home: Home,
    linear: Linear,
    github: Arc<FakeService>,
    tools: IntegrationTools,
}

impl Stage {
    async fn new() -> Self {
        let home = Home::of(&Json::Null);
        let seed = format!(
            "INSERT INTO devices (id, name, created_at) SELECT '{DEVICE}', 'Mac', '{AT}' WHERE NOT EXISTS (SELECT 1 FROM devices WHERE id = '{DEVICE}');
             INSERT INTO actors (id, kind, display_name, created_at) VALUES ('{PERSON}', 'person', 'You', '{AT}'),
               ('{SYSTEM}', 'system', 'Althar', '{AT}');
             INSERT INTO projects (id, slug, name, created_by_actor_id, created_at) VALUES ('{PROJECT}', 'kestrel', 'Kestrel', '{PERSON}', '{AT}');
             INSERT INTO threads (id, project_id, kind, owner_actor_id, created_at) VALUES ('{COORDINATOR}', '{PROJECT}', 'coordinator', '{PERSON}', '{AT}');
             INSERT INTO runtime_instances (id, device_id, pid, app_version, started_at) VALUES ('{LAUNCH}', '{DEVICE}', 1, '1', '{AT}');
             INSERT INTO connections (id, device_id, product, web_url, api_url, account_id, account_login, auth, credential_ref, state,
                 workspace_key, workspace_name, created_at, updated_at)
               VALUES ('{CONNECTION}', '{DEVICE}', 'linear', 'https://linear.app', 'https://api.linear.app/graphql', 'me', 'you', 'token',
                 'its-token', 'ready', 'kestrel', 'Kestrel', '{AT}', '{AT}');
             INSERT INTO user_inputs (id, project_id, thread_id, sequence, command_id, body, author_actor_id, disposition, state, sender_kind, accepted_at)
               VALUES ('{MESSAGE}', '{PROJECT}', '{COORDINATOR}', 1, 'cmd_00000000000000000000000000000001', 'Write it down.', '{PERSON}', 'after_current', 'delivered', 'window', '{AT}');
             INSERT INTO turn_deliveries (id, project_id, thread_id, provider_session_id, origin, state, controller_generation, requested_at)
               VALUES ('{TURN}', '{PROJECT}', '{COORDINATOR}', '{SESSION}', 'person', 'delivered', 1, '{AT}');
             INSERT INTO turn_delivery_inputs (delivery_id, user_input_id, project_id, position) VALUES ('{TURN}', '{MESSAGE}', '{PROJECT}', 1);"
        );
        home.beside.execute_batch(&seed).unwrap();
        let instance = Instance {
            workspace_id: "ws_1".to_owned(),
            device_id: DEVICE.to_owned(),
            person_id: PERSON.to_owned(),
            system_id: SYSTEM.to_owned(),
            coordinator_id: PERSON.to_owned(),
        };
        let linear = Linear::default();
        let github = Arc::new(FakeService::new(FakeServiceOptions::of(Product::GitHub)));
        let tools = begin(&home, &instance, (&linear, &github)).await;
        Self {
            home,
            linear,
            github,
            tools,
        }
    }

    async fn calls(&self, tool: &str, input: Value) -> Result<String, String> {
        let access = Access {
            role: Role::Coordinator,
            project_id: PROJECT.to_owned(),
            thread_id: COORDINATOR.to_owned(),
            session_id: SESSION.to_owned(),
            task_id: None,
            turn: None,
        };
        let input = serde_json::from_value(input).ok();
        let handlers = integrations::handlers::<()>(&self.tools);
        let done = handlers.done(tool, Call { input, access }).await;
        match done.unwrap() {
            Ok(Answer::Text(said)) => Ok(said),
            Err(Failure::Refused(said)) => Err(said),
            Err(Failure::Failed(fault)) => Err(fault.message.unwrap()),
            other => panic!("{tool} answers no words: {other:?}"),
        }
    }

    fn receipts(&self) -> String {
        let kept = "SELECT target, state, request FROM mutation_receipts ORDER BY rowid";
        self.home.read(kept).text()
    }
}

async fn begin(
    home: &Home,
    instance: &Instance,
    (linear, github): (&Linear, &Arc<FakeService>),
) -> IntegrationTools {
    let reads = Reads::new(home.ledger.store().clone());
    let secrets = InMemory::default();
    let token = Secret::new(r#"{"kind":"token","token":"made-up-for-a-test"}"#);
    secrets.set("its-token", token).await.unwrap();
    let live = Connectors::live(
        Apps {
            client_ids: HashMap::new(),
            github: None,
        },
        Arc::new(linear.clone()),
        Arc::new(Nothing),
        Arc::new(Nothing),
    );
    let git = Git::new(GitParts {
        spawner: Arc::new(Lanes::new()),
        clock: home.clock.shared(),
        opened: AfterOpen::immediate(),
        environment: Environment::of(std::env::vars()),
    });
    let github = github.clone();
    let github = Offered {
        info: *info_of(Product::GitHub),
        make: Some(Arc::new(move |_| github.adapter())),
        access: None,
    };
    let connections = Connections::begin(connections::Parts {
        ledger: home.ledger.clone(),
        reads: reads.clone(),
        instance: Arc::new(instance.clone()),
        secrets: Arc::new(secrets),
        connectors: Arc::new(Connectors {
            products: vec![Offered::from(info_of(Product::Linear)), github],
            callback_port: 0,
            ..live
        }),
        git: git.clone(),
        background: home.background.clone(),
        scope: Arc::new(home.scope.child()),
        after_open: AfterOpen::immediate(),
    })
    .await;
    let says = |failed: Failed| Fault::of("Failed", &failed.says());
    let errands = Errands::new(
        home.ledger.clone(),
        instance.clone(),
        LAUNCH.to_owned(),
        home.clock.shared(),
    );
    let drafts = Drafts::new(drafts::Parts {
        ledger: home.ledger.clone(),
        instance: instance.clone(),
        connections: connections.clone(),
        git: git.clone(),
        clock: home.clock.shared(),
        agents: Agents::new([]),
        going: Arc::new(NothingGoes),
        lead: Arc::new(Nothing),
        follow_ups: FollowUps::followed(
            home.ledger.clone(),
            home.background.clone(),
            home.scope.child(),
            LAUNCH.to_owned(),
            |_, _| &[],
        ),
        launch_id: LAUNCH.to_owned(),
    });
    let tools = IntegrationTools::default();
    tools.stand_on(integrations::Parts {
        ledger: home.ledger.clone(),
        reads: reads.clone(),
        instance: instance.clone(),
        connections,
        git,
        drafts,
        files: SentFiles {
            reads,
            device_id: DEVICE.to_owned(),
            coordinator_folder: Arc::new(|_| PathBuf::from("/nowhere")),
            granted: Arc::new(|_| None),
        },
        errands: ErrandTools {
            errands: Arc::new(errands),
            says,
        },
        says,
    });
    tools
}

/// An issue as Linear answers a read of it.
fn issue() -> Value {
    json!({ "issue": {
        "id": "issue-1", "identifier": "KES-1", "title": "It loses a cent", "description": "On refunds.",
        "url": "https://linear.app/kestrel/issue/KES-1", "priority": 0, "priorityLabel": "No priority",
        "updatedAt": AT, "createdAt": AT, "state": { "name": "Todo", "type": "unstarted" }, "assignee": null,
        "labels": { "nodes": [] }, "team": { "key": "KES", "name": "Kestrel" }, "project": null,
        "projectMilestone": null, "cycle": null, "parent": null, "dueDate": null, "estimate": null,
    } })
}

fn saved(ok: bool) -> Value {
    json!({ "result": { "success": ok, "document": { "id": "doc-1" } } })
}

#[tokio::test]
async fn a_resource_saved_keeps_what_it_said_and_sends_no_credential_an_agent_wrote() {
    let stage = Stage::new().await;
    let said = format!("How it signs in: {SECRET}");
    let was = json!({ "result": { "id": "doc-1", "title": "Notes", "content": said } });
    stage.linear.answers([Some(was), Some(saved(true))]);
    let input = json!({
        "entity": "document", "id": "doc-1", "message": MESSAGE,
        "data": { "content": format!("{said}\n\nAnd it rounds."), "title": format!("Notes {SECRET}") },
    });
    let answer = stage.calls("save_linear_resource", input.clone()).await;
    let answer = answer.unwrap();
    let asked = stage.linear.asked();
    let sent = &asked[1]["variables"];
    assert_eq!(sent["id"], "doc-1");
    // What the document said already goes back as it was; what the agent wrote anew goes without.
    assert_eq!(
        sent["input"]["content"],
        format!("{said}\n\nAnd it rounds.")
    );
    let title = sent["input"]["title"].as_str().unwrap();
    assert!(
        title.starts_with("Notes ") && !title.contains("made-up"),
        "{title}"
    );
    assert!(!stage.receipts().contains("made-up"));
    // Asked again, it is answered from its receipt.
    let again = stage.calls("save_linear_resource", input).await;
    assert_eq!(again.unwrap(), answer);
    assert!(stage.linear.asked().is_empty());
}

#[tokio::test]
async fn a_write_whose_answer_was_lost_is_never_sent_again_and_one_refused_may_be() {
    let stage = Stage::new().await;
    let viewer = || Some(json!({ "viewer": { "id": "me" } }));
    let input = |title: &str| json!({ "entity": "document", "data": { "title": title }, "message": MESSAGE });
    stage.linear.answers([viewer(), None]);
    let lost = stage.calls("save_linear_resource", input("One")).await;
    let lost = lost.unwrap_err();
    assert!(
        lost.starts_with("The action’s answer is uncertain: "),
        "{lost}"
    );
    stage.linear.asked();
    let again = stage.calls("save_linear_resource", input("One")).await;
    assert!(again.unwrap_err().contains("will not"));
    assert!(stage.linear.asked().is_empty());
    // One Linear says it didn't apply wasn't done: it may be asked for again.
    stage
        .linear
        .answers([viewer(), Some(saved(false)), viewer(), Some(saved(true))]);
    let refused = stage.calls("save_linear_resource", input("Two")).await;
    assert_eq!(
        refused.unwrap_err(),
        "The service did not apply the requested change."
    );
    let done = stage.calls("save_linear_resource", input("Two")).await;
    assert!(done.unwrap().contains("\"success\":true"));
    assert_eq!(stage.linear.asked().len(), 4);
}

#[tokio::test]
async fn an_issue_s_comments_and_relations_are_its_own() {
    let stage = Stage::new().await;
    // Linear has no such issue: said so, never an empty answer.
    let elsewhere =
        json!({ "issue": "#7", "comment": "c1", "body": "It rounds.", "message": MESSAGE });
    let none = stage.calls("edit_issue_comment", elsewhere).await;
    let words = "Althar can’t read #7: no connected tracker has it.";
    assert_eq!(none.unwrap_err(), words);
    let of = |id: &str| json!({ "comment": { "id": "c1", "issue": { "id": id }, "parent": null } });
    let input =
        json!({ "issue": "KES-1", "comment": "c1", "body": "It rounds now.", "message": MESSAGE });
    stage.linear.answers([Some(issue()), Some(of("issue-2"))]);
    let theirs = stage.calls("edit_issue_comment", input.clone()).await;
    assert_eq!(
        theirs.unwrap_err(),
        "That comment belongs to another issue."
    );
    stage.linear.asked();
    let viewer = || Some(json!({ "viewer": { "id": "me" } }));
    let done = Some(json!({ "result": { "success": true } }));
    stage
        .linear
        .answers([Some(issue()), Some(of("issue-1")), viewer(), done.clone()]);
    stage.calls("reply_to_issue_comment", input).await.unwrap();
    let replied = stage.linear.asked().pop().unwrap();
    let expected = json!({ "issueId": "issue-1", "body": "It rounds now.", "parentId": "c1" });
    assert_eq!(replied["variables"]["input"], expected);
    let blocked =
        json!({ "issue": "KES-1", "related": "issue-9", "type": "blocked_by", "message": MESSAGE });
    stage.linear.answers([Some(issue()), viewer(), done]);
    stage.calls("change_issue_relation", blocked).await.unwrap();
    let related = stage.linear.asked().pop().unwrap();
    let expected = json!({ "issueId": "issue-9", "relatedIssueId": "issue-1", "type": "blocks" });
    assert_eq!(related["variables"]["input"], expected);
}

#[tokio::test]
async fn a_raw_call_that_writes_waits_for_the_person_s_word_and_one_that_reads_does_not() {
    let stage = Stage::new().await;
    let page = json!({ "issues": { "nodes": [] } });
    stage.linear.answers([Some(page)]);
    let reads = json!({ "query": "{ issues { nodes { id } } }" });
    let read = stage.calls("tracker_api", reads).await.unwrap();
    assert_eq!(
        read,
        r#"{"status":200,"body":{"issues":{"nodes":[]}},"next":null}"#
    );
    stage.linear.asked();
    let writes = json!({ "query": "mutation { issueArchive(id: \"issue-1\") { success } }", "message": "input_none" });
    assert!(stage.calls("tracker_api", writes).await.is_err());
    assert!(stage.linear.asked().is_empty());
    assert_eq!(stage.receipts(), "[]");
}

#[tokio::test]
async fn a_review_posted_from_its_card_is_posted_once_though_what_went_up_was_cleaned() {
    let stage = Stage::new().await;
    let head = "a".repeat(40);
    stage.github.add_repository(&["kestrel", "api"]);
    let change = stage.github.add_pull_request(FakePullRequest {
        path: vec!["kestrel".to_owned(), "api".to_owned()],
        title: "Round up".to_owned(),
        author: "mara".to_owned(),
        source: Some("round-up".to_owned()),
        head_sha: Some(head.clone()),
        ..FakePullRequest::default()
    });
    let (task, thread) = (
        format!("task_{}", "7".repeat(32)),
        format!("thr_{}", "7".repeat(32)),
    );
    let (draft, url) = (format!("rdr_{}", "1".repeat(32)), &change.url);
    let seed = format!(
        "INSERT INTO connections (id, device_id, product, web_url, api_url, account_id, account_login, auth, credential_ref, state, created_at, updated_at)
           VALUES ('conn_00000000000000000000000000000002', '{DEVICE}', 'github', 'https://github.com', 'https://api.github.com', '1', 'you', 'token', 'its-token', 'ready', '{AT}', '{AT}');
         INSERT INTO tasks (id, project_id, title, slug, state, created_by_actor_id, created_at) VALUES ('{task}', '{PROJECT}', 'Read it', 'read-it', 'open', '{PERSON}', '{AT}');
         INSERT INTO threads (id, project_id, kind, task_id, created_at) VALUES ('{thread}', '{PROJECT}', 'task', '{task}', '{AT}');
         INSERT INTO review_drafts (id, project_id, task_id, thread_id, connection_id, product, repository, number, url, title, author, outside,
             head_commit, account, suggested, summary, comments, state, drafted_by_actor_id, created_at, updated_at)
           VALUES ('{draft}', '{PROJECT}', '{task}', '{thread}', 'conn_00000000000000000000000000000002', 'github', 'kestrel/api', 1, '{url}', 'Round up', 'mara', 0,
             '{head}', 'person', 'changes', 'It loses a cent. {SECRET}', '[]', 'pending', '{SYSTEM}', '{AT}', '{AT}');"
    );
    stage.home.beside.execute_batch(&seed).unwrap();
    let input = json!({ "draft": draft, "message": MESSAGE });
    let card = stage.calls("post_review", input.clone()).await.unwrap();
    let card: Value = serde_json::from_str(&card).unwrap();
    assert_eq!(
        (&card["state"], &card["verdict"]),
        (&json!("posted"), &json!("changes"))
    );
    assert!(!card["summary"].as_str().unwrap().contains("made-up"));
    // Asked again, it says the same, and posts nothing.
    let again = stage.calls("post_review", input).await.unwrap();
    assert_eq!(serde_json::from_str::<Value>(&again).unwrap(), card);
    let kept: Vec<Value> = serde_json::from_str(&stage.receipts()).unwrap();
    assert_eq!((kept.len(), stage.github.reviews_posted().len()), (1, 1));
}
