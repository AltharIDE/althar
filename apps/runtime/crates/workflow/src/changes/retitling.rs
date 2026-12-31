//! Another title or description for a pull request a task follows (`edit`, `titleOn`, packages/runtime/src/workflow/changes/
//! changeHost.ts): in the words given, by the project's naming, the task's title following once its host took it.

use althar_connectors::model::{ChangeEdit, ChangeState};
use althar_domain::kinds;
use althar_kit::js::{length, trim};
use althar_record::{Envelope, Writing, fields};
use althar_rt_place::code_hosts::check_logs::host_name;
use althar_rt_place::code_hosts::credit::for_host_anew;
use althar_rt_place::code_hosts::descriptions::{framed_of, same_description, with_described};
use althar_rt_place::code_hosts::pull_request_words::{described_as, title_words};
use althar_rt_place::policy::conventions::{
    Conventions, TitleIssue, conventions_at, rule_of, title_for,
};
use althar_rt_place::policy::names::NameKind;
use althar_rt_store::ActError;
use althar_rt_store::redact::redact_in_prose;
use althar_rt_store::task_title::{TITLE_LENGTH, retitle_task};

use super::Changes;
use super::opening::{IssueLink, is_there, issues_of};
use super::reaching::Reached;
use super::records::{same_path, word_of};
use super::redescribing::is_unsure;
use super::turns::Listening;
use crate::failed::Failed;

/// What a pull request is given: what isn't given stays as it is.
#[derive(Clone, Copy)]
pub(crate) struct Retitled<'a> {
    pub title: Option<&'a str>,
    pub body: Option<&'a str>,
}

/// The same, on one a task follows.
#[derive(Clone, Copy)]
pub(crate) struct Edit<'a> {
    pub task_id: &'a str,
    /// Which of the task's; without it, the one it follows.
    pub url: Option<&'a str>,
    pub given: Retitled<'a>,
    /// Who its task's title is set by.
    pub by: &'a str,
}

/// Why an edit didn't go, in its host's words, for who asked it; or, where its answer was lost, that nobody knows yet.
fn not_edited(service: &str, (name, url): (&str, &str), error: Failed) -> Failed {
    let said = match &error {
        Failed::Host(failed) => Some(failed.message.as_str()),
        _ => None,
    };
    let words = if is_unsure(&error) {
        let said = said.map_or_else(String::new, |said| format!(": {said}"));
        format!(
            "Althar couldn't tell whether {service} changed {name}{said}. The task's title stays as it was. Read it with read_pull_request before saying it changed or didn't; edit_pull_request sets it again if it should."
        )
    } else if let Some(said) = said {
        format!(
            "{service} wouldn't change {name}: {said}. Its title and description stay as they were, and so does the task's title. Tell the person what you would set; they can set it on {url}."
        )
    } else {
        return error;
    };
    Failed::Refused(words.into())
}

fn refused<T>(words: impl Into<String>) -> Result<T, Failed> {
    Err(Failed::Refused(words.into().into()))
}

impl Changes {
    /// Sets the title, the description or both of a pull request a task follows; what came of it, in words. For whoever doesn't
    /// have the task to itself.
    pub(crate) async fn edit(&self, edit: Edit<'_>) -> Result<String, Failed> {
        let listening = &self.0.listening;
        let editing = Box::pin(listening.edits(edit));
        listening.locks.with_lock(edit.task_id, editing).await
    }
}

