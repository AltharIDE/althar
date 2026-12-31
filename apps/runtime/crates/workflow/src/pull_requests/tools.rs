//! What a task's lead and the coordinator call of pull requests: a lead of its task's own, the coordinator of any of the
//! project's (`makeChangeLeadTools`, packages/runtime/src/workflow/changes/changeLeadTools.ts; workflow/reviews/reviews.ts;
//! workflow/pullRequests/coordinatorPullRequests.ts). What each tool is, its words and its input, is the catalog's
//! (`althar_tools::catalog`), and so is who may call it.

use std::sync::{Arc, OnceLock};

use althar_git::Git;
use althar_kit::clock::SharedClock;
use althar_kit::errors::ErrorCode;
use althar_kit::files::TaskRoot;
use althar_record::Ledger;
use althar_record::json::Json;
use althar_rt_place::code_hosts::pull_request_list::{Sought, find_pull_requests};
use althar_rt_place::code_hosts::read_checks::{ChecksAsked, LogAsked, named_pull};
use althar_rt_place::connections::Connections;
use althar_rt_store::{ActError, Instance, Reads};
use althar_tools::access::Access;
use althar_tools::catalog::Role;
use althar_tools::failure::{Failure, Fault};
use althar_tools::json::written;
use althar_tools::registry::{Answer, Call, Handlers};

use super::acting::Pull;
use super::places::Projects;
use super::writing::Replying;
use super::{queueing, releases};
use crate::changes::lead_acts::Meant;
use crate::changes::retitling::{Edit, Retitled};
use crate::changes::{Changes, refusal_of};
use crate::drafts::Drafts;
use crate::errands::Errands;
use crate::errands::taking::ToDo;
use crate::failed::Failed;
use crate::line::MergeLine;

/// What the tools for pull requests stand on.
pub struct Parts {
    pub changes: Changes,
    pub drafts: Drafts,
    pub ledger: Ledger,
    pub reads: Reads,
    pub instance: Instance,
    pub connections: Connections,
    pub git: Git,
    pub clock: SharedClock,
    pub line: MergeLine,
    pub errands: Arc<Errands>,
    /// Where the coordinators' copies are.
    pub worktree_root: TaskRoot,
    /// The runtime's words for what of a change didn't go.
    pub says: fn(Failed) -> Fault,
}

/// The tools for pull requests, once there is all they stand on: they are served before. Cloning it shares it.
#[derive(Clone, Default)]
pub struct PullRequestTools(Arc<OnceLock<Tools>>);

/// What one call works with. Cloning it shares it.
#[derive(Clone)]
pub(super) struct Tools {
    pub changes: Changes,
    drafts: Drafts,
    pub projects: Projects,
    clock: SharedClock,
    pub line: MergeLine,
    pub errands: Arc<Errands>,
    pub worktree_root: TaskRoot,
    says: fn(Failed) -> Fault,
}

/// A call as its tool takes it: who calls, and what it was given, as the record keeps it.
pub(super) struct Asked {
    pub access: Access,
    pub given: Json,
}

impl Asked {
    pub fn text(&self, name: &str) -> Option<&str> {
        self.given.text_of(name)
    }

    /// The task its lead calls from.
    pub fn task(&self) -> Result<&str, Failed> {
        let task = self.access.task_id.as_deref();
        task.ok_or(Failed::Refused("This tool is for a task’s lead.".into()))
    }

    pub fn project(&self) -> &str {
        &self.access.project_id
    }
}

impl Asked {
    /// The pull request a coordinator names, and the person's message for their word.
    fn pull<'a>(&'a self, named: &'a str) -> Pull<'a> {
        Pull {
            named,
            message: self.text("message"),
        }
    }

    fn retitled(&self) -> Retitled<'_> {
        Retitled {
            title: self.text("title"),
            body: self.text("description"),
        }
    }
}

