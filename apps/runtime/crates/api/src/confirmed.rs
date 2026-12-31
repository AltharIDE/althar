//! Permissions answered once a security key confirmed them (`networkPermissionApprovals`,
//! packages/runtime/src/api/clients/networkPermissionApprovals.ts): what the person is shown is the request as the workspace
//! has it, and the answer is a command of the device's that asked, taken once, its receipt kept like any other's. The
//! listener holds what waits to be confirmed and checks the proof (`security_keys`, in reach).

use std::sync::Arc;

use althar_agents::connection::Decided;
use althar_kit::clock::SharedClock;
use althar_kit::errors::{ApprovalRefusedWhy, ErrorCode};
use althar_record::ledger::pressed;
use althar_record::{Envelope, fields};
use althar_rt_place::policy::permissions::{Answer, Permissions};
use althar_rt_reach::approvals::security_keys::{Action, Always, Answers, Outcome, Shown};
use althar_rt_reach::identities::ClientIdentities;
use althar_rt_store::reads::first;
use althar_rt_store::{Lane, Reads};
use althar_rules::always::AlwaysScope;
use althar_rules::hosts::refuses_hosts_under;
use althar_rules::tools::plain_title;
use althar_wire::generated::{ApiError, ClientIdentity};
use althar_wire::server::Failure;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};

use crate::commands::{ApiCommands, Gives, Request, cause, request_digest};
use crate::errors::coded_as;
use crate::sessions::sender;

/// The name its receipts have, which no call of the contract's is.
const METHOD: &str = "AnswerWithProtectedApproval";

fn unavailable() -> Box<ApiError> {
    let why = ApprovalRefusedWhy::Unavailable;
    coded_as("ApprovalUnavailable", &ErrorCode::ApprovalRefused { why })
}

/// The workspace's permissions, as decisions confirmed with a security key answer them.
#[derive(Clone)]
pub struct Confirmed {
    pub permissions: Permissions,
    pub commands: Arc<ApiCommands>,
    pub identities: ClientIdentities,
    pub reads: Reads,
    pub clock: SharedClock,
}

fn scope(always: Always) -> AlwaysScope {
    match always {
        Always::Exact => AlwaysScope::Exact,
        Always::Prefix => AlwaysScope::Prefix,
        Always::Kind => AlwaysScope::Kind,
    }
}

/// The answer as its command is told apart by, its own id apart.
fn payload(action: &Action) -> Value {
    let mut said = json!({
        "attentionId": action.attention_id,
        "decision": action.decision(),
    });
    if let Some(reason) = &action.reason {
        said["reason"] = json!(reason);
    }
    if let Some(always) = action.always {
        said["always"] = json!(always.as_str());
    }
    said
}

/// Text, or null: none where it is anything else, or isn't said.
fn text_or_null(value: Option<&Value>) -> Option<Option<&str>> {
    match value? {
        Value::Null => Some(None),
        Value::String(text) => Some(Some(text)),
        _ => None,
    }
}

/// What a request shows, where it reads as one and offers what the answer keeps.
fn shown(payload: &str, action: &Action) -> Option<Shown> {
    let asked: Value = serde_json::from_str(payload).ok()?;
    let title = asked.get("title")?.as_str()?;
    let command = text_or_null(asked.get("command"))?;
    let mut offered = None;
    if let Some(words) = asked.get("always") {
        let word = |name: &str| text_or_null(words.get(name));
        let scopes = |name: &str| {
            let said = words.get(name)?.as_array()?;
            let read = said.iter().map(|one| Always::read(one.as_str()?));
            read.collect::<Option<Vec<_>>>()
        };
        let (command, prefix, kind) = (word("command")?, word("prefix")?, word("kind")?);
        let (allow, deny) = (scopes("allow")?, scopes("deny")?);
        offered = action.always.map(|always| {
            let scopes = if action.allow { allow } else { deny };
            let word = match always {
                Always::Exact => command,
                Always::Prefix => prefix,
                Always::Kind => kind,
            };
            word.filter(|word| !word.is_empty() && scopes.contains(&always))
        });
    }
    let remembered = match action.always {
        None => None,
        Some(_) => Some(offered??),
    };
    let under = !action.allow
        && action.always == Some(Always::Exact)
        && remembered.is_some_and(refuses_hosts_under);
    Some(Shown {
        title: plain_title(title),
        command: command.map(str::to_owned),
        remembered: remembered.map(str::to_owned),
        under,
    })
}

