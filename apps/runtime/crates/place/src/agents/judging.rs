//! The coordinator's turn that judges a permission request (`PermissionJudge`, packages/runtime/src/policy/permissions/
//! judge.ts; ADR-019): a bounded one, two at once, each at most a minute, only on agents with verified settings that remove
//! their tools; that it reads only, in a folder of its own, is never trusted as what holds it. Whatever goes wrong asks the
//! person, and its agent has stopped once it is over.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_agents::connection::{
    ConnectOptions, Connection, Connector, Decided, NewSessionOptions, OptionValue,
    PermissionDecision, SessionEvent, Transport,
};
use althar_agents::failures::AgentError;
use althar_agents::processes::clean_up;
use althar_agents::registry::{Agent, NoLaunch};
use althar_agents::sign_in::SignInStatus;
use althar_kit::background::contained;
use althar_kit::js;
use althar_record::{Lane, WriteError};
use althar_rt_store::redact::redact;
use althar_rt_store::{ActError, ReadError};
use futures_util::future::BoxFuture;
use tempfile::TempDir;
use tokio::sync::Semaphore;

use super::accounts::limits::{Limits, Pick};
use super::accounts::sign_ins::SignIns;
use super::accounts::{Account, Accounts};
use super::installs::downloads::within;
use super::models::coordinator::{Coordinator, suggested_coordinator};
use super::probing::{recorded_as, recorded_end, recorded_running};
use super::reaching::{Reaches, Start};
use super::services::AgentServices;
use super::{Base, off_thread};
use crate::policy::permissions::judge::{
    JudgeInput, Judges, Judgment, LONGEST_ANSWER, Ruling, ask, evidence_of, prompt_of, ruling_in,
};

/// How many judge at once.
const AT_ONCE: usize = 2;

/// How long one may take, its wait for its turn included.
const WITHIN: Duration = Duration::from_secs(60);

/// What each call its agent makes all the same is told.
const NO_TOOLS: &str = "A permission judge cannot use tools.";

/// The coordinator, judging on the agent, account and model it talks on. Cloning it shares it.
#[derive(Clone)]
pub struct CoordinatorJudges(Arc<Shared>);

/// What of the agents' it judges by.
pub struct Parts {
    pub base: Base,
    pub accounts: Accounts,
    pub sign_ins: SignIns,
    /// Where work can run now.
    pub limits: Limits,
    /// How an agent is reached.
    pub reaches: Arc<dyn Reaches>,
    /// Where one reached is connected to.
    pub connector: Connector,
}

impl From<&AgentServices> for Parts {
    fn from(agents: &AgentServices) -> Self {
        Self {
            base: agents.base.clone(),
            accounts: agents.accounts.clone(),
            sign_ins: agents.sign_ins.clone(),
            limits: agents.limits.clone(),
            reaches: agents.reaches.clone(),
            connector: agents.connector.clone(),
        }
    }
}

struct Shared {
    agents: Parts,
    slots: Semaphore,
}

