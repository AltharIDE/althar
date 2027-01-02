//! The descriptions a lead gives the task's pull requests as its step ends (`descriptionsOf` and `undescribedOf`,
//! packages/runtime/src/workflow/runs/runTools.ts): each by the slug of the repository it is for.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use althar_kit::js::trim;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_rt_place::code_hosts::descriptions::Undescribed;
use althar_rt_place::policy::conventions::conventions_at;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};

use super::{Tools, refuses};
use crate::changes::Unshipped;
use crate::runs::worktrees::Tree;

/// How many threads' descriptions are kept between a call sent back and the next.
const GIVEN_KEPT: usize = 64;

/// Descriptions, by repository's slug, in the order they came.
pub(super) type Described = Vec<(String, String)>;

/// What each lead described in a call Althar sent back, for the next: it needn't write it again. The latest threads last.
#[derive(Debug, Default)]
pub(super) struct GivenBefore(Mutex<VecDeque<(String, Described)>>);

impl GivenBefore {
    fn held(&self) -> std::sync::MutexGuard<'_, VecDeque<(String, Described)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What a thread's lead gave before, with what it gives now in its place.
    pub(super) fn and(&self, thread_id: &str, now: Described) -> Described {
        let held = self.held();
        let before = held.iter().find(|(thread, _)| thread == thread_id);
        let mut all = before.map(|(_, given)| given.clone()).unwrap_or_default();
        for (slug, text) in now {
            match all.iter_mut().find(|(known, _)| *known == slug) {
                Some((_, known)) => *known = text,
                None => all.push((slug, text)),
            }
        }
        all
    }

    pub(super) fn keep(&self, thread_id: &str, given: Described) {
        self.forget(thread_id);
        let mut held = self.held();
        held.push_back((thread_id.to_owned(), given));
        while held.len() > GIVEN_KEPT {
            held.pop_front();
        }
    }

    pub(super) fn forget(&self, thread_id: &str) {
        self.held().retain(|(thread, _)| thread != thread_id);
    }
}

/// The descriptions the lead gave, by the slug of the repository each is for; refused where it names none of the task's.
pub(super) fn described_in(
    worktrees: &[Tree],
    given: Option<&Json>,
) -> Result<Described, ActError> {
    let Some(Json::List(given)) = given else {
        return Ok(Described::new());
    };
    let mut named = Described::new();
    for description in given {
        let wanted = trim(description.text_of("repository").unwrap_or_default()).to_lowercase();
        let worktree = match (wanted.as_str(), worktrees) {
            ("", [only]) => Some(only),
            ("", _) => None,
            (wanted, all) => {
                (all.iter()).find(|one| one.slug == wanted || one.name.to_lowercase() == wanted)
            }
        };
        let Some(worktree) = worktree else {
            let names: Vec<&str> = worktrees.iter().map(|one| one.name.as_str()).collect();
            return Err(refuses(format!(
                "Say which repository each description is for: {}.",
                names.join(", ")
            )));
        };
        let text = description.text_of("text").unwrap_or_default();
        if trim(text).is_empty() {
            continue;
        }
        match named.iter_mut().find(|(slug, _)| *slug == worktree.slug) {
            Some((_, known)) => text.clone_into(known),
            None => named.push((worktree.slug.clone(), text.to_owned())),
        }
    }
    Ok(named)
}

/// Whether a repository's pull request needs no description now: it is open, and has its own, or its lead gave one in an
/// earlier report, `since` its last one opened.
fn needs_none(
    connection: &Connection,
    (folder_id, slug): (&str, &str),
    thread_id: &str,
    since: Option<&str>,
) -> Result<bool, ReadError> {
    let open = "SELECT 1 FROM repository_changes c JOIN external_links l ON l.kind = 'change' AND l.url = c.pull_request_url
          AND l.task_id = (SELECT task_id FROM folders WHERE id = c.folder_id)
        WHERE c.folder_id = ?1 AND l.state = 'open' LIMIT 1";
    if first(connection, open, [folder_id], |_| Ok(()))?.is_some() {
        return Ok(true);
    }
    let before = "SELECT 1 FROM thread_items WHERE thread_id = ?1 AND kind = 'step_result'
        AND json_extract(content, '$.descriptions.' || json_quote(?2)) IS NOT NULL
        AND (?3 IS NULL OR created_at > ?3) LIMIT 1";
    Ok(first(connection, before, (thread_id, slug, since), |_| Ok(()))?.is_some())
}

impl Tools {
    /// The task's repositories with a pull request to open that the lead hasn't described, now or before: in its template,
    /// where it has one. One with nothing to publish opens none, and one whose pull request is open has its description
    /// already, so neither needs one. Where a next one opens, only a description given since its last one did counts, as that
    /// one's describes it, each repository its own.
    pub(super) async fn undescribed(
        &self,
        thread_id: &str,
        worktrees: &[Tree],
        given: &Described,
        after: &[Unshipped],
    ) -> Result<Vec<Undescribed>, ActError> {
        let git = self.runs.changes.git();
        let mut undescribed = Vec::new();
        for worktree in worktrees {
            if given.iter().any(|(slug, _)| *slug == worktree.slug) {
                continue;
            }
            let path = Path::new(&worktree.path);
            if let Some(base) = &worktree.base
                && let Ok(0) = git.commits_ahead(path, base, "HEAD").await
            {
                continue;
            }
            let last = after.iter().find(|one| one.folder_id == worktree.id);
            let since = last.and_then(|one| one.opened_at.clone());
            let (of, thread) = (worktree.clone(), thread_id.to_owned());
            let has = self.read(move |connection| {
                needs_none(connection, (&of.id, &of.slug), &thread, since.as_deref())
            });
            if has.await? {
                continue;
            }
            undescribed.push(Undescribed {
                name: worktree.name.clone(),
                template: conventions_at(git, path, "HEAD").await.template,
            });
        }
        Ok(undescribed)
    }
}
