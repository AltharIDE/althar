//! What a session is given as its agent starts (`connectOnce`, packages/runtime/src/sessions/sessionConnections.ts): its
//! environment, what its settings hold it to, the rules its requests are decided by, and its skills. Worked out before
//! anything of the agent runs, so what it may do is settled first.

use std::sync::Arc;

use althar_agents::native::NativeProcesses;
use althar_agents::paths::dirname;
use althar_agents::registry::{Contained, Reads, Role as HeldTo, SessionOptions, UpFront};
use althar_agents::system::{System, Variables};
use althar_kit::machine::work::{COMPOSE, WORK, WORKER, Work, compose_of};
use althar_rt_place::agents::reaching::SIGNED_OUT_GIT_CONFIG;
use althar_rt_place::agents::tools::HeldSkills;
use althar_rt_place::policy::git_says::GitSays;
use althar_rt_place::policy::permissions::{Reach, RequestContext, Role};
use althar_rt_place::reviewing::Trust;
use althar_rules::context::RuleContext;
use althar_rules::decide::Hold;
use althar_rules::push_guard::{Guard, Guarding, guard_env, holds_on};
use althar_rules::reader::ReaderOptions;
use tokio::runtime::Handle;

use super::Core;
use super::connecting::Connecting;
use super::ports::{ForSession, GivenSkills};
use crate::state::thread::{TaskThread, ThreadContext, own_places_of};

/// How a session is held, as its thread and the person's trust say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Holding {
    /// It only reads: the coordinator, a reviewer, a review's lead.
    pub reads: bool,
    /// Its repositories' settings, hooks and plugins are the pull request's to write. Trusted fully, by the person's word or
    /// as the team's, it runs as the team's code does: no longer untrusted or offline.
    pub untrusted: bool,
    /// It has no network: a pull request from outside the project.
    pub offline: bool,
}

impl Holding {
    pub fn of(thread: &ThreadContext) -> Self {
        let review = match thread {
            ThreadContext::Task(task) if task.trust != Some(Trust::Full) => task.review.as_ref(),
            _ => None,
        };
        Self {
            reads: thread.only_reads(),
            untrusted: review.is_some(),
            offline: review.is_some_and(|review| review.outside),
        }
    }

    pub fn role(self) -> HeldTo {
        if self.reads {
            HeldTo::Reader
        } else {
            HeldTo::Lead
        }
    }
}

/// A session's skills, or why it has none that it should.
#[derive(Clone, Debug, Default)]
pub(super) struct SkillsGiven {
    pub skills: Option<GivenSkills>,
    pub failed: Option<String>,
    /// The person's own, turned off for its role or its project (ADR-097).
    pub held: HeldSkills,
}

/// What its agent is started with.
pub(super) struct Fitted {
    pub holding: Holding,
    /// Beside its account's home and the agent's own.
    pub env: Variables,
    /// What it is launched by, before what its sandbox lets through is known.
    pub launch: SessionOptions,
    pub request: RequestContext,
}

/// The variables that sign the person in to a code host: a token, or a way to one.
const SIGN_INS: [&str; 11] = [
    "GH_TOKEN",
    "GH_ENTERPRISE_TOKEN",
    "GITHUB_TOKEN",
    "GITHUB_ENTERPRISE_TOKEN",
    "GLAB_TOKEN",
    "GITLAB_TOKEN",
    "GITLAB_ACCESS_TOKEN",
    "SSH_AUTH_SOCK",
    "SSH_ASKPASS",
    "GIT_ASKPASS",
    "GIT_SSH",
];

/// How git reaches a host over SSH for an agent signed out: by none of the person's keys, agents or settings, in place of a
/// command of theirs that may name a key.
const SSH_SIGNED_OUT: &str =
    "ssh -F none -o BatchMode=yes -o IdentityAgent=none -o IdentityFile=none";

