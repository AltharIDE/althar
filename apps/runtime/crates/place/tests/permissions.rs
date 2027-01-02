//! What an agent asks leave for, and what it asks the person, step by step, held to the TypeScript's
//! (packages/runtime/tests/policy/permissions/permissionVectors.test.ts): each decided, judged, left to the person,
//! answered, set aside, answered later or withdrawn, with what the record keeps of it and what the clients hear.
#![cfg(unix)]
#![allow(
    clippy::disallowed_methods,
    reason = "an ask waits in a task of its own, as an agent's connection holds it"
)]

mod common;

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};

use althar_agents::connection::{Decided, FieldAnswer, PermissionDecision};
use althar_kit::background::Listening;
use althar_record::json::Json;
use althar_record::{Envelope, fields};
use althar_rt_place::policy::permissions::judge::{JudgeInput, Judges, Judgment};
use althar_rt_place::policy::permissions::{Answer, Permissions, RequestContext, Role, Shell};
use althar_rt_place::policy::questions::{Answered, AskContext, QuestionAnswered, Questions};
use althar_rt_store::decided_from::Sender;
use althar_rt_store::follow_ups::{Decision, Outcome};
use althar_rt_store::live::LiveEvent;
use althar_rt_store::{ActError, Live, ReadError};
use futures_util::future::BoxFuture;
use tokio::task::JoinHandle;

use common::support::home::{Home, PERSON, PROJECT, SESSION, THREAD, list};
use common::support::vectors;
use common::{asking, change_of, instance, json, lead, part, permission_request, read_as, revise};

const TASK: &str = "task_00000000000000000000000000000001";
const COORDINATOR: &str = "thr_00000000000000000000000000000001";
const NO_CALL: &str = "attn_00000000000000000000000000000009";

/// The coordinator as a case has it: what it says in turn, and what the person changes while it judges.
struct Scripted {
    ledger: althar_record::Ledger,
    judgments: Mutex<VecDeque<(Judgment, Option<Json>)>>,
}

impl Judges for Scripted {
    fn judge(&self, _: JudgeInput) -> BoxFuture<'static, Judgment> {
        let (judgment, meanwhile) = self.judgments.lock().unwrap().pop_front().unwrap();
        let ledger = self.ledger.clone();
        Box::pin(async move {
            if let Some(change) = meanwhile {
                revise(&ledger, change_of(&change)).await.unwrap();
            }
            judgment
        })
    }
}

struct Case {
    home: Home,
    permissions: Permissions,
    questions: Questions,
    listening: Listening<LiveEvent>,
    asked: BTreeMap<String, JoinHandle<Json>>,
    calls: BTreeMap<String, String>,
    heard: Vec<Json>,
    commands: u32,
}

fn refused(error: &ActError) -> Json {
    let by = match error {
        ActError::Read(ReadError::NotFound { .. }) => "NotFound",
        ActError::Refused(code) => code.tag(),
        other => panic!("{other}"),
    };
    fields! { "refused" => by }
}

/// What a step came to: done, or refused.
fn came_to<T>(result: Result<T, ActError>, said: impl FnOnce(T) -> Json) -> Json {
    result.map_or_else(|error| refused(&error), said)
}

fn done(_: ()) -> Json {
    Json::from("done")
}

fn decided(decision: &PermissionDecision) -> Json {
    fields! {
        "decision" => json(&decision.decision),
        "reason" if decision.reason.as_deref(),
        "decidedBy" if decision.decided_by.map(|by| json(&by)),
    }
}

fn told(answered: Answered) -> Json {
    match answered {
        Answered::Told => fields! { "told" => true },
        Answered::Kept => fields! { "told" => true, "kept" => true },
        Answered::ToTell(to) => fields! {
            "told" => false,
            "threadId" => to.thread_id,
            "taskId" => to.task_id,
            "projectId" => to.project_id,
            "body" => to.body,
        },
    }
}

fn event(event: &LiveEvent) -> Json {
    match event {
        LiveEvent::AttentionNeeded(call) => fields! {
            "_tag" => "AttentionNeeded",
            "threadId" => call.thread_id.as_str(),
            "attentionId" => call.attention_id.as_str(),
            "title" => call.title.as_str(),
            "reason" => call.reason.as_str(),
        },
        LiveEvent::AttentionClosed(call) => fields! {
            "_tag" => "AttentionClosed",
            "threadId" => call.thread_id.as_str(),
            "attentionId" => call.attention_id.as_str(),
            "outcome" => match call.outcome {
                Outcome::Answered => "answered",
                Outcome::Withdrawn => "withdrawn",
            },
            "setAside" if call.set_aside.as_ref().map(|aside| fields! {
                "title" => aside.title.as_str(),
                "decision" => match aside.decision {
                    Decision::Allow => "allow",
                    Decision::Reject => "reject",
                },
            }),
        },
        other => panic!("a call said {other:?}"),
    }
}

fn sender(step: &Json) -> Option<Sender> {
    step.text_of("sender").map(|kind| match kind {
        "window" => Sender::Window,
        "paired_device" => Sender::PairedDevice,
        "socket" => Sender::Socket,
        "command_line" => Sender::CommandLine,
        _ => Sender::Internal,
    })
}

