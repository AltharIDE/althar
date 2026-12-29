//! What each account's plan has left, step by step, and what a thread says of an agent out of usage (packages/runtime/
//! tests/agents/accounts/planUsageVectors.test.ts).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_agents::registry::{Agent, PaidBy};
use althar_agents::system::Variables;
use althar_agents::usage::{
    AccountUsage, CredentialsRead, EndpointRead, OpenCodeCredential, UsageAccount, UsageFault,
    UsageRead, UsageWindow, WindowKind,
};
use althar_rt_place::agents::accounts::ending::Stage;
use althar_rt_place::agents::accounts::limits::Room;
use althar_rt_place::agents::accounts::limits::words::{
    AgentOff, Face, Now, Onto, OutStep, Taker, Then, Waits, Who, back_words, gone_words, low_words,
    no_report_words, out_words, route_words, window_words,
};
use althar_rt_place::agents::accounts::sign_ins::SignIns;
use althar_rt_place::agents::accounts::usage::{PaidFor, PlanUsage, UsageSources};
use althar_rt_place::agents::accounts::{Accounts, Add};
use althar_rt_place::agents::models::preferences::set_agent_off;
use althar_rt_store::ActError;
use futures_util::future::BoxFuture;
use jiff::tz::TimeZone;
use rusqlite::Connection;
use serde_json::{Value, json};

use crate::accounts::copilot;
use crate::support::{Ground, numbers, refusal, said, same, vectors};

const VECTORS: &str = include_str!("../vectors/plan-usage.json");

/// The sources as a case says they answer, and what was asked of them.
#[derive(Default)]
pub struct Told {
    folder: String,
    answers: Mutex<Value>,
    asked: Mutex<Vec<String>>,
}

impl Told {
    fn ask(&self, said: String) {
        let said = said.replace(&self.folder, "$FOLDER");
        self.asked.lock().unwrap().push(said);
    }

    fn answer(&self, path: &str) -> Value {
        let answers = self.answers.lock().unwrap();
        answers.pointer(path).cloned().unwrap_or_default()
    }
}

fn home_of(home: &Variables) -> String {
    let values: Vec<&str> = home.iter().map(|(_, value)| value).collect();
    values.join(",")
}

fn read_of(answer: &Value) -> UsageRead {
    if answer.is_null() {
        return UsageRead::None;
    }
    serde_json::from_value(answer.clone()).unwrap()
}

impl UsageSources for Told {
    fn version(&self, agent: Arc<Agent>) -> BoxFuture<'_, Option<String>> {
        self.ask(format!("version {}", agent.id));
        let version = self.answer("/version");
        let version = version.as_str().unwrap_or("2.0.29").to_owned();
        Box::pin(async move { Some(version) })
    }

    fn channel(&self, agent: Arc<Agent>, home: Variables) -> BoxFuture<'_, UsageRead> {
        self.ask(format!("channel {} {}", agent.id, home_of(&home)));
        let answer = read_of(&self.answer(&format!("/channel/{}", agent.id)));
        Box::pin(async move { answer })
    }

    fn endpoint(
        &self,
        source: String,
        account: UsageAccount,
        after_limit: bool,
    ) -> BoxFuture<'_, EndpointRead> {
        let version = account.agent_version.as_deref().unwrap_or("-");
        self.ask(format!(
            "endpoint {source} {} {} {} {} {version} {after_limit}",
            account.agent, account.provider, account.home, account.named
        ));
        let answer = self.answer(&format!("/endpoint/{source}"));
        let answer = match answer["kind"].as_str() {
            Some("usage") => EndpointRead::Usage {
                usage: serde_json::from_value::<AccountUsage>(answer["usage"].clone()).unwrap(),
                stale: false,
            },
            Some("fault") => EndpointRead::Fault {
                fault: match answer["fault"].as_str().unwrap() {
                    "expired" => UsageFault::Expired,
                    _ => UsageFault::Unreachable,
                },
                message: answer["message"].as_str().unwrap().to_owned(),
                detail: answer["detail"].as_str().map(str::to_owned),
                last: None,
                waiting: None,
            },
            _ => EndpointRead::None,
        };
        Box::pin(async move { answer })
    }

    fn credentials(&self, agent: Arc<Agent>, home: Variables) -> BoxFuture<'_, CredentialsRead> {
        self.ask(format!("credentials {} {}", agent.id, home_of(&home)));
        let answer = self.answer("/credentials");
        let one = |one: &Value| OpenCodeCredential {
            provider: one["provider"].as_str().unwrap().to_owned(),
            pays: match one["pays"].as_str().unwrap() {
                "plan" => Some(PaidBy::Plan),
                "key" => Some(PaidBy::Key),
                _ => None,
            },
        };
        let answer = if answer["kind"] == "failed" {
            CredentialsRead::Failed {
                message: answer["message"].as_str().unwrap().to_owned(),
                detail: answer["detail"].as_str().map(str::to_owned),
            }
        } else {
            let listed = answer["credentials"].as_array();
            CredentialsRead::Credentials {
                credentials: listed.into_iter().flatten().map(one).collect(),
            }
        };
        Box::pin(async move { answer })
    }

    fn go(&self, agent: Arc<Agent>, home: Variables) -> BoxFuture<'_, UsageRead> {
        self.ask(format!("go {} {}", agent.id, home_of(&home)));
        let answer = read_of(&self.answer("/go"));
        Box::pin(async move { answer })
    }
}

