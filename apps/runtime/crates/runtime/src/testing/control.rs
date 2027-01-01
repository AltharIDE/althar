//! What a harness asks of the runtime beyond the wire (packages/runtime/src/api/testing/control.ts), done on its store
//! and its background registry: `{"type":"test","requestId":"1","do":"settle"}`, answered by one of the same `requestId`
//! once it is done, with its `value` or its `error`. What is asked before the runtime is up is done once it is.

use std::sync::Arc;
use std::time::Duration;

use althar_domain::{AggregateType, kinds};
use althar_kit::background::{Background, Scope};
use althar_protocol::pipe::{Control, OpenedAs};
use althar_record::rusqlite::OptionalExtension;
use althar_record::{Cause, Change, Envelope, WriteError, Writing, fields, set, sql};
use althar_rt_place::projects::opening::Open;
use althar_wire::generated::{ClientIdentity, ClientRole};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::digest::{SHA256, digest};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::watch;

use crate::runtime::Runtime;
use crate::testing::stand::Stand;

/// How long `settle` waits, on the computer's time, before it says what is still at work.
const SETTLES_WITHIN: Duration = Duration::from_secs(60);

/// What is asked (`TestAsk`).
#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "lowercase")]
enum Ask {
    Settle,
    Tick {
        r#loop: String,
    },
    Advance {
        ms: i64,
    },
    Trim {
        log: String,
    },
    Jump {
        log: String,
    },
    Project {
        path: String,
    },
    Ids {
        seed: String,
    },
    /// The statements the store's readers ran since last asked, a JSON list of each one's lane and words: only this runtime is asked it, by
    /// apps/runtime/compare/threadPlans.test.ts.
    Statements,
}

/// Why something asked couldn't be done, in words for whoever reads the harness's failure.
type Failed = Box<dyn std::error::Error + Send + Sync>;

/// The harness's end, held by the host.
pub struct TestControl {
    stand: Arc<Stand>,
    control: Control,
    background: Background,
    up: watch::Sender<Option<Arc<Runtime>>>,
}

impl TestControl {
    /// A runtime started on `stand`, asked over `control`.
    pub fn new(stand: Stand, control: Control, background: Background) -> Self {
        Self {
            stand: Arc::new(stand),
            control,
            background,
            up: watch::Sender::new(None),
        }
    }

    /// The runtime is up: what was asked before is done now.
    pub fn up(&self, runtime: Arc<Runtime>) {
        self.up.send_replace(Some(runtime));
    }

    /// The runtime has stopped: it is let go of.
    pub fn down(&self) {
        self.up.send_replace(None);
    }

    /// Whether the app's message was the harness's, now being done in `scope`.
    pub fn heard(&self, message: &Value, scope: &Scope) -> bool {
        if message["type"] != "test" {
            return false;
        }
        let request = message["requestId"].as_str().unwrap_or_default().to_owned();
        let asked = Ask::deserialize(message);
        let (stand, control) = (self.stand.clone(), self.control.clone());
        let (background, mut up) = (self.background.clone(), self.up.subscribe());
        // Never in a round, or `settle` would wait for itself.
        self.background
            .run("TestControl.ask", scope, move |_| async move {
                let done = async {
                    let runtime = (up.wait_for(Option::is_some).await?.clone())
                        .ok_or("The runtime has stopped.")?;
                    done(asked?, &stand, &background, &runtime).await
                };
                let answer = match done.await {
                    Ok(value) => {
                        json!({ "type": "tested", "requestId": request, "value": value })
                    }
                    Err(error) => {
                        json!({ "type": "tested", "requestId": request, "error": error.to_string() })
                    }
                };
                control.post(&answer);
            });
        true
    }
}

