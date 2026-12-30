//! What an agent is told of a task's pull requests (packages/runtime/src/connections/codeHosts/pullRequestStanding.ts): the
//! facts the task's card is built from ([`super::pull_requests`]), in a few words for the list and a short section for
//! reading one task. Nothing here asks a host: what Althar last saw is said as last seen, and what it can't tell is said so,
//! not guessed.

use std::collections::HashSet;

use serde::Deserialize;
use serde_json::Value;

use crate::json::{is_true, text_or_none};

/// A pull request as last seen, and when its link was last updated.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Seen {
    /// As a card shows it (`ChangeSummary`).
    pub change: Value,
    pub seen_at: Option<String>,
    /// The host it is on; none where that can't be told.
    pub host: Option<On>,
}

/// A code host, and whether Althar is connected to it.
#[derive(Clone, Debug, Deserialize)]
pub struct On {
    pub name: String,
    pub connected: bool,
}

/// A repository merged into its default branch on this computer, with no pull request.
#[derive(Clone, Debug, Deserialize)]
pub struct MergedHere {
    pub name: String,
    pub branch: String,
    pub remote: Option<String>,
    pub ahead: i64,
}

/// A task's pull requests, and the repositories with work that is in neither a pull request nor merged.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct PullRequests {
    pub changes: Vec<Seen>,
    pub merged: Vec<MergedHere>,
    /// How many repositories hold work of the task that is neither merged nor in a pull request: it isn't done while any
    /// does.
    pub unmerged: usize,
    /// How many commits are on its branches after their last pull request merged or closed, in none yet (ADR-034).
    #[serde(default)]
    pub unshipped: usize,
    /// A Ship of the task is under way: what waits for it goes up as it ends, after its review where the plan has one.
    #[serde(default)]
    pub shipping: bool,
}

/// One said among a task's: whether it is of an earlier round of its repository's work.
struct Told<'a> {
    seen: &'a Seen,
    earlier: bool,
}

impl Seen {
    fn said(&self, key: &str) -> &str {
        text_or_none(&self.change, key).unwrap_or_default()
    }

    pub fn state(&self) -> &str {
        self.said("state")
    }

    fn is_open(&self) -> bool {
        self.state() == "open"
    }

    fn unpushed(&self) -> i64 {
        number(&self.change, "unpushed")
    }

    /// How its branch parted from it, where it did.
    fn diverged(&self) -> Option<&Value> {
        self.change.get("diverged").filter(|one| !one.is_null())
    }

    fn checks(&self) -> Option<&Value> {
        self.change.get("checks").filter(|one| !one.is_null())
    }

    /// The commits not on it yet go up with a Ship.
    fn waits_for_ship(&self) -> bool {
        (self.change.get("pushing")).is_some_and(|pushing| is_true(pushing, "ship"))
    }

    /// The repository it is in, by its folder here where known.
    fn repository(&self) -> &str {
        text_or_none(&self.change, "slug").unwrap_or_else(|| self.said("repository"))
    }
}

/// A number it says; none is 0.
fn number(of: &Value, key: &str) -> i64 {
    #[expect(clippy::cast_possible_truncation, reason = "they are counts")]
    let number = of.get(key).and_then(Value::as_f64).map(|it| it as i64);
    number.unwrap_or_default()
}

fn plural(count: i64, noun: &str) -> String {
    let s = if count == 1 { "" } else { "s" };
    format!("{count} {noun}{s}")
}

fn checks_words(seen: &Seen) -> Option<&'static str> {
    let checks = seen.checks().filter(|_| seen.is_open())?;
    match text_or_none(checks, "outcome") {
        Some("none") => None,
        Some("passed") => Some("checks passing"),
        Some("running") => Some("checks pending"),
        _ => Some("checks failing"),
    }
}

