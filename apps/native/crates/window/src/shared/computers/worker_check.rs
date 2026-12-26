//! Asking a worker over the SSH address it was set up at (`useWorkers.ts`): Check again, its whole check run now, and
//! whether one that isn't connected reaches its workspace.
//!
//! What a check found shows at once, over the workspace's reads, until the worker's next heartbeats tell its workspace
//! the same: a sandbox an administrator let start, or an agent put right there, clears within seconds of the press, not
//! at the worker's next check of its own. A worker calls its workspace, never the other way round, so only it can say
//! which of the workspace's addresses it reaches.

use std::collections::HashMap;
use std::rc::Rc;

use althar_client::elsewhere::model::{CheckedAgent, WorkerReachFound, WorkerSandbox};
use althar_contract::{
    WorkerReadinessAgent, WorkerReadinessSandbox, WorkerReadinessSandboxPlain,
    WorkerReadinessSandboxProblem, WorkspaceWorker,
};
use jiff::Timestamp;

use super::worker_host::WorkersHost;
use crate::model::{Scope, State};

/// A worker's check run from here, by Check again.
#[derive(Clone, Debug, PartialEq)]
pub enum Checked {
    Checking,
    /// What it found of its sandbox.
    Sandbox(WorkerReadinessSandbox),
    /// What it found of each agent there.
    Agents(Vec<CheckedAgent>),
    /// It couldn't run.
    Failed,
    /// Its release ran its check without saying what it found: an older one.
    Unsaid,
}

fn starts(worker: &WorkspaceWorker) -> Option<bool> {
    let readiness = worker.readiness.as_ref()?;
    Some(matches!(
        readiness.sandbox,
        WorkerReadinessSandbox::Plain(_)
    ))
}

fn agent_starts(worker: &WorkspaceWorker, agent: &str) -> bool {
    (worker.readiness.as_ref())
        .and_then(|readiness| readiness.agents.as_ref())
        .is_some_and(|agents| {
            agents
                .iter()
                .any(|one| one.provider_id == agent && one.starts)
        })
}

/// Whether what a check found still says more than a read of its workspace does. A sandbox or an agent that starts now
/// is let go once the workspace says so too; one that still fails keeps its line until the next press, or until the
/// workspace says it starts after all.
fn still_says(check: &Checked, worker: Option<&WorkspaceWorker>) -> bool {
    let Some((worker, sandbox)) = worker.and_then(|worker| Some((worker, starts(worker)?))) else {
        return true;
    };
    match check {
        Checked::Checking => true,
        Checked::Sandbox(_) => !sandbox,
        // Each agent as the check found it: started or not, and signed in or not, where the workspace says who is.
        Checked::Agents(agents) => agents.iter().any(|agent| {
            (agent.started.is_some() && !agent_starts(worker, &agent.id))
                || (worker.signed_in.as_ref())
                    .is_some_and(|signed_in| signed_in.contains(&agent.id) != agent.signed_in)
        }),
        Checked::Failed | Checked::Unsaid => {
            !sandbox
                || (worker.signed_in.iter().flatten()).any(|agent| !agent_starts(worker, agent))
        }
    }
}

/// A worker as Check again found it, over the workspace's read: its sandbox, as the check said; or each agent it
/// started, and who it found signed in there.
pub fn checked_worker(worker: &WorkspaceWorker, check: Option<&Checked>) -> WorkspaceWorker {
    let mut shown = worker.clone();
    let Some(readiness) = &mut shown.readiness else {
        return shown;
    };
    match check {
        Some(Checked::Sandbox(sandbox)) => readiness.sandbox = sandbox.clone(),
        Some(Checked::Agents(agents)) => {
            let started: Vec<WorkerReadinessAgent> = agents
                .iter()
                .filter_map(|agent| {
                    let starts = agent.started?;
                    Some(WorkerReadinessAgent {
                        provider_id: agent.id.clone(),
                        starts,
                        problem: agent.message.clone().filter(|_| !starts),
                        extra: Default::default(),
                    })
                })
                .collect();
            let all = readiness.agents.get_or_insert_default();
            all.retain(|one| {
                !started
                    .iter()
                    .any(|agent| agent.provider_id == one.provider_id)
            });
            all.extend(started);
            if let Some(signed_in) = &mut shown.signed_in {
                signed_in.retain(|id| {
                    !agents
                        .iter()
                        .any(|agent| agent.id == *id && !agent.signed_in)
                });
                for agent in agents.iter().filter(|agent| agent.signed_in) {
                    if !signed_in.contains(&agent.id) {
                        signed_in.push(agent.id.clone());
                    }
                }
            }
        }
        _ => {}
    }
    shown
}

/// The checks run from here, by worker.
pub struct WorkerChecks {
    host: Option<Rc<dyn WorkersHost>>,
    checks: State<HashMap<String, Checked>>,
    scope: Scope,
}

