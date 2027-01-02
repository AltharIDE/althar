//! A reply on any of the project's pull requests, and another title or description for one (`replyOnPullRequest`,
//! `editPullRequest`, packages/runtime/src/workflow/pullRequests/coordinatorPullRequests.ts): at once on one Althar opened, or
//! whose author is the connected account or one of the repository's own people. An outside author's goes on the person's word:
//! a reply notifies them for good.

use althar_connectors::errors::ConnectorFailed;
use althar_connectors::model::{ChangeEdit, Reply, from_outside};
use althar_kit::js::trim;
use althar_record::rusqlite::Connection;
use althar_rt_place::code_hosts::credit::{for_host, for_host_anew};
use althar_rt_place::code_hosts::descriptions::{framed_of, same_description, with_described};
use althar_rt_place::code_hosts::pull_request_words::title_words;
use althar_rt_place::code_hosts::said_words::signed;
use althar_rt_store::reads::first;
use althar_rt_store::{Lane, ReadError};
use althar_tools::access::Access;
use althar_tools::catalog::Role;

use super::acting::{Found, Pull, refused};
use super::places::{Projects, says};
use crate::changes::Changes;
use crate::changes::redescribing::may_have_landed;
use crate::changes::retitling::{Edit, Retitled};
use crate::failed::Failed;
use crate::outward::lost;

/// What to reply, and in which thread; without one, in its conversation.
#[derive(Clone, Copy)]
pub(crate) struct Replying<'a> {
    pub body: &'a str,
    pub thread_id: Option<&'a str>,
    /// The agent it is signed with, as the person's colleagues read it under the person's account.
    pub by: Option<&'a str>,
}

/// That it isn't known whether something was done, where its host's answer was lost, else the failure as it is. The TypeScript
/// gives the failure alone, and an agent that replies again posts it twice.
pub(crate) fn unknown(whether: &str, failed: ConnectorFailed) -> Result<Failed, ConnectorFailed> {
    if !lost(&failed) {
        return Err(failed);
    }
    let said = failed.message;
    let words = format!(
        "Althar couldn't tell whether {whether}: {said}. Read it with read_pull_request before you do it again."
    );
    Ok(Failed::Refused(words.into()))
}

/// What isn't known of a reply whose answer was lost.
pub(crate) fn replied_on(name: &str) -> String {
    format!("the reply went on {name}")
}

/// Why something on a pull request didn't go, or that it isn't known whether it did, as who asked is told.
pub(super) fn not_done(whether: &str, failed: ConnectorFailed) -> Failed {
    unknown(whether, failed).unwrap_or_else(says)
}

/// The task of the project that follows a pull request, the one that opened it or was attached to it: the latest, where several
/// did.
pub(crate) fn task_following(
    connection: &Connection,
    project_id: &str,
    url: &str,
) -> Result<Option<String>, ReadError> {
    first(
        connection,
        "SELECT task_id FROM external_links WHERE project_id = ?1 AND kind = 'change' AND lower(url) = ?2
      ORDER BY created_at DESC LIMIT 1",
        [project_id, &url.to_lowercase()],
        |row| row.get(0),
    )
}

impl Found {
    /// Whether its author is one of the repository's own people: the connected account, or, where the host says (GitHub), a
    /// member. Elsewhere that isn't known, and an author not known to be is an outside one.
    async fn is_of_theirs(&self) -> bool {
        if self.is_persons().await {
            return true;
        }
        if !self.host.capabilities().reviews {
            return false;
        }
        let read = (self.host).change_to_review(&self.repository, self.now.number);
        let read = read.await;
        read.is_ok_and(|read| !from_outside(read.member, read.fork.as_deref()))
    }
}

impl Projects {
    /// One to reply on or to edit: an outside author's, on the person's word.
    async fn to_write(
        &self,
        access: &Access,
        tool: &'static str,
        pull: Pull<'_>,
    ) -> Result<Found, Failed> {
        let found = self.found(&access.project_id, pull.named).await?;
        if !found.own && !found.is_of_theirs().await {
            let whose = found.whose();
            let why = format!("{} is {whose}, an outside author’s", found.name);
            let on = (found.now.url.as_str(), pull.message);
            self.on_word(access, tool, on, &why).await?;
        }
        Ok(found)
    }