impl Answers for Confirmed {
    fn shown<'a>(
        &'a self,
        identity: &'a ClientIdentity,
        action: &'a Action,
    ) -> BoxFuture<'a, Option<Shown>> {
        let (id, actor_id) = (action.attention_id.clone(), identity.actor_id.clone());
        Box::pin(async move {
            let open = "SELECT payload FROM attention_requests
          WHERE id = ?1 AND kind = 'permission' AND state = 'open' AND addressee_actor_id = ?2";
            let asked = self.reads.run(Lane::Interactive, move |connection| {
                first(connection, open, (&id, &actor_id), |row| {
                    row.get::<_, String>(0)
                })
            });
            shown(&asked.await.ok()??, action)
        })
    }

    fn answer(
        &self,
        identity: ClientIdentity,
        action: Action,
        expires_at: i64,
    ) -> BoxFuture<'_, bool> {
        let this = self.clone();
        let (by, given) = (identity.clone(), action.clone());
        let work = async move {
            let refused = || Failure::Fail(unavailable());
            if this.clock.now_millis() >= expires_at {
                return Err(refused());
            }
            this.identities.check(&by).await.map_err(|_| refused())?;
            let said = fields! {
                "attentionId" => given.attention_id.as_str(),
                "decision" => given.decision(),
                "reason" if given.reason.as_deref(),
                "always" if given.always.map(Always::as_str),
            };
            // Kept as from the device that asked for the confirmation, over the connection it asked on.
            let answer = Answer {
                envelope: Envelope {
                    command_id: given.command_id.clone(),
                    command_type: "attention.answer",
                    actor_id: by.actor_id.clone(),
                    on_behalf_of: None,
                    device_id: by.device_id.clone(),
                    aggregate_id: None,
                    payload: said,
                },
                sender: Some(sender(&by.role)),
                attention_id: given.attention_id,
                decision: if given.allow {
                    Decided::Allow
                } else {
                    Decided::Reject
                },
                reason: given.reason,
                always: given.always.map(scope),
            };
            let cause = cause(&by, &given.command_id);
            let answering =
                pressed::over(by.device_id, cause.over(this.permissions.answer(answer)));
            answering.await.map_err(|error| {
                tracing::warn!(%error, "A permission confirmed with a security key wasn't answered");
                refused()
            })?;
            Ok(Value::Null)
        };
        let request = Request {
            identity,
            method: METHOD,
            command_id: action.command_id.clone(),
            payload: payload(&action),
            gives: Gives::Plain,
            approval: None,
            work: Box::new(move || Box::pin(work)),
        };
        Box::pin(async move { self.commands.execute(request).await.is_ok() })
    }

    fn outcome<'a>(
        &'a self,
        identity: &'a ClientIdentity,
        action: &'a Action,
    ) -> BoxFuture<'a, Option<Outcome>> {
        let digest = request_digest(METHOD, identity, &payload(action));
        let command_id = action.command_id.clone();
        let (actor_id, device_id) = (identity.actor_id.clone(), identity.device_id.clone());
        Box::pin(async move {
            let kept = "SELECT state, request_digest FROM api_commands
          WHERE actor_id = ?1 AND device_id = ?2 AND command_id = ?3 AND method = ?4";
            let receipt = self.reads.run(Lane::Interactive, move |connection| {
                let of = (&actor_id, &device_id, &command_id, METHOD);
                first(connection, kept, of, |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })
            });
            Some(match receipt.await.ok()? {
                None => Outcome::Pending,
                Some((_, of)) if of != digest => Outcome::Refused,
                Some((state, _)) => match state.as_str() {
                    "succeeded" => Outcome::Accepted,
                    "failed" | "uncertain" => Outcome::Refused,
                    _ => Outcome::Pending,
                },
            })
        })
    }
}
