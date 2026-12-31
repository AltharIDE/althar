//! What is said of a task's folder on its worker, in words to show (`behindWords` and its like,
//! packages/runtime/src/api/workerWorkspace/execution.ts). A worker is named as the person named it.

use std::sync::LazyLock;

use althar_kit::js::pattern::Pattern;
use althar_kit::js::{is_space, length, slice_to, trim};

use super::Execution;
use super::folders::FetchesFrom;

/// Why the workspace's copy of a task may lack work done on its worker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Behind {
    /// Its worker went offline before its last changes came back.
    Offline,
    /// It is kept there while the worker isn't connected, and comes back once it is.
    Kept,
    /// Its worker stopped keeping it.
    Lost,
    /// It was let go while its worker was away.
    Stopped,
}

/// A worker, named to go in a sentence, or to start one.
#[derive(Clone, Debug)]
pub(super) struct Name(Option<String>);

impl Name {
    /// Why it can't fetch a repository from its code host, in sentences: what git said there, and how to sign it in (`cantFetch`,
    /// packages/words/src/en/errors/work.ts).
    pub fn cant_fetch(&self, from: &FetchesFrom, problem: &str) -> String {
        let place = from.host.as_ref().map_or_else(
            || from.repository.clone(),
            |host| format!("{} from {host}", from.repository),
        );
        let said = trim(problem.trim_end_matches(|c: char| c == '.' || is_space(c)));
        let why = match said {
            "" => ".".to_owned(),
            said => format!(": {said}."),
        };
        let fix = match from.sign_in.as_slice() {
            [] => "Sign its git in to the code host there, with a credential helper or an SSH key the host accepts.".to_owned(),
            commands => format!("Sign its git in there: run {}.", commands.join(", then ")),
        };
        format!("{} can’t fetch {place}{why} {fix}", self.starts())
    }

    /// To start a sentence.
    pub fn starts(&self) -> &str {
        self.0.as_deref().unwrap_or("The worker")
    }

    /// To go in one.
    pub fn goes(&self) -> &str {
        self.0.as_deref().unwrap_or("the worker")
    }

    pub fn is_stopping(&self) -> String {
        format!(
            "{} isn’t connected, so what runs in the task’s folder there stops once it’s back. What wasn’t pushed from there doesn’t come into the task.",
            self.starts()
        )
    }

    /// What the workspace's copy of a task is, where its folder on its worker ended or is away.
    pub fn behind(&self, why: Behind) -> String {
        let name = self.starts();
        match why {
            Behind::Offline => format!(
                "{name} went offline, and what was done in the task’s folder there since its branch was last pushed went with it. The task’s branch is as it was last pushed."
            ),
            Behind::Stopped => format!(
                "{name} wasn’t connected as the task’s folder there was let go, so what wasn’t pushed from there didn’t come into the task."
            ),
            Behind::Kept => format!(
                "{name} isn’t connected. It keeps the task’s folder there, with what was done since its branch was last pushed, which goes up once it’s back."
            ),
            Behind::Lost => format!(
                "{name} stopped keeping the task’s folder before the workspace could take it up again, so what wasn’t pushed from there went with it."
            ),
        }
    }

    /// A task's last changes on its worker that haven't come back yet, and why: they stay there until they do.
    pub fn short(&self, why: &str) -> String {
        format!(
            "{} came back without the task’s folder, and its last changes there haven’t come back yet: {why} They stay on {}, and come back as it reconnects.",
            self.starts(),
            self.goes()
        )
    }

    /// A task's last changes on its worker, kept beside its checkout here, which had moved on meanwhile.
    pub fn aside(&self, at: &str) -> String {
        format!(
            "{} came back without the task’s folder, and the task’s checkout here had changed meanwhile, so its last changes there are kept beside it, at {at} in its repository.",
            self.starts()
        )
    }

    /// Why nothing starts in a folder moving off its worker.
    pub fn is_moving(&self) -> String {
        format!(
            "This task is moving off {}: it carries on where it goes.",
            self.goes()
        )
    }
}

impl Execution {
    pub(super) fn name_of(&self, worker_id: &str) -> Name {
        let workers = self.open().and_then(|open| open.workers().ok());
        let mut workers = workers.unwrap_or_default().into_iter();
        let worker = workers.find(|one| one.worker_id == worker_id);
        Name(worker.and_then(|one| one.name))
    }
}

/// What git said of a push that didn't go, as the host said it where it did: its own lines, not its progress.
pub(super) fn git_said(said: &str) -> String {
    static OWN: LazyLock<Pattern> =
        LazyLock::new(|| Pattern::new(r"^(?:fatal:|error:|remote:|!|hint: Updates were rejected)"));
    static EMPTY: LazyLock<Pattern> = LazyLock::new(|| Pattern::new(r"^remote:\s*$"));
    let lines = || {
        said.split('\n')
            .map(|line| line.strip_suffix('\r').unwrap_or(line))
    };
    let own = lines().map(trim);
    let own: Vec<&str> = own
        .filter(|line| OWN.test(line) && !EMPTY.test(line))
        .collect();
    let shown = if own.is_empty() {
        let any: Vec<&str> = lines().filter(|line| !trim(line).is_empty()).collect();
        any[any.len().saturating_sub(3)..].join(" ")
    } else {
        own.join(" ")
    };
    match length(&shown) > 600 {
        true => format!("{}…", slice_to(&shown, 599)),
        false => shown,
    }
}

#[cfg(test)]
mod tests {
    use super::git_said;

    #[test]
    fn a_push_refused_is_said_in_gits_own_lines() {
        let said = "Enumerating objects: 5\r\nremote: \nremote: Permission denied\r\n ! [remote rejected] main\nerror: failed to push\n";
        assert_eq!(
            git_said(said),
            "remote: Permission denied ! [remote rejected] main error: failed to push"
        );
        assert_eq!(git_said("one\ntwo\n\nthree\nfour\n"), "two three four");
        let long = git_said(&format!("fatal: {}", "x".repeat(700)));
        assert_eq!((long.chars().count(), long.ends_with('…')), (600, true));
    }
}
