//! Where a project's Run runs, and what runs there (the renderer's `Runs.tsx`, the parts of it that are no component):
//! the default branch, a task's worktree, or a branch or pull request the remote has, which Althar fetches as it runs, in
//! a copy of its own (ADR-066). A branch picked is the project's Work toward too (ADR-093): what new tasks work toward,
//! and what Run's own place runs a copy of; a task or a pull request is only where Run runs. A run going on the old
//! branch keeps going there until it stops.

use std::collections::{BTreeSet, HashMap};
use std::sync::LazyLock;

use althar_contract::{Launch, OfferedRefs, ProjectRepository, RunProjectPayload, Runnable};
use althar_words::words;
use jiff::Timestamp;
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::features::project::worker_placement::worker_name_of;
use crate::shared::words::{ago, running};

/// How long a run that hasn't said where it answers is taken as starting, in milliseconds; after, as running with no
/// address, as an app's window.
pub const STARTING_FOR: i64 = 10_000;

/// Something to run on from the remote: an open pull request, or a branch (the kit's `BranchChoice`, as data has it).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum BranchChoice {
    Pull {
        number: u64,
        /// As its host writes it: PR #12, MR !12.
        name: String,
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        author: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        draft: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fork: Option<bool>,
        /// Its repository, where the project has several.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        repository: Option<String>,
    },
    Branch {
        branch: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        repository: Option<String>,
    },
}

impl BranchChoice {
    pub fn repository(&self) -> Option<&str> {
        match self {
            BranchChoice::Pull { repository, .. } | BranchChoice::Branch { repository, .. } => {
                repository.as_deref()
            }
        }
    }

    /// One choice's key, among the rest: the key of the place it becomes.
    pub fn key(&self) -> String {
        let repository = self.repository().unwrap_or_default();
        match self {
            BranchChoice::Pull { number, .. } => format!("{repository}:#{number}"),
            BranchChoice::Branch { branch, .. } => format!("{repository}:{branch}"),
        }
    }

    /// The same pull request or branch, whatever repository either says: a run's place says none.
    fn same(&self, other: &BranchChoice) -> bool {
        if let (Some(a), Some(b)) = (self.repository(), other.repository())
            && a != b
        {
            return false;
        }
        match (self, other) {
            (BranchChoice::Pull { number: a, .. }, BranchChoice::Pull { number: b, .. }) => a == b,
            (BranchChoice::Branch { branch: a, .. }, BranchChoice::Branch { branch: b, .. }) => {
                a == b
            }
            _ => false,
        }
    }

    /// As a run of it is asked for.
    pub fn on(&self, payload: RunProjectPayload) -> RunProjectPayload {
        let repository = self.repository().map(str::to_owned);
        match self {
            BranchChoice::Pull { number, .. } => RunProjectPayload {
                pull_request: Some(number.to_string()),
                repository,
                ..payload
            },
            BranchChoice::Branch { branch, .. } => RunProjectPayload {
                branch: Some(branch.clone()),
                repository,
                ..payload
            },
        }
    }
}

/// What a place is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlaceKind {
    Main,
    Task,
    Pull,
    Branch,
}

/// Where Run runs (the kit's `RunPlace`, as data has it, and as the window keeps the one picked).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunPlace {
    /// `main`, `task:<id>`, or a choice's key.
    pub key: String,
    pub kind: PlaceKind,
    /// The default branch's name, a task's title, a pull request's number (PR #12), a branch.
    pub label: String,
    /// Quieter, after it: a pull request's title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// What runs there now, by name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running: Option<Vec<String>>,
    /// What failed there, in a few words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<String>,
    /// The choice it is, for a pull request or branch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choice: Option<BranchChoice>,
    /// Its label sums up several repositories' branches, not one branch's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub several: Option<bool>,
}

const MAIN: &str = "main";

impl RunPlace {
    fn new(key: impl Into<String>, kind: PlaceKind, label: impl Into<String>) -> RunPlace {
        RunPlace {
            key: key.into(),
            kind,
            label: label.into(),
            detail: None,
            running: None,
            failed: None,
            choice: None,
            several: None,
        }
    }

    /// The default branch, where the project's Run runs until another place is picked.
    pub fn main() -> RunPlace {
        RunPlace::new(MAIN, PlaceKind::Main, MAIN)
    }

    /// A task's worktree.
    pub fn task(id: &str, title: &str) -> RunPlace {
        RunPlace::new(format!("task:{id}"), PlaceKind::Task, title)
    }

    /// The task whose worktree it is.
    pub fn task_id(&self) -> Option<&str> {
        (self.kind == PlaceKind::Task)
            .then(|| self.key.strip_prefix("task:"))
            .flatten()
    }

