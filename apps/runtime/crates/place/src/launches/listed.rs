//! What a project runs as an agent reads it, names it and waits for it (packages/runtime/src/workspace/launches/launches.ts:
//! `runnables`, and what `run_project` and `stop_project` look at): the runnables that say how they run here, and a run as it
//! goes.

use std::sync::Arc;
use std::time::Duration;

use althar_kit::clock::SharedClock;
use althar_kit::js;
use althar_rt_store::ActError;
use althar_rules::system::Platform;

use super::launch::Launch;
use super::places::run_of_kept;
use super::printed::uncoloured;
use super::run_process::ended_how;
use super::{Launches, on_disk};

/// How often a run an agent waits for is looked at.
const LOOKED_EVERY: Duration = Duration::from_millis(250);
/// How many of the last lines a run printed an agent reads, when it ended at once.
const LAST_LINES: usize = 15;

/// One of a project's runnables, with what it runs in the person's checkout now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Runnable {
    pub id: String,
    pub name: Option<String>,
    pub command: String,
    /// The repository it runs in, by name.
    pub repository: String,
    /// It is its repository's own way to run, with no command of its own.
    pub own: bool,
}

/// A run, as an agent that started it, or would stop it, reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Told {
    pub id: String,
    pub name: Option<String>,
    pub command: String,
    pub url: Option<String>,
    /// The commit Althar fetched of the branch or pull request it runs a copy of.
    pub commit: Option<String>,
    /// How it ended by itself, in words after "ended at once".
    pub ended: Option<String>,
    /// The last lines it printed, both streams; none where it printed nothing.
    pub last: Option<String>,
}

fn told(launch: &Arc<Launch>) -> Told {
    let now = launch.now().clone();
    let ended = now
        .ended
        .map(|ended| ended_how(ended.code, ended.signal.as_deref(), Platform::here()));
    Told {
        id: launch.id.clone(),
        name: launch.name.clone(),
        command: launch.command.clone(),
        url: now.url,
        commit: (launch.copied.as_ref()).map(|copied| copied.commit.clone()),
        ended,
        last: last_lines(&launch.printed()),
    }
}

/// The last lines of what a run printed, without its colours.
fn last_lines(printed: &str) -> Option<String> {
    let printed = uncoloured(printed);
    let lines: Vec<&str> = js::trim_end(&printed).split('\n').collect();
    let last = lines[lines.len().saturating_sub(LAST_LINES)..].join("\n");
    (!last.is_empty()).then_some(last)
}

impl Launches {
    /// What the project runs, in its order: those that say how they run in the person's checkout.
    pub async fn runnables(&self, project_id: &str) -> Result<Vec<Runnable>, ActError> {
        let project = self.project(project_id, None).await?;
        let listed = move || {
            let each = project.kept.iter().filter_map(|kept| {
                let mut places = project.places.iter();
                let place = places.find(|place| place.binding.id == kept.binding_id)?;
                let run = run_of_kept(kept, &place.binding, &place.root, Platform::here())?;
                Some(Runnable {
                    id: kept.id.clone(),
                    name: kept.name.clone(),
                    command: run.command,
                    repository: place.binding.name.clone(),
                    own: kept.command.is_none(),
                })
            });
            each.collect()
        };
        Ok(on_disk(listed).await?)
    }

    /// A run once it says where it answers, or ends, or `within` goes by, as it is then; none once it is gone from the list.
    pub async fn settled(&self, clock: &SharedClock, id: &str, within: Duration) -> Option<Told> {
        let until = clock.now_millis() + i64::try_from(within.as_millis()).unwrap_or(i64::MAX);
        loop {
            let run = told(&self.0.runs.get(id)?);
            if run.url.is_some() || run.ended.is_some() || clock.now_millis() > until {
                return Some(run);
            }
            clock.sleep(LOOKED_EVERY).await;
        }
    }

    /// The runs of a project in one place, a task's worktrees or with no task its copies of a branch, in the order they
    /// started, those that ended by themselves too.
    pub fn in_place(&self, project_id: &str, task_id: Option<&str>) -> Vec<Told> {
        let there =
            |one: &Launch| one.project_id == project_id && one.task_id.as_deref() == task_id;
        self.0.runs.those(there).iter().map(told).collect()
    }

    /// Where the project's runs answer, by the address each says.
    pub fn answering(&self, project_id: &str) -> Vec<String> {
        let going = |one: &Launch| one.project_id == project_id && one.is_going();
        let going = self.0.runs.those(going);
        going
            .iter()
            .filter_map(|one| one.now().url.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_lines_are_those_with_something_said_before_the_end() {
        assert_eq!(last_lines(""), None);
        assert_eq!(last_lines(" \n\n"), None);
        assert_eq!(
            last_lines("\u{1b}[31mone\u{1b}[0m\ntwo\n\n").unwrap(),
            "one\ntwo"
        );
        let many: Vec<String> = (1..=20).map(|at| at.to_string()).collect();
        let last = last_lines(&many.join("\n")).unwrap();
        assert!(last.starts_with("6\n") && last.ends_with("\n20"), "{last}");
    }
}
