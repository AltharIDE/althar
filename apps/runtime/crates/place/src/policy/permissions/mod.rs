//! Permission requests, answered from the project's rules (packages/runtime/src/policy/permissions/permissions.ts;
//! ADR-007). Every request is recorded, and so is every decision, with the option sent to the agent, and, where the
//! project's allow rules answered, the rules and the revision they belong to. Where the project has the coordinator decide,
//! what no rule answers, the allow rules included, is judged by it in a fresh session (ADR-019, [`judge`]). What the rules
//! keep for the person, or the coordinator leaves to them, becomes an attention request, and the agent waits until the
//! person answers or the turn is cancelled. An answer can keep a rule (ADR-018): Allow always and Deny always save one to
//! the project, and every request still waiting is decided again by the rules as they now are.
//!
//! Where a session's sandbox holds its shell commands (ADR-071), a command it holds runs without the rules reading it,
//! short of what the project itself never allows or asks about; what crosses meets the rules. Every ask and refusal is
//! recorded with the kind it is counted as, which the project's rules show the person ([`super::tally`]).
//!
//! A request that can't be judged, recorded or read is refused: nothing here falls back to letting one through.

mod answering;
mod asked;
mod asking;
mod deciding;
pub mod judge;
mod judging;
pub(super) mod kept;
mod now;
mod reach;
pub(super) mod sessions;
mod waiting;

use std::sync::Arc;

use althar_agents::connection::{Decided, PermissionDecision, PermissionRequest};
use althar_agents::registry::PermissionMeanings;
use althar_git::Git;
use althar_git::push_guard::Guards;
use althar_kit::background::{Background, Scope};
use althar_record::{Envelope, Ledger};
use althar_rt_store::decided_from::Sender;
use althar_rt_store::follow_ups::FollowUps;
use althar_rt_store::{Cpu, Instance, Live, Reads};
use althar_rules::always::AlwaysScope;
use althar_rules::context::RuleContext;
use althar_rules::decide::Hold;
use althar_rules::reader::ReaderOptions;
use althar_rules::system::Machine;
use tokio::runtime::Handle;

use super::revisions::Policies;
pub use asked::{action_digest, refused_words, request_read};
use judge::Judges;
pub use reach::{Reach, up_front};
pub use sessions::{Release, move_session, release_session};
use waiting::State;

/// What the lead is told of a call it was made to go on without: the person is away, and it is kept
/// (docs/decisions/097).
pub const SET_ASIDE: &str = "The person is away, so this isn’t answered yet. Go on with what doesn’t need it; Althar tells you when they answer, and the call is theirs to allow until then.";

/// Where a lead's shell is now, as its agent's own record says, read again for each command; none where it can't tell.
pub type Shell = Arc<dyn Fn() -> Option<String> + Send + Sync>;

/// What a request is decided by.
#[derive(Clone, Debug)]
pub enum Role {
    /// A task's lead works under the project's rules.
    Task(Box<RuleContext>),
    /// A role that only reads, under the reader's rules, which never ask.
    Reader(ReaderOptions),
}

/// Where a request comes from, and what the rules need to decide it.
#[derive(Clone)]
pub struct RequestContext {
    pub project_id: String,
    pub thread_id: String,
    /// The task the session works on; none for the coordinator.
    pub task_id: Option<String>,
    /// The provider session's row id.
    pub session_id: String,
    pub meanings: PermissionMeanings,
    pub rules: Role,
    /// How the session's sandbox holds its shell commands, where it has one Althar relies on (ADR-071).
    pub sandbox: Option<Hold>,
    pub shell: Option<Shell>,
}

/// The person's answer to a request that waits on them.
#[derive(Clone, Debug)]
pub struct Answer {
    pub envelope: Envelope,
    /// The client it came over, which its decision keeps.
    pub sender: Option<Sender>,
    pub attention_id: String,
    pub decision: Decided,
    pub reason: Option<String>,
    /// The rule it keeps, by the scope they chose of those offered.
    pub always: Option<AlwaysScope>,
}

/// What it stands on.
pub struct Parts {
    pub ledger: Ledger,
    pub reads: Reads,
    pub instance: Instance,
    pub live: Live,
    pub follow_ups: FollowUps,
    pub judges: Arc<dyn Judges>,
    pub git: Git,
    /// Althar's hooks folder, whose passes let through what the person allowed.
    pub guards: Arc<Guards>,
    pub machine: Machine,
    pub cpu: Cpu,
    pub background: Background,
    pub scope: Scope,
}

struct Shared {
    parts: Parts,
    policies: Policies,
    /// The runtime's threads, which a request let go of is withdrawn on.
    handle: Handle,
    state: State,
}

/// Every session's requests, and what of them waits on the person. Cloning it shares it.
#[derive(Clone)]
pub struct Permissions {
    shared: Arc<Shared>,
}

impl Permissions {
    /// With nothing waiting yet. It must be made within a tokio runtime.
    pub fn new(parts: Parts) -> Self {
        let policies = Policies::new(
            parts.ledger.clone(),
            parts.reads.clone(),
            parts.instance.clone(),
        );
        Self {
            shared: Arc::new(Shared {
                parts,
                policies,
                handle: Handle::current(),
                state: State::default(),
            }),
        }
    }

    /// How an agent's connection decides, for a session's requests (`Decides`). One withdrawn with its session is refused.
    pub fn decides(&self, context: RequestContext) -> althar_agents::connection::Decides {
        let permissions = self.clone();
        Arc::new(move |request: PermissionRequest| {
            let (permissions, context) = (permissions.clone(), context.clone());
            Box::pin(async move {
                let decided = permissions.decide(context, request).await;
                decided.unwrap_or_else(could_not_decide)
            })
        })
    }
}

/// What a request is answered where Althar can't say otherwise.
fn could_not_decide() -> PermissionDecision {
    PermissionDecision {
        decision: Decided::Reject,
        reason: Some("Althar could not decide.".to_owned()),
        decided_by: None,
    }
}
