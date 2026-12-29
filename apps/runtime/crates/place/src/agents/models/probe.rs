//! Asking an agent its models: it is started in an empty folder, read-only, signed in as the account, its settings are read,
//! it is put on each model in turn to read its levels, and it is stopped, recording nothing but its process. That is
//! recorded before it is spawned, as any agent's is, so one a crash leaves behind is stopped at the next launch.

use std::sync::Arc;
use std::time::Duration;

use althar_agents::connection::{
    ConnectOptions, Connection, Decided, NewSessionOptions, PermissionDecision, Session, Transport,
};
use althar_agents::failures::{
    AgentError, Failure, StartFailure, Told, closing_failure_of, start_failure_of,
};
use althar_agents::processes::clean_up;
use althar_agents::registry::{Agent, NoLaunch, Role, SessionOptions};
use althar_domain::kinds;
use althar_kit::js::patterns;
use althar_record::{WriteError, set};

use super::Models;
use super::offered::{Offered, walk};
use crate::agents::accounts::Account;
use crate::agents::installs::downloads::within;
use crate::agents::off_thread;
use crate::agents::reaching::Start;

/// How long starting an agent to ask it its settings may take.
const STARTS_WITHIN: Duration = Duration::from_secs(30);

patterns! {
    NOT_THERE = new(r"\bENOENT\b");
}

/// Whether a start that failed so may pass if it is made once more, afresh (packages/runtime/src/agents/installs/
/// startAgain.ts): the agent crashed or stopped with no reason a person can act on, never one of those, nor a program that
/// isn't there.
pub fn starts_again(error: &AgentError) -> bool {
    let passing = |why: Option<StartFailure>| matches!(why, None | Some(StartFailure::Crashed));
    let said = |words: &str| passing(start_failure_of(words, Told::default()));
    match error {
        AgentError::Exited(gone) => passing(closing_failure_of(&gone.stderr)),
        AgentError::RequestFailed(failed) => {
            matches!(failed.failure, Failure::Unknown | Failure::Transient) && said(&failed.message)
        }
        AgentError::StartFailed(failed) => said(&failed.reason) && !NOT_THERE.test(&failed.reason),
        AgentError::OptionUnavailable(_) | AgentError::TurnInProgress(_) => false,
    }
}

