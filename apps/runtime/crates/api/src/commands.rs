//! Commands over the API, each taken once whoever sends it again (packages/runtime/src/api/clients/apiCommands.ts): its
//! receipt is made as it is admitted and closed with what it answered, in `api_commands`, which every connection and the
//! next launch read. A retry is answered from it, or waits for the one under way; its id with another payload, or from
//! another device, is refused. The work belongs to the runtime, never to the connection that asked: a client gone leaves it
//! running. One a launch stopped under is left with an outcome nobody knows, and is never done again.

use std::collections::HashMap;
use std::panic::AssertUnwindSafe;
use std::sync::{Arc, Mutex, MutexGuard};

use althar_kit::background::{Background, Scope};
use althar_kit::errors::{CommandRefusedWhy, ErrorCode};
use althar_protocol::approval::Approval;
use althar_record::json::sha256_hex;
use althar_record::{Cause, Ledger, WriteError, fields, set, sql};
use althar_rt_store::ActError;
use althar_rt_store::reads::first;
use althar_wire::generated::{ApiError, ClientIdentity};
use althar_wire::server::{Answered, Answering, Failure};
use futures_util::FutureExt as _;
use serde_json::Value;
use tokio::sync::watch;

use crate::errors::{coded_as, error_of_text, error_text};
use crate::receipts::{decoded, encoded};

/// How many commands run at once.
const MAX_IN_FLIGHT: usize = 128;
/// How many of one device's do.
const MAX_PER_DEVICE: usize = 16;

/// A command as it is asked for.
pub struct Request {
    pub identity: ClientIdentity,
    /// Its name in the contract.
    pub method: &'static str,
    /// Its own id.
    pub command_id: String,
    /// What it is told apart by from another of its id: its payload as it came, its id in it.
    pub payload: Value,
    /// What its answer is, as its receipt keeps it.
    pub gives: Gives,
    /// The phone's approval it is made by, whose challenge admitting it uses up: taken as its receipt is, in turn with every
    /// other command's, so a replay of the same command finds it gone.
    pub approval: Option<Arc<Approval>>,
    /// What does it, once it is admitted.
    pub work: Box<dyn FnOnce() -> Answering + Send>,
}

/// What a command answers, for its receipt.
#[derive(Clone, Copy, Debug)]
pub enum Gives {
    /// Nothing, which its receipt keeps as `undefined`; or a plain value, as it is: never `null`, which reads as nothing.
    Plain,
    /// An object, its fields in the order the TypeScript's receipt has them.
    Fields(&'static [&'static str]),
}

/// How a command came out, as every caller waiting on it is told: its answer, or its error.
type Outcome = Result<Value, Box<ApiError>>;
type Waiting = watch::Receiver<Option<Outcome>>;

#[derive(Default)]
struct Running {
    /// By who asked and the command's id.
    commands: HashMap<(String, String), Waiting>,
    by_device: HashMap<String, usize>,
}

/// The commands' receipts, and those under way.
pub struct ApiCommands {
    ledger: Ledger,
    background: Background,
    /// The runtime's: what is admitted ends with it, not with its caller.
    scope: Scope,
    /// This launch.
    launch_id: String,
    /// One is admitted at a time, so two of one id can't both be the first.
    admission: tokio::sync::Mutex<()>,
    running: Mutex<Running>,
}

/// What a receipt there already says.
struct Kept {
    digest: String,
    launch_id: String,
    state: String,
    result: Option<String>,
    error: Option<String>,
}

fn refused(why: CommandRefusedWhy, reason: &str) -> Box<ApiError> {
    coded_as(reason, &ErrorCode::CommandRefused { why })
}

fn unknown_outcome() -> Box<ApiError> {
    refused(CommandRefusedWhy::OutcomeUnknown, UNKNOWN_OUTCOME)
}

const UNKNOWN_OUTCOME: &str = "CommandOutcomeUnknown";

fn unrecorded() -> Box<ApiError> {
    refused(CommandRefusedWhy::Unrecorded, "CommandUnavailable")
}

/// A command's digest, as its receipt keeps it (`requestDigest`): its workspace is said as `homeId`, as receipts were
/// kept before workspaces named it.
pub fn request_digest(method: &str, identity: &ClientIdentity, payload: &Value) -> String {
    let said = fields! {
        "method" => method,
        "identity" => fields! {
            "actorId" => identity.actor_id.as_str(),
            "deviceId" => identity.device_id.as_str(),
            "role" => identity.role.as_str(),
            "homeId" => identity.workspace_id.as_str(),
        },
        "payload" => payload.clone(),
    };
    sha256_hex(&said.canonical())
}

/// Whether `id` is a command's: `cmd_` and 32 digits in lower-case hexadecimal.
fn is_command_id(id: &str) -> bool {
    id.strip_prefix("cmd_").is_some_and(|digits| {
        digits.len() == 32
            && digits
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    })
}

