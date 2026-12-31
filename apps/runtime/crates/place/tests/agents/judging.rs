//! The coordinator's turn that judges a permission request (packages/runtime/tests/policy/permissions/permissionJudge.test.ts):
//! it has no tools, two run at once, each ends within its time, and whatever goes wrong asks the person.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_agents::connection::{Connector, PermissionRequest, Transport};
use althar_agents::processes::Processes;
use althar_agents::registry::{Agent, NoLaunch};
use althar_kit::background::Scope;
use althar_rt_place::agents::judging::{CoordinatorJudges, Parts};
use althar_rt_place::agents::reaching::{Reaches, Start};
use althar_rt_place::policy::permissions::judge::{JudgeInput, Judges as _, Judgment, Ruling, ask};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader, DuplexStream};

use crate::models::Run;
use crate::support::Ground;

const PROJECT: &str = "proj_00000000000000000000000000000001";
const TASK: &str = "task_00000000000000000000000000000001";
const LEAD: &str = "thr_00000000000000000000000000000002";
const HELD: usize = 1 << 16;

/// What a judge's agent does with its turn.
#[derive(Clone)]
enum Does {
    /// Says this, with what it cost.
    Says(String),
    /// Asks to use a tool first, then says how it was answered, as its reason.
    Asks,
    /// Never answers.
    Hangs,
}

/// Every agent, as a judge, and what they were asked.
struct Judge {
    does: Does,
    asked: Arc<Mutex<Vec<(String, Value)>>>,
    folders: Mutex<Vec<String>>,
}

impl Judge {
    fn asked(&self, method: &str) -> Vec<Value> {
        let asked = self.asked.lock().unwrap();
        let of = asked.iter().filter(|(one, _)| one == method);
        of.map(|(_, params)| params.clone()).collect()
    }
}

impl Reaches for Judge {
    #[expect(
        clippy::disallowed_methods,
        reason = "the agent is another program, not the runtime's work"
    )]
    fn reach(&self, agent: Arc<Agent>, start: Start) -> BoxFuture<'_, Result<Transport, NoLaunch>> {
        self.folders.lock().unwrap().push(start.cwd.clone());
        let (input, hears) = tokio::io::duplex(HELD);
        let (speaks, output) = tokio::io::duplex(HELD);
        let mode = agent.modes.read_only.clone();
        tokio::spawn(plays(
            self.does.clone(),
            mode,
            self.asked.clone(),
            (hears, speaks),
        ));
        Box::pin(async {
            Ok(Transport::InProcess {
                input: Box::new(input),
                output: Box::new(output),
            })
        })
    }
}