impl WorkerChecks {
    pub fn new(host: Option<Rc<dyn WorkersHost>>, scope: &Scope) -> WorkerChecks {
        WorkerChecks {
            host,
            checks: State::new(HashMap::new(), scope),
            scope: scope.clone(),
        }
    }

    pub fn of(&self, worker_id: &str) -> Option<Checked> {
        self.checks.read(|checks| checks.get(worker_id).cloned())
    }

    /// Runs a worker's check now: its sandbox, said as soon as the check sees it, where the workspace says it fails;
    /// else its agents, each started once.
    pub fn check(&self, worker: &WorkspaceWorker) {
        let (Some(host), Some(ssh)) = (&self.host, &worker.ssh) else {
            return;
        };
        let id = worker.worker_id.clone();
        self.checks.update(|checks| {
            checks.insert(id.clone(), Checked::Checking);
        });
        let settle = {
            let checks = self.checks.clone();
            move |found| {
                checks.update(|checks| {
                    if checks.get(&id) == Some(&Checked::Checking) {
                        checks.insert(id, found);
                    }
                });
            }
        };
        if starts(worker) != Some(false) {
            let asked = host.agents(ssh);
            self.scope.detach(async move {
                settle(match asked.await {
                    // A release that doesn't say its check says no agent: the workspace's reads stand.
                    Ok(agents) if agents.is_empty() => Checked::Unsaid,
                    Ok(agents) => Checked::Agents(agents),
                    Err(_) => Checked::Failed,
                });
            });
            return;
        }
        let asked = host.check(ssh);
        self.scope.detach(async move {
            settle(match asked.await {
                Ok(None) => Checked::Unsaid,
                Ok(Some(WorkerSandbox::Starts { .. })) => Checked::Sandbox(
                    WorkerReadinessSandbox::Plain(WorkerReadinessSandboxPlain::default()),
                ),
                Ok(Some(WorkerSandbox::Fails { problem, fix, .. })) => Checked::Sandbox(
                    WorkerReadinessSandbox::Problem(WorkerReadinessSandboxProblem {
                        problem,
                        fix,
                        ..WorkerReadinessSandboxProblem::default()
                    }),
                ),
                Err(_) => Checked::Failed,
            });
        });
    }

    /// Lets go of each check a read of the workspace now says too.
    pub fn confirmed(&self, workers: &[WorkspaceWorker]) {
        self.checks.update_if(|checks| {
            let before = checks.len();
            checks.retain(|id, check| {
                still_says(check, workers.iter().find(|one| one.worker_id == *id))
            });
            checks.len() != before
        });
    }
}

/// A worker asked whether it reaches its workspace: what it found, when it last answered, and whether it is being
/// asked now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReachAsked {
    pub found: Option<WorkerReachFound>,
    pub at: Option<Timestamp>,
    pub checking: bool,
}

/// Each worker asked from here, while it isn't connected.
pub struct WorkerReaches {
    host: Option<Rc<dyn WorkersHost>>,
    asked: State<HashMap<String, ReachAsked>>,
    scope: Scope,
}

impl WorkerReaches {
    pub fn new(host: Option<Rc<dyn WorkersHost>>, scope: &Scope) -> WorkerReaches {
        WorkerReaches {
            host,
            asked: State::new(HashMap::new(), scope),
            scope: scope.clone(),
        }
    }

    pub fn of(&self, worker_id: &str) -> Option<ReachAsked> {
        self.asked.read(|asked| asked.get(worker_id).cloned())
    }

    /// Asks it now, giving it where its workspace asks workers to reach it; what it found before stays shown meanwhile.
    pub fn ask(&self, worker: &WorkspaceWorker, addresses: Option<&[String]>) {
        let (Some(host), Some(ssh)) = (&self.host, &worker.ssh) else {
            return;
        };
        let id = worker.worker_id.clone();
        self.asked.update(|asked| {
            asked.entry(id.clone()).or_default().checking = true;
        });
        let asking = host.reach(ssh, &id, addresses.unwrap_or_default());
        let asked = self.asked.clone();
        self.scope.detach(async move {
            let found = asking.await.unwrap_or(WorkerReachFound::Off);
            asked.update(|asked| {
                if let Some(one) = asked.get_mut(&id) {
                    *one = ReachAsked {
                        found: Some(found),
                        at: Some(althar_words::clock::now()),
                        checking: false,
                    };
                }
            });
        });
    }

    /// Lets go of each that has connected since: what it found is of no use then.
    pub fn confirmed(&self, workers: &[WorkspaceWorker]) {
        self.asked.update_if(|asked| {
            let before = asked.len();
            asked.retain(|id, _| {
                !workers
                    .iter()
                    .any(|one| one.worker_id == *id && one.connected)
            });
            asked.len() != before
        });
    }
}