/// What the environment of an agent that reads what a stranger wrote adds to `reaching`'s, which takes the hosts' tools'
/// folders and git's helpers away: every agent is given these of Althar's own environment (`child_environment`), and one
/// that reviews a stranger's change is signed out of them all. Empty, each reads as not set to git, ssh and the hosts' tools.
fn without_tokens() -> Variables {
    let none = SIGN_INS.into_iter().map(|name| (name, ""));
    none.chain([("GIT_SSH_COMMAND", SSH_SIGNED_OUT)]).collect()
}

/// A repository's branches a push to which always asks: its default, and what its work goes into.
fn kept_branches(thread: &TaskThread) -> Vec<String> {
    let mut branches = Vec::new();
    for repository in &thread.repositories {
        branches.push(repository.default_branch.clone());
        // A fork's task bound for the repository it came from has that repository's default too, by whatever name its clone
        // has that remote: a worktree's base is always on a remote, where it could be fetched.
        let base = repository.base_ref.as_str();
        if let Some(theirs) = base.strip_prefix("upstream/") {
            branches.push(theirs.to_owned());
        } else if !repository.local && !base.starts_with("origin/") {
            branches.extend(base.split_once('/').map(|(_, branch)| branch.to_owned()));
        }
        branches.extend(repository.toward.clone());
    }
    branches
}

impl Core {
    /// Whether a lead's git runs Althar's guard on this computer.
    fn guard_holds(&self) -> bool {
        holds_on(self.machine.platform)
    }

    /// What a lead's environment adds so its git runs Althar's guard, which stops at git itself what can't be undone from
    /// the task (ADR-071). Where Althar's hooks can't be written, nothing: the start fails, as a lead without them would be
    /// held less than its rules say.
    async fn guard_env(
        &self,
        session_id: &str,
        thread: &TaskThread,
    ) -> Result<Vec<(String, String)>, String> {
        let (guards, machine) = (self.guards.clone(), self.machine.clone());
        let git = GitSays {
            git: self.git.clone(),
            handle: Handle::current(),
        };
        let (session, task_branch) = (session_id.to_owned(), thread.branch.clone());
        let mut defaults = vec![thread.default_branch.clone()];
        // Only the task's own repositories: a scratch one in its temp folder is the lead's to do with as it likes.
        let mut repositories = vec![thread.cwd.clone()];
        for repository in &thread.repositories {
            defaults.push(repository.default_branch.clone());
            repositories.push(repository.worktree.clone());
        }
        // The branches its work goes into too (ADR-093): a task never pushes straight onto those either.
        let towards: Vec<String> = (thread.repositories.iter())
            .filter_map(|repository| repository.toward.clone())
            .collect();
        let made = tokio::task::spawn_blocking(move || {
            let made = guards.guard(machine.temp.as_ref())?;
            let guard = Guard {
                hooks: made.hooks,
                passes: made.passes,
            };
            let guarding = Guarding {
                session: &session,
                task_branch: Some(&task_branch),
                default_branches: &defaults,
                towards: &towards,
                repositories: &repositories,
                settings: SIGNED_OUT_GIT_CONFIG,
            };
            Ok::<_, std::io::Error>(guard_env(&guarding, &guard, &git, &machine))
        });
        match made.await {
            Ok(Ok(env)) => Ok(env),
            Ok(Err(error)) => Err(error.to_string()),
            Err(error) => Err(error.to_string()),
        }
    }