    /// `reply_on_pull_request`, signed as from Althar.
    pub(super) async fn reply(
        &self,
        access: &Access,
        pull: Pull<'_>,
        (replying, agents): (Replying<'_>, &[String]),
    ) -> Result<String, Failed> {
        if trim(replying.body).is_empty() {
            return refused("Say what to reply.".to_owned());
        }
        let found = self.to_write(access, "reply_on_pull_request", pull).await?;
        let reply = Reply {
            body: signed(&for_host(replying.body, agents), replying.by, None),
            thread_id: replying.thread_id.map(str::to_owned),
        };
        let (name, number) = (&found.name, found.now.number);
        let replied = found.host.reply(&found.repository, number, &reply).await;
        match replied {
            Ok(comment) => {
                let at = comment
                    .url
                    .map_or_else(String::new, |url| format!(": {url}"));
                Ok(format!("Replied on {name}{at}."))
            }
            Err(failed) => Err(not_done(&replied_on(name), failed)),
        }
    }

    /// `edit_pull_request`: on one a task follows, as that task's lead would, by the project's naming, the task's title following;
    /// on any other, as given, without the agents' credit, what Althar put around a description it wrote staying.
    pub(super) async fn edit(
        &self,
        access: &Access,
        pull: Pull<'_>,
        given: Retitled<'_>,
        (changes, agents): (&Changes, &[String]),
    ) -> Result<String, Failed> {
        if given.title.is_none() && given.body.is_none() {
            return refused("Give a title, a description, or both.".to_owned());
        }
        let found = self.to_write(access, "edit_pull_request", pull).await?;
        let (name, now, service) = (&found.name, &found.now, found.service());
        if !found.is_open() {
            let state = found.state();
            return refused(format!(
                "{name} is {state}, so its title and description stay as they are."
            ));
        }
        let (project, url) = (access.project_id.clone(), now.url.clone());
        let following = self.reads.run(Lane::Background, move |connection| {
            task_following(connection, &project, &url)
        });
        if let Some(task) = following.await? {
            let by = match access.role {
                Role::Coordinator => &self.instance.coordinator_id,
                _ => &self.instance.system_id,
            };
            let edit = Edit {
                task_id: &task,
                url: Some(&now.url),
                given,
                by,
            };
            let edited = changes.edit(edit).await;
            return edited.map_err(|error| match error {
                Failed::Host(failed) => says(failed),
                error => error,
            });
        }
        let title = given.title.map(|title| title_words(title, agents, None));
        if title.as_deref() == Some("") {
            return refused("Give it a title: what the change does, in a few words.".to_owned());
        }
        let described = given.body.map(|body| {
            let anew = for_host_anew(&framed_of(&now.body).described, body, agents);
            trim(&anew).to_owned()
        });
        if described.as_deref() == Some("") {
            return refused("Say what the description should say.".to_owned());
        }
        let body = described.map(|described| with_described(&now.body, &described));
        let edit = ChangeEdit {
            title: title.filter(|title| *title != now.title),
            body: body.filter(|body| !same_description(body, &now.body)),
            ..ChangeEdit::default()
        };
        if edit.title.is_none() && edit.body.is_none() {
            return Ok(format!("{name} says that already."));
        }
        let edited = found.host.edit_change(&found.repository, now, &edit).await;
        let edited = edited.map_err(|failed| {
            let said = &failed.message;
            Failed::Refused(match may_have_landed(&failed) {
                true => format!(
                    "Althar couldn't tell whether {service} changed {name}: {said}. Read it before saying it changed or didn't."
                ),
                false => format!(
                    "{service} wouldn't change {name}: {said}. Tell the person what you would set; they can set it on {}.",
                    now.url
                ),
            }.into())
        })?;
        let mut lines = Vec::new();
        if edit.title.is_some() {
            lines.push(format!(
                "{name} is called “{}” now, where it was “{}”.",
                edited.title, now.title
            ));
        }
        if edit.body.is_some() {
            lines.push(format!("{name} has the new description."));
        }
        Ok(lines.join(" "))
    }
}