async fn plays(
    does: Does,
    mode: Option<String>,
    asked: Arc<Mutex<Vec<(String, Value)>>>,
    (hears, mut speaks): (DuplexStream, DuplexStream),
) {
    let mut lines = BufReader::new(hears).lines();
    let mut prompt = Value::Null;
    let update = |update: Value| json!({ "jsonrpc": "2.0", "method": "session/update", "params": { "sessionId": "judging", "update": update } });
    let says = |text: &str| {
        [
            update(
                json!({ "sessionUpdate": "usage_update", "used": 100, "size": 10_000, "cost": { "amount": 0.002, "currency": "USD" } }),
            ),
            update(
                json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": text } }),
            ),
        ]
    };
    let ended = |id: &Value| json!({ "jsonrpc": "2.0", "id": id, "result": { "stopReason": "end_turn", "usage": { "inputTokens": 100, "outputTokens": 20, "totalTokens": 120 } } });
    while let Ok(Some(line)) = lines.next_line().await {
        let heard: Value = serde_json::from_str(&line).unwrap();
        let method = heard["method"].as_str().unwrap_or_default().to_owned();
        asked
            .lock()
            .unwrap()
            .push((method.clone(), heard["params"].clone()));
        let answers =
            |result: Value| vec![json!({ "jsonrpc": "2.0", "id": heard["id"], "result": result })];
        let said = match (method.as_str(), &does) {
            ("initialize", _) => answers(json!({ "protocolVersion": 1, "agentCapabilities": {} })),
            ("session/new", _) => {
                let modes = json!([{ "id": mode, "name": "Read" }]);
                answers(
                    json!({ "sessionId": "judging", "modes": { "currentModeId": mode, "availableModes": modes } }),
                )
            }
            ("session/prompt", Does::Says(text)) => {
                let mut said = says(text).to_vec();
                said.push(ended(&heard["id"]));
                said
            }
            ("session/prompt", Does::Asks) => {
                prompt = heard["id"].clone();
                vec![
                    json!({ "jsonrpc": "2.0", "id": 77, "method": "session/request_permission", "params": {
                    "sessionId": "judging",
                    "toolCall": { "toolCallId": "write", "title": "Write a file", "kind": "edit" },
                    "options": [
                        { "optionId": "yes", "name": "Allow", "kind": "allow_once" },
                        { "optionId": "no", "name": "Reject", "kind": "reject_once" },
                    ],
                } }),
                ]
            }
            ("session/prompt", Does::Hangs) => Vec::new(),
            // How it answered what was asked.
            ("", _) if heard["id"] == 77 => {
                let how = heard["result"]["outcome"]["optionId"]
                    .as_str()
                    .unwrap_or("nothing");
                let text = json!({ "decision": "deny", "reason": format!("Answered {how}.") });
                let mut said = says(&text.to_string()).to_vec();
                said.push(ended(&prompt));
                said
            }
            _ if heard.get("id").is_some() && !method.is_empty() => answers(json!({})),
            _ => Vec::new(),
        };
        for one in said {
            if speaks
                .write_all(format!("{one}\n").as_bytes())
                .await
                .is_err()
            {
                return;
            }
        }
    }
}

/// A project whose coordinator last ran on `agent`, with a task at work.
async fn ground(agent: &str) -> Ground {
    let at = "2026-11-01T09:00:00.000Z";
    let seed = format!(
        "INSERT INTO projects (id, slug, name, created_by_actor_id, created_at) SELECT '{PROJECT}', 'books', 'Books', id, '{at}' FROM actors;
         INSERT INTO threads (id, project_id, kind, owner_actor_id, created_at)
           SELECT 'thr_00000000000000000000000000000001', '{PROJECT}', 'coordinator', id, '{at}' FROM actors;
         INSERT INTO tasks (id, project_id, title, slug, state, created_by_actor_id, created_at)
           SELECT '{TASK}', '{PROJECT}', 'Round up', 'round-up', 'open', id, '{at}' FROM actors;
         INSERT INTO threads (id, project_id, kind, task_id, created_at) VALUES ('{LEAD}', '{PROJECT}', 'task', '{TASK}', '{at}');
         INSERT INTO provider_sessions (id, project_id, thread_id, agent_id, state, started_at)
           VALUES ('sess_00000000000000000000000000000001', '{PROJECT}', 'thr_00000000000000000000000000000001', '{agent}', 'stopped', '{at}')"
    );
    Ground::of(&json!({ "seed": [seed] })).await
}

fn judges(ground: &Ground, does: Does) -> (CoordinatorJudges, Arc<Judge>) {
    let run = Run::over(ground, &json!([]));
    let judge = Arc::new(Judge {
        does,
        asked: Arc::default(),
        folders: Mutex::default(),
    });
    let base = ground.base.clone();
    let processes = Processes::new(&base.background, base.computer.env.clone());
    let parts = Parts {
        connector: Connector::new(&processes),
        accounts: run.accounts,
        sign_ins: run.sign_ins,
        limits: run.limits,
        reaches: judge.clone(),
        base,
    };
    (CoordinatorJudges::new(parts), judge)
}

