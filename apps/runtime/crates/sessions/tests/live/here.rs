//! The sessions with the agents by their own services (`Here`): which account a start runs on, where work goes whose agent
//! or model the person turned off, and what the thread says of it.

use althar_rt_place::agents::accounts::Add;
use althar_rt_sessions::lead_choice::LeadChoice;
use althar_rt_sessions::sessions::Asked;
use althar_rt_sessions::sessions::here::Here;
use althar_rt_sessions::sessions::ports::{AgentsHere, Further, Gone, Onward};
use althar_rt_sessions::stand_in::{StandIn, StandsInWhy};
use althar_rt_store::live::TurnStopper;
use serde_json::json;

use crate::common::support::home::THREAD;
use crate::support::{Runtime, asked};

const SESSIONS: &str =
    "SELECT s.agent_id, s.state, s.model, s.effort, a.name FROM provider_sessions s
    LEFT JOIN agent_accounts a ON a.id = s.account_id ORDER BY s.rowid DESC LIMIT 1";
const NOTICES: &str = "SELECT json_extract(content, '$.severity'), json_extract(content, '$.title')
    FROM thread_items WHERE kind = 'notice' ORDER BY rowid DESC LIMIT 1";
const PROJECT: &str = "proj_00000000000000000000000000000001";

fn small(agent_id: &str) -> Asked {
    Asked {
        model: Some("small".to_owned()),
        ..asked(agent_id)
    }
}

impl Runtime {
    /// Its sessions' agents.
    fn here(&self) -> Here {
        Here::new(self.now.services.clone().unwrap())
    }

    /// Turns agents off as a whole, as the person does.
    fn turns_off(&self, agent_id: &str) {
        let off = "INSERT INTO agent_blocks (agent_id, updated_at) VALUES (?1, '2026-11-02T08:59:00.000Z')";
        self.home.beside.execute(off, [agent_id]).unwrap();
    }

    /// Turns a model off for an agent.
    fn turns_model_off(&self, agent_id: &str, model: &str) {
        let off = "INSERT INTO model_blocks (agent_id, model, updated_at) VALUES (?1, ?2, '2026-11-02T08:59:00.000Z')";
        self.home.beside.execute(off, [agent_id, model]).unwrap();
    }