    /// The skills chosen for the session, laid out in a folder of its own. They load in every role, on agents whose registry
    /// says how; offline outside reviews omit them. Nothing goes in the repository, the account's home or the person's own
    /// folders. A failure here costs the session its skills, not its start: the thread says so once it has started.
    pub(super) async fn skills_for(&self, connecting: &Connecting) -> SkillsGiven {
        let thread = connecting.thread();
        let session = || ForSession {
            role: thread.tool_role(),
            project_id: thread.project_id(),
            session_id: &connecting.session_id,
            agent: &connecting.agent,
            folders: thread.folders().into_iter().map(str::to_owned).collect(),
        };
        let held = self.outfit.held_skills(session()).await;
        if Holding::of(thread).offline || connecting.agent.skills.is_none() {
            return SkillsGiven {
                held,
                ..SkillsGiven::default()
            };
        }
        match self.outfit.skills(session(), held.names.clone()).await {
            Ok(skills) => SkillsGiven {
                skills,
                failed: None,
                held,
            },
            Err(failed) => {
                tracing::warn!(session = connecting.session_id, %failed, "Could not set up skills for the session");
                SkillsGiven {
                    skills: None,
                    failed: Some(failed),
                    held,
                }
            }
        }
    }

    /// What the session's agent is started with, but for its skills and its tools.
    pub(super) async fn fit(
        &self,
        connecting: &Connecting,
        given: &SkillsGiven,
    ) -> Result<Fitted, FitFailed> {
        let thread = connecting.thread();
        let session_id = connecting.session_id.as_str();
        let holding = Holding::of(thread);
        let mut env = self.agents.env(&connecting.account);
        if holding.untrusted {
            env = without_tokens().with(&env);
        }
        // Whose work it is, in its environment, so all it starts is counted as that work's however it runs.
        let work = match thread {
            ThreadContext::Coordinator(coordinator) => Work::Coordinator(&coordinator.project_id),
            ThreadContext::Task(task) => Work::Task(&task.task_id),
            ThreadContext::Reviewer(reviewer) => Work::Task(&reviewer.task_id),
        };
        env.set(WORK, work.said());
        if let ThreadContext::Task(task) = thread {
            // A task's own folder names its Compose stack, as its setup, its runs and its teardown have it, a review's that
            // runs the pull request's code too; the person's checkout, Local, keeps Compose's own name.
            let own = task.repositories.iter().find(|one| !one.local);
            let stack = own.map(|one| dirname(System::here(), &one.worktree));
            if let Some(name) = stack.and_then(|folder| compose_of(&folder)) {
                env.set(COMPOSE, name);
            }
            if !holding.reads && self.guard_holds() {
                let guard = self.guard_env(session_id, task).await;
                for (name, value) in guard.map_err(FitFailed::Guard)? {
                    env.set(name, value);
                }
            }
        }
        env.set(WORKER, session_id);
        let rules = self.policies.current(thread.project_id()).await?.rules;
        let web = !holding.offline && rules.leads_reach_web.unwrap_or(true);
        let skills = given.skills.as_ref();
        let launch = SessionOptions {
            web: Some(web),
            untrusted: holding.untrusted,
            offline: holding.untrusted && holding.offline,
            skills: skills.map(|skills| skills.folder.to_string_lossy().into_owned()),
            held_skills: given.held.agent.clone(),
            ..SessionOptions::default()
        };
        Ok(Fitted {
            holding,
            env,
            launch,
            request: self.request_of(connecting, holding, web),
        })
    }

    /// What the session's requests are decided by.
    fn request_of(&self, connecting: &Connecting, holding: Holding, web: bool) -> RequestContext {
        let thread = connecting.thread();
        let rules = match thread {
            ThreadContext::Coordinator(coordinator) => {
                let bases = coordinator
                    .repositories
                    .iter()
                    .map(|copy| copy.base.clone());
                let bases: Vec<String> = bases.collect();
                Role::Task(Box::new(RuleContext {
                    worktree: coordinator.folder.clone(),
                    default_branch: bases.first().cloned().unwrap_or("main".to_owned()),
                    default_branches: Some(bases),
                    read_only: true,
                    ..RuleContext::default()
                }))
            }
            ThreadContext::Task(task) if !holding.reads => {
                let own = own_places_of(task);
                Role::Task(Box::new(RuleContext {
                    worktree: own.worktree,
                    worktrees: Some(own.worktrees),
                    canvases: Some(own.canvases),
                    shared: own.shared,
                    default_branch: task.default_branch.clone(),
                    default_branches: Some(kept_branches(task)),
                    task_branch: Some(task.branch.clone()),
                    // Its git stops what can't be undone whatever runs it, so a Never of only that needn't read the rest.
                    guarded: self.guard_holds(),
                    ..RuleContext::default()
                }))
            }
            ThreadContext::Task(_) | ThreadContext::Reviewer(_) => Role::Reader(ReaderOptions {
                web,
                offline: holding.offline,
                cwd: Some(thread.cwd().to_owned()),
                ..ReaderOptions::default()
            }),
        };
        RequestContext {
            project_id: thread.project_id().to_owned(),
            thread_id: thread.thread_id().to_owned(),
            task_id: thread.task_id().map(str::to_owned),
            session_id: connecting.session_id.clone(),
            meanings: connecting.agent.permissions.clone(),
            rules,
            sandbox: None,
            shell: None,
        }
    }