fn paid(by: Option<PaidBy>) -> &'static str {
    match by {
        Some(PaidBy::Plan) => "plan",
        Some(PaidBy::Key) => "key",
        None => "unknown",
    }
}

fn paid_json(paid_for: Option<PaidFor>) -> Value {
    let Some(one) = paid_for else {
        return Value::Null;
    };
    let mut said = json!({ "paidBy": paid(Some(one.by)), "plan": one.plan });
    if let Some(providers) = one.providers {
        let each = providers.into_iter();
        let each: serde_json::Map<_, _> = each.map(|(id, by)| (id, json!(paid(by)))).collect();
        said["providers"] = each.into();
    }
    if let Some(why) = one.no_reading {
        said["noReading"] = json!(why);
    }
    if one.no_week {
        said["noWeek"] = json!(true);
    }
    said
}

/// A view with only the accounts a case is about.
fn about(shown: &Value, mut view: Value) -> Value {
    if let Some(accounts) = view.get_mut("accounts").and_then(Value::as_array_mut) {
        let shown = shown.as_array().unwrap();
        accounts.retain(|account| shown.contains(&account["agentId"]));
    }
    view
}

/// What a case runs over: a runtime's services, made again where it starts again.
struct Run {
    accounts: Accounts,
    sign_ins: SignIns,
    usage: PlanUsage,
}

impl Run {
    fn over(ground: &Ground, told: &Arc<Told>) -> Self {
        let copilot = copilot(ground);
        let accounts = Accounts::new(ground.base.clone(), Arc::new(copilot.clone()));
        let sign_ins = SignIns::new(ground.base.clone(), accounts.clone(), copilot);
        let usage = PlanUsage::new(
            ground.base.clone(),
            accounts.clone(),
            sign_ins.clone(),
            told.clone(),
        );
        usage.begin();
        Self {
            accounts,
            sign_ins,
            usage,
        }
    }

    async fn which(&self, which: &Value) -> Result<String, ActError> {
        let all = self.accounts.of(which[0].as_str().unwrap()).await?;
        let place = usize::try_from(which[1].as_u64().unwrap()).unwrap();
        let id = all.get(place).map(|account| account.id.clone());
        Ok(id.unwrap_or_else(|| "acc_missing".to_owned()))
    }