impl Case {
    fn of(input: &Json) -> Self {
        let home = Home::of(input);
        let live = Live::new();
        let judgment = |one: &Json| {
            (
                read_as(one.get("judgment").unwrap()),
                one.get("meanwhile").cloned(),
            )
        };
        let judges = Scripted {
            ledger: home.ledger.clone(),
            judgments: Mutex::new(list(input.get("judgments")).iter().map(judgment).collect()),
        };
        let judges = Arc::new(judges);
        let (permissions, questions) = asking(&home, live.clone(), judges, Arc::default());
        Self {
            listening: live.listen(),
            home,
            permissions,
            questions,
            asked: BTreeMap::new(),
            calls: BTreeMap::new(),
            heard: Vec::new(),
            commands: 100,
        }
    }

    fn envelope(&mut self, command_type: &'static str, step: &Json, payload: Json) -> Envelope {
        self.commands += 1;
        let n = part(step, "command").unwrap_or(self.commands);
        Envelope {
            command_id: format!("cmd_{n:032x}"),
            command_type,
            actor_id: PERSON.to_owned(),
            on_behalf_of: None,
            device_id: instance().device_id,
            aggregate_id: None,
            payload,
        }
    }

    /// Holds an ask, and carries on once it is answered or the person is asked.
    async fn start(&mut self, name: &str, mut asking: JoinHandle<Json>) -> Json {
        let waits = loop {
            tokio::select! {
                biased;
                said = self.listening.take() => {
                    let said = said.unwrap();
                    self.heard.push(event(&said));
                    if let LiveEvent::AttentionNeeded(call) = said {
                        self.calls.insert(name.to_owned(), call.attention_id);
                        break "waits";
                    }
                }
                answered = &mut asking => {
                    asking = tokio::spawn(async move { answered.unwrap() });
                    break "answered";
                }
            }
        };
        self.asked.insert(name.to_owned(), asking);
        Json::from(waits)
    }

    /// What was said before an ask is no word of it: a call that reached a device is said to need the person again.
    fn hear_rest(&mut self) {
        let said = self.listening.clear();
        self.heard.extend(said.iter().map(event));
    }

    fn call(&self, step: &Json) -> String {
        let call = self.calls.get(step.text_of("of").unwrap());
        call.map_or(NO_CALL, String::as_str).to_owned()
    }

    async fn ask(&mut self, step: &Json) -> Json {
        let task = step.get("task");
        let rules = match step.get("rules") {
            None => Role::Task(Box::new(read_as(&fields! {
                "worktree" => "/althar/none/checkout",
                "defaultBranch" => "main",
                "taskBranch" => "althar/fix",
            }))),
            Some(rules) => Role::Reader(read_as(rules)),
        };
        let shell = part::<String>(step, "shell");
        let of = lead(rules);
        let context = RequestContext {
            thread_id: if task.is_some() { COORDINATOR } else { THREAD }.to_owned(),
            task_id: of.task_id.clone().filter(|_| task.is_none()),
            session_id: part(step, "session").unwrap_or_else(|| SESSION.to_owned()),
            sandbox: part(step, "sandbox"),
            shell: shell.map(|shell| -> Shell { Arc::new(move || Some(shell.clone())) }),
            ..of
        };
        let decides = self.permissions.decides(context);
        self.hear_rest();
        let asking = decides(permission_request(step.get("request").unwrap()));
        let asking = tokio::spawn(async move { decided(&asking.await) });
        self.start(step.text_of("name").unwrap(), asking).await
    }

    async fn question(&mut self, step: &Json) -> Json {
        let asks = self.questions.asks(AskContext {
            project_id: PROJECT.to_owned(),
            thread_id: THREAD.to_owned(),
            task_id: Some(TASK.to_owned()),
            session_id: part(step, "session").unwrap_or_else(|| SESSION.to_owned()),
        });
        self.hear_rest();
        let asking = asks(read_as(step.get("question").unwrap()));
        let asking = tokio::spawn(async move { json(&asking.await) });
        self.start(step.text_of("name").unwrap(), asking).await
    }

