//! What the coordinator does on the code host to any of the project's pull requests, whoever opened it (ADR-081; packages/
//! runtime/src/workflow/pullRequests/coordinatorPullRequests.ts): run its checks again and bring its branch up to date, at
//! once; mark it ready, close and reopen it, at once on Althar's own and the person's own, anyone else's on the person's word;
//! and reply on it and edit it ([`super::writing`]). The person's word is their own message in this turn, which the call names.
//! Closing one where declining is final (Bitbucket Cloud) goes on their word whoever opened it.
//!
//! Every call reads the pull request from its host first, so a stale picture of it is never acted on. What a host can't do is
//! refused in its own words (ADR-082), never a quiet no-op.

use std::sync::Arc;

use althar_connectors::model::{
    BranchUpdate, ChangeRequest, ChangeState, CodeHost, Person, Repository,
};
use althar_kit::js::{slice_to, trim};
use althar_record::fields;
use althar_record::rusqlite::Connection;
use althar_rt_place::code_hosts::check_logs::host_name;
use althar_rt_place::code_hosts::said_words::name_of;
use althar_rt_store::reads::first;
use althar_rt_store::{Lane, ReadError};
use althar_tools::access::Access;

use super::places::{Projects, Unplaced, says};
use super::rerunning::{Chosen, Saying, chosen, run_again};
use super::writing::not_done;
use crate::changes::guarded::{is_kept_theirs, is_shared};
use crate::changes::left_by::keep_update;
use crate::changes::records::word_of;
use crate::errands::word::{Asks, stands};
use crate::failed::Failed;

/// One of the project's pull requests, as its host has it now.
pub(super) struct Found {
    pub host: Arc<dyn CodeHost>,
    pub repository: Repository,
    pub now: ChangeRequest,
    /// Whether a task of the project opened it, rather than followed it.
    pub own: bool,
    /// As the host says it: PR #12.
    pub name: String,
}

impl Found {
    pub fn is_open(&self) -> bool {
        self.now.state == ChangeState::Open
    }

    pub fn state(&self) -> &'static str {
        word_of(self.now.state)
    }

    pub fn service(&self) -> &'static str {
        host_name(self.host.as_ref())
    }

    /// Who opened it, as a refusal says it.
    pub fn whose(&self) -> String {
        match &self.now.author {
            None => "someone else’s".to_owned(),
            Some(author) => format!("{}’s", author.login),
        }
    }

    /// Whether the connected account, the person's own, opened it.
    pub async fn is_persons(&self) -> bool {
        let Some(Person { id, .. }) = &self.now.author else {
            return false;
        };
        let account = self.host.account().await;
        account.is_ok_and(|account| account.id == *id)
    }
}

pub(super) fn refused<T>(words: String) -> Result<T, Failed> {
    Err(Failed::Refused(words.into()))
}

/// Whether a task of the project opened a pull request, not one it was attached to, which someone else opened.
fn opened_by_althar(
    connection: &Connection,
    project_id: &str,
    url: &str,
) -> Result<bool, ReadError> {
    let opened = first(
        connection,
        "SELECT 1 FROM external_links WHERE project_id = ?1 AND kind = 'change' AND lower(url) = ?2
          AND json_extract(snapshot, '$.attached') IS NOT 1 LIMIT 1",
        [project_id, &url.to_lowercase()],
        |_| Ok(()),
    )?;
    Ok(opened.is_some())
}

/// What an outside author can be asked, for the coordinator to offer the person: posting it is a reply on their pull request,
/// which goes on the person's word.
fn ask_author(target: &str) -> String {
    format!(
        "Could you bring this branch up to date with {target}? It has fallen behind, and Althar's account can't push to your fork. Thank you!"
    )
}

/// Which pull request a call names, and the person's message it names for their word.
#[derive(Clone, Copy)]
pub(crate) struct Pull<'a> {
    pub named: &'a str,
    pub message: Option<&'a str>,
}

impl Projects {
    pub(super) async fn found(&self, project_id: &str, named: &str) -> Result<Found, Failed> {
        if trim(named).is_empty() {
            return refused("Say which pull request: its link, or its number (#123).".to_owned());
        }
        let place = self.place_of(project_id, named, false).await;
        let place = place.map_err(Unplaced::act)?;
        let host = place.host;
        let repository = host.repository(&place.path).await.map_err(says)?;
        let now = host.change(&repository, place.number, false).await;
        let now = now.map_err(says)?;
        let (project, url) = (project_id.to_owned(), now.url.clone());
        let own = self.reads.run(Lane::Background, move |connection| {
            opened_by_althar(connection, &project, &url)
        });
        let own = own.await?;
        let words = host.words();
        let name = name_of(words.short, words.prefix, now.number);
        Ok(Found {
            host,
            repository,
            now,
            own,
            name,
        })
    }

