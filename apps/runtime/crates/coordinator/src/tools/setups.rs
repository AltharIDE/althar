//! A folder made ready to work in (`install_dependencies` and `record_setup`, packages/runtime/src/workspace/launches/
//! setups.ts; ADR-023): the setup run again, as Althar runs it, and the one a lead records for every later task's folder.
//!
//! What a lead records runs outside any sandbox in every later worktree, with nobody asked then. So one that gives a folder
//! more than it had, or takes the place of the person's own, waits for their yes on the card a change to the project's
//! settings waits on, and the files it names come to the lead's folder with that yes. The TypeScript asks only before it
//! replaces the person's own.

use althar_rt_place::projects::setup::Tidy;
use althar_rt_place::setups::again::NotSetUp;
use althar_rt_place::setups::recording::{Given, Kept};
use althar_rules::json::Json;
use althar_tools::catalog::Role;
use althar_tools::failure::Failure;
use althar_tools::registry::{Answer, Call};

use super::planner::{Planner, Planning, text};
use super::settings::asking;
use crate::settings::{Asked, setup_waits};

/// What a lead is told of a teardown it recorded: it runs as its own task's folder goes too.
const TEARDOWN_KEPT: &str =
    "Its teardown runs in each task's folder, this one's too, just before the folder goes.";
/// Why the person is asked of a setup that gives a folder no more than theirs did.
const THEIRS: &str = "the setup it replaces is theirs";

impl Planner {
    fn not_set_up(&self, error: NotSetUp) -> Failure {
        match error {
            NotSetUp::Refused(words) => Failure::Refused(words),
            NotSetUp::Act(error) => self.failed(error),
        }
    }
}

/// `install_dependencies`.
pub(super) async fn install_dependencies(
    planning: Planning,
    call: Call,
) -> Result<Answer, Failure> {
    let planner = planning.get()?;
    let named = call.input.as_ref().and_then(Json::text);
    let (access, setups) = (&call.access, &planner.setups);
    let said = if access.role == Role::Coordinator {
        let root = planner.queries.reading.config.worktree_root.now();
        let of = (access.project_id.as_str(), access.thread_id.as_str());
        setups.install_for_coordinator(&root, of, named).await
    } else {
        let Some(task_id) = &access.task_id else {
            return Err(Failure::Refused(
                "This tool is for a task’s lead or the coordinator.".to_owned(),
            ));
        };
        setups.install_for_lead(task_id, named).await
    };
    said.map(Answer::Text)
        .map_err(|error| planner.not_set_up(error))
}

fn texts(given: &Json, name: &str) -> Vec<String> {
    let items = given.field(name).and_then(Json::array).unwrap_or_default();
    let texts = items.iter().filter_map(Json::text);
    texts.map(str::to_owned).collect()
}

/// What a lead is told of a setup kept as it recorded it, `brought` what its files came to in its folder.
fn recorded(name: &str, tidy: &Tidy, brought: &[String]) -> String {
    let undone = match tidy.teardown.is_empty() {
        true => String::new(),
        false => format!(" {TEARDOWN_KEPT}"),
    };
    if tidy.commands.is_empty() && tidy.copy.is_empty() {
        return format!(
            "Recorded that {name} needs nothing set up: later tasks' leads won't be asked again.{undone}"
        );
    }
    let here = match brought {
        [] => String::new(),
        brought => format!(" In your folder now: {}.", brought.join("; ")),
    };
    format!(
        "Recorded {name}'s setup: Althar gets every later task's folder ready with it before its lead starts.{undone}{here}"
    )
}

/// What a lead on a worker is told of a setup it recorded.
fn recorded_for_workers(name: &str, tidy: &Tidy) -> String {
    let undone = match tidy.teardown.is_empty() {
        true => "",
        false => " Its teardown is kept for workers, which don't run one yet.",
    };
    if tidy.commands.is_empty() {
        return format!("Recorded that {name} needs nothing more set up on a worker.{undone}");
    }
    let copied = match tidy.copy.is_empty() {
        true => "",
        false => " Files to copy aren’t taken to a worker: record them on the workspace.",
    };
    format!(
        "Recorded {name}'s setup for workers: every worker runs it before a later task's lead starts there. The setup on the workspace stays as it was.{undone}{copied}"
    )
}

