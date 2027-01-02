//! Which of the workspace's workers can take a task's work, and why one can't, in a sentence
//! (packages/contracts/src/workers/workerPlacement.ts, its words packages/words/src/en/errors/work.ts).

use althar_kit::js::slice_last;

use crate::enrolled::{Listed, WorkersHere};
use crate::runs::said::{Platform, Started};

/// A worker as the window names it: by its system and the end of its id, `Linux worker 3f9a2c`. Linux where it hasn't said.
pub fn name_of(worker_id: &str, platform: Option<Platform>) -> String {
    let system = match platform {
        Some(Platform::Macos) => "Mac",
        Some(Platform::Windows) => "Windows",
        _ => "Linux",
    };
    format!("{system} worker {}", slice_last(worker_id, 6))
}

/// A worker connected to a project as the person named it, else by its system and the end of its id; none where it isn't.
pub fn listed_as(workers: &dyn WorkersHere, project_id: &str, worker_id: &str) -> Option<String> {
    let mut listed = workers.list(project_id).into_iter();
    let its = listed.find(|one| one.live.worker_id == worker_id);
    its.map(|one| one.called())
}

/// A worker as the person named it, connected or not; else by its system and the end of its id.
pub fn called(workers: &dyn WorkersHere, project_id: &str, worker_id: &str) -> String {
    if let Some(name) = listed_as(workers, project_id, worker_id) {
        return name;
    }
    let mut enrolled = workers.enrolled().unwrap_or_default().into_iter();
    let named = enrolled.find(|one| one.worker_id == worker_id);
    let name = named.and_then(|one| one.name);
    name.unwrap_or_else(|| name_of(worker_id, None))
}

/// Why a worker can't run an agent for a task now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentUnfit {
    /// Not connected, or no longer granted this project.
    Gone,
    /// It hasn't checked it can run a task.
    Unchecked,
    /// Its agents' sandbox can't start there, by its problem's code.
    Sandbox(&'static str),
    /// It doesn't have the agent.
    Agent,
    SignedOut,
    /// The agent couldn't start there, in its own words, or hasn't yet.
    Starts(Option<String>),
}

impl AgentUnfit {
    /// In a sentence, by the worker's name.
    pub fn words(&self, name: &str) -> String {
        match self {
            Self::Gone => format!("{name} isn’t connected to this project now."),
            Self::Unchecked => format!(
                "{name} hasn’t checked it can run a task yet. A worker checks itself as it starts, and an older one updates itself within the hour."
            ),
            Self::Sandbox("NoUserNamespaces") => format!(
                "{name} can’t start its agents’ sandbox until its administrator allows it once: Settings › Computers has the command."
            ),
            Self::Sandbox(_) => format!(
                "{name} can’t start its agents’ sandbox. Settings › Computers says what it found."
            ),
            Self::Agent => format!("{name} doesn’t have the lead’s agent."),
            Self::SignedOut => format!(
                "The lead’s agent isn’t signed in on {name}. Sign it in from its sheet in Settings › Computers."
            ),
            Self::Starts(None) => format!(
                "{name} hasn’t started the lead’s agent once yet: it does as the agent signs in there."
            ),
            Self::Starts(Some(problem)) => {
                format!("The lead’s agent couldn’t start on {name}: {problem}")
            }
        }
    }
}

impl Listed {
    /// As the person named it, else by its system and the end of its id.
    pub fn called(&self) -> String {
        let platform = self.live.capacity.as_ref().map(|one| one.platform);
        let named = self.name.clone();
        named.unwrap_or_else(|| name_of(&self.live.worker_id, platform))
    }

    /// The agents it offers the project, by id.
    pub fn providers(&self) -> Vec<String> {
        let all = self.live.capabilities.iter();
        all.map(|one| one.provider_id.clone()).collect()
    }

    /// Why it can't run an agent now; none where it can.
    pub fn agent_unfit(&self, agent_id: &str) -> Option<AgentUnfit> {
        let said = &self.live.said;
        let Some(readiness) = &said.readiness else {
            return Some(AgentUnfit::Unchecked);
        };
        if let Some(sandbox) = &readiness.sandbox {
            return Some(AgentUnfit::Sandbox(sandbox.problem));
        }
        let mut offers = self.live.capabilities.iter();
        if !offers.any(|one| one.provider_id == agent_id) {
            return Some(AgentUnfit::Agent);
        }
        let is_signed_in = |signed_in: &Vec<String>| signed_in.iter().any(|one| one == agent_id);
        if !said.signed_in.as_ref().is_none_or(is_signed_in) {
            return Some(AgentUnfit::SignedOut);
        }
        let mut started = readiness.agents.iter();
        match started.find(|one| one.provider_id == agent_id) {
            Some(Started { starts: true, .. }) => None,
            started => Some(AgentUnfit::Starts(
                started.and_then(|one| one.problem.clone()),
            )),
        }
    }