impl Tools {
    async fn replies(&self, asked: &Asked) -> Result<String, Failed> {
        let named = named_pull(&asked.given);
        let by = self.changes.signer(&asked.access.session_id).await?;
        let replying = Replying {
            body: asked.text("body").unwrap_or_default(),
            thread_id: asked.text("thread_id"),
            by: by.as_deref(),
        };
        if asked.access.role != Role::Coordinator {
            let task = asked.task()?;
            let meant = self.changes.meant(task, named.as_deref(), "").await?;
            if let Meant::Its(url) = meant {
                let url = url.as_deref();
                return self.changes.reply_for_lead(task, url, replying).await;
            }
        }
        let named = named.unwrap_or_default();
        let agents = self.changes.agent_names();
        let to = asked.pull(&named);
        self.projects
            .reply(&asked.access, to, (replying, &agents))
            .await
    }

    async fn edits(&self, asked: &Asked) -> Result<String, Failed> {
        let (named, given) = (named_pull(&asked.given), asked.retitled());
        if asked.access.role != Role::Coordinator {
            const OTHERS: &str = ", or another of the project's by its link or number";
            let task = asked.task()?;
            let meant = self.changes.meant(task, named.as_deref(), OTHERS).await?;
            if let Meant::Its(url) = meant {
                let edit = Edit {
                    task_id: task,
                    url: url.as_deref(),
                    given,
                    by: &self.projects.instance.system_id,
                };
                return self.changes.edit(edit).await;
            }
        }
        let named = named.unwrap_or_default();
        let agents = self.changes.agent_names();
        let of = (&self.changes, &agents[..]);
        self.projects
            .edit(&asked.access, asked.pull(&named), given, of)
            .await
    }
}

impl PullRequestTools {
    /// The runtime has all of it.
    pub fn stand_on(&self, parts: Parts) {
        let tools = Tools {
            changes: parts.changes,
            drafts: parts.drafts,
            projects: Projects {
                ledger: parts.ledger,
                reads: parts.reads,
                instance: parts.instance,
                connections: parts.connections,
                git: parts.git,
            },
            clock: parts.clock,
            line: parts.line,
            errands: parts.errands,
            worktree_root: parts.worktree_root,
            says: parts.says,
        };
        // The runtime makes one; a second would change nothing.
        let _ = self.0.set(tools);
    }

    /// What a call does over them, in words.
    pub(super) async fn done<F, Fut>(self, call: Call, does: F) -> Result<Answer, Failure>
    where
        F: FnOnce(Tools, Asked) -> Fut,
        Fut: Future<Output = Result<String, Failed>>,
    {
        self.asks(call, does).await.map(Answer::Text)
    }

    /// What a call comes to over them.
    pub(super) async fn asks<T, F, Fut>(self, call: Call, does: F) -> Result<T, Failure>
    where
        F: FnOnce(Tools, Asked) -> Fut,
        Fut: Future<Output = Result<T, Failed>>,
    {
        let Some(tools) = self.0.get().cloned() else {
            let starting = "Althar is still starting. Call it again.";
            return Err(Failure::Refused(starting.to_owned()));
        };
        // What an agent sent is JSON, so it reads as what the record keeps.
        let given = (call.input.as_ref()).and_then(|input| Json::parse(&written(input)).ok());
        let asked = Asked {
            access: call.access,
            given: given.unwrap_or(Json::Null),
        };
        let says = tools.says;
        let done = Box::pin(does(tools, asked)).await;
        done.map_err(|error| told(says, error))
    }
}

/// Why a call failed: what is the host's or the person's to put right is told as it is, a refusal; anything else as what broke.
fn told(says: fn(Failed) -> Fault, error: Failed) -> Failure {
    let error = match error {
        Failed::Refused(words) => return Failure::Refused(words.into_owned()),
        // As the merge line and the errands refuse, in words only this workspace has.
        Failed::Act(ActError::Said { words, .. }) => return Failure::Refused(words),
        error => error,
    };
    if let Some(words) = refusal_of(&error) {
        return Failure::Refused(words);
    }
    let refused = matches!(&error, Failed::Act(ActError::Refused(code))
        if matches!(**code, ErrorCode::ReviewRefused { .. }));
    let fault = says(error);
    match fault.words.clone().filter(|_| refused) {
        Some(words) => Failure::Refused(words),
        None => Failure::Failed(fault),
    }
}