    /// What a lead's sandbox lets through from the start, as the rules stand now; nothing for a role that only reads, nor
    /// where the rules can't say.
    pub(super) async fn up_front_for(
        &self,
        connecting: &Connecting,
        fitted: &Fitted,
    ) -> Option<Reach> {
        let Role::Task(rules) = &fitted.request.rules else {
            return None;
        };
        let agent = &connecting.agent;
        if !agent.up_front() {
            return None;
        }
        let project = connecting.thread().project_id();
        let task = fitted.request.task_id.as_deref();
        let worked_out = self.outfit.reach(project, task).await?;
        let up_front = (self.permissions).up_front(project, task, (**rules).clone(), worked_out);
        up_front.await.ok()
    }

    /// The options its session is started with, once what its sandbox lets through is known.
    pub(super) fn options_of(
        &self,
        connecting: &Connecting,
        fitted: &Fitted,
        up_front: Option<&Reach>,
    ) -> SessionOptions {
        let mut options = fitted.launch.clone();
        if fitted.holding.untrusted {
            return options;
        }
        if let Some(copies) = &connecting.loaded.copies {
            let said = |paths: &[std::path::PathBuf]| {
                let paths = paths.iter().map(|path| path.to_string_lossy().into_owned());
                paths.collect()
            };
            options.contained = Some(Contained {
                folder: copies.folder.to_string_lossy().into_owned(),
                reads: Reads {
                    allowed: said(&copies.reads.allowed),
                    denied: said(&copies.reads.denied),
                },
            });
        }
        options.sandbox = up_front.map(|reach| UpFront {
            commands: reach.commands.clone(),
            hosts: reach.hosts.clone(),
            denied_hosts: reach.denied_hosts.clone(),
            writes: reach.writes.clone(),
        });
        options
    }

    /// Where the session's sandbox holds its shell commands, what it holds runs without being read (ADR-071).
    pub(super) async fn hold_of(
        &self,
        connecting: &Connecting,
        fitted: &Fitted,
        options: &SessionOptions,
    ) -> Option<Hold> {
        let agent = &connecting.agent;
        if !agent.is_ready() {
            agent.ready(self.spawner.as_ref()).await;
        }
        let hold = agent.holds(fitted.holding.role(), options)?;
        Some(Hold {
            outside: hold.outside,
            unsandboxed: hold.unsandboxed,
        })
    }

    /// What records the processes Althar's own agent starts, for one of those.
    pub(super) fn natives_of(&self, connecting: &Connecting) -> Option<Arc<dyn NativeProcesses>> {
        connecting.agent.native.as_ref()?;
        Some(Arc::new(super::natives::Natives::new(
            self,
            connecting.thread().project_id(),
            &connecting.session_id,
        )))
    }
}

/// Why nothing could be worked out to start with.
#[derive(Debug, thiserror::Error)]
pub(super) enum FitFailed {
    #[error("Althar's hooks couldn't be written: {0}")]
    Guard(String),
    #[error(transparent)]
    Act(#[from] althar_rt_store::ActError),
}
