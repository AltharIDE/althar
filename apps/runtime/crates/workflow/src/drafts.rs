//! What an agent drafted that goes outside only on the person's word: a review of someone else's pull request, an issue, and
//! changes to issues (packages/runtime/src/workflow/reviews/reviews.ts, coordinator/issueDrafts.ts and workflow/tasks/
//! issueChanges.ts). Each waits as a card: the person changes it, sends it or discards it, and only what waits on them can be;
//! two presses never send it twice, as it is marked before anything is asked of its host or its tracker.
//!
//! What an agent wrote is cleaned as it goes out, without its credit or what looks like a credential; what the person typed
//! themselves goes as they typed it ([`typed`]).
//!
//! A lead hears what became of its own draft in its next turn, which starts one, and once, however often it is told.
//!
//! What a launch left being sent is settled as the next starts ([`settle_left`]).

mod changes;
mod filing;
mod issue;
mod left;
pub mod pace;
mod proposing;
mod review;
mod reviewing;
mod typed;

use std::sync::Arc;

use althar_connectors::errors::Reason;
use althar_domain::AggregateType;
use althar_git::Git;
use althar_kit::background::KeyedLock;
use althar_kit::clock::SharedClock;
use althar_record::json::{Json, sha256_hex};
use althar_record::{Fact, Ledger, Writing};
use althar_rt_place::agents::Agents;
use althar_rt_place::code_hosts::credit::for_host;
use althar_rt_place::connections::Connections;
use althar_rt_place::going::Going;
use althar_rt_store::items::{Content, update_item};
use althar_rt_store::reads::rows;
use althar_rt_store::{ActError, Instance, Lane, ReadError, Reads};

pub use self::left::settle_left;
use self::pace::IssuePace;
pub use self::review::{CommentEdit, ReviewEdit};
use crate::changes::lead::{Lead, Told};
use crate::failed::Failed;
use crate::outward::Outside;

pub use self::issue::IssueEdit;

/// What drafts go outside with.
pub struct Parts {
    pub ledger: Ledger,
    pub instance: Instance,
    pub connections: Connections,
    pub git: Git,
    pub clock: SharedClock,
    /// The agents Althar runs, whose credit nothing sent has.
    pub agents: Agents,
    pub going: Arc<dyn Going>,
    pub lead: Arc<dyn Lead>,
    /// This launch, for what is done outside Althar.
    pub launch_id: String,
}

/// What waits on the person before it goes outside. Cloning it shares it.
#[derive(Clone)]
pub struct Drafts(Arc<Inner>);

struct Inner {
    ledger: Ledger,
    reads: Reads,
    instance: Instance,
    connections: Connections,
    git: Git,
    clock: SharedClock,
    agents: Agents,
    going: Arc<dyn Going>,
    lead: Arc<dyn Lead>,
    outside: Outside,
    /// One review drafted at a time on a task: two calls at once make one draft, never two that both post.
    drafting: KeyedLock,
    /// One filing at a time on a tracker's account.
    pace: IssuePace,
}

/// What a lead is told of: the fact's own id of a draft of its, and which revision of it says so.
struct Of<'a> {
    /// What the message is of, as its command says it: `issueDraft`, `issueChanges`.
    about: &'static str,
    id: &'a str,
    revision: i64,
    thread_id: &'a str,
}

impl Drafts {
    pub fn new(parts: Parts) -> Self {
        let outside = Outside {
            ledger: parts.ledger.clone(),
            launch_id: parts.launch_id,
            system_id: parts.instance.system_id.clone(),
        };
        Self(Arc::new(Inner {
            reads: Reads::new(parts.ledger.store().clone()),
            pace: IssuePace::new(parts.clock.clone(), pace::PACE),
            ledger: parts.ledger,
            instance: parts.instance,
            connections: parts.connections,
            git: parts.git,
            drafting: KeyedLock::new(),
            clock: parts.clock,
            agents: parts.agents,
            going: parts.going,
            lead: parts.lead,
            outside,
        }))
    }
}

