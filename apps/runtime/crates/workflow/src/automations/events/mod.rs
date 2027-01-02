//! What happened for an automation that runs on an event (packages/runtime/src/workflow/tasks/automationEvents.ts): each look
//! reads the project's repositories on their code hosts, or its trackers, as they are now, and says each thing the event is so
//! of as a sighting, keyed by what it happened to and, where it can happen again to the same one, its version: a pull request
//! at its head, a branch's head, a comment. The automation keeps what it has seen (`automation_seen`) and runs on what it
//! hasn't; a condition that stops holding, where the look read everything, is let go, so it runs again once it holds again.
//! What the automation narrows its event to (`filters`) is part of what the event is so of. Nothing here starts anything.
//!
//! What Althar's own tasks opened is theirs to watch: a pull request one of them opened is no one else's to run on while it is
//! open. One it opened that merges or closes is, as anyone's is, but for one the automation's own runs opened: it never runs
//! on what it did (`own`), or it would start itself again without end.

mod branch;
mod filters;
mod hosts;
mod issues;
mod own;
mod pull_requests;
pub(super) mod reviewable;

use std::collections::{HashMap, HashSet};

use althar_connectors::dates::date_parse;
use althar_rt_place::connections::Connections;
use althar_rt_store::{ReadError, Reads};
use serde_json::Value;

use self::filters::{Compared, Filters};

/// Pages its first look reads at most, a hundred each, of open pull requests as of issues: read to the end, so what was so
/// before it was turned on isn't taken for new. Every look reads as many issues where no search finds the ones it is after:
/// whose label contains or matches something.
const FIRST_PAGES: usize = 10;

/// What it happens to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Every {
    PullRequestOpened,
    ReviewRequested,
    PullRequestPushed,
    ChecksFailed,
    PullRequestConflicted,
    PullRequestApproved,
    ChangesRequested,
    PullRequestCommented,
    Mentioned,
    PullRequestMerged,
    PullRequestClosed,
    BranchPushed,
    BranchChecksFailed,
    IssueOpened,
    IssueAssigned,
    IssueLabeled,
}

impl Every {
    pub(super) fn of(word: &str) -> Option<Self> {
        Some(match word {
            "pullRequestOpened" => Self::PullRequestOpened,
            "reviewRequested" => Self::ReviewRequested,
            "pullRequestPushed" => Self::PullRequestPushed,
            "checksFailed" => Self::ChecksFailed,
            "pullRequestConflicted" => Self::PullRequestConflicted,
            "pullRequestApproved" => Self::PullRequestApproved,
            "changesRequested" => Self::ChangesRequested,
            "pullRequestCommented" => Self::PullRequestCommented,
            "mentioned" => Self::Mentioned,
            "pullRequestMerged" => Self::PullRequestMerged,
            "pullRequestClosed" => Self::PullRequestClosed,
            "branchPushed" => Self::BranchPushed,
            "branchChecksFailed" => Self::BranchChecksFailed,
            "issueOpened" => Self::IssueOpened,
            "issueAssigned" => Self::IssueAssigned,
            "issueLabeled" => Self::IssueLabeled,
            _ => return None,
        })
    }

    /// Whether it happens to a pull request, which a review can take.
    pub(super) const fn is_of_pull_request(self) -> bool {
        !self.is_of_branch() && !self.is_of_issue()
    }

    const fn is_of_branch(self) -> bool {
        matches!(self, Self::BranchPushed | Self::BranchChecksFailed)
    }

    const fn is_of_issue(self) -> bool {
        matches!(
            self,
            Self::IssueOpened | Self::IssueAssigned | Self::IssueLabeled
        )
    }
}

/// An event an automation runs on, narrowed as it says.
pub(super) struct Event {
    every: Every,
    only: Filters,
    /// The label an issue comes to have, as it is written, and how it is compared.
    label: (String, Compared),
}

impl Event {
    /// A schedule's; none where it is a time.
    pub(super) fn of(schedule: &Value) -> Option<Self> {
        let label = schedule["label"].as_str().unwrap_or_default();
        Some(Self {
            every: Every::of(schedule["every"].as_str()?)?,
            only: Filters::of(schedule),
            label: (
                althar_kit::js::trim(label).to_owned(),
                Compared::of(schedule["match"].as_str(), label),
            ),
        })
    }
}

