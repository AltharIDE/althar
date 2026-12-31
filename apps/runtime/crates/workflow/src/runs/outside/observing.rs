//! One read of a condition a step waits on (`observeExternal`, packages/runtime/src/workflow/runs/externalWaits.ts): what its
//! code host says now, by the connectors' own caches and rate limits.

use std::sync::Arc;
use std::time::Duration;

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::json::Num;
use althar_connectors::model::{ChangeState, Check, CodeHost, Repository};
use althar_kit::js::{by_language, date_parse};
use althar_rt_place::connections::service_failed;
use althar_rt_store::external_waits::{ChecksUntil, Condition, Target, Until};
use althar_rt_store::{ActError, ReadError};
use serde_json::json;

use super::checks_ready;
use crate::runs::service::Inner;
use crate::runs::tools::refuses;

/// How long one read of a condition may take.
const LONGEST: Duration = Duration::from_secs(30);

/// What a condition was seen to be.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::runs) struct Observation {
    pub met: bool,
    /// What it is, to say when it changes.
    pub seen: Option<String>,
    /// How it is, in a line for the lead.
    pub summary: Option<String>,
    /// Why it can't be met any more, in words for the person.
    pub blocked: Option<String>,
    /// Why it couldn't be read, and when a host that limits how often may be asked again.
    pub error: Option<String>,
    pub retry_at: Option<String>,
}

/// Why a condition couldn't be read.
#[derive(Debug)]
pub(super) enum Unseen {
    Refused(&'static str),
    Host(Box<ConnectorFailed>),
    Read(ReadError),
    TooLong,
}

impl From<ConnectorFailed> for Unseen {
    fn from(failed: ConnectorFailed) -> Self {
        Self::Host(Box::new(failed))
    }
}

impl From<ReadError> for Unseen {
    fn from(error: ReadError) -> Self {
        Self::Read(error)
    }
}

impl Unseen {
    /// As its lead is told, where it is read as the wait is asked for.
    pub fn told(self) -> ActError {
        match self {
            Self::Refused(words) => refuses(words),
            Self::Host(failed) => service_failed(&failed).into(),
            Self::Read(error) => error.into(),
            Self::TooLong => refuses(
                "Althar could not record that: Operation timed out after '30s'. Try again, or tell the person.",
            ),
        }
    }

    /// As its wait keeps it. One nothing but the person can put right blocks the wait.
    pub fn observed(self) -> Observation {
        let (error, blocks) = match &self {
            Self::Refused(words) => ((*words).to_owned(), true),
            Self::Host(failed) => {
                let blocks = matches!(
                    failed.reason,
                    Reason::Unauthorized | Reason::Forbidden | Reason::NotFound
                );
                (failed.message.clone(), blocks)
            }
            Self::Read(ReadError::NotFound { .. }) => (
                "The saved connection is no longer available.".to_owned(),
                true,
            ),
            _ => ("The code host could not be read.".to_owned(), false),
        };
        let blocked = blocks.then(|| {
            format!("The wait cannot read its target: {error}. Restore access or tell the lead what to do instead.")
        });
        Observation {
            blocked,
            error: Some(error),
            retry_at: match self {
                Self::Host(failed) => failed.retry_at,
                _ => None,
            },
            ..Observation::default()
        }
    }
}

/// Texts in one order, whatever order their host gave them in.
fn ordered(texts: impl Iterator<Item = serde_json::Value>) -> Vec<String> {
    let mut texts: Vec<String> = texts.map(|text| text.to_string()).collect();
    texts.sort_by(|a, b| by_language(a, b));
    texts
}

fn states(checks: &[Check]) -> Vec<String> {
    ordered(checks.iter().map(|one| json!([one.id, one.state])))
}

/// A commit's checks, as `of` names what they are of.
fn observed(checks: &[Check], until: ChecksUntil, (of, head): (&str, &str)) -> Observation {
    let each: Vec<String> = (checks.iter())
        .map(|one| format!("{}: {}", one.name, one.state.as_str()))
        .collect();
    let stand = match each.is_empty() {
        true => "no checks reported".to_owned(),
        false => each.join(", "),
    };
    Observation {
        met: checks_ready(checks, until),
        seen: Some(json!([head, states(checks)]).to_string()),
        summary: Some(format!("{of}: {stand}.")),
        ..Observation::default()
    }
}

/// A pull request a condition is of: what its repository is called, on its host, and its number there.
struct Pull<'a> {
    host: Arc<dyn CodeHost>,
    repository: Repository,
    name: String,
    number: Num,
    until: Until,
    last_seen: Option<&'a str>,
}

