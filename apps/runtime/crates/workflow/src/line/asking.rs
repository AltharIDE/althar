//! `merge_pull_request` (`mergeNow`, packages/runtime/src/coordinator/mergeLine.ts; ADR-081, ADR-097): one of the project's pull
//! requests merged on the person's word, at the head that was read, by the coordinator or a lead. The word is kept as an errand
//! whose one step is the merge, taken now where it can be, and in a later turn of the same thread's where it waits: Althar
//! wakes it for each step.

use althar_connectors::model::{ChangeState, MergeMethod, QueueKind};
use althar_record::fields;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_rt_place::code_hosts::check_logs::host_name;
use althar_rt_place::code_hosts::read_checks::named_pull;
use althar_rt_place::code_hosts::said_words::name_of;
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use althar_tools::access::Access;
use althar_tools::catalog::Role;

use super::binding::method_of;
use super::entries::{Entry, Request};
use super::words::short;
use super::{Line, MergeLine};
use crate::changes::records::json_of;
use crate::errands::taking::MERGE;
use crate::failed::{Failed, refused};
use crate::pull_requests::places::{Unplaced, says};
use crate::pull_requests::writing::task_following;

/// The key a merge's step is kept by.
const STEP: &str = "merge";

/// A lead's own task: its slug, and the pull requests it follows.
struct Own {
    task_id: String,
    slug: String,
    urls: Vec<String>,
}

fn own_of(connection: &Connection, project_id: &str, task_id: String) -> Result<Own, ReadError> {
    let urls = rows(
        connection,
        "SELECT url FROM external_links WHERE project_id = ?1 AND task_id = ?2 AND kind = 'change' AND listening = 1
          ORDER BY created_at, rowid",
        [project_id, &task_id],
        |row| row.get(0),
    )?;
    let slug = "SELECT slug FROM tasks WHERE id = ?1";
    let slug = first(connection, slug, [&task_id], |row| row.get(0))?;
    Ok(Own {
        task_id,
        slug: slug.unwrap_or_else(|| "<slug>".to_owned()),
        urls,
    })
}

impl MergeLine {
    /// Merges what the person asked for. Under the project's lock, as the sweep is: the line moves one step at a time.
    pub(crate) async fn merge(&self, access: &Access, given: &Json) -> Result<String, Failed> {
        let line = &self.0;
        let merging = Box::pin(line.merge(access, given));
        let merged = line.locks.with_lock(&access.project_id, merging).await;
        line.poke.offer(());
        merged
    }
}

impl Line {
    /// A lead's own task's pull requests, where it names none; none yet, it keeps the merge for when there is one. None for the
    /// coordinator.
    async fn own_pull_requests(&self, access: &Access) -> Result<Option<Own>, Failed> {
        let task = access.task_id.clone().filter(|_| access.role == Role::Lead);
        let Some(task) = task else {
            return Ok(None);
        };
        let project = access.project_id.clone();
        let own = self.read(move |connection| own_of(connection, &project, task));
        let own = own.await?;
        if own.urls.is_empty() {
            let slug = &own.slug;
            return Err(refused(format!(
                "Your task has no pull request yet. To merge it once it has one, keep_errand with a merge_pull_request step: target task:{slug}, its taskId, and wait {{kind: task_pull_request, target: {slug}}}."
            )));
        }
        Ok(Some(own))
    }

    async fn entry_of(&self, project_id: &str, errand_id: &str) -> Result<Option<Entry>, Failed> {
        let mut entries = self.entries(project_id).await?.into_iter();
        Ok(entries.find(|entry| entry.errand_id == errand_id))
    }

    async fn merge(&self, access: &Access, given: &Json) -> Result<String, Failed> {
        let project_id = access.project_id.as_str();
        if let Some(errand) = given.text_of("errand") {
            let Some(entry) = self.entry_of(project_id, errand).await? else {
                return Err(refused(
                    "That errand has no merge waiting. read_errands shows the open ones.",
                ));
            };
            let step = given.text_of("step");
            if step.is_some_and(|step| step != entry.step_key) {
                return Err(refused(format!(
                    "The waiting merge step is \"{}\".",
                    entry.step_key
                )));
            }
            return self.step_for(access, &entry).await;
        }
        let Some(message) = given.text_of("message") else {
            return Err(refused(
                "Name the person’s message (read_turn gives its id), or an errand and its step, as its news says.",
            ));
        };
        let named = named_pull(given);
        let own = match &named {
            None => self.own_pull_requests(access).await?,
            Some(_) => None,
        };
        if let Some(own) = own.as_ref().filter(|own| own.urls.len() > 1) {
            return self.merge_all(access, (given, message), own).await;
        }
        let only = own.and_then(|own| own.urls.into_iter().next());
        let Some(named) = named.or(only) else {
            return Err(refused(
                "Say which pull request: its link, or its number (#123).",
            ));
        };
        self.merge_one(access, (given, message), &named).await
    }

    /// Its task's, all of them: kept as one errand, which merges them one after another in the order its card shows.
    async fn merge_all(
        &self,
        access: &Access,
        (given, message): (&Json, &str),
        own: &Own,
    ) -> Result<String, Failed> {
        let project_id = access.project_id.as_str();
        let method = given.text_of("method");
        // The way the person asked for is theirs to change, never Althar's: refused before anything is kept.
        for url in own.urls.iter().filter(|_| method.is_some()) {
            let place = self.projects.place_of(project_id, url, false).await;
            let place = place.map_err(Unplaced::act)?;
            let repository = place.host.repository(&place.path).await.map_err(says)?;
            method_of(&repository, method).map_err(refused)?;
        }
        let slug = own.slug.as_str();
        let now = given.get("now") == Some(&Json::Bool(true));
        let step = fields! {
            "key" => STEP,
            "tool" => MERGE,
            "taskId" => own.task_id.as_str(),
            "target" => format!("task:{slug}"),
            "request" => fields! { "method" if method, "now" if now.then_some(true) },
            "waits" => Json::List(vec![fields! { "kind" => "task_pull_request", "target" => slug }]),
        };
        let errands = &self.errands;
        let errand = errands.keep_watched(access, message, vec![step]).await?;
        self.bind_merges_of(project_id, &errand).await?;
        match self.entry_of(project_id, &errand).await? {
            Some(first) => self.step_for(access, &first).await,
            None => Ok(format!(
                "Kept: your task’s {} pull requests merge one after another once all of them are ready (none a draft). Althar wakes you for each step.",
                own.urls.len()
            )),
        }
    }