/// Something that happened, as a look sights it.
#[derive(Clone, Debug, Default)]
pub(super) struct Sighting {
    /// What it happened to and, where it can happen to it again, its version: what the automation keeps as seen.
    pub(super) key: String,
    /// Its page; empty where it has none.
    pub(super) url: String,
    /// How a review of it is asked for: by its number where the project has one repository on a host, else by its link.
    pub(super) named: String,
    /// The head its latest review saw, where this is what was pushed after it.
    pub(super) since: Option<String>,
    /// What it happened to, in a few words, as its run's history names it: `#12 Fix the login`, `DEV-3 Broken export`.
    pub(super) title: String,
    /// A pull request's head as its listing gave it.
    pub(super) head: Option<String>,
    /// When it happened, as near as the look can tell: the oldest runs first.
    pub(super) at: String,
    /// What happened, in a sentence, for its run's brief: the words of others in it are quoted, never instructions.
    pub(super) said: String,
    /// The automation's own run did it: seen, and never run on.
    pub(super) is_own: bool,
    /// When it can have come to be so at the latest, where that is known: one so by the time the automation was turned on was
    /// so already, though its first look didn't read as far.
    pub(super) by: Option<String>,
}

/// A pull request whose comments a look read, and what it found there: read, once all of it was seen or run on.
#[derive(Debug)]
pub(super) struct ReadThrough {
    pub(super) on: String,
    pub(super) found: Vec<String>,
}

/// What a look sighted.
#[derive(Debug, Default)]
pub(super) struct Sighted {
    pub(super) sightings: Vec<Sighting>,
    /// Every place it read was read to its end, so what it didn't sight isn't so.
    pub(super) is_whole: bool,
    /// Why some of it couldn't be read.
    pub(super) failed: Vec<String>,
    /// Every failure was the network's or the host's limit, which pass by themselves.
    pub(super) is_passing: bool,
    pub(super) read: Vec<ReadThrough>,
}

/// Why a look couldn't look, and whether that passes by itself.
#[derive(Debug)]
pub(super) struct Unsighted {
    pub(super) why: String,
    pub(super) is_passing: bool,
}

/// What a look goes by.
pub(super) struct LookAt {
    pub(super) automation_id: String,
    pub(super) project_id: String,
    /// When the automation was turned on.
    pub(super) since: String,
    /// When each pull request's comments were last read with all found there seen or run on (`ReadThrough::on`).
    pub(super) read: HashMap<String, i64>,
    /// What it sights is only kept as so already: what it can't read to be sure of is taken as so too.
    pub(super) is_first: bool,
    /// The keys it has seen: what it wouldn't run on costs no call to learn more of.
    pub(super) seen: HashSet<String>,
}

/// What a look reads.
#[derive(Clone, Copy)]
pub(super) struct Around<'a> {
    pub(super) reads: &'a Reads,
    pub(super) connections: &'a Connections,
}

/// What a part of a look found, and whether it was read to its end.
#[derive(Default)]
struct Found {
    sightings: Vec<Sighting>,
    is_whole: bool,
    read: Vec<ReadThrough>,
}

/// A time as its milliseconds: hosts and trackers write theirs each their own way, with an offset or none, with
/// milliseconds or none.
pub(super) fn time_of(iso: &str) -> i64 {
    date_parse(iso).unwrap_or(i64::MIN)
}

/// A commit as a line says it: its first characters.
fn short(sha: &str, length: usize) -> &str {
    sha.get(..length).unwrap_or(sha)
}

/// What a look sights for an automation's event, on the project's repositories or its trackers.
pub(super) async fn sight(
    around: Around<'_>,
    event: &Event,
    at: &LookAt,
) -> Result<Result<Sighted, Unsighted>, ReadError> {
    if event.every.is_of_issue() {
        issues::on_trackers(around, event, at).await
    } else {
        hosts::on_hosts(around, event, at).await
    }
}
