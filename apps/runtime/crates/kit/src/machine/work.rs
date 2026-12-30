//! Whose work a process is, as its environment says it (packages/runtime/src/kit/machine/machine.ts): so all it starts is
//! counted and stopped as that work's, however it runs.

use crate::js::patterns;

/// The variable that says whose work a process is.
pub const WORK: &str = "ALTHAR_WORK";
/// The exact run that started a process.
pub const RUN: &str = "ALTHAR_RUN";
/// The exact agent session that started a process.
pub const WORKER: &str = "ALTHAR_WORKER";
/// The variable Docker Compose names a stack by, its containers, networks and volumes after it.
pub const COMPOSE: &str = "COMPOSE_PROJECT_NAME";

patterns! {
    NOT_COMPOSE = new("[^a-z0-9_-]+");
    BEFORE_A_NAME = new("^[^a-z0-9]+");
}

/// A piece of work, as [`WORK`] says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Work<'a> {
    /// A task's, by its id.
    Task(&'a str),
    /// A project's coordinator's, by the project.
    Coordinator(&'a str),
    /// A run of a project's default branch.
    Run(&'a str),
}

impl<'a> Work<'a> {
    /// What [`Self::said`] said, read back; none for anything else.
    pub fn of(said: &'a str) -> Option<Self> {
        let (kind, id) = said.split_once(':')?;
        if id.is_empty() || id.contains(char::is_whitespace) {
            return None;
        }
        match kind {
            "task" => Some(Self::Task(id)),
            "coordinator" => Some(Self::Coordinator(id)),
            "run" => Some(Self::Run(id)),
            _ => None,
        }
    }

    pub fn said(self) -> String {
        match self {
            Self::Task(task) => format!("task:{task}"),
            Self::Coordinator(project) => format!("coordinator:{project}"),
            Self::Run(project) => format!("run:{project}"),
        }
    }
}

/// The stack name a task's folder gives what starts in it (`<project>-<task>`, as the folder is
/// `<root>/<project>/<task>`): its own, so tasks' stacks of the same repository never take each other's containers, nor the
/// person's from their own checkout, which Compose names after the repository's folder. As Compose takes it: lower case,
/// letters, digits, dashes and underscores, from a letter or a digit. None where the folder names none.
pub fn compose_of(task_folder: &str) -> Option<String> {
    let parts: Vec<&str> = (task_folder.split(['\\', '/']))
        .filter(|part| !part.is_empty())
        .collect();
    let last = parts[parts.len().saturating_sub(2)..]
        .join("-")
        .to_lowercase();
    let name = BEFORE_A_NAME.replace_all(&NOT_COMPOSE.replace_all(&last, "-"), "");
    (!name.is_empty()).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::{Work, compose_of};

    #[test]
    fn a_piece_of_work_is_read_back_as_it_was_said() {
        for work in [Work::Task("t1"), Work::Coordinator("p1"), Work::Run("p1")] {
            assert_eq!(Work::of(&work.said()), Some(work));
        }
        assert_eq!(Work::of("althar"), None);
        assert_eq!(Work::of("task:"), None);
        assert_eq!(Work::of("task:t 1"), None);
        assert_eq!(Work::of("step:t1"), None);
    }

    #[test]
    fn a_tasks_stack_is_named_by_its_own_folder() {
        let name = |folder| compose_of(folder);
        assert_eq!(name("/w/Shop/Fix_it").as_deref(), Some("shop-fix_it"));
        assert_eq!(name(r"C:\w\My Shop\é1").as_deref(), Some("my-shop--1"));
        assert_eq!(name("/__/--"), None);
        assert_eq!(name("/"), None);
        assert_eq!(Work::Task("task_a").said(), "task:task_a");
        assert_eq!(Work::Coordinator("prj_a").said(), "coordinator:prj_a");
    }
}