fn asked() -> JudgeInput {
    JudgeInput {
        project_id: PROJECT.to_owned(),
        thread_id: LEAD.to_owned(),
        task_id: Some(TASK.to_owned()),
        request: PermissionRequest {
            session_id: "lead".to_owned(),
            tool_call_id: "call-1".to_owned(),
            title: "touch one.txt".to_owned(),
            kind: serde_json::from_value(json!("execute")).unwrap(),
            raw_input: Some(json!({ "command": "touch one.txt" })),
            paths: Vec::new(),
            options: Vec::new(),
            mcp: None,
            althar: None,
        },
        rules: serde_json::from_value(
            json!({ "mode": "coordinator", "ask": [], "never": [], "allow": [], "commands": [] }),
        )
        .unwrap(),
        folder: serde_json::from_value(json!({ "worktree": "/nowhere", "defaultBranch": "main" }))
            .unwrap(),
    }
}

async fn judged(does: Does) -> (Judgment, Arc<Judge>) {
    let ground = ground("claude-code").await;
    let (judges, judge) = judges(&ground, does);
    let judgment = judges.judge(asked()).await;
    for folder in judge.folders.lock().unwrap().iter() {
        assert!(!std::path::Path::new(folder).exists(), "{folder} is left");
    }
    (judgment, judge)
}

#[tokio::test]
async fn a_request_is_judged_in_a_turn_with_no_tools_and_its_receipt_is_kept() {
    let says = r#"{"decision":"allow","reason":"The task needs it."}"#;
    let (judgment, judge) = judged(Does::Says(says.to_owned())).await;
    assert_eq!(judgment.decision, Ruling::Allow, "{judgment:?}");
    assert_eq!(judgment.reason, "The task needs it.");
    assert_eq!(judgment.agent_id.as_deref(), Some("claude-code"));
    assert_eq!(judgment.session_id.as_deref(), Some("judging"));
    assert!(judgment.account_id.is_some());
    assert_eq!(judgment.cost.map(|cost| cost.amount), Some(0.002));
    assert_eq!(json!(judgment.usage)["totalTokens"], 120);
    let began = &judge.asked("session/new")[0];
    let options = &began["_meta"]["claudeCode"]["options"];
    assert_eq!(options["tools"], json!([]), "{began}");
    assert_eq!(options["settings"]["disableAllHooks"], true);
    assert_eq!(began["mcpServers"], json!([]));
}

#[tokio::test]
async fn a_judge_that_asks_for_a_tool_is_told_no() {
    let (judgment, _) = judged(Does::Asks).await;
    assert_eq!(judgment.decision, Ruling::Deny, "{judgment:?}");
    assert_eq!(judgment.reason, "Answered no.");
}

#[tokio::test]
async fn an_answer_that_cannot_be_read_asks_the_person() {
    for says in ["Yes.".to_owned(), "é".repeat(8_001)] {
        let (judgment, _) = judged(Does::Says(says)).await;
        assert_eq!(judgment.decision, Ruling::Ask);
        assert_eq!(judgment.reason, ask::INVALID);
    }
}

#[tokio::test]
async fn an_agent_whose_tools_cannot_be_taken_away_judges_nothing() {
    let ground = ground("codex").await;
    let (judges, judge) = judges(&ground, Does::Hangs);
    let judgment = judges.judge(asked()).await;
    assert_eq!(judgment.reason, ask::NOT_WITHOUT_TOOLS);
    assert!(judge.folders.lock().unwrap().is_empty());
}

#[tokio::test]
async fn two_judge_at_once_and_each_ends_within_its_time() {
    let ground = ground("claude-code").await;
    let (judges, judge) = judges(&ground, Does::Hangs);
    let scope = Scope::new();
    let background = &ground.base.background;
    let judging: Vec<_> = (0..3)
        .map(|_| background.fork("a judgment", &scope, judges.judge(asked())))
        .collect();
    let started = async {
        while judge.asked("session/prompt").len() < 2 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(20), started)
        .await
        .expect("two judge");
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(judge.asked("session/new").len(), 2);
    ground.clock.advance(Duration::from_secs(60)).await;
    for one in judging {
        let judgment = one.join().await.done().expect("a judgment");
        assert_eq!(judgment.decision, Ruling::Ask);
        assert_eq!(judgment.reason, ask::TIMED_OUT);
    }
    for folder in judge.folders.lock().unwrap().iter() {
        assert!(!std::path::Path::new(folder).exists(), "{folder} is left");
    }
}