/// The tools done here, with what each answers.
pub fn handlers(tools: &PullRequestTools) -> Handlers<ToDo> {
    leads(tools)
        .and(leads_acts(tools))
        .and(coordinators(tools))
        .and(coordinators_acts(tools))
        .and(releases::tools::handlers(tools))
        .and(releases::tools::asked_for(tools))
        .and(queueing::handlers(tools))
}

/// A lead's, of its task's own.
fn leads<A>(tools: &PullRequestTools) -> Handlers<A> {
    let [reads, checks, log, base, links, drafts] = std::array::from_fn(|_| tools.clone());
    Handlers::default()
        .with("read_pull_request (lead)", move |call| {
            reads
                .clone()
                .done(call, |tools: Tools, asked: Asked| async move {
                    tools.changes.read_for_lead(asked.task()?).await
                })
        })
        .with("read_checks (lead)", move |call| {
            checks
                .clone()
                .done(call, |tools: Tools, asked: Asked| async move {
                    let wanted = ChecksAsked::of(&asked.given);
                    tools.changes.checks_for_lead(asked.task()?, &wanted).await
                })
        })
        .with("read_check_log (lead)", move |call| {
            log.clone()
                .done(call, |tools: Tools, asked: Asked| async move {
                    let wanted = LogAsked::of(&asked.given);
                    tools
                        .changes
                        .check_log_for_lead(asked.task()?, &wanted)
                        .await
                })
        })
        .with("read_default_branch_checks (lead)", move |call| {
            base.clone()
                .done(call, |tools: Tools, asked: Asked| async move {
                    let named = named_pull(&asked.given);
                    let task = asked.task()?;
                    tools
                        .changes
                        .base_checks_for_lead(task, named.as_deref())
                        .await
                })
        })
        .with("link_pull_request", move |call| {
            links
                .clone()
                .done(call, |tools: Tools, asked: Asked| async move {
                    tools.drafts.link_pull_requests(&asked.access).await
                })
        })
        .with("draft_review", move |call| {
            drafts
                .clone()
                .done(call, |tools: Tools, asked: Asked| async move {
                    let given = serde_json::from_str(&asked.given.text());
                    let given = given.map_err(|error| {
                        Failed::Refused(format!("Althar couldn’t read that: {error}").into())
                    })?;
                    tools.drafts.draft_review(&asked.access, given).await
                })
        })
}

/// The coordinator's, of any of the project's.
fn coordinators<A>(tools: &PullRequestTools) -> Handlers<A> {
    let [finds, reads, checks, log, base] = std::array::from_fn(|_| tools.clone());
    Handlers::default()
        .with("find_pull_requests", move |call| {
            finds
                .clone()
                .done(call, |tools: Tools, asked: Asked| async move {
                    let Projects {
                        ledger: _,
                        reads,
                        instance,
                        connections,
                        git,
                    } = &tools.projects;
                    let sought = Sought::of(&asked.given);
                    let of = (asked.project(), sought, tools.clock.now_millis());
                    let found =
                        find_pull_requests(reads, connections, git, &instance.device_id, of);
                    Ok(found.await?)
                })
        })
        .with("read_pull_request (coordinator)", move |call| {
            reads
                .clone()
                .done(call, |tools: Tools, asked: Asked| async move {
                    let named = named_pull(&asked.given).unwrap_or_default();
                    tools.projects.read_one(asked.project(), &named).await
                })
        })
        .with("read_checks (coordinator)", move |call| {
            checks
                .clone()
                .done(call, |tools: Tools, asked: Asked| async move {
                    let wanted = ChecksAsked::of(&asked.given);
                    tools.projects.read_checks(asked.project(), &wanted).await
                })
        })
        .with("read_check_log (coordinator)", move |call| {
            log.clone()
                .done(call, |tools: Tools, asked: Asked| async move {
                    let wanted = LogAsked::of(&asked.given);
                    tools
                        .projects
                        .read_check_log(asked.project(), &wanted)
                        .await
                })
        })
        .with("read_default_branch_checks (coordinator)", move |call| {
            base.clone()
                .done(call, |tools: Tools, asked: Asked| async move {
                    let of = (asked.text("repository"), asked.text("branch"));
                    tools.projects.read_base_checks(asked.project(), of).await
                })
        })
}