    /// The same place, or the same pull request or branch.
    pub fn same(&self, other: &RunPlace) -> bool {
        self.key == other.key
            || matches!((&self.choice, &other.choice), (Some(a), Some(b)) if a.same(b))
    }
}

/// The branch a repository's Run copies: the one its project works toward in it, else its default.
pub fn branch_of(one: &ProjectRepository) -> &str {
    one.work_toward
        .as_deref()
        .or(one.default_branch.as_deref())
        .unwrap_or(MAIN)
}

/// The default branch of a repository.
pub fn default_of(one: &ProjectRepository) -> &str {
    one.default_branch.as_deref().unwrap_or(MAIN)
}

/// It runs a copy of the default branch, or of what the project works toward.
fn on_main(launch: &Launch) -> bool {
    launch.task_id.is_none() && launch.branch.is_none()
}

/// Where a run with no task runs, by name. While one runs there, the branch its copy is of, as it says: the copy stays as
/// it was until nothing runs there, even where Work toward has moved since. Otherwise the branch the project works toward
/// (ADR-093), which the next run copies, else its default branch; with repositories that go different ways, a sum of them
/// (the one moved off its default, and how many stay).
pub fn main_of(repositories: &[ProjectRepository], launches: &[Launch]) -> RunPlace {
    let names: BTreeSet<&str> = repositories.iter().map(branch_of).collect();
    if names.len() <= 1 {
        let running = launches
            .iter()
            .find(|launch| on_main(launch) && launch.ended.is_none())
            .map(|launch| launch.r#where.as_str());
        let label = running.or(names.first().copied()).unwrap_or(MAIN);
        return RunPlace {
            label: label.to_owned(),
            ..RunPlace::main()
        };
    }
    // Repositories that go different ways: no one branch is the word. Those moved off their defaults are said by name.
    let said = &words().app.projects.runs_mix;
    let moved: Vec<&ProjectRepository> = repositories
        .iter()
        .filter(|one| one.work_toward.is_some() && one.work_toward != one.default_branch)
        .collect();
    let rest = (repositories.len() - moved.len()) as f64;
    let label = match moved.as_slice() {
        [] => said.defaults.to_owned(),
        [first] => said.one(&first.name, branch_of(first), rest),
        all if rest == 0. => said.all(all.len() as f64),
        all => said.several(all.len() as f64, rest),
    };
    RunPlace {
        label,
        several: Some(true),
        ..RunPlace::main()
    }
}

/// A pull request's number in what a run of it was fetched as: PR #12 · feature/x, MR !12.
fn pull_number(label: &str) -> Option<u64> {
    static PULL: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(?:\S+ )?[#!](\d+)(?: · |$)").expect("a pattern"));
    PULL.captures(label)?.get(1)?.as_str().parse().ok()
}

/// Whether a run is at a place: the default branch's, a task's, or one fetched of that pull request or branch. A run
/// doesn't say its repository, so where the project has several, `repository` is its runnable's: a branch of the same name
/// in another repository is another place.
pub fn runs_at(launch: &Launch, place: &RunPlace, repository: Option<&str>) -> bool {
    match place.kind {
        PlaceKind::Main => return on_main(launch),
        PlaceKind::Task => return launch.task_id.as_deref() == place.task_id(),
        PlaceKind::Pull | PlaceKind::Branch => {}
    }
    let (None, Some(branch), Some(choice)) = (&launch.task_id, &launch.branch, &place.choice)
    else {
        return false;
    };
    if let (Some(own), Some(chosen)) = (repository, choice.repository())
        && own != chosen
    {
        return false;
    }
    match choice {
        BranchChoice::Pull { number, .. } => pull_number(branch) == Some(*number),
        BranchChoice::Branch { branch: chosen, .. } => {
            pull_number(branch).is_none() && branch == chosen
        }
    }
}

/// The place a run is at, from what it says of itself, and the repository of its runnable where the project has several.
pub fn place_of_launch(launch: &Launch, repository: Option<&str>) -> RunPlace {
    if let Some(task_id) = &launch.task_id {
        return RunPlace::task(task_id, &launch.r#where);
    }
    let Some(branch) = &launch.branch else {
        return RunPlace::main();
    };
    let repository = repository.map(str::to_owned);
    let (kind, label, detail, choice) = match pull_number(branch) {
        None => (
            PlaceKind::Branch,
            branch.clone(),
            None,
            BranchChoice::Branch {
                branch: branch.clone(),
                repository,
            },
        ),
        Some(number) => {
            let (name, of) = match branch.split_once(" · ") {
                Some((name, of)) => (name, Some(of.to_owned())),
                None => (branch.as_str(), None),
            };
            let choice = BranchChoice::Pull {
                number,
                name: name.to_owned(),
                title: of.clone().unwrap_or_else(|| name.to_owned()),
                branch: of.clone(),
                author: None,
                draft: None,
                fork: None,
                repository,
            };
            (PlaceKind::Pull, name.to_owned(), of, choice)
        }
    };
    RunPlace {
        detail,
        choice: Some(choice.clone()),
        ..RunPlace::new(choice.key(), kind, label)
    }
}

/// A run asked for, until the runtime says it: fetching a branch or pull request, or what went wrong with that; or a press
/// before the runtime says a run exists.
#[derive(Clone, Debug, PartialEq)]
pub enum Attempt {
    Fetching,
    Starting {
        /// The runs there were when it was pressed, which a launch it hasn't seen replaces.
        seen: Vec<String>,
        token: u64,
        runnable_id: String,
        place: Box<RunPlace>,
    },
    Unfetched {
        why: String,
        at: String,
    },
}

/// Each run asked for, by its place and what it runs.
pub type Attempts = HashMap<String, Attempt>;

/// An attempt's key: the place and what it runs.
pub fn attempt_key(place: &RunPlace, runnable_id: &str) -> String {
    format!("{}\n{runnable_id}", place.key)
}

/// A run as the button says it: fetching, starting, up where it answers, or how it ended by itself; a stopped one is
/// gone.
#[derive(Clone, Debug, PartialEq)]
pub enum TargetRun {
    Fetching,
    Unfetched {
        why: String,
        since: String,
    },
    /// `pending`: no launch yet, so nothing to stop until there is.
    Starting {
        pending: bool,
    },
    Running {
        url: Option<String>,
        /// The worker it runs on, by name.
        on: Option<String>,
        since: String,
    },
    Ended {
        code: Option<f64>,
        since: String,
    },
}

/// What the project runs at a place, with its run there.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub id: String,
    pub name: Option<String>,
    pub command: String,
    /// Who said to run it, as data names it.
    pub from: String,
    pub run: Option<TargetRun>,
}

/// Where a run answers, as it is said: the address without its scheme or a bare trailing slash. A run on a worker answers
/// at an address of Althar's own that says nothing, so it says where it answers there: its port by the worker's name,
/// `hermes-box:5173`.
pub fn address_of(url: &str, shown: Option<&str>) -> String {
    static PREVIEW: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^althar-preview://proc_[a-f0-9]{32}\.proj_[a-f0-9]{32}(?:[/?#]|$)")
            .expect("a pattern")
    });
    if PREVIEW.is_match(url) {
        return shown
            .unwrap_or(words().app.shared.running.preview)
            .to_owned();
    }
    let bare = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    bare.strip_suffix('/').unwrap_or(bare).to_owned()
}