impl ApiCommands {
    /// The commands of this launch, those an earlier one left under way closed as nobody knows how they came out.
    pub async fn begin(
        ledger: Ledger,
        background: Background,
        scope: Scope,
        launch_id: String,
    ) -> Result<Self, WriteError> {
        let (error, launch) = (error_text(&unknown_outcome()), launch_id.clone());
        ledger
            .write(None, move |writing| {
                writing.run(
                    sql!(
                        "UPDATE api_commands SET state = 'uncertain', error = ?1, completed_at = ?2
      WHERE state = 'pending' AND runtime_instance_id <> ?3"
                    ),
                    (error, writing.timestamp()?, launch),
                )?;
                Ok::<_, WriteError>(())
            })
            .await?;
        Ok(Self {
            ledger,
            background,
            scope,
            launch_id,
            admission: tokio::sync::Mutex::default(),
            running: Mutex::default(),
        })
    }

    fn running(&self) -> MutexGuard<'_, Running> {
        self.running
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Does a command once, or answers as the first of its id did.
    pub async fn execute(self: &Arc<Self>, request: Request) -> Answered<Value> {
        // Admitting it and starting it are one step of the runtime's own: a caller that goes meanwhile strands neither.
        let this = self.clone();
        let admitting = self
            .background
            .fork("ApiCommands.admit", &self.scope, async move {
                this.admit(request).await
            });
        let mut waiting = match admitting.join().await.done() {
            Some(Ok(Admitted::Said(answer))) => return Ok(answer),
            Some(Ok(Admitted::Running(waiting))) => waiting,
            Some(Err(error)) => return Err(Failure::Fail(error)),
            None => return Err(Failure::Fail(unknown_outcome())),
        };
        let told = waiting.wait_for(Option::is_some).await;
        let outcome = told.ok().and_then(|outcome| outcome.clone());
        outcome
            .unwrap_or_else(|| Err(unknown_outcome()))
            .map_err(Failure::Fail)
    }

    async fn admit(self: &Arc<Self>, request: Request) -> Result<Admitted, Box<ApiError>> {
        let Request {
            identity,
            method,
            command_id,
            payload,
            gives,
            approval,
            work,
        } = request;
        if !is_command_id(&command_id) {
            return Err(refused(CommandRefusedWhy::BadId, "InvalidCommand"));
        }
        let digest = request_digest(method, &identity, &payload);
        let key = (identity.actor_id.clone(), command_id.clone());
        let _turn = self.admission.lock().await;
        if let Some(approval) = approval {
            approval.take()?;
        }
        let room = {
            let running = self.running();
            let of_device = running.by_device.get(&identity.device_id);
            running.commands.len() < MAX_IN_FLIGHT
                && of_device.copied().unwrap_or_default() < MAX_PER_DEVICE
        };
        let kept = self
            .receipt(&key, &identity, method, digest.clone(), room)
            .await;
        let kept = kept.map_err(|error| {
            tracing::warn!(call = method, error = %error, "A command couldn't be admitted");
            unrecorded()
        })?;
        match kept {
            Receipt::Made => {}
            Receipt::NoRoom => return Err(refused(CommandRefusedWhy::TooMany, "CommandCapacity")),
            Receipt::There(kept) => return self.answered(kept, &key, &digest),
        }
        let (tell, waiting) = watch::channel(None);
        {
            let mut running = self.running();
            running.commands.insert(key.clone(), waiting.clone());
            *running
                .by_device
                .entry(identity.device_id.clone())
                .or_default() += 1;
        }
        let ending = Ending {
            commands: self.clone(),
            key: key.clone(),
            device_id: identity.device_id,
        };
        let this = self.clone();
        self.background
            .fork("ApiCommands.perform", &self.scope, async move {
                let work = AssertUnwindSafe(async { work().await });
                let work = work.catch_unwind().await;
                // The app has heard of the panic itself, and where it was.
                let outcome = match work.unwrap_or_else(|_| Err(Failure::die("It panicked"))) {
                    Ok(answer) => Ok(answer),
                    Err(Failure::Fail(error)) => Err(error),
                    // What broke in the handler, whose outcome nobody can tell.
                    Err(Failure::Die(why)) => {
                        tracing::warn!(call = method, why = %why, "A command broke");
                        Err(unknown_outcome())
                    }
                };
                let outcome = this.complete(&key, gives, outcome).await;
                // Out of those under way before anyone hears of it, so what they send next has its room.
                drop(ending);
                let _ = tell.send(Some(outcome));
            });
        Ok(Admitted::Running(waiting))
    }