impl Pull<'_> {
    async fn observed(&self) -> Result<Observation, Unseen> {
        let (host, repository) = (&self.host, &self.repository);
        let pull = host.change(repository, self.number, true).await?;
        let (name, state) = (&self.name, pull.state.as_str());
        if pull.state == ChangeState::Closed && self.until != Until::Changed {
            return Ok(Observation {
                seen: Some(state.to_owned()),
                blocked: Some(format!(
                    "{name} was closed without merging. Decide whether to reopen it or change the goal."
                )),
                ..Observation::default()
            });
        }
        let head = pull.head_sha.as_deref();
        let until = match self.until {
            Until::Merged => {
                return Ok(Observation {
                    met: pull.state == ChangeState::Merged,
                    seen: Some(state.to_owned()),
                    summary: Some(format!("{name}: {state}.")),
                    ..Observation::default()
                });
            }
            Until::Changed => {
                let checks = match head {
                    Some(head) => host.checks(repository, head, true).await?,
                    None => Vec::new(),
                };
                let activity = host.activity(repository, self.number, None).await?;
                // Never the order a host gives them in, nor a clock that says nothing of a change there: what is new of its
                // comments, its reviews and its queue is.
                let seen = json!([
                    state,
                    pull.head_sha,
                    pull.updated_at,
                    pull.queued,
                    pull.left_queue.flatten(),
                    pull.queue_sha.flatten(),
                    states(&checks),
                    ordered(activity.comments.iter().map(|one| json!([one.id, one.at]))),
                    ordered(activity.reviews.iter().map(|one| json!([one.id, one.at]))),
                ])
                .to_string();
                return Ok(Observation {
                    met: self.last_seen.is_some_and(|last| last != seen),
                    seen: Some(seen),
                    summary: Some(format!(
                        "{name} changed; read its current state before acting."
                    )),
                    ..Observation::default()
                });
            }
            Until::ChecksComplete => ChecksUntil::ChecksComplete,
            Until::ChecksPassed => ChecksUntil::ChecksPassed,
        };
        let Some(head) = head else {
            return Ok(Observation {
                summary: Some(format!("{name}: its head is not known yet.")),
                ..Observation::default()
            });
        };
        let checks = host.checks(repository, head, true).await?;
        Ok(observed(&checks, until, (name, head)))
    }
}

impl Inner {
    /// What a condition is now.
    pub(super) async fn observes(&self, condition: &Condition) -> Result<Observation, Unseen> {
        let clock = self.background.clock();
        tokio::select! {
            seen = self.looks_outside(condition) => seen,
            () = clock.sleep(LONGEST) => Err(Unseen::TooLong),
        }
    }

    async fn looks_outside(&self, condition: &Condition) -> Result<Observation, Unseen> {
        match &condition.target {
            Target::Time { at } => Ok(Observation {
                met: date_parse(at.as_str()).is_some_and(|at| self.now_millis() >= at),
                seen: Some(at.to_string()),
                summary: Some(format!("Time reached: {at}.")),
                ..Observation::default()
            }),
            Target::Checks {
                repository,
                reference,
                until,
                connection_id,
                path,
            } => {
                let (host, on) = self.hosted(connection_id, path).await?;
                let checks = host.checks(&on, reference, true).await?;
                let of = format!("{repository} at {reference}");
                Ok(observed(&checks, *until, (&of, reference)))
            }
            Target::PullRequest {
                repository,
                number,
                until,
                connection_id,
                path,
            } => {
                let name = format!("{repository}#{number}");
                // Once seen to change, it has.
                if *until == Until::Changed && condition.met == Some(true) {
                    return Ok(Observation {
                        met: true,
                        seen: condition.seen.clone(),
                        summary: Some(format!("{name} changed during this wait.")),
                        ..Observation::default()
                    });
                }
                let (host, on) = self.hosted(connection_id, path).await?;
                let pull = Pull {
                    host,
                    repository: on,
                    name,
                    number: Num(*number as f64),
                    until: *until,
                    last_seen: condition.seen.as_deref(),
                };
                pull.observed().await
            }
        }
    }

    /// A repository on the host its connection reaches.
    async fn hosted(
        &self,
        connection_id: &str,
        path: &[String],
    ) -> Result<(Arc<dyn CodeHost>, Repository), Unseen> {
        let (_, adapters) = self.connections.adapters(connection_id).await?;
        let Some(host) = adapters.host else {
            return Err(Unseen::Refused(
                "The connection no longer reaches this code host.",
            ));
        };
        let repository = host.repository(path).await?;
        Ok((host, repository))
    }
}