/// Why its state may not be today's: its host isn't connected or isn't known, nothing asks it for news, or it was closed,
/// which stops that (it can be reopened). A merged one doesn't change again.
fn stale_words(seen: &Seen) -> Option<String> {
    if seen.state() == "merged" {
        return None;
    }
    match &seen.host {
        None => Some("its host is not known".to_owned()),
        Some(host) if !host.connected => Some(format!("{} is not connected", host.name)),
        // Althar stops asking after it sees one closed, connected or not: a reopened one wouldn't show.
        _ if seen.state() == "closed" => Some("not watched since it closed".to_owned()),
        _ if !is_true(&seen.change, "listening") => Some("not being watched".to_owned()),
        _ => None,
    }
}

/// Who pushes the commits not on it yet: Ship, where they wait for it; Althar as its lead's turn ends, where the project
/// says so and nothing held them (ADR-072); else the person.
fn pushed_words(seen: &Seen, shipping: bool) -> String {
    if seen.waits_for_ship() {
        let when = if shipping {
            "which is under way: they go up as it ends"
        } else {
            "which sends them up after its review where the plan has one"
        };
        return format!(
            "they wait for Ship, {when}. Nothing else pushes them, the person's Push included."
        );
    }
    match seen.change.get("pushing") {
        None => "the person pushes them.".to_owned(),
        Some(pushing) => match text_or_none(pushing, "held") {
            None => "Althar pushes them as the lead's turn ends.".to_owned(),
            Some(held) => {
                format!("the person pushes them, since they didn't go up by themselves: {held}.")
            }
        },
    }
}

/// One in a few words: `PR #113 draft, checks passing, 2 unpushed`.
fn change_words(seen: &Seen, several: bool) -> String {
    let mut parts = vec![match seen.state() {
        "open" if is_true(&seen.change, "draft") => "draft".to_owned(),
        "open" => "ready for review".to_owned(),
        state => state.to_owned(),
    }];
    parts.extend(checks_words(seen).map(str::to_owned));
    if seen.is_open() && seen.unpushed() > 0 {
        let how = if seen.waits_for_ship() {
            "waiting for Ship"
        } else {
            "unpushed"
        };
        parts.push(format!("{} {how}", seen.unpushed()));
    }
    let short = seen.said("short");
    if seen.is_open() && seen.diverged().is_some() {
        parts.push(format!("diverged from {short}"));
    }
    parts.extend(stale_words(seen).map(|stale| format!("as last seen ({stale})")));
    let place = match seen.repository() {
        place if several && !place.is_empty() => format!("{place}: "),
        _ => String::new(),
    };
    let prefix = seen.said("prefix");
    let number = number(&seen.change, "number");
    format!("{place}{short} {prefix}{number} {}", parts.join(", "))
}

fn merged_words(merged: &MergedHere, several: bool) -> String {
    let place = if several {
        format!("{}: ", merged.name)
    } else {
        String::new()
    };
    let behind = match &merged.remote {
        Some(remote) if merged.ahead > 0 => {
            format!("; {} not on {remote} yet", plural(merged.ahead, "commit"))
        }
        _ => String::new(),
    };
    let branch = &merged.branch;
    format!("{place}merged locally into {branch}, no pull request{behind}")
}

fn unmerged_words(count: usize) -> String {
    let repositories = if count == 1 {
        "repository"
    } else {
        "repositories"
    };
    format!("{count} {repositories} with work not merged or in a pull request yet")
}

/// A task's in the order they're told: in each repository its latest (the open one, else the newest) first, then those of
/// its earlier rounds of work, newest first (ADR-034).
fn in_order(changes: &[Seen]) -> Vec<Told<'_>> {
    let mut repositories: Vec<(&str, Vec<&Seen>)> = Vec::new();
    for seen in changes {
        let place = seen.repository();
        match repositories.iter_mut().find(|(of, _)| *of == place) {
            Some((_, all)) => all.push(seen),
            None => repositories.push((place, vec![seen])),
        }
    }
    let each = repositories.into_iter().flat_map(|(_, all)| {
        let open = all.iter().position(|seen| seen.is_open());
        let latest = open.unwrap_or(all.len() - 1);
        let first = Told {
            seen: all[latest],
            earlier: false,
        };
        let earlier = (all.into_iter().enumerate().rev())
            .filter(move |(at, _)| *at != latest)
            .map(|(_, seen)| Told {
                seen,
                earlier: true,
            });
        std::iter::once(first).chain(earlier).collect::<Vec<_>>()
    });
    each.collect()
}