    async fn merge_one(
        &self,
        access: &Access,
        (given, message): (&Json, &str),
        named: &str,
    ) -> Result<String, Failed> {
        let project_id = access.project_id.as_str();
        let place = self.projects.place_of(project_id, named, false).await;
        let place = place.map_err(Unplaced::act)?;
        let (host, number) = (place.host.as_ref(), place.number);
        let repository = host.repository(&place.path).await.map_err(says)?;
        let words = host.words();
        let name = name_of(words.short, words.prefix, number);
        let change = host.change(&repository, number, true).await.map_err(says)?;
        match change.state {
            ChangeState::Merged => return Ok(format!("{name} is merged already.")),
            ChangeState::Closed => {
                return Err(refused(format!(
                    "{name} is closed, so it can’t be merged. reopen_pull_request opens it again."
                )));
            }
            ChangeState::Open => {}
        }
        if change.draft {
            return Err(refused(format!(
                "{name} is a draft, so it can’t be merged: mark_ready marks one of Althar’s own ready, or the person marks it on {}.",
                host_name(host)
            )));
        }
        let Some(head) = given.text_of("head") else {
            return Err(refused(format!(
                "Name the head you read, so what is merged is what the person saw: {name} is at {} now.",
                change.head_sha.as_deref().unwrap_or("no commit")
            )));
        };
        if change.head_sha.as_deref() != Some(head) {
            return Err(refused(format!(
                "{name} moved on to {} since {}. Read it again before merging what nobody saw.",
                short(change.head_sha.as_deref()),
                short(Some(head))
            )));
        }
        let method = method_of(&repository, given.text_of("method"));
        let now = given.get("now") == Some(&Json::Bool(true));
        let asked = (change.url.as_str(), head);
        let same = method.as_ref().ok().map(|method| (*method, now));
        if let Some((entry, sent_back)) = self.kept_already(access, asked, same).await? {
            // That errand is what the person's fresh word is for: a second would only wait in line behind it, and it goes on with
            // the steps after its merge (a tag once it merges).
            self.errands.word(access, message).await?;
            if sent_back {
                let said = fields! { "head" => head, "message" => message };
                let id = format!("readmitted:{message}");
                self.note(project_id, entry.step(), "queue_readmitted", id, said)
                    .await?;
            }
            return self.step_for(access, &entry).await;
        }
        let method = method.map_err(refused)?;
        let target = change.target.as_str();
        let way = self.ways_of(host, &repository, target).await;
        let way = way.map_err(|failed| match failed {
            Failed::Host(failed) => says(failed),
            other => other,
        })?;
        let (project, url) = (project_id.to_owned(), change.url.clone());
        let task = self.read(move |connection| task_following(connection, &project, &url));
        let path = repository.path.join("/");
        let request = Request {
            repository: format!("{}:{path}", host.product().as_str()),
            number,
            method,
            now,
            title: Some(change.title.clone()),
        };
        let waits = match way.queue {
            Some(QueueKind::MergeQueue) => "merge_queue",
            Some(QueueKind::MergeTrain) => "merge_train",
            None if now => "merge_in_flight",
            None => "merge_line",
        };
        let step = fields! {
            "key" => STEP,
            "tool" => MERGE,
            "taskId" if task.await?,
            "target" => change.url.as_str(),
            "head" => head,
            "branch" => target,
            "request" => json_of(&request),
            "waits" => Json::List(vec![
                fields! { "kind" => waits, "target" => format!("{path} {target}") },
                fields! { "kind" => "checks", "target" => head },
            ]),
        };
        let errands = &self.errands;
        let errand = errands.keep_watched(access, message, vec![step]).await?;
        match self.entry_of(project_id, &errand).await? {
            Some(entry) => self.step_for(access, &entry).await,
            None => Ok(
                "That merge is settled already: read_errands shows what is still open.".to_owned(),
            ),
        }
    }

    /// The merge of it this thread keeps already at this head, and whether its host's queue sent it back, which the person's word
    /// puts back in whichever way it was asked: else one asked for the same way, `same` its method and whether it goes now. One
    /// asked for alone beside all of its task's stays its own, so either can be called off; one kept from a press is Althar's to
    /// take, never an agent's.
    async fn kept_already(
        &self,
        access: &Access,
        (url, head): (&str, &str),
        same: Option<(MergeMethod, bool)>,
    ) -> Result<Option<(Entry, bool)>, Failed> {
        for entry in self.entries(&access.project_id).await? {
            let is_it = entry.open
                && entry.thread_id == access.thread_id
                && entry.head == head
                && entry.target.to_lowercase() == url.to_lowercase();
            if !is_it {
                continue;
            }
            let sent_back = self.notes(&entry).await?.sent_back_at(Some(head));
            let of = (entry.request.method, entry.request.now);
            if sent_back || (entry.alone && !entry.pressed && same == Some(of)) {
                return Ok(Some((entry, sent_back)));
            }
        }
        Ok(None)
    }
}
