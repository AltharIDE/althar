//! Where a task's repositories stand, as git says: what changed, what isn't committed and its commits, and whether each
//! branch is published.

use std::path::Path;

use althar_git::Git;
use althar_git::remotes::PUSHED;
use althar_kit::js::{length, patterns, slice_to};

use super::read::Change;
use crate::briefs::parts::short;
use crate::state::thread::{TaskRepository, TaskThread, Why};

/// How much of what git says a brief carries, in characters.
const SAID_AT_MOST: usize = 4_000;

patterns! {
    // A remote's copy of a branch, up to the branch's name.
    REMOTES_COPY = new(r"^refs/remotes/[^/]+/");
}

/// What of the task's work git says, by repository where there are several; none where there is nothing of it to say.
#[derive(Default)]
pub struct Stands {
    pub commits: Option<String>,
    pub changed: Option<String>,
    pub status: Option<String>,
}

fn cap(text: String) -> String {
    if length(&text) > SAID_AT_MOST {
        format!("{}\n…", slice_to(&text, SAID_AT_MOST))
    } else {
        text
    }
}

/// Where each repository stands, by name where there are several; nothing after a compaction, which the agent knows.
pub async fn stand(git: &Git, thread: &TaskThread, why: &Why) -> Stands {
    if *why == Why::Compaction {
        return Stands::default();
    }
    let several = thread.repositories.len() > 1;
    let (mut commits, mut changed, mut status) = (Vec::new(), Vec::new(), Vec::new());
    for repository in &thread.repositories {
        let worktree = Path::new(&repository.worktree);
        let named = |said: Result<String, _>| {
            let said: String = said.unwrap_or_default();
            match (several, said.is_empty()) {
                (_, true) => None,
                (true, false) => Some(format!("{}:\n{said}", repository.name)),
                (false, false) => Some(said),
            }
        };
        if let Some(base) = &repository.base_commit {
            changed.extend(named(git.git(worktree, ["diff", "--stat", base]).await));
        }
        status.extend(named(
            git.looking().git(worktree, ["status", "--short"]).await,
        ));
        if let (Some(base), false) = (&repository.base_commit, *why == Why::Start) {
            let range = format!("{base}..HEAD");
            commits.extend(named(
                git.git(worktree, ["log", "--oneline", "-20", &range]).await,
            ));
        }
    }
    let said = |of: Vec<String>| (!of.is_empty()).then(|| cap(of.join("\n")));
    Stands {
        commits: said(commits),
        changed: said(changed),
        status: said(status),
    }
}

/// Whether a branch is published, as Althar knows it, not as an unfetched remote says: its pull request's head, else what
/// Althar pushed of it or a remote's copy of it here. None of these says it was never pushed, so nothing here allows
/// rewriting it.
pub async fn published(
    git: &Git,
    repository: &TaskRepository,
    change: Option<&Change>,
    several: bool,
) -> Option<String> {
    // With no branch yet, nothing of it is anywhere else.
    if !repository.branched {
        return None;
    }
    let (name, branch) = (&repository.name, &repository.branch);
    let named = if several {
        format!("{name}'s branch {branch}")
    } else {
        format!("the branch {branch}")
    };
    let first = named.chars().next().map(char::to_uppercase);
    let capital: String = first
        .into_iter()
        .flatten()
        .chain(named.chars().skip(1))
        .collect();
    if let Some(Change { url, at }) = change {
        let at = at
            .as_ref()
            .map_or_else(String::new, |at| format!(" at {}", slice_to(at, 12)));
        return Some(format!(
            "{capital} is published: its pull request, {url}, has it{at}."
        ));
    }
    let format = "--format=%(refname) %(objectname)";
    let listed = git.git(
        Path::new(&repository.worktree),
        ["for-each-ref", format, "refs/remotes", PUSHED],
    );
    let Ok(listed) = listed.await else {
        // Git couldn't say: unknown is taken as published, so nothing here allows rewriting it.
        return Some(format!(
            "Althar can't tell whether {named} is published: take it that it is."
        ));
    };
    let refs = || listed.lines().filter_map(|line| line.split_once(' '));
    let own = format!("{PUSHED}{branch}");
    if let Some((_, commit)) = refs().find(|(name, _)| *name == own) {
        return Some(format!(
            "{capital} is published: Althar pushed it, at {}.",
            short(commit)
        ));
    }
    let copy = refs().find(|(name, _)| {
        (REMOTES_COPY.find(name)).is_some_and(|(_, end)| name.get(end..) == Some(branch))
    });
    Some(match copy {
        None => format!(
            "{capital} isn't on any remote Althar knows of, but it may still have been pushed some other way."
        ),
        Some((name, commit)) => {
            let name = name.strip_prefix("refs/remotes/").unwrap_or(name);
            format!(
                "{capital} is published: {name} has it at {}.",
                short(commit)
            )
        }
    })
}