impl PullRequests {
    /// Its repositories with a pull request or merged here.
    fn repositories(&self) -> usize {
        let named: HashSet<&str> = self.changes.iter().map(Seen::repository).collect();
        named.len() + self.merged.len()
    }

    /// Everything they come to, for its line in the list; empty for a task with none.
    pub fn list_words(&self) -> String {
        let several = self.repositories() > 1;
        let changes = in_order(&self.changes).into_iter().map(|told| {
            let earlier = if told.earlier { "earlier " } else { "" };
            format!("{earlier}{}", change_words(told.seen, several))
        });
        let merged = self.merged.iter().map(|one| merged_words(one, several));
        let mut words: Vec<String> = changes.chain(merged).collect();
        if words.is_empty() {
            return String::new();
        }
        if self.unmerged > 0 {
            words.push(unmerged_words(self.unmerged));
        }
        if self.unshipped > 0 {
            let commits = plural(self.unshipped as i64, "commit");
            words.push(format!(
                "{commits} after its last pull request, in none yet"
            ));
        }
        words.join("; ")
    }

    /// Whether a task whose pull requests have all been merged is finished by it, so `ready` doesn't suggest it still waits
    /// on the person; not while any is open, while a repository's work is in none, when it has none, or when any is closed,
    /// which may have been reopened since without Althar seeing it.
    pub fn is_finished(&self) -> bool {
        if self.unmerged > 0 || self.unshipped > 0 {
            return false;
        }
        // Each repository by its latest: one closed before its next merged is history (ADR-034).
        let told = in_order(&self.changes);
        let mut latest = told.iter().filter(|told| !told.earlier);
        !(self.changes.is_empty() && self.merged.is_empty())
            && latest.all(|told| told.seen.state() == "merged")
    }

    /// Whether any of its work merged.
    pub fn has_merged(&self) -> bool {
        !self.merged.is_empty() || self.changes.iter().any(|seen| seen.state() == "merged")
    }

    /// The "Pull request" section of a task, for reading it; empty for a task with none.
    pub fn section_words(&self) -> String {
        let repositories = self.repositories();
        let several = repositories > 1;
        let changes = in_order(&self.changes).into_iter().map(|told| {
            let earlier = if told.earlier { "Earlier: " } else { "" };
            let section = change_section(told.seen, several, self.shipping);
            format!("{earlier}{section}")
        });
        let merged = self.merged.iter().map(|one| merged_words(one, several));
        let sections: Vec<String> = changes.chain(merged).collect();
        if sections.is_empty() {
            return String::new();
        }
        let s = if sections.len() > 1 { "s" } else { "" };
        let latest = if self.changes.len() > repositories {
            ", the latest first"
        } else {
            ""
        };
        let mut parts = vec![format!(
            "Pull request{s}{latest}:\n{}",
            sections.join("\n\n")
        )];
        if self.unmerged > 0 {
            let left = unmerged_words(self.unmerged);
            parts.push(format!("{left}: the task is not done."));
        }
        if self.unshipped > 0 {
            let (is, them) = match self.unshipped {
                1 => ("is", "it"),
                _ => ("are", "them"),
            };
            let commits = plural(self.unshipped as i64, "commit");
            parts.push(format!(
                "{commits} on the task's branch {is} after its last pull request, which merged or closed, and in none yet: the person opens a new pull request for {them} from the task, or leaves {them} out."
            ));
        }
        if self.is_finished() {
            let finished = "The task is finished (merged): nothing waits on the person.";
            parts.push(finished.to_owned());
        }
        parts.join("\n\n")
    }
}