    async fn take(&self, ground: &Ground, told: &Told, step: &Value) -> Result<Value, ActError> {
        let usage = &self.usage;
        let text = |at: usize| step[at].as_str().unwrap().to_owned();
        match step[0].as_str().unwrap() {
            "answers" => *told.answers.lock().unwrap() = step[1].clone(),
            "now" => {
                let view = usage.now(step[1] == true).await?;
                return Ok(serde_json::to_value(view).unwrap());
            }
            "refresh" => {
                let mut ids = Vec::new();
                for which in step[1].as_array().unwrap() {
                    ids.push(self.which(which).await?);
                }
                usage.refresh(&ids, step[2] == true).await?;
            }
            "heard" => {
                let windows: Vec<UsageWindow> = serde_json::from_value(step[2].clone()).unwrap();
                let id = self.which(&step[1]).await?;
                let agent = step[1][0].as_str().unwrap();
                usage.heard(&id, agent, &windows).await;
            }
            "dismiss" => {
                let id = self.which(&step[1]).await?;
                let stage = Stage::of(&text(3)).unwrap();
                usage.dismiss(&id, &text(2), stage).await?;
            }
            "paidBy" => {
                let id = self.which(&step[1]).await?;
                return Ok(paid_json(usage.paid_by(&id).await?));
            }
            "fault" => {
                let id = self.which(&step[1]).await?;
                return Ok(json!(usage.sign_in_fault(&id).await));
            }
            "add" => {
                let add = Add {
                    agent_id: text(1),
                    name: text(2),
                    folder: None,
                };
                self.accounts.add(add).await?;
            }
            "off" => {
                let (agent, off) = (text(1), step[2] == true);
                let ledger = &ground.base.ledger;
                let write = ledger.write(None, move |writing| {
                    set_agent_off(writing, &agent, off).map_err(ActError::from)
                });
                write.await?;
            }
            "write" => std::fs::write(format!("{}/{}", ground.at(), text(1)), text(2)).unwrap(),
            "forget" => self.sign_ins.forget(step[1][0].as_str().unwrap()),
            "sql" => {
                let mut sql = text(1);
                let named = [
                    ("$CODEX", "codex"),
                    ("$OPENCODE", "opencode"),
                    ("$CLAUDE", "claude-code"),
                ];
                for (name, agent) in named {
                    sql = sql.replace(name, &self.which(&json!([agent, 0])).await?);
                }
                let beside = Connection::open(ground.store()).unwrap();
                beside.pragma_update(None, "foreign_keys", false).unwrap();
                beside.execute_batch(&sql).unwrap();
            }
            "advance" => {
                let by = Duration::from_millis(step[1].as_u64().unwrap());
                ground.clock.advance(by).await;
            }
            step => panic!("no step {step}"),
        }
        Ok(Value::Null)
    }
}

/// Which agent a source was asked of.
fn asked_of(asked: &str) -> &str {
    let place = if asked.starts_with("endpoint") { 2 } else { 1 };
    asked.split(' ').nth(place).unwrap()
}

/// The rows of kept windows, read, as nothing goes by the order of their fields.
fn windows_read(output: &mut Value) {
    for row in output["rows"]["readings"].as_array_mut().unwrap() {
        let kept = row[4].as_str().unwrap();
        row[4] = serde_json::from_str(kept).unwrap();
    }
}

#[tokio::test]
async fn reads_the_plans_as_the_typescript_does() {
    for (name, input, mut output) in vectors(VECTORS) {
        if input.get("steps").is_none() {
            continue;
        }
        let mut ground = Ground::of(&input["ground"]).await;
        let told = Arc::new(Told {
            folder: ground.at(),
            ..Told::default()
        });
        let shown = &input["shown"];
        let mut run = Run::over(&ground, &told);
        let mut views = run.usage.told();
        let mut each = Vec::new();
        for step in input["steps"].as_array().unwrap() {
            if step[0] == "again" {
                ground.again().await;
                run = Run::over(&ground, &told);
                views = run.usage.told();
                continue;
            }
            let gave = run.take(&ground, &told, step).await;
            ground.base.background.settled().await;
            let mut mine = match gave {
                Ok(gave) => json!({ "gave": about(shown, gave) }),
                Err(error) => json!({ "refused": refusal(&error) }),
            };
            let mut asked = std::mem::take(&mut *told.asked.lock().unwrap());
            asked.retain(|one| shown.as_array().unwrap().contains(&json!(asked_of(one))));
            asked.sort();
            mine["asked"] = json!(asked);
            let heard = views.clear().into_iter();
            let heard = heard.map(|view| about(shown, serde_json::to_value(&*view).unwrap()));
            mine["told"] = heard.collect();
            each.push(mine);
        }
        let all = json!({
            "steps": each,
            "rows": {
                "readings": ground.rows("SELECT account_id, agent_id, source, plan, windows, observed_at FROM plan_usage_readings ORDER BY (SELECT a.rowid FROM agent_accounts a WHERE a.id = account_id), observed_at, rowid").await,
                "weeks": ground.rows("SELECT account_id, used_percent, resets_at, observed_at FROM plan_usage_weeks ORDER BY (SELECT a.rowid FROM agent_accounts a WHERE a.id = account_id), observed_at, rowid").await,
                "settings": ground.rows("SELECT key, value, updated_at FROM settings ORDER BY key").await,
            },
        });
        let mut mine = said(&all, &ground.at());
        windows_read(&mut mine);
        windows_read(&mut output);
        same(&name, &numbers(mine), &numbers(output));
    }
}

fn who(value: &Value) -> Who<'_> {
    Who {
        agent: value["agent"].as_str().unwrap(),
        model: value["model"].as_str(),
    }
}

