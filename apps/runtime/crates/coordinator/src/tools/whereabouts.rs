//! Where an agent says a task runs, as the person would say it (`whereaboutsOf`, packages/runtime/src/store/plans/
//! workerLookup.ts): the workspace, any free worker, or one of the workspace's workers by its id, its name, or the end of its id as
//! the window names an unnamed one. An exact id wins over every other way of naming one, and a name or end of id that more than one
//! worker answers to is refused with their ids, so a placement never lands on a worker nobody meant. A worker the project may use and
//! connected now is found among the project's; one that isn't is looked for in the workspace's own ledger, so the answer says why that
//! one can't be used rather than that the project has none.

use althar_kit::js;
use althar_rt_place::worktrees::on_disk;
use althar_rt_store::ReadError;
use althar_rt_store::reads::first;
use althar_rt_workers::enrolled::WorkersHere;
use althar_rt_workers::placement::name_of;
use althar_rt_workers::runs::said::Platform;
use althar_tools::failure::Failure;

use super::planner::Planner;

/// Where a task runs, as its plan keeps it and as it is said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placing {
    /// Any worker with room (`auto`), or none for the workspace.
    pub runs_on: Option<String>,
    pub name: String,
}

const WORKSPACE: [&str; 11] = [
    "workspace",
    "the workspace",
    "this workspace",
    "home",
    "the home",
    "this home",
    "this mac",
    "this computer",
    "here",
    "local",
    "null",
];

const ANY: [&str; 6] = [
    "auto",
    "any",
    "any worker",
    "any free worker",
    "a free worker",
    "whichever is free",
];

impl Placing {
    /// The workspace.
    pub fn workspace() -> Self {
        Self {
            runs_on: None,
            name: "the workspace".to_owned(),
        }
    }

    /// Whichever worker is free.
    pub fn any() -> Self {
        Self {
            runs_on: Some("auto".to_owned()),
            name: "any free worker".to_owned(),
        }
    }

    /// Where `said` says; refused with why where it can't be.
    fn of(said: &str, project: &Project, workers: &Workers) -> Result<Self, String> {
        let wanted = plain(said);
        if WORKSPACE.contains(&wanted.as_str()) {
            return Ok(Self::workspace());
        }
        if ANY.contains(&wanted.as_str()) {
            return Ok(Self::any());
        }
        let everyone = workers.everyone();
        let by = |is: &dyn Fn(&Named) -> bool| -> Vec<&Named> {
            everyone.iter().copied().filter(|one| is(one)).collect()
        };
        let mut matched = by(&|one| one.worker_id.to_lowercase() == wanted);
        if matched.is_empty() {
            matched = by(&|one| one.answers_to(&wanted));
        }
        let called = js::trim(said);
        if matched.len() > 1 {
            let each = |one: &&Named| format!("{} ({})", one.shown(), one.worker_id);
            let each: Vec<String> = matched.iter().map(each).collect();
            return Err(format!(
                "More than one worker answers to {called}: {}. Name the one you mean by its id.",
                each.join(", ")
            ));
        }
        if let Some(one) = matched.first() {
            if workers.is_usable(&one.worker_id) {
                return Ok(Self {
                    runs_on: Some(one.worker_id.clone()),
                    name: one.shown(),
                });
            }
            let mut enrolled = workers.enrolled.iter().flatten();
            if let Some(known) = enrolled.find(|known| known.named.worker_id == one.worker_id) {
                return Err(known.unusable(project));
            }
        }
        // Nobody by that name: what there is, the project's own first, never "none" while one is connected.
        let others: Vec<String> = match &workers.enrolled {
            None => workers.usable.iter().map(Named::shown).collect(),
            Some(enrolled) => (enrolled.iter())
                .map(|one| {
                    let usable = workers.is_usable(&one.named.worker_id);
                    one.listed(usable, project)
                })
                .collect(),
        };
        Err(match others.is_empty() {
            true => format!(
                "No worker is called {called}: this workspace has no workers. Place it on the workspace, or add a worker in Settings › Computers."
            ),
            false => format!(
                "No worker is called {called}. This workspace’s workers: {}; or the workspace.",
                others.join(", ")
            ),
        })
    }
}