    /// Takes the person's word for what is done to a pull request, `why` it needs it: said so the agent knows what to name, or to
    /// ask the person rather than do it.
    pub(super) async fn on_word(
        &self,
        access: &Access,
        tool: &'static str,
        (url, message): (&str, Option<&str>),
        why: &str,
    ) -> Result<(), Failed> {
        let named = message.filter(|message| !trim(message).is_empty());
        let Some(message) = named else {
            return refused(format!(
                "{why}, so it goes on the person’s word: name their message in this turn that asks it (message, from read_turn). Where they haven’t asked, tell them what you would do and why."
            ));
        };
        let asks = Asks {
            tool,
            message: message.to_owned(),
            target: url.to_owned(),
            request: fields! { "target" => url },
            task_id: None,
        };
        let access = access.clone();
        let read = self.reads.run(Lane::Background, move |connection| {
            stands(connection, &access, &asks)
        });
        let word = read.await?;
        word.map(drop).map_err(|why| Failed::Refused(why.into()))
    }

    /// One to mark ready, close or reopen: at once where Althar or the person opened it, on the person's word where anyone else
    /// did.
    async fn to_move(
        &self,
        access: &Access,
        tool: &'static str,
        pull: Pull<'_>,
    ) -> Result<Found, Failed> {
        let found = self.found(&access.project_id, pull.named).await?;
        if !found.own && !found.is_persons().await {
            let why = format!("{} is {}", found.name, found.whose());
            let on = (found.now.url.as_str(), pull.message);
            self.on_word(access, tool, on, &why).await?;
        }
        Ok(found)
    }

    /// `mark_ready`: it can go back to a draft on the host.
    pub(super) async fn mark_ready(
        &self,
        access: &Access,
        pull: Pull<'_>,
    ) -> Result<String, Failed> {
        let found = self.to_move(access, "mark_ready", pull).await?;
        let (service, name) = (found.service(), &found.name);
        if !found.is_open() {
            let state = found.state();
            return refused(format!("{name} is {state}, so it can't be marked ready."));
        }
        if !found.now.draft {
            return Ok(format!("{name} is ready for review already."));
        }
        if !found.host.capabilities().drafts {
            return refused(format!(
                "{service} has no drafts, so there's nothing to mark ready on {name}."
            ));
        }
        let ready = found.host.mark_ready(&found.repository, &found.now).await;
        let ready = ready.map_err(|failed| not_done(&format!("{name} is ready now"), failed));
        Ok(match ready?.draft {
            true => format!(
                "{name} is still a draft: {service} didn't mark it ready. The person marks it from {}.",
                found.now.url
            ),
            false => format!(
                "{name} is ready for review. It can go back to a draft on {service} if that was a mistake."
            ),
        })
    }

    /// `close_pull_request`: unmerged.
    pub(super) async fn close(&self, access: &Access, pull: Pull<'_>) -> Result<String, Failed> {
        const TOOL: &str = "close_pull_request";
        let found = self.to_move(access, TOOL, pull).await?;
        let name = &found.name;
        if !found.is_open() {
            return Ok(format!("{name} is {} already.", found.state()));
        }
        // Declining can't be taken back where the host can't reopen: on the irreversible list.
        if !found.host.capabilities().reopen {
            let why = format!("Declining {name} on {} is final", found.service());
            let on = (found.now.url.as_str(), pull.message);
            self.on_word(access, TOOL, on, &why).await?;
        }
        let closed = found.host.close_change(&found.repository, &found.now).await;
        let closed = closed.map_err(|failed| not_done(&format!("{name} is closed"), failed));
        Ok(match closed?.state {
            ChangeState::Closed => {
                format!("{name} is closed, unmerged. reopen_pull_request opens it again.")
            }
            state => format!("{name} is {} now, so it wasn't closed.", word_of(state)),
        })
    }

    /// `reopen_pull_request`: where the host can; else it says so in the host's own words.
    pub(super) async fn reopen(&self, access: &Access, pull: Pull<'_>) -> Result<String, Failed> {
        let found = self.to_move(access, "reopen_pull_request", pull).await?;
        let name = &found.name;
        if found.is_open() {
            return Ok(format!("{name} is open already."));
        }
        let opened = found.host.reopen_change(&found.repository, &found.now);
        let opened = opened.await;
        let opened = opened.map_err(|failed| not_done(&format!("{name} is open again"), failed));
        let draft = match opened?.draft {
            true => " It is a draft.",
            false => "",
        };
        Ok(format!("{name} is open again.{draft}"))
    }

