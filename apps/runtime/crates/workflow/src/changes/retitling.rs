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
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::first;
use althar_rt_store::redact::redact_in_prose;
use althar_rt_store::task_title::{TITLE_LENGTH, retitle_task};
use althar_rt_store::{ActError, content};

use super::Changes;
use super::opening::{IssueLink, is_there, issues_of};
use super::reaching::Reached;
use super::records::{Snapshot, links_of, same_path, word_of};
use super::redescribing::{is_unsure, refusal_of};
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

/// What came of a task's new title on each of its pull requests: those that took it, and those that kept theirs.
#[derive(Default)]
struct Followed {
    said: Vec<String>,
    kept: Vec<String>,
}

impl Changes {
    /// A task's open pull requests take its title, those Althar opened, by the project's naming; what came of each, in words.
    pub async fn follow_title(&self, task_id: &str) -> Vec<String> {
        let listening = &self.0.listening;
        let following = Box::pin(listening.follows_title(task_id));
        match listening.locks.with_lock(task_id, following).await {
            Ok(Followed { said, kept }) => said.into_iter().chain(kept).collect(),
            Err(error) => {
                tracing::warn!(place = "Changes.followTitle", %error, "A task’s pull request did not follow its title");
                Vec::new()
            }
        }
    }

    /// The same, apart: what a host refused goes in the task's thread, where the person renamed it. One at a time on a task, each
    /// with its title as it is then, so of two renames the last one's stands on the host.
    pub fn follow_title_later(&self, task_id: &str) {
        let (inner, task_id) = (self.0.clone(), task_id.to_owned());
        let listening = &self.0.listening;
        let following = async move {
            if let Err(error) = inner.listening.says_kept(task_id).await {
                tracing::warn!(place = "Changes.followTitle", %error, "A task’s pull request did not follow its title");
            }
        };
        (listening.background).fork("Changes.followTitle", &listening.scope, following);
    }
}

impl Listening {
    async fn says_kept(&self, task_id: String) -> Result<(), Failed> {
        let following = Box::pin(self.follows_title(&task_id));
        let Followed { kept, .. } = self.locks.with_lock(&task_id, following).await?;
        if kept.is_empty() {
            return Ok(());
        }
        let saying = move |writing: &Writing<'_>| {
            let thread = writing.read(|connection| {
                let thread = "SELECT project_id, id FROM threads WHERE task_id = ?1 AND kind = 'task' LIMIT 1";
                let found: Option<(String, String)> = first(connection, thread, [&task_id], |row| {
                    Ok((row.get(0)?, row.get(1)?))
                })?;
                Ok::<_, ActError>(found)
            })?;
            let Some((project_id, thread_id)) = thread else {
                return Ok(());
            };
            for line in kept {
                let notice = content!(Notice; "source" => "runtime", "severity" => "warning", "title" => line);
                add_item(writing, &At::of(&project_id, &thread_id), &notice)?;
            }
            Ok::<_, ActError>(())
        };
        Ok(self.ledger.write(None, saying).await?)
    }

    async fn follows_title(&self, task_id: &str) -> Result<Followed, Failed> {
        let task = task_id.to_owned();
        let read = self.read(move |connection| {
            let title = "SELECT title FROM tasks WHERE id = ?1";
            let title: Option<String> = first(connection, title, [&task], |row| row.get(0))?;
            Ok((title, links_of(connection, &task)?))
        });
        let (title, links) = read.await?;
        let mut followed = Followed::default();
        let Some(title) = title else {
            return Ok(followed);
        };
        for link in links {
            // One a task follows that someone else opened keeps the title its author gave it: only an edit asked for changes it.
            let seen = link.seen().ok();
            let its = |seen: &Snapshot| seen.is_open() && !seen.is("attached");
            let Some(seen) = seen.filter(its).filter(|_| link.connection_id.is_some()) else {
                continue;
            };
            let name = seen.name();
            match Box::pin(self.takes_title(task_id, seen.url(), &title)).await {
                Ok(None) => {}
                Ok(Some(title)) => {
                    followed
                        .said
                        .push(format!("{name} is called “{title}” now."));
                }
                Err(error) if is_unsure(&error) => followed.kept.push(format!(
                    "Althar couldn’t tell whether {name} took the task’s title: its host’s answer was lost. Look at it before saying either way."
                )),
                Err(error) => {
                    let why = refusal_of(&error);
                    let why = why.unwrap_or_else(|| "Althar couldn’t reach it.".to_owned());
                    followed.kept.push(format!("{name} kept its title: {why}"));
                }
            }
        }
        Ok(followed)
    }

    /// The title an open one has now, where it had another.
    async fn takes_title(
        &self,
        task_id: &str,
        url: &str,
        words: &str,
    ) -> Result<Option<String>, Failed> {
        let on = self.current(task_id, Some(url)).await?;
        let now = (on.host).change(&on.repository, on.seen.number(), false);
        let now = now.await?;
        if now.state != ChangeState::Open {
            return Ok(None);
        }
        let task = task_id.to_owned();
        let issues = self.read(move |connection| issues_of(connection, &task));
        let issue = issues.await?.into_iter().next();
        let conventions = match self.worktree_of(task_id, on.seen.url()).await? {
            Some(folder) => Some(conventions_at(&self.git, &folder.path, "HEAD").await),
            None => None,
        };
        let titled = self.title_on(&on, words, (conventions.as_ref(), issue.as_ref()));
        let title = titled.await?;
        if title == now.title {
            return Ok(None);
        }
        let edit = ChangeEdit {
            title: Some(title.clone()),
            ..ChangeEdit::default()
        };
        self.edit_on_host(&on, &now, &edit).await?;
        Ok(Some(title))
    }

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