/// Why an agent couldn't be asked.
#[derive(Debug, thiserror::Error)]
enum NotAsked {
    #[error(transparent)]
    Agent(#[from] AgentError),
    #[error("it took too long to start")]
    TookTooLong,
    #[error(transparent)]
    NoLaunch(#[from] NoLaunch),
    #[error("a folder for it couldn't be made")]
    NoFolder(#[from] std::io::Error),
    #[error(transparent)]
    Unrecorded(#[from] WriteError),
}

impl Models {
    /// What an account's agent says it offers; none where it couldn't be asked, which is logged.
    pub(super) async fn probe(&self, agent: &Arc<Agent>, account: &Account) -> Option<Offered> {
        let asked = self.ask(agent, account).await;
        if let Err(error) = &asked {
            let (name, account) = (&agent.name, &account.name);
            tracing::warn!(%error, "Could not read {name}'s models ({account})");
        }
        asked.ok()
    }

    async fn ask(&self, agent: &Arc<Agent>, account: &Account) -> Result<Offered, NotAsked> {
        let root = self.base().roots.probe.clone();
        let made = off_thread(move || {
            let root = root.map_or_else(std::env::temp_dir, std::path::PathBuf::from);
            std::fs::create_dir_all(&root)?;
            let mut making = tempfile::Builder::new();
            making.prefix("althar-models-").tempdir_in(root)
        });
        let folder = made.await?;
        let cwd = folder.path().to_string_lossy().into_owned();
        let asked = self.ask_in(agent, account, &cwd).await;
        // What asking found is kept all the same, where a folder Windows still holds would lose it.
        let what = "where an agent was asked its models";
        off_thread(move || clean_up(&folder.keep(), what)).await;
        asked
    }

    async fn ask_in(
        &self,
        agent: &Arc<Agent>,
        account: &Account,
        cwd: &str,
    ) -> Result<Offered, NotAsked> {
        let accounts = self.accounts();
        // The account's own home, as its sessions get it: Copilot CLI's account host among it.
        accounts.prepare(account).await;
        let start = || Start::of(cwd, accounts.env(account));
        let mut transport = self.reaches().reach(agent.clone(), start()).await?;
        let recorded = match &transport {
            Transport::Process { spec, .. } => {
                let args = serde_json::to_string(&spec.args).unwrap_or_default();
                Some(self.recorded(spec.command.clone(), args).await?)
            }
            Transport::InProcess { .. } | Transport::Remote { .. } => None,
        };
        let id = recorded.as_deref();
        let mut asked = self.attempt(agent, transport, cwd, id).await;
        // A start that may pass is made once more, afresh, as a session's is: the failed one's adapter has stopped, and the
        // agent's sign-in is read again, before a new process of its adapter starts.
        if matches!(&asked, Err(NotAsked::Agent(error)) if starts_again(error)) {
            self.sign_ins().forget(&agent.id);
            transport = self.reaches().reach(agent.clone(), start()).await?;
            asked = self.attempt(agent, transport, cwd, id).await;
        }
        if let Some(id) = recorded {
            // It was closed, so its agent has stopped; one that never started, or failed on the way, isn't known to have.
            let state = if asked.is_ok() { "exited" } else { "unknown" };
            let ended = self.base().ledger.write(None, move |writing| {
                let ended = set!("processes";
                    "state" => state.to_owned(),
                    "ended_at" => writing.timestamp()?,
                );
                writing.change(&id, &ended).map(|_| ())
            });
            ended.await?;
        }
        asked
    }

    /// Its process, about to be started.
    async fn recorded(&self, executable: String, args: String) -> Result<String, WriteError> {
        let device = self.base().instance.device_id.clone();
        let launch = self.base().launch.to_string();
        let recording = self.base().ledger.write(None, move |writing| {
            let id = writing.id::<kinds::Process>()?;
            writing.insert(&set!("processes";
                "id" => id.clone(),
                "device_id" => device,
                "runtime_instance_id" => launch,
                "purpose" => "probe".to_owned(),
                "executable" => executable,
                "args_redacted" => args,
                "controller_generation" => 1,
                "state" => "launching".to_owned(),
                "launched_at" => writing.timestamp()?,
            ))?;
            Ok::<_, WriteError>(id)
        });
        recording.await
    }

    /// One start of the asking: whatever it did, its adapter has stopped as it ends.
    async fn attempt(
        &self,
        agent: &Agent,
        transport: Transport,
        cwd: &str,
        recorded: Option<&str>,
    ) -> Result<Offered, NotAsked> {
        let clock = self.base().clock();
        let mut open = None;
        let started = within(clock, STARTS_WITHIN, async {
            let connection = self.connect(agent, transport).await?;
            let connection = open.insert(connection);
            if let Some(id) = recorded {
                self.running(id, connection).await?;
            }
            session_of(agent, connection, cwd).await
        })
        .await;
        let asked = match started {
            None => Err(NotAsked::TookTooLong),
            Some(Err(error)) => Err(error),
            Some(Ok(session)) => {
                let images = open.as_ref().is_some_and(|open| open.info().images);
                let asked = walk(agent, &session, images, clock).await;
                session.close().await;
                Ok(asked)
            }
        };
        if let Some(open) = open {
            open.close().await;
        }
        asked
    }

    async fn connect(&self, agent: &Agent, transport: Transport) -> Result<Connection, NotAsked> {
        let connecting = self.connector().connect(ConnectOptions {
            transport,
            checkpoint: None,
            // It is never prompted, so it has nothing to ask.
            on_permission: Arc::new(|_| {
                let decision = PermissionDecision {
                    decision: Decided::Reject,
                    reason: None,
                    decided_by: None,
                };
                Box::pin(std::future::ready(decision))
            }),
            permissions: agent.permissions.clone(),
            fails_in_text: None,
            on_question: None,
        });
        Ok(connecting.await?)
    }

    async fn running(&self, id: &str, connection: &Connection) -> Result<(), WriteError> {
        let Some(process) = connection.process() else {
            return Ok(());
        };
        let (id, pid) = (id.to_owned(), i64::from(process.pid));
        let started_at = process.os_started_at.clone();
        let digest = process.environment_digest.clone();
        let running = self.base().ledger.write(None, move |writing| {
            let running = set!("processes";
                "pid" => pid,
                "process_group_id" => pid,
                "os_started_at" => started_at,
                "environment_digest" => digest,
                "state" => "running".to_owned(),
            );
            writing.change(&id, &running).map(|_| ())
        });
        running.await
    }
}

async fn session_of(
    agent: &Agent,
    connection: &Connection,
    cwd: &str,
) -> Result<Session, NotAsked> {
    let meta = agent.session_meta(Role::Reader, &SessionOptions::default());
    let starting = connection.new_session(NewSessionOptions {
        cwd: cwd.to_owned(),
        mode: agent.modes.reader.clone(),
        mode_option_id: Some(agent.options.mode.clone()),
        meta: meta.and_then(|meta| meta.as_object().cloned()),
        ..NewSessionOptions::default()
    });
    Ok(starting.await?)
}
