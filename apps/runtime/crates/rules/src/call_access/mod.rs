//! What every call of the workspace's API needs from a member of an organization: the permission it checks and how its
//! project is found (packages/runtime/src/policy/permissions/callAccess.ts). Today's connections (the window, a paired
//! device, a socket) act for the profile's one person and don't consult it; it is what a member's connection is checked
//! against once members connect (ADR-113's member role).
//!
//! A call this doesn't know is refused, so a new one can't be let through without deciding what it needs. Finding the
//! project of what a call names (`Located::Row`) is for the layer that reads the store.

mod table;

use althar_access::{
    Actor, Decision, Index, Permission, Refusal, Request, authorize, visible_projects,
};
use serde::{Serialize, Serializer};
use serde_json::Value;

/// Where a call's project comes from: its payload names the project, or something that belongs to one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Locator {
    /// A project.
    Project,
    /// A task.
    Task,
    /// A thread.
    Thread,
    /// A plan of a task.
    Plan,
    /// An item of a thread.
    Item,
    /// A request for the person's attention.
    Attention,
    /// A draft of an issue.
    IssueDraft,
    /// A draft of a review.
    ReviewDraft,
    /// Changes to an issue.
    IssueChanges,
    /// An automation.
    Automation,
    /// A canvas.
    Canvas,
    /// A terminal: held in memory by the workspace, as the next three are, not in its store. A member is refused these
    /// until the workspace can say whose they are.
    Terminal,
    /// A launch.
    Launch,
    /// A preview's socket.
    PreviewSocket,
    /// A snapshot of a worker's.
    WorkerSnapshot,
    /// A picture by its digest, from the artifact store, which a member is refused until a digest is traced to its project.
    Picture,
}

/// What a call names, before its project is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Located<'a> {
    /// The project itself.
    Project(&'a str),
    /// A row of a table, which carries its project (`project_id`).
    Row {
        /// The table, one of a few fixed names, never the payload's.
        table: &'static str,
        /// The row's id.
        id: &'a str,
    },
    /// Nothing the store can say the project of.
    Nowhere,
}

impl Locator {
    /// The payload's field that names it.
    pub fn field(self) -> &'static str {
        match self {
            Locator::Project => "projectId",
            Locator::Task => "taskId",
            Locator::Thread => "threadId",
            Locator::Plan => "planId",
            Locator::Item => "itemId",
            Locator::Attention => "attentionId",
            Locator::IssueDraft | Locator::ReviewDraft => "draftId",
            Locator::IssueChanges => "changesId",
            Locator::Automation => "automationId",
            Locator::Canvas => "canvasId",
            Locator::Terminal | Locator::Launch | Locator::WorkerSnapshot => "id",
            Locator::PreviewSocket => "socket",
            Locator::Picture => "digest",
        }
    }

    /// The table its id is a row of, where the store keeps it.
    pub fn table(self) -> Option<&'static str> {
        Some(match self {
            Locator::Task => "tasks",
            Locator::Thread => "threads",
            Locator::Plan => "task_plans",
            Locator::Item => "thread_items",
            Locator::Attention => "attention_requests",
            Locator::IssueDraft => "issue_drafts",
            Locator::ReviewDraft => "review_drafts",
            Locator::IssueChanges => "issue_changes",
            Locator::Automation => "automations",
            Locator::Canvas => "canvases",
            Locator::Project
            | Locator::Terminal
            | Locator::Launch
            | Locator::PreviewSocket
            | Locator::WorkerSnapshot
            | Locator::Picture => return None,
        })
    }

    /// What a payload names by it.
    pub fn located(self, payload: &Value) -> Located<'_> {
        match (payload.get(self.field()).and_then(Value::as_str), self) {
            (Some(id), Locator::Project) => Located::Project(id),
            (Some(id), _) => self
                .table()
                .map_or(Located::Nowhere, |table| Located::Row { table, id }),
            (None, _) => Located::Nowhere,
        }
    }
}

/// What a call needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallAccess {
    /// Anyone connected: the connection's own state, or the workspace's harmless descriptions.
    Open,
    /// Allowed, but what it answers spans projects and must be cut to the ones the member can see.
    Visible,
    /// The workspace itself, or the organization: its folders, workers, devices, agents, integrations.
    Organization(Permission),
    /// On one project, found through the payload.
    Project(Permission, Locator),
    /// The person's own setup (their agent accounts, presets, defaults, MCP servers), kept per profile today. Not shared.
    Personal,
}

impl CallAccess {
    /// What a call needs, by its name; none for one the API doesn't have.
    pub fn of(call: &str) -> Option<CallAccess> {
        table::access_of(call)
    }
}

/// Whether a member may make a call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallDecision {
    /// They may.
    Allowed,
    /// They may, with the answer cut to these projects.
    AllowedOnly(Vec<String>),
    /// They may not.
    Refused(Refusal),
}

impl From<Decision> for CallDecision {
    fn from(decision: Decision) -> Self {
        match decision {
            Decision::Allowed => CallDecision::Allowed,
            Decision::Refused(why) => CallDecision::Refused(why),
        }
    }
}

impl Serialize for CallDecision {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Written<'a> {
            allowed: bool,
            #[serde(skip_serializing_if = "Option::is_none")]
            only: Option<&'a [String]>,
            #[serde(skip_serializing_if = "Option::is_none")]
            reason: Option<Refusal>,
        }
        let (allowed, only, reason) = match self {
            CallDecision::Allowed => (true, None, None),
            CallDecision::AllowedOnly(projects) => (true, Some(projects.as_slice()), None),
            CallDecision::Refused(why) => (false, None, Some(*why)),
        };
        Written {
            allowed,
            only,
            reason,
        }
        .serialize(serializer)
    }
}

/// What a call acts on beyond its project, where its caller knows.
#[derive(Clone, Debug, Default)]
pub struct ActsOn {
    /// Who owns the task it acts on.
    pub task_owner: Option<String>,
    /// Every repository it changes.
    pub repositories: Option<Vec<String>>,
}

/// May this member make this call? `project` finds the project of what the payload names, and is asked only where the
/// call needs one. Personal calls are refused for now: a shared workspace keeps one profile's setup. So is a call this
/// doesn't know. `now` is in milliseconds since the epoch.
pub fn decide_call<E>(
    index: &Index,
    actor: &Actor,
    call: &str,
    acts_on: ActsOn,
    now: f64,
    project: impl FnOnce(Locator) -> Result<Option<String>, E>,
) -> Result<CallDecision, E> {
    let refused = |why| Ok(CallDecision::Refused(why));
    let ask = |permission, project, acts_on: ActsOn| {
        let request = Request {
            actor: actor.clone(),
            permission,
            project,
            team: None,
            task_owner: acts_on.task_owner,
            repositories: acts_on.repositories,
            now,
        };
        CallDecision::from(authorize(index, &request))
    };
    if now >= index.expires_at as f64 {
        return refused(Refusal::ListExpired);
    }
    match CallAccess::of(call) {
        None | Some(CallAccess::Personal) => refused(Refusal::NotPermitted),
        Some(CallAccess::Open) => Ok(CallDecision::Allowed),
        Some(CallAccess::Visible) => Ok(CallDecision::AllowedOnly(visible_projects(
            index, actor, now,
        ))),
        Some(CallAccess::Organization(permission)) => Ok(ask(permission, None, ActsOn::default())),
        Some(CallAccess::Project(permission, from)) => match project(from)? {
            None => refused(Refusal::NotFound),
            found => Ok(ask(permission, found, acts_on)),
        },
    }
}