    /// The receipt of a command, made where there is none and there is room for it.
    async fn receipt(
        &self,
        (actor_id, command_id): &(String, String),
        identity: &ClientIdentity,
        method: &'static str,
        digest: String,
        room: bool,
    ) -> Result<Receipt, ActError> {
        let row = set!("api_commands";
            "actor_id" => actor_id.clone(),
            "command_id" => command_id.clone(),
            "workspace_id" => identity.workspace_id.clone(),
            "device_id" => identity.device_id.clone(),
            "role" => identity.role.as_str().to_owned(),
            "method" => method.to_owned(),
            "request_digest" => digest,
            "runtime_instance_id" => self.launch_id.clone(),
            "state" => "pending".to_owned(),
        );
        let (actor_id, command_id) = (actor_id.clone(), command_id.clone());
        self.ledger
            .write(None, move |writing| {
                let kept = writing.read::<_, ActError>(|connection| {
                    Ok(first(
                        connection,
                        "SELECT request_digest, runtime_instance_id, state, result, error FROM api_commands
          WHERE actor_id = ?1 AND command_id = ?2",
                        (&actor_id, &command_id),
                        |row| {
                            Ok(Kept {
                                digest: row.get(0)?,
                                launch_id: row.get(1)?,
                                state: row.get(2)?,
                                result: row.get(3)?,
                                error: row.get(4)?,
                            })
                        },
                    )?)
                })?;
                if let Some(kept) = kept {
                    return Ok(Receipt::There(kept));
                }
                if !room {
                    return Ok(Receipt::NoRoom);
                }
                let received = set!("api_commands"; "received_at" => writing.timestamp()?);
                writing.insert(&row.and(received))?;
                Ok(Receipt::Made)
            })
            .await
    }

    /// What a receipt there already answers a command of its id.
    fn answered(
        &self,
        kept: Kept,
        key: &(String, String),
        digest: &str,
    ) -> Result<Admitted, Box<ApiError>> {
        if kept.digest != digest {
            return Err(refused(CommandRefusedWhy::IdReused, "CommandIdReused"));
        }
        match kept.state.as_str() {
            "succeeded" => {
                let answer = kept.result.as_deref().and_then(decoded);
                answer.map(Admitted::Said).ok_or_else(unrecorded)
            }
            "failed" | "uncertain" => {
                Err(kept.error.as_deref().map_or_else(unrecorded, error_of_text))
            }
            _ => {
                let waiting = self.running().commands.get(key).cloned();
                waiting
                    .filter(|_| kept.launch_id == self.launch_id)
                    .map(Admitted::Running)
                    .ok_or_else(unknown_outcome)
            }
        }
    }

    /// Closes a command's receipt with how it came out, which is what its callers are told: that nobody knows, where the
    /// receipt couldn't be closed.
    async fn complete(&self, key: &(String, String), gives: Gives, outcome: Outcome) -> Outcome {
        let (state, result, error) = match &outcome {
            Ok(answer) => ("succeeded", Some(encoded(answer, gives)), None),
            Err(error) if error.reason == UNKNOWN_OUTCOME => {
                ("uncertain", None, Some(error_text(error)))
            }
            Err(error) => ("failed", None, Some(error_text(error))),
        };
        let (actor_id, command_id) = key.clone();
        let closed = self.ledger.write(None, move |writing| {
            writing.run(
                sql!(
                    "UPDATE api_commands SET state = ?1, result = ?2, error = ?3, completed_at = ?4
              WHERE actor_id = ?5 AND command_id = ?6 AND state = 'pending'"
                ),
                (
                    state,
                    result,
                    error,
                    writing.timestamp()?,
                    actor_id,
                    command_id,
                ),
            )?;
            Ok::<_, WriteError>(())
        });
        match closed.await {
            Ok(()) => outcome,
            Err(error) => {
                tracing::error!(error = %error, "Could not finish an API command receipt");
                Err(unknown_outcome())
            }
        }
    }
}

enum Admitted {
    /// Answered before.
    Said(Value),
    /// Under way.
    Running(Waiting),
}

enum Receipt {
    Made,
    NoRoom,
    There(Kept),
}

/// A command under way, out of those counted once it is over however it ends.
struct Ending {
    commands: Arc<ApiCommands>,
    key: (String, String),
    device_id: String,
}

impl Drop for Ending {
    fn drop(&mut self) {
        let mut running = self.commands.running();
        running.commands.remove(&self.key);
        let left = running.by_device.get_mut(&self.device_id);
        if let Some(left) = left {
            *left = left.saturating_sub(1);
            if *left == 0 {
                running.by_device.remove(&self.device_id);
            }
        }
    }
}

/// What a command's own writes are caused by: who asked, and the command.
pub fn cause(identity: &ClientIdentity, command_id: &str) -> Cause {
    Cause {
        actor_id: identity.actor_id.clone(),
        command_id: Some(command_id.to_owned()),
    }
}