impl Listening {
    async fn edits(&self, edit: Edit<'_>) -> Result<String, Failed> {
        let Retitled { title, body } = edit.given;
        if title.is_none() && body.is_none() {
            return refused("Give a title, a description, or both.");
        }
        let on = self.current(edit.task_id, edit.url).await?;
        let (host, name) = (on.host.as_ref(), on.seen.name());
        let now = host.change(&on.repository, on.seen.number(), false).await?;
        if now.state != ChangeState::Open {
            let state = word_of(now.state);
            return refused(format!(
                "{name} is {state}, so its title and description stay as they are."
            ));
        }
        let task = edit.task_id.to_owned();
        let issues = self.read(move |connection| issues_of(connection, &task));
        let issue = issues.await?.into_iter().next();
        let agents = self.agent_names();
        let key = issue.as_ref().map(|issue| issue.key.as_str());
        let words = title.map(|title| title_words(title, &agents, key));
        match &words {
            Some(words) if words.is_empty() => {
                return refused("Give it a title: what the change does, in a few words.");
            }
            Some(words) if length(words) > TITLE_LENGTH => {
                return refused(format!(
                    "That title is {} characters, and the task's card takes it too. Keep it to {TITLE_LENGTH}: what the change does, in a few words.",
                    length(words)
                ));
            }
            _ => {}
        }
        // As its repository's worktree has them now, where it is here.
        let folder = self.worktree_of(edit.task_id, on.seen.url()).await?;
        let conventions = match &folder {
            Some(folder) => Some(conventions_at(&self.git, &folder.path, "HEAD").await),
            None => None,
        };
        let title = match &words {
            Some(words) => {
                let titled = self.title_on(&on, words, (conventions.as_ref(), issue.as_ref()));
                Some(titled.await?)
            }
            None => None,
        };
        let body = match body {
            Some(body) => {
                let template = conventions.as_ref().and_then(|its| its.template.as_ref());
                let anew = for_host_anew(&framed_of(&now.body).described, body, &agents);
                let described =
                    described_as(&anew, template.map(|template| template.text.as_str()));
                if described.is_empty() {
                    return refused("Say what the description should say.");
                }
                Some(with_described(&now.body, &described))
            }
            None => None,
        };
        let set = ChangeEdit {
            title: title.clone().filter(|title| *title != now.title),
            body: (body.clone()).filter(|body| !same_description(body, &now.body)),
            ..ChangeEdit::default()
        };
        if set.title.is_some() || set.body.is_some() {
            let edited = self.edit_on_host(&on, &now, &set).await;
            edited.map_err(|error| not_edited(host_name(host), (&name, &now.url), error))?;
        }
        let mut lines = Vec::new();
        if let (Some(title), Some(words)) = (&title, words) {
            let already = if set.title.is_none() {
                "already"
            } else {
                "now"
            };
            lines.push(format!("{name} is called “{title}” {already}."));
            // The task is called what its pull request is, in the words given: its card follows once the host took them.
            if self.retitles(edit, words.clone()).await? {
                lines.push(format!("The task's card says “{words}”."));
            }
        }
        if body.is_some() {
            lines.push(match set.body {
                None => format!("{name}'s description says that already."),
                Some(_) => format!("{name} has the new description."),
            });
        }
        Ok(lines.join(" "))
    }

    /// The title the project's naming gives one of the task's pull requests for these words, as it gave it when it opened: by
    /// the project's rule, else the worktree's docs, with the issue's key where its host wouldn't link it; and `After #12:` for
    /// one after the task's last in that repository merged or closed (ADR-034).
    async fn title_on(
        &self,
        on: &Reached,
        words: &str,
        (conventions, issue): (Option<&Conventions>, Option<&IssueLink>),
    ) -> Result<String, Failed> {
        let rules = self.policies.current(&on.link.project_id).await?.rules;
        let rule = rule_of(NameKind::Title, rules.title_pattern.as_deref());
        let docs = conventions.and_then(|conventions| conventions.title.as_ref());
        let pattern = rule.or(docs.map(|title| title.pattern.as_str()));
        let path = on.seen.repository();
        let mut before = self.all_seen(&on.link.task_id).await?;
        let at = before.iter().position(|one| one.url() == on.seen.url());
        before.truncate(at.unwrap_or(0));
        let after =
            (before.iter().rev()).find(|one| !one.is_open() && same_path(&one.repository(), &path));
        let title = match after {
            None => words.to_owned(),
            Some(after) => format!("After {}: {words}", after.called().1),
        };
        let issue = issue.map(|issue| TitleIssue {
            key: &issue.key,
            same_host: is_there(issue, on.host.product(), &path),
        });
        // As its host is sent it, so it isn't set again for what never goes there.
        Ok(redact_in_prose(&title_for(pattern, &title, issue)))
    }

    /// Whether the task is called something else now.
    async fn retitles(&self, edit: Edit<'_>, title: String) -> Result<bool, ActError> {
        let (task, by) = (edit.task_id.to_owned(), edit.by.to_owned());
        let device = self.instance.device_id.clone();
        let renaming = move |writing: &Writing<'_>| {
            let title = trim(&title).to_owned();
            let envelope = Envelope {
                command_id: writing.id::<kinds::Command>()?,
                command_type: "task.rename",
                actor_id: by,
                on_behalf_of: None,
                device_id: device,
                aggregate_id: None,
                payload: fields! { "taskId" => task.as_str(), "title" => title.as_str() },
            };
            retitle_task(writing, &envelope, &task, &title)
        };
        self.ledger.write(None, renaming).await
    }
}