fn run_of(launch: &Launch, now: &str) -> TargetRun {
    let at = |iso: &str| iso.parse::<Timestamp>().unwrap_or_default();
    let on = launch
        .worker_id
        .as_deref()
        .map(|worker| worker_name_of(worker, None));
    if let Some(ended) = &launch.ended {
        return TargetRun::Ended {
            code: ended.code.map(|code| code.0),
            since: ago(&ended.at, at(now)),
        };
    }
    let ran = at(now).as_millisecond() - at(&launch.started_at).as_millisecond();
    if launch.url.is_none() && ran < STARTING_FOR {
        return TargetRun::Starting { pending: false };
    }
    TargetRun::Running {
        url: launch
            .url
            .as_deref()
            .map(|url| address_of(url, launch.shown.as_deref())),
        on,
        since: running(&launch.started_at, now),
    }
}

/// The runs of `one` at a place, oldest first.
pub fn runs_of<'a>(launches: &'a [Launch], one: &Runnable, place: &RunPlace) -> Vec<&'a Launch> {
    launches
        .iter()
        .filter(|launch| {
            launch.runnable_id.as_deref() == Some(&one.id)
                && runs_at(launch, place, Some(&one.repository))
        })
        .collect()
}

/// What the project runs at a place, each with its run there: one fetching or that couldn't be, else the one going, else
/// the last.
pub fn targets_of(
    runnables: &[Runnable],
    launches: &[Launch],
    place: &RunPlace,
    now: &str,
    attempts: &Attempts,
) -> Vec<Target> {
    // A pull request or branch is one repository's: only what that repository runs can run there.
    let only = place.choice.as_ref().and_then(BranchChoice::repository);
    runnables
        .iter()
        .filter(|one| only.is_none_or(|only| one.repository == only))
        .map(|one| {
            let mine = runs_of(launches, one, place);
            let going = mine.iter().find(|launch| launch.ended.is_none());
            let here = going.or(mine.last()).copied();
            let run = match attempts.get(&attempt_key(place, &one.id)) {
                Some(Attempt::Fetching) => Some(TargetRun::Fetching),
                Some(Attempt::Unfetched { why, at }) => Some(TargetRun::Unfetched {
                    why: why.clone(),
                    since: ago(at, now.parse().unwrap_or_default()),
                }),
                Some(Attempt::Starting { seen, .. })
                    if here.is_none_or(|here| seen.contains(&here.id)) =>
                {
                    Some(TargetRun::Starting { pending: true })
                }
                _ => here.map(|here| run_of(here, now)),
            };
            Target {
                id: one.id.clone(),
                name: one.name.clone(),
                command: one.command.clone(),
                from: one.from.as_str().to_owned(),
                run,
            }
        })
        .collect()
}