impl Inner {
    /// What an agent wrote, as it goes outside: without its credit or what looks like a credential.
    fn cleaned(&self, text: &str) -> String {
        for_host(text, &self.agent_names())
    }

    fn agent_names(&self) -> Vec<String> {
        let agents = self.agents.all().into_iter();
        agents.map(|agent| agent.entry().name.clone()).collect()
    }

    /// Tells a task's lead what became of a draft of its, quietly: in its thread, as input Althar writes, by a command made of
    /// what it tells, so told again it is that message still. Nothing for the coordinator's, which it hears as news, nor for a
    /// task that is over. A lead that isn't running is told all the same: it reads it as it is resumed. What it was told of
    /// stands, whether or not it could be.
    async fn tell_lead(&self, of: Of<'_>, words: String) {
        let told = async {
            let thread = of.thread_id.to_owned();
            let leads = move |connection: &_| {
                let sql = "SELECT t.id FROM threads t JOIN tasks k ON k.id = t.task_id
                    WHERE t.id = ?1 AND t.kind = 'task' AND k.state = 'open'";
                let found = rows(connection, sql, [&thread], |row| row.get::<_, String>(0))?;
                Ok::<_, ReadError>(!found.is_empty())
            };
            if !self.reads.run(Lane::Interactive, leads).await? {
                return Ok(());
            }
            let key = format!("told {}\0{}\0{}\0{words}", of.about, of.id, of.revision);
            let told = Told {
                command_id: format!("cmd_{}", &sha256_hex(&key)[..32]),
                actor_id: None,
                thread_id: of.thread_id.to_owned(),
                about: (of.about, of.id.to_owned()),
                body: words,
                note: false,
            };
            self.lead.tell(told).await.map(drop)
        };
        if let Err(error) = told.await {
            let error: Failed = error;
            tracing::warn!(%error, what = of.about, "Could not tell a lead what became of its draft");
        }
    }
}

/// Whether a failure leaves what was sent perhaps there: its host or tracker didn't answer in time or at all, or answered with
/// what Althar couldn't read, after it may have taken it. A refusal it answered with takes nothing; nor does a connection that
/// is gone. Anything else is taken to be uncertain, never confidently unsent.
fn is_uncertain(error: &Failed) -> bool {
    match error {
        Failed::Host(failed) => {
            matches!(failed.reason, Reason::Unreachable | Reason::InvalidResponse)
        }
        Failed::Act(ActError::Read(ReadError::NotFound { .. })) => false,
        _ => true,
    }
}

/// Records what became of a draft: `kind` names it, `id` and `revision` which draft.
fn record(
    writing: &Writing<'_>,
    (project_id, actor_id): (&str, &str),
    (aggregate_type, id, revision): (AggregateType, &str, i64),
    kind: &'static str,
    payload: Json,
) -> Result<(), ActError> {
    writing.record(&Fact {
        project_id: Some(project_id),
        aggregate_type,
        aggregate_id: id,
        revision,
        kind,
        payload,
        actor_id,
        command_id: None,
    })?;
    Ok(())
}

/// Shows a draft as it now stands on its card, in the thread it was drafted in.
fn show(
    writing: &Writing<'_>,
    (project_id, thread_id): (&str, &str),
    card: &Content,
) -> Result<(), ActError> {
    let id = card.subject().unwrap_or_default();
    let items: Vec<String> = writing.read(|connection| {
        let sql =
            "SELECT id FROM thread_items WHERE thread_id = ?1 AND kind = ?2 AND subject_id = ?3";
        let of = [thread_id, card.kind().as_str(), id];
        rows(connection, sql, of, |row| row.get(0)).map_err(ActError::from)
    })?;
    for item in items {
        update_item(writing, project_id, &item, card)?;
    }
    Ok(())
}
