//! What the record keeps of a run: its process, recorded before it is spawned, so one a crash leaves behind is known at the
//! next launch, and its card in the thread it was asked for in.

use std::sync::Arc;

use althar_agents::processes::{Owned, ProcessExit};
use althar_agents::registry::LaunchSpec;
use althar_domain::ThreadItemKind;
use althar_record::json::Json;
use althar_record::{WriteError, Writing, set};
use althar_rt_store::ActError;
use althar_rt_store::items::{At, Content, add_item, update_item};
use althar_rt_store::reads::rows;
use althar_rt_store::redact::redact;

use super::Launches;
use super::launch::{Launch, ended_card};

/// How a run's process is over, as its row says.
pub(super) enum Over {
    /// By itself.
    Exited(ProcessExit),
    /// Stopped.
    Killed,
    /// It never came to run, or nobody knows.
    Unknown,
}

impl Launches {
    /// Records a run's process, about to be started.
    pub(super) async fn recorded(
        &self,
        id: &str,
        project_id: &str,
        spec: &LaunchSpec,
    ) -> Result<(), WriteError> {
        let (id, project_id) = (id.to_owned(), project_id.to_owned());
        let device = self.0.parts.instance.device_id.clone();
        let launch = self.0.parts.launch.to_string();
        // A command line may give a key, `API_KEY=… bun dev`: what is kept of it says so and not the key.
        let args: Vec<Json> = (spec.args.iter())
            .map(|one| Json::from(redact(one)))
            .collect();
        let (executable, args) = (spec.command.clone(), Json::from(args).text());
        let write = move |writing: &Writing<'_>| {
            writing.insert(&set!("processes";
                "id" => id,
                "project_id" => project_id,
                "device_id" => device,
                "runtime_instance_id" => launch,
                "purpose" => "run".to_owned(),
                "executable" => executable,
                "args_redacted" => args,
                "controller_generation" => 1,
                "state" => "launching".to_owned(),
                "launched_at" => writing.timestamp()?,
            ))
        };
        self.0.parts.ledger.write(None, write).await
    }

    /// Records that it runs, as this process: when it started.
    pub(super) async fn recorded_running(
        &self,
        id: &str,
        owned: &Owned,
    ) -> Result<String, WriteError> {
        let id = id.to_owned();
        let pid = i64::from(owned.pid);
        let running = set!("processes";
            "pid" => pid,
            "process_group_id" => pid,
            "os_started_at" => owned.os_started_at.clone(),
            "environment_digest" => owned.environment_digest.clone(),
            "state" => "running".to_owned(),
        );
        let write = move |writing: &Writing<'_>| {
            writing.change(&id, &running)?;
            writing.timestamp()
        };
        self.0.parts.ledger.write(None, write).await
    }

    /// Records that it was over at `at`, as its launch and its card say it too.
    pub(super) async fn recorded_over(
        &self,
        id: &str,
        at: String,
        over: Over,
    ) -> Result<(), WriteError> {
        let id = id.to_owned();
        let write = move |writing: &Writing<'_>| {
            let ended = match over {
                Over::Exited(exit) => set!("processes";
                    "state" => "exited".to_owned(),
                    "exit_code" => exit.code,
                    "signal" => exit.signal,
                    "ended_at" => at,
                ),
                Over::Killed => {
                    set!("processes"; "state" => "killed".to_owned(), "ended_at" => at)
                }
                Over::Unknown => {
                    set!("processes"; "state" => "unknown".to_owned(), "ended_at" => at)
                }
            };
            writing.change(&id, &ended).map(|_| ())
        };
        self.0.parts.ledger.write(None, write).await
    }

    /// Posts a run's card in the thread it was asked for in. A run doesn't fail with its card.
    pub(super) async fn post(&self, launch: &Launch, thread_id: &str) {
        let at = At::of(&launch.project_id, thread_id);
        let card = launch.card();
        let write = move |writing: &Writing<'_>| add_item(writing, &at, &card);
        match self.0.parts.ledger.write(None, write).await {
            Ok(added) => launch.now().card = Some(added.id),
            Err(error) => tracing::warn!(%error, "Could not post a run’s card"),
        }
    }

    /// Keeps a run's card in step with it.
    pub(super) async fn keep_card(&self, launch: &Arc<Launch>) {
        let Some(id) = launch.now().card.clone() else {
            return;
        };
        // As it is when it is written: two that keep it at once leave it as it is last.
        let launch = launch.clone();
        let write = move |writing: &Writing<'_>| {
            update_item(writing, &launch.project_id, &id, &launch.card()).map(|_| ())
        };
        if let Err(error) = self.0.parts.ledger.write::<_, ActError>(None, write).await {
            tracing::warn!(%error, "Could not keep a run’s card");
        }
    }

    /// A run's card an earlier launch left open says its run stopped: none outlives Althar.
    pub(super) async fn close_cards(&self) -> Result<(), ActError> {
        let write = |writing: &Writing<'_>| {
            let open: Vec<(String, String, String)> = writing.read(|connection| {
                rows(
                    connection,
                    "SELECT id, project_id, content FROM thread_items
                    WHERE kind = 'run' AND json_extract(content, '$.ended') IS NULL",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .map_err(ActError::from)
            })?;
            let at = writing.timestamp()?;
            for (id, project_id, content) in open {
                let Some(mut card) = Content::read(ThreadItemKind::Run, &content) else {
                    continue;
                };
                card.set("ended", ended_card(at.clone(), None, true, None));
                update_item(writing, &project_id, &id, &card)?;
            }
            Ok::<_, ActError>(())
        };
        self.0.parts.ledger.write(None, write).await
    }
}