/// What a lead does, to its task's own, and, for a reply or an edit, to any of the project's.
fn leads_acts<A>(tools: &PullRequestTools) -> Handlers<A> {
    let [reruns, hands, replies, edits, pushes] = std::array::from_fn(|_| tools.clone());
    Handlers::default()
        .with("push_to_pull_request", move |call| {
            pushes
                .clone()
                .done(call, |tools: Tools, asked: Asked| async move {
                    let named = named_pull(&asked.given);
                    let task = asked.task()?;
                    tools.changes.push_for_lead(task, named.as_deref()).await
                })
        })
        .with("rerun_check (lead)", move |call| {
            reruns
                .clone()
                .done(call, |tools: Tools, asked: Asked| async move {
                    let (task, named) = (asked.task()?, named_pull(&asked.given));
                    let check = asked.text("check");
                    tools
                        .changes
                        .rerun_for_lead(task, named.as_deref(), check)
                        .await
                })
        })
        .with("hand_checks_to_person", move |call| {
            hands
                .clone()
                .done(call, |tools: Tools, asked: Asked| async move {
                    let (task, named) = (asked.task()?, named_pull(&asked.given));
                    let said = (asked.text("why").unwrap_or_default(), asked.text("fix"));
                    tools
                        .changes
                        .hand_checks(task, named.as_deref(), said)
                        .await
                })
        })
        .with("reply_on_pull_request (lead)", move |call| {
            replies
                .clone()
                .done(call, |tools: Tools, asked: Asked| async move {
                    tools.replies(&asked).await
                })
        })
        .with("edit_pull_request (lead)", move |call| {
            edits
                .clone()
                .done(call, |tools: Tools, asked: Asked| async move {
                    tools.edits(&asked).await
                })
        })
}

/// What the coordinator does, to any of the project's.
fn coordinators_acts<A>(tools: &PullRequestTools) -> Handlers<A> {
    let [reruns, readies, closes, reopens, updates, replies, edits] =
        std::array::from_fn(|_| tools.clone());
    Handlers::default()
        .with("rerun_check (coordinator)", move |call| {
            reruns
                .clone()
                .done(call, |tools: Tools, asked: Asked| async move {
                    let named = named_pull(&asked.given);
                    let of = (asked.text("repository"), asked.text("check"));
                    tools
                        .projects
                        .rerun(asked.project(), named.as_deref(), of)
                        .await
                })
        })
        .with("mark_ready", move |call| {
            readies
                .clone()
                .done(call, |tools: Tools, asked: Asked| async move {
                    let named = named_pull(&asked.given).unwrap_or_default();
                    tools
                        .projects
                        .mark_ready(&asked.access, asked.pull(&named))
                        .await
                })
        })
        .with("close_pull_request", move |call| {
            closes
                .clone()
                .done(call, |tools: Tools, asked: Asked| async move {
                    let named = named_pull(&asked.given).unwrap_or_default();
                    tools
                        .projects
                        .close(&asked.access, asked.pull(&named))
                        .await
                })
        })
        .with("reopen_pull_request", move |call| {
            reopens
                .clone()
                .done(call, |tools: Tools, asked: Asked| async move {
                    let named = named_pull(&asked.given).unwrap_or_default();
                    tools
                        .projects
                        .reopen(&asked.access, asked.pull(&named))
                        .await
                })
        })
        .with("update_branch", move |call| {
            updates
                .clone()
                .done(call, |tools: Tools, asked: Asked| async move {
                    let named = named_pull(&asked.given).unwrap_or_default();
                    tools.projects.update_branch(asked.project(), &named).await
                })
        })
        .with("reply_on_pull_request (coordinator)", move |call| {
            replies
                .clone()
                .done(call, |tools: Tools, asked: Asked| async move {
                    tools.replies(&asked).await
                })
        })
        .with("edit_pull_request (coordinator)", move |call| {
            edits
                .clone()
                .done(call, |tools: Tools, asked: Asked| async move {
                    tools.edits(&asked).await
                })
        })
}