    async fn stops(&self) {
        self.sessions()
            .stop(THREAD, TurnStopper::Person)
            .await
            .unwrap();
        self.settled().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lead_runs_on_its_agents_usual_account_at_the_efforts_the_person_set() {
    let runtime = Runtime::with_services().await;
    let set = "INSERT INTO model_preferences (agent_id, model, effort, updated_at)
        VALUES ('codex', 'small', 'high', '2026-11-02T08:59:00.000Z')";
    runtime.home.beside.execute_batch(set).unwrap();
    runtime.lead().await;
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["codex","active","small","high","main"]]"#
    );
    // Its first turn, in which it is briefed.
    assert_eq!(runtime.turns(1).await, ["completed"]);
    assert_eq!(runtime.rows(NOTICES), "[]");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lead_runs_in_the_home_of_the_account_asked_for() {
    let runtime = Runtime::with_services().await;
    let accounts = runtime.now.services.as_ref().unwrap().accounts.clone();
    let add = Add {
        agent_id: "codex".to_owned(),
        name: "work".to_owned(),
        folder: None,
    };
    let work = accounts.add(add).await.unwrap();
    let home = work.home.clone().unwrap();
    let here = runtime.here();
    let agent = here.agent("codex").unwrap();
    assert_eq!(here.home(&agent, &work), home);
    assert_eq!(
        here.env(&work).get(&agent.home.variable),
        Some(home.as_str())
    );
    // Its usual one is where the agent has it, and nothing points there.
    let main = accounts.of("codex").await.unwrap().remove(0);
    assert_eq!(here.env(&main).get(&agent.home.variable), None);
    let usual = runtime.home.root().join("homes/codex");
    assert_eq!(here.home(&agent, &main), usual.to_string_lossy());

    let on_work = Asked {
        account_id: Some(work.id),
        ..asked("codex")
    };
    runtime.sessions().start(on_work).await.unwrap();
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["codex","active","small","medium","work"]]"#
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn work_of_an_agent_turned_off_goes_to_another_or_waits() {
    let runtime = Runtime::with_services().await;
    runtime.turns_off("codex");
    assert!(runtime.here().is_off("codex").await.unwrap());
    runtime.lead().await;
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["claude-code","active","small","medium","main"]]"#
    );
    assert_eq!(
        runtime.rows(NOTICES),
        r#"[["info","Codex is turned off, so Claude Code takes the work over."]]"#
    );
    runtime.stops().await;
    runtime.turns_off("claude-code");
    let none = runtime.sessions().start(asked("codex")).await.unwrap_err();
    assert_eq!(
        none.to_string(),
        "Codex is turned off, and no other agent has room to take the work. \
         Try again once another agent has room, or hand it to one."
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_model_turned_off_runs_through_another_agent_or_another_model_and_the_thread_says_so() {
    let runtime = Runtime::with_services().await;
    runtime.turns_model_off("codex", "small");
    // On its own default, which is off: another model of its takes over, unsaid, as none was asked for.
    runtime.lead().await;
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["codex","active","large","medium","main"]]"#
    );
    assert_eq!(runtime.rows(NOTICES), "[]");
    runtime.stops().await;
    runtime.sessions().start(small("codex")).await.unwrap();
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["claude-code","active","small","medium","main"]]"#
    );
    assert_eq!(
        runtime.rows(NOTICES),
        r#"[["info","Small is turned off for Codex: it carries on through Claude Code."]]"#
    );
    runtime.stops().await;
    runtime.turns_model_off("claude-code", "small");
    runtime.sessions().start(small("codex")).await.unwrap();
    assert_eq!(
        runtime.rows(SESSIONS),
        r#"[["codex","active","large","medium","main"]]"#
    );
    assert_eq!(
        runtime.rows(NOTICES),
        r#"[["warning","Small is turned off for Codex, and no other agent with room offers it, so Large on Codex, a different model, takes the work over."]]"#
    );
    runtime.stops().await;
    runtime.turns_model_off("codex", "large");
    let none = runtime.sessions().start(asked("codex")).await.unwrap_err();
    assert_eq!(
        none.to_string(),
        "Small is switched off for Codex, and it has no other model on. Switch one on in Settings, or pick another agent."
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_model_gone_from_its_agents_list_carries_on_through_another_that_has_it() {
    let runtime = Runtime::with_services().await;
    // Each agent has said what it offers.
    for agent in ["claude-code", "codex"] {
        runtime.sessions().start(asked(agent)).await.unwrap();
        runtime.stops().await;
    }
    let here = runtime.here();
    assert!(here.listed_lately("codex", "small").await);
    assert!(!here.listed_lately("codex", "made-up").await);
    let gone = |besides: &[&str]| Gone {
        agent_id: "codex".to_owned(),
        model: "small".to_owned(),
        project_id: PROJECT.to_owned(),
        reviewing: None,
        worker: None,
        besides: besides.iter().map(ToString::to_string).collect(),
    };
    let services = runtime.now.services.as_ref().unwrap();
    let account = |agent: &'static str| async move {
        let mut accounts = services.accounts.of(agent).await.unwrap();
        accounts.remove(0)
    };
    here.model_gone(&account("codex").await, "small").await;
    assert_eq!(
        here.past_gone(gone(&[])).await,
        Some(Further {
            to: Onward {
                agent_id: "claude-code".to_owned(),
                account_id: Some(account("claude-code").await.id),
                model: Some("small".to_owned()),
                off: false,
            },
            agent: "Claude Code".to_owned(),
            said: "Codex stopped listing Small: it carries on through Claude Code.".to_owned(),
        })
    );
    assert_eq!(here.past_gone(gone(&["claude-code"])).await, None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn who_leads_again_is_said_by_name_and_two_agents_may_run_the_same_model() {
    let runtime = Runtime::with_services().await;
    for agent in ["claude-code", "codex"] {
        runtime.sessions().start(asked(agent)).await.unwrap();
        runtime.stops().await;
    }
    let here = runtime.here();
    let lead = |agent: &str, model: &str| LeadChoice {
        agent_id: agent.to_owned(),
        model: Some(model.to_owned()),
        effort: None,
    };
    let same = here.same_model().await.unwrap();
    assert!(same(&lead("codex", "small"), &lead("claude-code", "small")));
    assert!(!same(
        &lead("codex", "small"),
        &lead("claude-code", "large")
    ));
    let given = |why| StandIn {
        agent_id: "codex".to_owned(),
        model: Some("small".to_owned()),
        effort: None,
        account_id: None,
        until: None,
        why,
        attempt_id: None,
    };
    // With usage left, as far as is known.
    let spent = here.spent(&given(None), PROJECT).await.unwrap();
    assert_eq!(spent, None);
    let stood_in = lead("claude-code", "large");
    let back = |why| {
        let (here, stood_in) = (&here, &stood_in);
        async move { here.back_words(&given(why), stood_in, None).await }
    };
    assert_eq!(
        back(None).await,
        "Small on Codex has usage again and takes over again from Large on Claude Code."
    );
    assert_eq!(
        back(Some(StandsInWhy::Stall)).await,
        "The step Large on Claude Code took over is done: Small on Codex leads again."
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_that_reaches_its_accounts_limit_leaves_it_out_until_it_is_tried_again() {
    let runtime = Runtime::with_services().await;
    runtime.lead().await;
    runtime.turns(1).await;
    let account = runtime.sessions().on(THREAD).unwrap().account.clone();
    let here = runtime.here();
    assert_eq!(here.out_until(&account).await.unwrap(), None);
    runtime
        .script
        .then("lead", json!([{ "fail": "usage-limit" }]));
    runtime.say("Fix the total.").await;
    assert_eq!(runtime.turns(2).await[1], "failed:usage_limit");
    // No reset was said: it is tried again in an hour.
    let until = here.out_until(&account).await.unwrap().unwrap();
    let limited = "SELECT strftime('%Y-%m-%dT%H:%M', observed_at, '+1 hour') FROM account_statuses";
    let limited: String = (runtime.home.beside)
        .query_row(limited, [], |row| row.get(0))
        .unwrap();
    assert!(
        until.starts_with(&limited),
        "{until}, an hour on: {limited}"
    );
}