/// A project, as its workers are found and it is named to an agent.
struct Project {
    id: String,
    name: String,
}

/// What names a worker: its id, the name the person gave it, and its system.
#[derive(Clone, Debug)]
struct Named {
    worker_id: String,
    name: Option<String>,
    platform: Option<Platform>,
}

impl Named {
    /// As the window names it.
    fn shown(&self) -> String {
        let name = self.name.clone();
        name.unwrap_or_else(|| name_of(&self.worker_id, self.platform))
    }

    /// Whether `wanted` names it other than by its id: its name, the window's name for it, or the end of its id.
    fn answers_to(&self, wanted: &str) -> bool {
        if wanted.is_empty() {
            return false;
        }
        let names = [
            self.name.clone(),
            Some(self.shown()),
            Some(name_of(&self.worker_id, None)),
        ];
        if names.iter().flatten().any(|name| plain(name) == wanted) {
            return true;
        }
        // The end of its id, as the window shows an unnamed one's: six hex digits or more.
        let is_hex = |digit: u8| matches!(digit, b'0'..=b'9' | b'a'..=b'f');
        wanted.len() >= 6
            && wanted.bytes().all(is_hex)
            && self.worker_id.to_lowercase().ends_with(wanted)
    }
}

/// A worker the workspace enrolled.
#[derive(Clone, Debug)]
struct Known {
    named: Named,
    is_connected: bool,
    /// The projects the workspace lets it work on, which it checks again before any run there.
    project_ids: Vec<String>,
}

impl Known {
    fn is_granted(&self, project: &Project) -> bool {
        self.project_ids.contains(&project.id)
    }

    /// Among those there are, with why it isn't one the project may use.
    fn listed(&self, usable: bool, project: &Project) -> String {
        let name = self.named.shown();
        if usable {
            return name;
        }
        match (self.is_connected, self.is_granted(project)) {
            (false, _) => format!("{name} (not connected)"),
            (true, false) => format!("{name} (connected, not on {})", project.name),
            (true, true) => format!("{name} (connected)"),
        }
    }

    /// Why it isn't among those the project may use now.
    fn unusable(&self, project: &Project) -> String {
        let (name, project_name) = (self.named.shown(), &project.name);
        if !self.is_connected {
            return format!(
                "{name} isn’t connected to this workspace now. Once it is back (its card in Settings › Computers says so), try again; or place it on the workspace or another worker."
            );
        }
        if !self.is_granted(project) {
            return format!(
                "{name} is connected, but isn’t allowed to work on {project_name}. The person ticks {project_name} under its projects in Settings › Computers; then try again."
            );
        }
        format!(
            "{name} is connected and may work on {project_name}, but hasn’t offered any agent for it yet. Try again in a moment; where it stays so, restarting Althar’s worker on that box has it say again what it runs."
        )
    }
}

/// A project's workers connected now, and every worker of the workspace, as an agent may name them.
#[derive(Debug, Default)]
struct Workers {
    usable: Vec<Named>,
    /// None where the workspace isn't listening for workers.
    enrolled: Option<Vec<Known>>,
}

impl Workers {
    /// It reads the disk.
    fn now(workers: &dyn WorkersHere, project_id: &str) -> Self {
        let platform = |live: &althar_rt_workers::runs::pool::Connected| {
            live.capacity.as_ref().map(|one| one.platform)
        };
        let usable = workers.list(project_id).into_iter().map(|one| Named {
            platform: platform(&one.live),
            worker_id: one.live.worker_id,
            name: one.name,
        });
        let known = |one: althar_rt_workers::enrolled::Enrolled| Known {
            is_connected: one.is_connected(),
            named: Named {
                platform: one.live.as_ref().and_then(platform),
                worker_id: one.worker_id,
                name: one.name,
            },
            project_ids: one.project_ids,
        };
        let usable = usable.collect();
        let enrolled = workers.enrolled();
        Self {
            usable,
            enrolled: enrolled.map(|all| all.into_iter().map(known).collect()),
        }
    }