/// `record_setup`.
pub(super) async fn record_setup(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let planner = planning.get()?;
    let Some(task_id) = call.access.task_id.clone() else {
        return Err(Failure::Refused(
            "This tool is for a task’s lead.".to_owned(),
        ));
    };
    let input = call.input.unwrap_or_default();
    let given = Given {
        copy: texts(&input, "copy"),
        commands: texts(&input, "commands"),
        teardown: texts(&input, "teardown"),
        repository: text(&input, "repository").map(str::to_owned),
    };
    let setups = &planner.setups;
    let recording = setups.recording(&task_id, given).await;
    let recording = recording.map_err(|error| planner.not_set_up(error))?;
    let (ours, by) = (recording.clone(), planner.parts.instance.system_id.clone());
    if recording.is_for_workers {
        let kept = planner.write(move |writing| ours.keep_for_workers(writing, &by));
        kept.await?;
        let said = recorded_for_workers(&recording.name, &recording.tidy);
        return Ok(Answer::Text(said));
    }
    // Decided and written in one transaction, so what the person changes meanwhile is never replaced without their yes.
    let kept = planner
        .write(move |writing| ours.keep(writing, &by, |before| !setup_waits(before, &ours.tidy)));
    if kept.await? != Kept::Waits {
        let brought = match recording.tidy.copy.is_empty() {
            true => Vec::new(),
            false => {
                let brought = setups.bring(&recording).await;
                brought.map_err(|error| planner.failed(error))?
            }
        };
        let said = recorded(&recording.name, &recording.tidy, &brought);
        return Ok(Answer::Text(said));
    }
    let asked = Asked {
        section: Some("project/running".to_owned()),
        change: Some(recording.change()),
        waits: Some(THEIRS),
        ..Asked::default()
    };
    let asked = Box::pin(planner.settings.change(asking(call.access), asked)).await;
    let said = asked.map_err(|error| planner.failed(error))?;
    let files = match recording.tidy.copy.is_empty() {
        true => "",
        false => " The files it copies come to your folder with their yes.",
    };
    Ok(Answer::Text(format!("{said}{files}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_was_recorded() {
        let tidy = |copy: &[&str], commands: &[&str], teardown: &[&str]| {
            let all = |lines: &[&str]| lines.iter().map(|&line| line.to_owned()).collect();
            Tidy {
                copy: all(copy),
                commands: all(commands),
                teardown: all(teardown),
            }
        };
        assert_eq!(
            recorded("ledger", &tidy(&[], &[], &["make down"]), &[]),
            "Recorded that ledger needs nothing set up: later tasks' leads won't be asked again. Its teardown runs in each task's folder, this one's too, just before the folder goes."
        );
        assert_eq!(
            recorded(
                "ledger",
                &tidy(&[".env"], &["make"], &[]),
                &["Copied .env".to_owned(), "Already there: a".to_owned()]
            ),
            "Recorded ledger's setup: Althar gets every later task's folder ready with it before its lead starts. In your folder now: Copied .env; Already there: a."
        );
        assert_eq!(
            recorded_for_workers("ledger", &tidy(&[".env"], &[], &["make down"])),
            "Recorded that ledger needs nothing more set up on a worker. Its teardown is kept for workers, which don't run one yet."
        );
        assert_eq!(
            recorded_for_workers("ledger", &tidy(&[".env"], &["make"], &["make down"])),
            "Recorded ledger's setup for workers: every worker runs it before a later task's lead starts there. The setup on the workspace stays as it was. Its teardown is kept for workers, which don't run one yet. Files to copy aren’t taken to a worker: record them on the workspace."
        );
    }
}