    async fn step(&mut self, step: &Json) -> Json {
        match step.text_of("do").unwrap() {
            "ask" => self.ask(step).await,
            "question" => self.question(step).await,
            "told" => {
                let asked = self.asked.remove(step.text_of("name").unwrap());
                asked.unwrap().await.unwrap()
            }
            "let go" => {
                let asked = self.asked.remove(step.text_of("name").unwrap()).unwrap();
                asked.abort();
                let _ = asked.await;
                self.home.background.settled().await;
                done(())
            }
            "answer" => {
                let attention_id = self.call(step);
                let decision: Decided = read_as(step.get("decision").unwrap());
                let payload = fields! { "attentionId" => attention_id.as_str(), "decision" => json(&decision) };
                let answer = Answer {
                    envelope: self.envelope("attention.answer", step, payload),
                    sender: sender(step),
                    attention_id,
                    decision,
                    reason: part(step, "reason"),
                    always: part(step, "always"),
                };
                came_to(self.permissions.answer(answer).await, done)
            }
            "set aside" => {
                let aside = self.permissions.set_aside(&self.call(step)).await;
                came_to(aside, Json::from)
            }
            "written aside" => {
                let aside = "UPDATE attention_requests SET payload = json_set(payload, '$.setAside', json('true'))";
                self.home.beside.execute(aside, []).unwrap();
                done(())
            }
            "forget allowed" => {
                let task_id = step.text_of("task").unwrap_or(TASK);
                self.permissions.forget_allowed(task_id, THREAD);
                done(())
            }
            "reached" => {
                let device = step.text_of("device").unwrap();
                let at = "2026-11-02T09:00:05.000Z";
                came_to(
                    self.permissions.reached(&self.call(step), device, at).await,
                    done,
                )
            }
            "set" => {
                let change = change_of(step.get("change").unwrap());
                came_to(revise(&self.home.ledger, change).await, done)
            }
            "reconsider" => {
                self.permissions.reconsider(PROJECT, None).await;
                done(())
            }
            "allow everything" => {
                let on = read_as(step.get("on").unwrap());
                let task_id = step.text_of("task").unwrap_or(TASK);
                let payload = fields! { "taskId" => task_id, "allowEverything" => on };
                let envelope = self.envelope("task.set_allow_everything", step, payload);
                let allowed = self.permissions.allow_everything(envelope, task_id, on);
                came_to(allowed.await, done)
            }
            "withdraw all" => {
                self.permissions.withdraw_all(SESSION).await;
                done(())
            }
            "say" => {
                let attention_id = self.call(step);
                let answers: BTreeMap<String, FieldAnswer> = read_as(step.get("answers").unwrap());
                let payload =
                    fields! { "attentionId" => attention_id.as_str(), "answers" => json(&answers) };
                let given = QuestionAnswered {
                    envelope: self.envelope("question.answer", step, payload),
                    sender: sender(step),
                    attention_id,
                    answers,
                };
                let keep: bool = part(step, "keep").unwrap_or(false);
                let answering =
                    (self.questions).answer_placed(given, move |_| Ok((!keep).then_some(())));
                came_to(answering.await.map(|(answered, _)| answered), told)
            }
            "tell" => came_to(self.questions.tell(&self.call(step)).await, told),
            "release" => {
                self.questions.release(SESSION).await;
                done(())
            }
            other => panic!("{other} isn't a step"),
        }
    }
}

/// Every JSON a row keeps of the rules as what it says: the order of a revision's fields says nothing.
fn read_rules(name: &str, rows: &Json) -> Json {
    let kept = |row: &Json| {
        let Json::List(row) = row else {
            return row.clone();
        };
        let policy = name == "policies" || row.contains(&Json::from("policy.revised"));
        let read = |value: &Json| match value {
            Json::Text(text) if policy && text.starts_with('{') => {
                Json::parse(&Json::parse(text).unwrap().canonical()).unwrap()
            }
            Json::Fields(_) if policy => Json::parse(&value.canonical()).unwrap(),
            _ => value.clone(),
        };
        Json::List(row.iter().map(read).collect())
    };
    Json::List(list(Some(rows)).iter().map(kept).collect())
}

async fn plays(input: &Json, output: &Json) -> Vec<String> {
    let input = common::support::home::long_words(&input.text());
    let mut case = Case::of(&input);
    if let Some(rules) = input.get("rules") {
        revise(&case.home.ledger, change_of(rules)).await.unwrap();
    }
    let mut after = Vec::new();
    for step in list(input.get("steps")) {
        after.push(case.step(step).await);
    }
    case.home.background.settled().await;
    case.hear_rest();
    let mut mine = vec![
        ("after".to_owned(), Json::List(after)),
        (
            "heard".to_owned(),
            Json::List(std::mem::take(&mut case.heard)),
        ),
    ];
    mine.extend(case.home.rows(input.get("reads").unwrap()));
    let mine = case.home.said(&Json::Fields(mine));
    let mut wrong = Vec::new();
    for (name, theirs) in output.fields().unwrap() {
        let mine = read_rules(name, mine.get(name).unwrap());
        let theirs = read_rules(name, theirs);
        let (mine, theirs) = (list(Some(&mine)), list(Some(&theirs)));
        for at in 0..mine.len().max(theirs.len()) {
            let (mine, theirs) = (mine.get(at).map(Json::text), theirs.get(at).map(Json::text));
            if mine != theirs {
                wrong.push(format!(
                    "{name} {at}:\n    here  {}\n    there {}",
                    mine.unwrap_or_default(),
                    theirs.unwrap_or_default()
                ));
            }
        }
    }
    wrong
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn each_request_and_question_goes_as_it_does_in_the_typescript() {
    let mut wrong = Vec::new();
    for case in vectors("permissions.json") {
        let found = plays(&case.input, &case.output).await;
        if !found.is_empty() {
            wrong.push(format!("{}\n  {}", case.name, found.join("\n  ")));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
}