    /// `rerun_check`: the failed checks of a pull request, or of the default branch's latest commit, once more; or the one named.
    pub async fn rerun(
        &self,
        project_id: &str,
        named: Option<&str>,
        (repository, check): (Option<&str>, Option<&str>),
    ) -> Result<String, Failed> {
        let named = named.filter(|named| !trim(named).is_empty());
        let (host, repository, at, name) = match named {
            None => {
                let (host, repository) = self.repository_of(project_id, repository).await?;
                let branch = repository.default_branch.clone();
                (host, repository, branch.clone(), branch)
            }
            Some(named) => {
                let found = self.found(project_id, named).await?;
                let (name, state) = (&found.name, found.state());
                if !found.is_open() {
                    return refused(format!("{name} is {state}, so its checks don't run again."));
                }
                let Some(head) = found.now.head_sha else {
                    return refused(format!("{name} has no commits, so no checks."));
                };
                (found.host, found.repository, head, found.name)
            }
        };
        let of = (host.as_ref(), &repository);
        let all = host.checks(&repository, &at, false).await.map_err(says)?;
        let checks = match chosen(all, &name, check)? {
            Chosen::Run(checks) => checks,
            Chosen::Nothing(why) => return Ok(why),
        };
        let (service, hosting) = (host_name(host.as_ref()), host.hosting());
        let whole = match hosting.reruns_whole {
            true => " (the whole pipeline, on the same commit)",
            false => "",
        };
        let theirs = format!("{service}'s builds are another service's");
        Ok(run_again(of, checks).await.said(&Saying {
            again: &|names, one| {
                let go = if one { "it goes" } else { "they go" };
                format!(
                    "Running {names} on {name} again{whole}. read_pull_request or read_checks shows how {go}."
                )
            },
            why: hosting.says.not_rerun.unwrap_or(&theirs),
            pageless: "The person runs it again where it ran.",
            refused: &format!("{service} would not run"),
        }))
    }

    /// `update_branch`: merges what a pull request goes into into its branch on the host, at the head just read. A merge commit,
    /// never a rebase, never a forced push, so it can be undone by the branch's author. A conflict stops and names the files, and
    /// Althar settles none. On a fork's branch the account can't push to, nothing is done and the answer says the author can be
    /// asked.
    pub async fn update_branch(&self, project_id: &str, named: &str) -> Result<String, Failed> {
        let found = self.found(project_id, named).await?;
        let (host, repository, now) = (found.host.as_ref(), &found.repository, &found.now);
        let (name, service, target) = (&found.name, found.service(), &now.target);
        if !found.is_open() {
            let state = found.state();
            return refused(format!(
                "{name} is {state}, so its branch isn't brought up to date."
            ));
        }
        let Some(from) = &now.head_sha else {
            return refused(format!("{name} has no commits to bring up to date."));
        };
        let (project, url) = (project_id.to_owned(), now.url.clone());
        let kept = self.reads.run(Lane::Background, move |connection| {
            is_kept_theirs(connection, &project, &url)
        });
        if kept.await? || is_shared(host, repository, now).await.map_err(says)? {
            return refused(format!(
                "{name} is from {}, a default or protected branch, so its branch isn't brought up to date: only the person pushes there.",
                now.source
            ));
        }
        // The target's head it merges in, so the merge it makes is told from someone else's: unread, only its first parent is.
        let base = host.branch_head(repository, target).await.ok();
        let updated = host.update_branch(repository, now, from).await;
        let whether = format!("{name}'s branch was brought up to date");
        Ok(
            match updated.map_err(|failed| not_done(&whether, failed))? {
                BranchUpdate::Updated { head } => {
                    // What it made is Althar's own, not someone else's push: a task's lead's commits on top of it still go up by
                    // themselves.
                    let update = (from.as_str(), base.as_deref(), head.as_deref());
                    let of = (project_id, now.url.as_str());
                    keep_update((&self.ledger, &self.instance.system_id), of, update).await;
                    match head {
                        None => format!(
                            "{service} is merging {target} into {name}'s branch. Its checks run again on the result; read_pull_request shows how it goes."
                        ),
                        Some(head) => format!(
                            "Merged {target} into {name}'s branch, now at {}. Its checks run again on the result. It is a merge commit, nothing rebased or forced.",
                            slice_to(&head, 12)
                        ),
                    }
                }
                BranchUpdate::Current => format!(
                    "{name}'s branch has all of {target} already, so there was nothing to merge."
                ),
                BranchUpdate::Conflict { files } => {
                    let files = match files.is_empty() {
                        true => format!("{service} didn't say in which files."),
                        false => format!("It conflicts in {}.", files.join(", ")),
                    };
                    format!(
                        "{name}'s branch conflicts with {target}, so nothing was merged. {files} Althar doesn't settle conflicts here: it is a task's lead that merges {target} in and resolves them, or the author."
                    )
                }
                BranchUpdate::Moved { head } => {
                    let at = head.map_or_else(String::new, |head| {
                        format!(" (now at {})", slice_to(&head, 12))
                    });
                    format!(
                        "{name}'s branch moved on since it was read{at}, so nothing was merged, to leave that push as it is. Read it again with read_pull_request and call this again if it is still behind."
                    )
                }
                BranchUpdate::NoAccess { reason } => format!(
                    "Althar's account can't push to {name}'s branch, so it wasn't updated: {reason} The author can bring it up to date. Asking them is a reply on an outside author's pull request, which goes on the person's word: where they asked for it, reply_on_pull_request with their message; else offer them something like “{}”",
                    ask_author(target)
                ),
            },
        )
    }
}