    /// Whether a model is one its agent offers there, by its id, or by its id and name as a plan may keep it (`gpt-6.2-sol GPT-6.2
    /// Sol`). One that hasn't said takes any.
    pub fn offers_model(&self, agent_id: &str, model: Option<&str>) -> bool {
        let readiness = self.live.said.readiness.as_ref();
        let mut models = readiness.into_iter().flat_map(|one| &one.models);
        let models = models.find(|one| one.provider_id == agent_id);
        let models = models.filter(|one| !one.models.is_empty());
        let (Some(model), Some(models)) = (model, models) else {
            return true;
        };
        let is_it = |id: &str| {
            let rest = model.strip_prefix(id);
            rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
        };
        models.models.iter().any(|(id, _)| is_it(id))
    }
}

/// Why a run can't start on its assigned worker (`workerRefusal`, packages/runtime/src/workspace/workers/workerOpening.ts); none where
/// it can. `worker` is it as the project lists it, where it does.
pub fn refusal(
    worker: Option<&Listed>,
    worker_id: &str,
    agent_id: &str,
    model: Option<&str>,
) -> Option<String> {
    let Some(worker) = worker else {
        return Some(AgentUnfit::Gone.words(&name_of(worker_id, None)));
    };
    let name = worker.called();
    if let Some(unfit) = worker.agent_unfit(agent_id) {
        return Some(unfit.words(&name));
    }
    let offers = worker.offers_model(agent_id, model);
    (!offers).then(|| format!("That model isn’t available on {name}."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::wire::AgentWorkerCapability;
    use crate::runs::pool::Connected;
    use crate::runs::said::{Models, Readiness, Said, SandboxProblem};

    fn listed(change: impl FnOnce(&mut Readiness, &mut Said)) -> Listed {
        let mut readiness = Readiness {
            sandbox: None,
            tools: Vec::new(),
            models: vec![Models {
                provider_id: "codex".to_owned(),
                models: vec![("gpt-6.2-sol".to_owned(), "GPT-6.2 Sol".to_owned())],
            }],
            agents: vec![Started {
                provider_id: "codex".to_owned(),
                starts: true,
                problem: None,
            }],
        };
        let mut said = Said::default();
        change(&mut readiness, &mut said);
        said.readiness = Some(readiness);
        Listed {
            name: Some("box".to_owned()),
            is_busy: false,
            live: Connected {
                worker_id: format!("wrk_{}", "3f9a2c".repeat(5)),
                said,
                capabilities: vec![AgentWorkerCapability {
                    provider_id: "codex".to_owned(),
                    ..Default::default()
                }],
                ..Connected::default()
            },
        }
    }

    fn why(worker: &Listed, agent: &str, model: Option<&str>) -> Option<String> {
        refusal(Some(worker), &worker.live.worker_id, agent, model)
    }

    #[test]
    fn one_that_can_run_the_agent_with_its_model_takes_it() {
        let worker = listed(|_, _| {});
        for model in [None, Some("gpt-6.2-sol"), Some("gpt-6.2-sol GPT-6.2 Sol")] {
            assert_eq!(why(&worker, "codex", model), None, "{model:?}");
        }
        let not = Some("That model isn’t available on box.".to_owned());
        assert_eq!(why(&worker, "codex", Some("gpt-6.2-solo")), not);
        let untold = listed(|readiness, _| readiness.models.clear());
        assert_eq!(why(&untold, "codex", Some("any")), None);
    }

    #[test]
    fn why_one_cant_is_the_first_thing_that_keeps_it() {
        let blocked = listed(|readiness, _| {
            readiness.sandbox = Some(SandboxProblem {
                problem: "NoUserNamespaces",
                fix: None,
            });
        });
        let said = why(&blocked, "claude", None).unwrap();
        assert!(said.starts_with("box can’t start its agents’ sandbox until"));
        let ready = listed(|_, _| {});
        let said = why(&ready, "claude", None).unwrap();
        assert_eq!(said, "box doesn’t have the lead’s agent.");
        let out = listed(|readiness, said| {
            said.signed_in = Some(Vec::new());
            readiness.agents.clear();
        });
        assert!(
            why(&out, "codex", None)
                .unwrap()
                .contains("isn’t signed in on box")
        );
        let fails = listed(|readiness, _| {
            readiness.agents[0].starts = false;
            readiness.agents[0].problem = Some("no key".to_owned());
        });
        let said = why(&fails, "codex", None).unwrap();
        assert_eq!(said, "The lead’s agent couldn’t start on box: no key");
        let gone = refusal(None, "wrk_00003f9a2c", "codex", None).unwrap();
        assert_eq!(
            gone,
            "Linux worker 3f9a2c isn’t connected to this project now."
        );
    }
}