async fn done(
    ask: Ask,
    stand: &Stand,
    background: &Background,
    runtime: &Runtime,
) -> Result<Option<String>, Failed> {
    match ask {
        Ask::Settle => settled(background).await?,
        Ask::Tick { r#loop } => background.tick(&r#loop).await?,
        Ask::Advance { ms } => stand.advance(ms),
        Ask::Ids { seed } => stand.seed(&seed),
        Ask::Trim { log } => {
            let kept = kept_as(runtime, log);
            let trimmed = runtime
                .ledger()
                .write(None, move |writing| trim(writing, &kept));
            trimmed.await?;
        }
        Ask::Jump { log } => {
            let kept = kept_as(runtime, log.clone());
            let jumped = runtime
                .ledger()
                .write(None, move |writing| jump(writing, &log, &kept));
            jumped.await?;
        }
        Ask::Statements => {
            return Ok(Some(serde_json::to_string(&althar_record::heard::heard())?));
        }
        Ask::Project { path } => return Ok(Some(opened(runtime, path).await?)),
    }
    Ok(None)
}

/// The repository at `path` opened as a project, as the person opens one: its id.
async fn opened(runtime: &Runtime, path: String) -> Result<String, Failed> {
    let instance = runtime.instance();
    let command_id = runtime
        .ledger()
        .write(None, |writing| writing.id::<kinds::Command>())
        .await?;
    let cause = Cause {
        actor_id: instance.person_id.clone(),
        command_id: Some(command_id.clone()),
    };
    let envelope = Envelope {
        command_id,
        command_type: "project.open",
        actor_id: instance.person_id.clone(),
        on_behalf_of: None,
        device_id: instance.device_id.clone(),
        aggregate_id: None,
        payload: fields! { "path" => path.as_str() },
    };
    let open = Open {
        envelope,
        path,
        name: None,
        repositories: None,
        project_id: None,
        bring_back: false,
        ink: None,
        computer: false,
    };
    Ok(runtime.projects().open(&cause, open).await?.project_id)
}

/// Over once the background work is settled, or failed once it has gone on for a minute, naming what is still in a round.
async fn settled(background: &Background) -> Result<(), Failed> {
    if tokio::time::timeout(SETTLES_WITHIN, background.settled())
        .await
        .is_ok()
    {
        return Ok(());
    }
    let busy: Vec<String> = (background.running().into_iter())
        .filter(|work| work.busy)
        .map(|work| work.name)
        .collect();
    let still = if busy.is_empty() {
        "a wake not taken".to_owned()
    } else {
        busy.join(", ")
    };
    Err(format!("Still at work: {still}").into())
}

/// The workspace's own log, as the store keeps it, by no project.
fn kept_as(runtime: &Runtime, log: String) -> String {
    if log == runtime.instance().workspace_id {
        String::new()
    } else {
        log
    }
}

/// A log's history cut to its last place, as one trimmed would be.
fn trim(writing: &Writing<'_>, log: &str) -> Result<(), WriteError> {
    writing.run(
        sql!(
            "DELETE FROM change_log_places WHERE log = ?1
              AND sequence < (SELECT max(sequence) FROM change_log_places WHERE log = ?1)"
        ),
        [log],
    )?;
    Ok(())
}

/// A change on a project's log, and every place it took ten on, in one transaction: as the log moved and came back.
fn jump(writing: &Writing<'_>, project: &str, log: &str) -> Result<(), WriteError> {
    let last: Option<i64> = writing.read(|connection| {
        connection
            .query_row(
                "SELECT max(sequence) FROM change_log_places WHERE log = ?1",
                [log],
                |row| row.get(0),
            )
            .optional()
            .map(Option::flatten)
            .map_err(WriteError::from)
    })?;
    writing.notify(&Change {
        project_id: Some(project),
        aggregate_type: AggregateType::ThreadItem,
        aggregate_id: &writing.id::<kinds::ThreadItem>()?,
        revision: 1,
    })?;
    writing.run(
        sql!(
            "UPDATE change_log_places SET sequence = sequence + 10 WHERE log = ?1 AND sequence > ?2"
        ),
        (log, last.unwrap_or(0)),
    )?;
    Ok(())
}

/// A key for the next client registered, by how many there are: nobody signs with it, and two runtimes keep the same one,
/// so a harness compares what they kept (`nextKey`, packages/runtime/src/api/testing/control.ts).
fn next_key(writing: &Writing<'_>) -> Result<String, WriteError> {
    let clients: i64 = writing.read::<_, WriteError>(|connection| {
        Ok(connection.query_row("SELECT count(*) FROM client_devices", [], |row| row.get(0))?)
    })?;
    let key = digest(&SHA256, format!("client {clients}").as_bytes());
    Ok(URL_SAFE_NO_PAD.encode(key.as_ref()))
}

/// Who a connection opened as someone else is: another of the person's devices, or another person's window, each with a
/// key of its own registered now (`serveAs`).
pub async fn identity(runtime: &Runtime, opened: OpenedAs) -> Result<ClientIdentity, Failed> {
    let (name, role) = match opened {
        OpenedAs::Device => ("Phone", ClientRole::PairedDevice),
        OpenedAs::Actor => ("Another person’s window", ClientRole::Socket),
    };
    let person = runtime.instance().person_id.clone();
    let (device_id, actor_id) = runtime
        .ledger()
        .write(None, move |writing| {
            let device = writing.id::<kinds::Device>()?;
            let at = writing.timestamp()?;
            writing.insert(&set!("devices";
                "id" => device.clone(),
                "name" => name.to_owned(),
                "created_at" => at.clone(),
            ))?;
            writing.insert(&set!("client_devices";
                "device_id" => device.clone(),
                "actor_id" => person.clone(),
                "public_key" => next_key(writing)?,
                "role" => if opened == OpenedAs::Actor { "socket" } else { "paired_device" }.to_owned(),
                "revision" => 1,
                "created_at" => at,
            ))?;
            writing.notify(&Change {
                project_id: None,
                aggregate_type: AggregateType::ClientDevice,
                aggregate_id: &device,
                revision: 1,
            })?;
            if opened == OpenedAs::Device {
                return Ok::<_, WriteError>((device, person));
            }
            // Another person, with a socket of their own: an actor of the workspace's that isn't its person.
            let actor = writing.id::<kinds::Actor>()?;
            writing.insert(&set!("actors";
                "id" => actor.clone(),
                "kind" => "person".to_owned(),
                "display_name" => "Another person".to_owned(),
                "created_at" => writing.timestamp()?,
            ))?;
            writing.run(
                sql!("UPDATE client_devices SET actor_id = ?1 WHERE device_id = ?2"),
                (&actor, &device),
            )?;
            Ok((device, actor))
        })
        .await?;
    Ok(ClientIdentity {
        workspace_id: runtime.instance().workspace_id.clone(),
        actor_id,
        device_id,
        role,
        extra: Default::default(),
    })
}