/// What one of what the project runs is called: its name, else its command.
fn name_of<'a>(runnables: &'a [Runnable], id: Option<&str>) -> &'a str {
    runnables
        .iter()
        .find(|one| Some(one.id.as_str()) == id)
        .map_or("", |one| one.name.as_deref().unwrap_or(&one.command))
}

/// A run's repository, by its runnable's.
pub fn repository_of<'a>(runnables: &'a [Runnable], launch: &Launch) -> Option<&'a str> {
    runnables
        .iter()
        .find(|one| Some(&one.id) == launch.runnable_id.as_ref())
        .map(|one| one.repository.as_str())
}

/// What runs at a place, and what failed there, as the switcher says it.
pub fn said_at(
    place: &RunPlace,
    runnables: &[Runnable],
    launches: &[Launch],
    attempts: &Attempts,
    several: bool,
) -> RunPlace {
    let t = &words().app.projects.runs;
    let here: Vec<&Launch> = launches
        .iter()
        .filter(|launch| {
            let own = several.then(|| repository_of(runnables, launch)).flatten();
            runs_at(launch, place, own)
        })
        .collect();
    let named = |launch: &Launch| name_of(runnables, launch.runnable_id.as_deref());
    let mut failed: Vec<String> = here
        .iter()
        .filter_map(|launch| {
            let code = launch.ended.as_ref()?.code.map(|code| code.0);
            (code != Some(0.)).then(|| t.exited(named(launch), code))
        })
        .collect();
    failed.extend(
        runnables
            .iter()
            .filter(|one| {
                let attempt = attempts.get(&attempt_key(place, &one.id));
                matches!(attempt, Some(Attempt::Unfetched { .. }))
            })
            .map(|one| t.unfetched(name_of(runnables, Some(&one.id)))),
    );
    let live: Vec<String> = here
        .iter()
        .filter(|launch| launch.ended.is_none())
        .map(|launch| named(launch).to_owned())
        .collect();
    RunPlace {
        running: (!live.is_empty()).then_some(live),
        failed: match failed.len() {
            0 => None,
            1 => failed.pop(),
            many => Some(t.failed(many as f64)),
        },
        ..place.clone()
    }
}

/// What the repositories offer, as the picker lists it: each one's pull requests, then its branches, saying which
/// repository where there are several.
pub fn choices_of(offered: &[OfferedRefs]) -> Vec<BranchChoice> {
    let several = offered.len() > 1;
    let of = |one: &OfferedRefs| several.then(|| one.repository.clone());
    let pulls = offered.iter().flat_map(|one| {
        one.pull_requests
            .iter()
            .map(move |pull| BranchChoice::Pull {
                number: pull.number.0 as u64,
                name: pull.name.clone(),
                title: pull.title.clone(),
                branch: Some(pull.branch.clone()),
                author: pull.author.clone(),
                draft: Some(pull.draft),
                fork: Some(pull.fork),
                repository: of(one),
            })
    });
    let branches = offered.iter().flat_map(|one| {
        one.branches.iter().map(move |branch| BranchChoice::Branch {
            branch: branch.clone(),
            repository: of(one),
        })
    });
    pulls.chain(branches).collect()
}

/// Words worth searching the host for: a few letters, not a number, which runs that pull request as it is.
pub fn searchable(typed: &str) -> bool {
    let number = typed.strip_prefix(['#', '!']).unwrap_or(typed);
    let is_number = !number.is_empty() && number.chars().all(|one| one.is_ascii_digit());
    typed.encode_utf16().count() >= 2 && !is_number
}