/// Why its turn failed: all of them say its agent did.
#[derive(Debug, thiserror::Error)]
enum Failed {
    #[error(transparent)]
    Agent(#[from] AgentError),
    #[error(transparent)]
    NoLaunch(#[from] NoLaunch),
    #[error(transparent)]
    Act(#[from] ActError),
    #[error("a folder for it couldn't be made")]
    NoFolder(#[from] std::io::Error),
}

impl From<ReadError> for Failed {
    fn from(error: ReadError) -> Self {
        Self::Act(error.into())
    }
}

impl From<WriteError> for Failed {
    fn from(error: WriteError) -> Self {
        Self::Act(error.into())
    }
}

/// What a turn has open, so that whatever ends it closes it.
#[derive(Default)]
struct Open {
    folder: Option<TempDir>,
    connection: Option<Connection>,
    /// Its process's row, where it runs as one.
    process: Option<String>,
}

/// What is known so far of a judgment, which a turn cut short keeps.
#[derive(Clone)]
struct Receipt(Arc<Mutex<Judgment>>);

impl Receipt {
    fn now(&self) -> MutexGuard<'_, Judgment> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn asks(why: &str) -> (Ruling, String) {
    (Ruling::Ask, why.to_owned())
}

impl CoordinatorJudges {
    pub fn new(agents: impl Into<Parts>) -> Self {
        Self(Arc::new(Shared {
            agents: agents.into(),
            slots: Semaphore::new(AT_ONCE),
        }))
    }
}

impl Judges for CoordinatorJudges {
    fn judge(&self, input: JudgeInput) -> BoxFuture<'static, Judgment> {
        let shared = self.0.clone();
        let base = &self.0.agents.base;
        let (tell, told) = tokio::sync::oneshot::channel();
        // On its own, so its agent is stopped and its process kept as ended though whoever asked has gone: which cuts it short.
        let judging = async move {
            let mut tell = tell;
            let judgment = shared.judged(&input, tell.closed()).await;
            let _ = tell.send(judgment);
        };
        base.background
            .fork("Permissions.judge", &base.scope, judging);
        Box::pin(async { told.await.unwrap_or_else(|_| Judgment::ask(ask::FAILED)) })
    }
}

impl Shared {
    async fn judged(&self, input: &JudgeInput, gone: impl Future<Output = ()>) -> Judgment {
        let clock = self.agents.base.clock();
        let began = clock.now_millis();
        let receipt = Receipt(Arc::new(Mutex::new(Judgment::ask(ask::FAILED))));
        let mut open = Open::default();
        let turn = async {
            let _slot = self.slots.acquire().await;
            self.evaluates(input, &receipt, &mut open).await
        };
        // On the heap: a session's start and its turn are in it.
        let turn = within(clock, WITHIN, contained(Box::pin(turn)));
        let said = tokio::select! {
            said = turn => said,
            () = gone => Some(None),
        };
        let finished = matches!(said, Some(Some(Ok(_))));
        let (decision, reason) = match said {
            None => asks(ask::TIMED_OUT),
            Some(Some(Ok(ruled))) => ruled,
            Some(Some(Err(error))) => {
                tracing::warn!(%error, "The coordinator could not judge a request");
                asks(ask::FAILED)
            }
            Some(None) => asks(ask::FAILED),
        };
        self.closes(open, finished).await;
        let known = receipt.now().clone();
        Judgment {
            decision,
            reason,
            duration_ms: clock.now_millis() - began,
            ..known
        }
    }

    /// Stops its agent, and removes its folder as best it can: the judgment stands, where a folder Windows still holds failing it
    /// would leave the request to the person as one the coordinator couldn't decide.
    async fn closes(&self, open: Open, finished: bool) {
        if let Some(connection) = open.connection {
            connection.close().await;
        }
        if let Some(id) = open.process
            && let Err(error) = recorded_end(&self.agents.base, id, finished).await
        {
            tracing::warn!(%error, "Could not keep that a judge’s agent ended");
        }
        if let Some(folder) = open.folder {
            let what = "where the coordinator judged a request";
            off_thread(move || clean_up(&folder.keep(), what)).await;
        }
    }

    async fn evaluates(
        &self,
        input: &JudgeInput,
        receipt: &Receipt,
        open: &mut Open,
    ) -> Result<(Ruling, String), Failed> {
        let agents = &self.agents;
        let choice = suggested_coordinator(&agents.limits, &input.project_id).await?;
        let Some(choice) = choice.filter(|choice| choice.available) else {
            return Ok(asks(ask::UNAVAILABLE));
        };
        {
            let mut known = receipt.now();
            known.agent_id = Some(choice.agent_id.clone());
            known.model = choice.model.clone();
        }
        let Some(agent) = agents.base.agents.find(&choice.agent_id) else {
            return Ok(asks(ask::UNAVAILABLE));
        };
        let Some(isolation) = &agent.permission_judge else {
            return Ok(asks(ask::NOT_WITHOUT_TOOLS));
        };
        let account = agents.limits.pick(Pick {
            agent_id: &choice.agent_id,
            project_id: Some(&input.project_id),
            thread_id: Some(&choice.thread_id),
            account_id: None,
            prefer_account_id: None,
            model: choice.model.as_deref(),
            reserve: None,
        });
        let account = account.await?;
        receipt.now().account_id = Some(account.id.clone());
        let signed = agents.sign_ins.account(&account, false).await;
        if signed.status == SignInStatus::SignedOut
            || agents.limits.out_account(&account.id).await?.is_some()
        {
            return Ok(asks(ask::ACCOUNT));
        }
        let of = input.clone();
        let evidence = (agents.base.reads).run(Lane::Interactive, move |connection| {
            evidence_of(connection, &of)
        });
        let Some(evidence) = evidence.await? else {
            return Ok(asks(ask::NO_TASK));
        };
        let prompt = match prompt_of(input, &evidence) {
            Ok(prompt) => prompt,
            Err(why) => return Ok(asks(why)),
        };
        let asked = Asking {
            agent: &agent,
            account,
            choice,
            meta: isolation.session_meta.as_object().cloned(),
            prompt,
        };
        self.asks_agent(input, asked, receipt, open).await
    }

    async fn asks_agent(
        &self,
        input: &JudgeInput,
        asked: Asking<'_>,
        receipt: &Receipt,
        open: &mut Open,
    ) -> Result<(Ruling, String), Failed> {
        let Asking {
            agent,
            account,
            choice,
            meta,
            prompt,
        } = asked;
        let (agents, base) = (&self.agents, &self.agents.base);
        agents.accounts.prepare(&account).await;
        let making = off_thread(|| {
            let mut making = tempfile::Builder::new();
            making.prefix("althar-permission-").tempdir()
        });
        let cwd = open.folder.insert(making.await?).path();
        let cwd = cwd.to_string_lossy().into_owned();
        let start = Start::of(cwd.clone(), agents.accounts.env(&account));
        let transport = agents.reaches.reach(agent.clone(), start).await?;
        if let Transport::Process { spec, .. } = &transport {
            let args = spec.args.iter().map(|one| redact(one)).collect::<Vec<_>>();
            let args = serde_json::to_string(&args).unwrap_or_default();
            let purpose = ("agent", Some(input.project_id.clone()));
            let recording = recorded_as(base, purpose, (spec.command.clone(), args));
            open.process = Some(recording.await?);
        }
        let connecting = agents.connector.connect(ConnectOptions {
            transport,
            checkpoint: None,
            on_permission: Arc::new(|_| {
                let decision = PermissionDecision {
                    decision: Decided::Reject,
                    reason: Some(NO_TOOLS.to_owned()),
                    decided_by: None,
                };
                Box::pin(std::future::ready(decision))
            }),
            permissions: agent.permissions.clone(),
            fails_in_text: None,
            on_question: None,
            on_spawn: None,
        });
        let connection = &*open.connection.insert(connecting.await?);
        if let (Some(id), Some(process)) = (&open.process, connection.process()) {
            recorded_running(base, id, process.clone()).await?;
        }
        let session = connection.new_session(NewSessionOptions {
            cwd,
            mode: agent.modes.read_only.clone(),
            mode_option_id: Some(agent.options.mode.clone()),
            meta,
            ..NewSessionOptions::default()
        });
        let session = session.await?;
        receipt.now().session_id = Some(session.id().to_owned());
        if let Some(model) = &choice.model {
            session.set_option(&agent.options.model, model).await?;
        }
        if let (Some(effort), Some(option)) = (&choice.effort, &agent.options.effort) {
            session.set_option(option, effort).await?;
        }
        let options = session.options();
        let on = options.iter().find(|one| one.id == agent.options.model);
        let on = on.and_then(|one| match &one.current_value {
            OptionValue::Text(on) => Some(on.clone()),
            _ => None,
        });
        let on = on.or_else(|| choice.model.clone());
        receipt.now().model = on.clone();
        if choice.model.is_some() && on != choice.model {
            return Ok(asks(ask::ANOTHER_MODEL));
        }
        let mut turn = session.prompt(&prompt, &[])?;
        let (mut text, mut complete) = (String::new(), false);
        while let Some(event) = turn.next().await {
            match event? {
                SessionEvent::AgentMessage { text: more, .. } => {
                    text.push_str(&more);
                    if js::length(&text) > LONGEST_ANSWER {
                        return Ok(asks(ask::INVALID));
                    }
                }
                SessionEvent::ContextUsage {
                    cost: Some(cost), ..
                } => receipt.now().cost = Some(cost),
                SessionEvent::TurnEnded {
                    stop_reason,
                    usage,
                    failure,
                    ..
                } => {
                    receipt.now().usage = usage;
                    complete = stop_reason == "end_turn" && failure.is_none();
                }
                _ => {}
            }
        }
        Ok(match complete {
            true => ruling_in(&text),
            false => asks(ask::UNFINISHED),
        })
    }
}

/// What is asked, of whom.
struct Asking<'a> {
    agent: &'a Arc<Agent>,
    account: Account,
    choice: Coordinator,
    /// What takes its tools away.
    meta: Option<serde_json::Map<String, serde_json::Value>>,
    prompt: String,
}