    fn is_usable(&self, worker_id: &str) -> bool {
        self.usable.iter().any(|one| one.worker_id == worker_id)
    }

    /// Every worker the workspace knows of, as the project's list has it where it does, else as the ledger has it.
    fn everyone(&self) -> Vec<&Named> {
        let listed = |id: &str| self.usable.iter().find(|one| one.worker_id == id);
        let enrolled = self.enrolled.iter().flatten().map(|one| &one.named);
        let mut all: Vec<&Named> = enrolled
            .map(|one| listed(&one.worker_id).unwrap_or(one))
            .collect();
        for one in &self.usable {
            if !all.iter().any(|known| known.worker_id == one.worker_id) {
                all.push(one);
            }
        }
        all
    }
}

fn plain(text: &str) -> String {
    let text = js::trim(text).to_lowercase();
    let words: Vec<&str> = (text.split(js::is_space))
        .filter(|word| !word.is_empty())
        .collect();
    words.join(" ")
}

impl Planner {
    /// Where an agent said a task runs, found before anything changes; refused with why where it can't be.
    pub(super) async fn placing_in(
        &self,
        project_id: &str,
        said: &str,
    ) -> Result<Placing, Failure> {
        let id = project_id.to_owned();
        let name = self.read(move |connection| {
            let name = "SELECT name FROM projects WHERE id = ?1";
            first(connection, name, [&id], |row| row.get::<_, String>(0))
        });
        let project = Project {
            id: project_id.to_owned(),
            name: name.await?.unwrap_or_else(|| "this project".to_owned()),
        };
        let (here, said) = (self.workers.clone(), said.to_owned());
        let found = on_disk(move || {
            let workers = Workers::now(&*here, &project.id);
            Placing::of(&said, &project, &workers)
        });
        let gone = || ReadError::unreadable("the workspace’s workers", "the read was let go");
        let found = found.await.ok_or_else(|| self.failed(gone()))?;
        found.map_err(Failure::Refused)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn text(of: &Value, name: &str) -> Option<String> {
        of[name].as_str().map(str::to_owned)
    }

    fn named(of: &Value) -> Named {
        Named {
            worker_id: text(of, "workerId").unwrap(),
            name: text(of, "name"),
            platform: match of["capacity"]["platform"].as_str() {
                Some("macos") => Some(Platform::Macos),
                Some("windows") => Some(Platform::Windows),
                Some(_) => Some(Platform::Linux),
                None => None,
            },
        }
    }

    fn known(of: &Value) -> Known {
        let projects = of["projectIds"].as_array().unwrap().iter();
        Known {
            named: named(of),
            is_connected: of["connected"] == true,
            project_ids: projects.map(|id| id.as_str().unwrap().to_owned()).collect(),
        }
    }

    /// Held to packages/runtime/tests/store/plans/workerLookupVectors.test.ts.
    #[test]
    fn a_worker_is_found_as_the_typescript_finds_it() {
        let vectors: Vec<Value> =
            serde_json::from_str(include_str!("../../tests/vectors/whereabouts.json")).unwrap();
        assert!(vectors.len() > 20);
        for vector in vectors {
            let given = &vector["input"];
            let workers = Workers {
                usable: given["usable"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(named)
                    .collect(),
                enrolled: (given["enrolled"].as_array()).map(|all| all.iter().map(known).collect()),
            };
            let project = Project {
                id: "prj_here".to_owned(),
                name: "ledger".to_owned(),
            };
            let said = given["said"].as_str().unwrap();
            let found = match Placing::of(said, &project, &workers) {
                Ok(placing) => json!({ "runsOn": placing.runs_on, "name": placing.name }),
                Err(refused) => json!({ "refused": refused }),
            };
            assert_eq!(found, vector["output"], "{said}");
        }
    }
}