fn taker(value: &Value) -> Option<Taker<'_>> {
    value.is_object().then(|| Taker {
        who: who(value),
        own_work: value["ownWork"] == true,
        stands_in: value["standsIn"] == true,
        other_model: value["otherModel"] == true,
    })
}

fn kind(value: &Value) -> WindowKind {
    serde_json::from_value(value.clone()).unwrap()
}

fn words(how: &str, input: &Value, now: Now<'_>) -> String {
    let from = input["from"].as_str().unwrap_or_default();
    let step = input["step"].as_str().map(|step| match step {
        "implement" => OutStep::Implement,
        "settle" => OutStep::Settle,
        _ => OutStep::Review,
    });
    match how {
        "window" => window_words(kind(&input["kind"]), input["label"].as_str()),
        "out" => {
            let then = match (taker(&input["to"]), input["waits"].as_str()) {
                (Some(to), _) => Then::Takes(to),
                (None, None) => Then::Nothing,
                (None, Some("message")) => Then::Waits(Waits::Message),
                (None, Some(_)) => Then::Waits(Waits::Step {
                    nothing_free: input["nothingFree"] == true,
                }),
            };
            out_words(from, input["resetsAt"].as_str(), step, then, now)
        }
        "low" => {
            let room = &input["room"];
            let room = Room {
                agent_id: "codex".to_owned(),
                account_id: "a".to_owned(),
                left_percent: room["leftPercent"].as_f64().unwrap(),
                resets_at: room["resetsAt"].as_str().map(str::to_owned),
                kind: kind(&room["kind"]),
                label: None,
            };
            low_words(from, &room, step, taker(&input["to"]), now)
        }
        "noReport" => {
            let (from, to) = (who(&input["from"]), who(&input["to"]));
            no_report_words(from, to, step, input["did"].as_str())
        }
        "back" => {
            let stalled = input["why"] == "stall";
            back_words(who(&input["given"]), who(&input["standIn"]), stalled)
        }
        "gone" => gone_words(who(&input["from"]), input["to"]["agent"].as_str().unwrap()),
        _ => {
            let to = &input["to"];
            let onto = to.is_object().then(|| Onto {
                who: who(to),
                other_model: to["otherModel"] == true,
            });
            let off = match &input["agentOff"] {
                Value::Bool(true) => Some(AgentOff::Off),
                Value::String(_) => Some(AgentOff::NoAccount),
                _ => None,
            };
            route_words(who(&input["from"]), onto, off)
        }
    }
}

#[test]
fn says_what_a_thread_does_of_an_agent_out_of_usage() {
    let face = Face::of(TimeZone::UTC, "en_US.UTF-8");
    let mut said = 0;
    for (name, input, output) in vectors(VECTORS) {
        let Some(how) = input["how"].as_str() else {
            continue;
        };
        let now = Now {
            at: crate::support::STARTS,
            face: &face,
        };
        assert_eq!(words(how, &input["input"], now), output, "{name}");
        said += 1;
    }
    assert!(said > 100, "{said}");
}

#[test]
fn writes_the_time_as_the_computers_country_does() {
    use althar_rt_place::agents::accounts::limits::words::when_words;
    let later = "2026-11-12T14:05:00.000Z";
    let said = [
        ("en_US.UTF-8", "November 12, 2:05 PM"),
        ("C", "November 12, 2:05 PM"),
        ("en_CA.UTF-8", "November 12, 2:05 p.m."),
        ("en_AU", "12 November, 2:05 pm"),
        ("en_GB.UTF-8", "12 November, 14:05"),
        ("hu_HU.UTF-8", "12 November, 14:05"),
    ];
    for (language, words) in said {
        let face = Face::of(TimeZone::UTC, language);
        let now = Now {
            at: crate::support::STARTS,
            face: &face,
        };
        assert_eq!(when_words(later, now), words, "{language}");
    }
    // The host's word goes before the environment's, which an app opened from a Mac's Finder has none of.
    let env = |lang: &str| Variables::from_iter([("LANG".to_owned(), lang.to_owned())]);
    for (said, env, halves) in [
        (Some("en-GB"), env("en_US.UTF-8"), None),
        (Some("en-GB"), Variables::none(), None),
        (None, env("en_AU.UTF-8"), Some(("am", "pm"))),
        (None, Variables::none(), Some(("AM", "PM"))),
    ] {
        assert_eq!(Face::here(said, &env).halves, halves, "{said:?}");
    }
    let face = Face::of(TimeZone::UTC, "en_GB");
    let now = Now {
        at: crate::support::STARTS,
        face: &face,
    };
    assert_eq!(when_words("not a time", now), "not a time");
}