fn check_section(seen: &Seen) -> Option<String> {
    if !seen.is_open() {
        return None;
    }
    let Some(checks) = seen.checks() else {
        return Some("Checks: not fetched yet.".to_owned());
    };
    let count = |key| number(checks, key);
    let (total, passed, running) = (count("total"), count("passed"), count("running"));
    let outcome = text_or_none(checks, "outcome").unwrap_or_default();
    if outcome == "none" || total == 0 {
        return Some("Checks: none reported.".to_owned());
    }
    Some(match outcome {
        "failed" => {
            let list = |key: &str| checks.get(key).and_then(Value::as_array);
            let named: Vec<&str> = (list("failing").into_iter().flatten())
                .filter_map(Value::as_str)
                .collect();
            let names = if named.is_empty() {
                (list("list").into_iter().flatten())
                    .filter(|one| text_or_none(one, "state") == Some("failed"))
                    .filter_map(|one| text_or_none(one, "name"))
                    .collect()
            } else {
                named
            };
            let names = match names.is_empty() {
                true => String::new(),
                false => format!(" ({})", names.join(", ")),
            };
            let pending = match running {
                0 => String::new(),
                running => format!(", {running} pending"),
            };
            format!("Checks: failing{names}; {passed} of {total} passed{pending}.")
        }
        "running" => {
            format!("Checks: pending ({running} of {total} still running; {passed} passed).")
        }
        _ => format!("Checks: passing ({passed} of {total})."),
    })
}

/// How the task's branch parted from it, so no plain push would be taken: rewritten here, or moved on there.
fn diverged_words(seen: &Seen) -> Option<String> {
    let (diverged, noun) = (seen.diverged()?, seen.said("noun"));
    if text_or_none(diverged, "kind") == Some("rewritten") {
        let local = plural(number(diverged, "local"), "commit");
        let there = plural(number(diverged, "onPullRequest"), "commit");
        return Some(format!(
            "The task's branch was rewritten since it was pushed: {local} in place of {there} on the {noun}, so it takes no plain push. The person has the lead merge what was pushed, from the task's card."
        ));
    }
    Some(format!(
        "The {noun} has commits pushed from elsewhere that the task's branch doesn't, so it takes no plain push. The person has the lead merge them in, from the task's card."
    ))
}

/// Whether it conflicts with the branch it merges into, as its host last said; not known where the host hasn't worked it
/// out, or doesn't say.
fn conflict_words(seen: &Seen) -> String {
    let target = text_or_none(&seen.change, "target").unwrap_or("the base");
    match seen.change.get("conflicts") {
        Some(Value::Bool(true)) => format!(
            "Conflicts with {target}, as its host says: it can't merge until {target} is merged into its branch and the conflict settled."
        ),
        Some(Value::Bool(false)) => format!("Conflicts with {target}: none, as its host says."),
        _ => format!("Conflicts with {target}: not known (its host hasn't said)."),
    }
}

fn change_section(seen: &Seen, several: bool, shipping: bool) -> String {
    let when = match &seen.seen_at {
        None => String::new(),
        Some(at) => format!("; last updated {at}"),
    };
    let title = match seen.said("title") {
        "" => String::new(),
        title => format!(": {title}"),
    };
    let mut lines = vec![format!("{}{title}", change_words(seen, several))];
    if !seen.said("url").is_empty() {
        lines.push(format!("URL: {}", seen.said("url")));
    }
    match seen.state() {
        "merged" => lines.push(format!("Merged{when}.")),
        "closed" => lines.push(format!(
            "Closed without merging{when}. Althar stopped watching it then, so it may have been reopened since."
        )),
        _ => {}
    }
    lines.extend(check_section(seen));
    if seen.is_open() {
        let unpushed = seen.unpushed();
        if unpushed > 0 {
            let (commits, noun) = (plural(unpushed, "commit"), seen.said("noun"));
            let are = if unpushed == 1 { "is" } else { "are" };
            let pushed = pushed_words(seen, shipping);
            lines.push(format!(
                "{commits} on the task's branch {are} not on the {noun} yet; {pushed}"
            ));
        }
        lines.extend(diverged_words(seen));
        lines.push(conflict_words(seen));
    }
    if let Some(stale) = stale_words(seen) {
        lines.push(format!(
            "Possibly out of date: {stale}, so this is as last seen."
        ));
    }
    lines.join("\n")
}
