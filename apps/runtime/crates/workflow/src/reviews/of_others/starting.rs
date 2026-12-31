//! A review started on a pull request (`start`, packages/runtime/src/workflow/reviews/reviews.ts): its head fetched into a
//! copy to read, its task made with what was asked, and its lead started on it, or left for its plan to start.

use std::path::{Path, PathBuf};

use althar_connectors::model::{
    ChangeRequest, ChangeState, ChangeToReview, ChangeWords, from_outside,
};
use althar_domain::{AggregateType, TaskState, kinds};
use althar_kit::errors::ReviewRefusedWhy as Why;
use althar_kit::js::{self, patterns, trim};
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::states::links::seen;
use althar_record::states::tasks::new_task;
use althar_record::{Envelope, Fact, Set, WriteError, Writing, fields, set};
use althar_rt_place::projects::names::{free_slug, slugify};
use althar_rt_place::reviewing::copy_reviewed;
use althar_rt_place::settings::switches;
use althar_rt_store::cards::post_card;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::search_rows::index_task;
use althar_rt_store::{ActError, Lane, ReadError, content};
use serde::{Deserialize, Serialize};

use super::fetching::{Fetched, FetchedFrom};
use super::{Inner, Refusal, Reviews, of_host};
use crate::pull_requests::places::{Binding, Place};

patterns! {
    LAST_WORD = new(r"\s+\S*$");
}

/// How long a review task's title may be, as any task's.
const TITLE_LENGTH: usize = 60;

/// Who leads one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lead {
    pub agent_id: String,
    pub model: Option<String>,
    pub effort: Option<String>,
}

impl Lead {
    /// A plan's step as it keeps it.
    pub(super) fn of(step: &Json) -> Self {
        let text = |name| step.text_of(name).map(str::to_owned);
        Self {
            agent_id: text("agentId").unwrap_or_default(),
            model: text("model"),
            effort: text("effort"),
        }
    }
}

/// A review task as it is made, for what else must hold of it then.
pub struct Made<'a> {
    pub task_id: &'a str,
    pub slug: &'a str,
    pub thread_id: &'a str,
    /// The pull request's title.
    pub title: &'a str,
}

/// A review asked for.
pub struct Asked {
    pub envelope: Envelope,
    pub project_id: String,
    /// Its link, or its number in the project's repository.
    pub pull_request: String,
    pub lead: Lead,
    /// What the person asked for, in their words.
    pub request: Option<String>,
    /// The head an earlier review of it saw: this one reviews what was pushed after it.
    pub since: Option<String>,
    /// Its lead waits for the task's plan, which the person can hold or change, to start it; else it starts at once.
    pub planned: bool,
    /// Reviews a pull request that merged already, from the head it merged; one closed without merging has nothing to read.
    pub after_merge: bool,
    /// Whether an automation's reviews post themselves, where one asks for it; else the person's own setting says.
    pub posts: Option<bool>,
}

/// Whether its lead started; planned, whether its copy is there for one to read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leading {
    Yes,
    /// It couldn't, which its thread says.
    No,
    /// It was stopped, with its task, as it started: nothing failed.
    Stopped,
}

/// A review task that started, or the one reviewing that pull request already.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Started {
    pub task_id: String,
    pub slug: String,
    pub thread_id: String,
    /// The pull request as people say it: pull request #12.
    pub name: String,
    pub title: String,
    pub author: String,
    pub outside: bool,
    /// It was under way already: nothing new started.
    pub already: bool,
    /// The review asked for is over (posted, or its task closed): asked again as the same request, nothing starts.
    pub done: bool,
    pub leading: Leading,
    /// A review of it posts itself once drafted.
    pub posts: bool,
}

/// The rows of one, as its command's receipt keeps them.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Rows {
    task_id: String,
    slug: String,
    thread_id: String,
    folder_id: String,
    path: String,
}

/// The pull request as the review's link keeps it, its fields in the TypeScript's order.
pub(super) fn reviewed(
    place: &Place,
    (pull, fetched): (&ChangeToReview, &Fetched),
    (author, outside, since): (&str, bool, Option<&str>),
) -> Json {
    let (change, words) = (&pull.change, place.host.words());
    let texts = |all: &[String]| -> Json {
        let all = all.iter().map(|one| Json::from(one.as_str()));
        Json::List(all.collect())
    };
    fields! {
        "repository" => texts(&place.path),
        "number" => change.number.0,
        "url" => change.url.as_str(),
        "title" => change.title.as_str(),
        "author" => author,
        "member" => pull.member,
        "fork" => pull.fork.as_deref().map(texts),
        "outside" => outside,
        "head" => fetched.head.as_str(),
        "base" => change.target.as_str(),
        "baseCommit" => fetched.base_commit.as_str(),
        "merged" if (change.state == ChangeState::Merged).then_some(true),
        "since" if since,
        "additions" => change.additions.map(|lines| lines.0),
        "deletions" => change.deletions.map(|lines| lines.0),
        "changedFiles" => change.changed_files.map(|files| files.0),
        "words" => fields! { "noun" => words.noun, "short" => words.short, "prefix" => words.prefix },
    }
}

/// Its branch as its host names it: a fork's by who has it.
pub(super) fn branch_of(pull: &ChangeToReview) -> String {
    match &pull.fork {
        None => pull.change.source.clone(),
        Some(fork) => match fork.first() {
            Some(owner) => format!("{owner}:{}", pull.change.source),
            None => pull.change.source.clone(),
        },
    }
}

/// Where a pull request under review is.
pub(super) struct On<'a> {
    pub connection_id: &'a str,
    pub product: &'a str,
    /// Its repository's path there.
    pub path: &'a str,
    pub words: &'a ChangeWords,
}

/// The link of a task to a pull request it reviews, but for its id, its times and what was seen of it.
pub(super) fn link_row(
    (project_id, task_id): (&str, &str),
    on: On<'_>,
    change: &ChangeRequest,
) -> Set {
    let (words, number) = (on.words, change.number);
    set!("external_links";
        "project_id" => project_id.to_owned(),
        "task_id" => task_id.to_owned(),
        "connection_id" => on.connection_id.to_owned(),
        "product" => on.product.to_owned(),
        "kind" => "review".to_owned(),
        "external_id" => change.id.clone(),
        "ref" => format!("{}{}{number}", on.path, words.prefix),
        "key" => format!("{} {}{number}", words.short, words.prefix),
        "url" => change.url.clone(),
    )
}

/// Its title, cut at a word, so it reads as words.
fn title_of(words: &ChangeWords, change: (&str, &str)) -> String {
    let (number, title) = change;
    let full = format!("Review {}{number}: {title}", words.prefix);
    if js::length(&full) <= TITLE_LENGTH {
        return full;
    }
    let cut = js::slice_to(&full, TITLE_LENGTH - 1);
    format!("{}…", LAST_WORD.without_first(&cut))
}

/// One reviewing it still, where one is: asked twice, nothing starts twice.
fn reviewing(
    connection: &Connection,
    (project_id, url): (&str, &str),
) -> Result<Option<(String, String, String)>, ReadError> {
    let already = "SELECT k.id, k.slug, t.id FROM external_links x
        JOIN tasks k ON k.id = x.task_id JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
        WHERE x.project_id = ?1 AND x.kind = 'review' AND x.url = ?2 AND k.state = 'open' ORDER BY k.created_at DESC LIMIT 1";
    first(connection, already, (project_id, url), |row| {
        Ok((row.get(0)?, row.get(1)?, row.get(2)?))
    })
}

/// What a review task's rows are made of.
struct Making {
    envelope: Envelope,
    project_id: String,
    request: Option<String>,
    binding: Binding,
    connection_id: String,
    product: &'static str,
    /// What its link is called there, and how the pull request reads.
    path: String,
    words: ChangeWords,
    pull: ChangeToReview,
    snapshot: Json,
    outside: bool,
    title: String,
    device_id: String,
    worktree_root: PathBuf,
}

impl Making {
    fn make<E: From<ActError>>(
        &self,
        writing: &Writing<'_>,
        also: impl FnOnce(&Writing<'_>, &Made<'_>) -> Result<(), E>,
        links: impl FnOnce(&Writing<'_>, &str) -> Result<(), ActError>,
    ) -> Result<Rows, E> {
        let rows = self.rows(writing)?;
        // Named in the transaction that makes it, before its card is shown.
        links(writing, &rows.task_id)?;
        let shown = post_card(writing, &self.project_id, &rows.task_id);
        shown?;
        // Found by the pull request it reviews, as by its title.
        index_task(writing, &rows.task_id)?;
        let made = Made {
            task_id: &rows.task_id,
            slug: &rows.slug,
            thread_id: &rows.thread_id,
            title: &self.pull.change.title,
        };
        also(writing, &made)?;
        Ok(rows)
    }

    fn rows(&self, writing: &Writing<'_>) -> Result<Rows, ActError> {
        let (project, change) = (self.project_id.as_str(), &self.pull.change);
        let taken: Vec<String> = writing.read(|connection| {
            let live = "SELECT 1 FROM projects WHERE id = ?1 AND archived_at IS NULL";
            if first(connection, live, [project], |_| Ok(()))?.is_none() {
                return Err(ActError::not_found("project", project));
            }
            let taken = "SELECT slug FROM tasks WHERE project_id = ?1";
            Ok(rows(connection, taken, [project], |row| row.get(0))?)
        })?;
        let (at, task_id) = (writing.timestamp()?, writing.id::<kinds::Task>()?);
        let named = format!("review {} {}", change.number, change.title);
        let slug = free_slug(&slugify(&named, "review"), &taken);
        let request = self.request.as_deref().map(trim);
        let request = request.filter(|words| !words.is_empty());
        let columns = set!("tasks";
            "id" => task_id.clone(),
            "project_id" => project.to_owned(),
            "title" => self.title.clone(),
            "description" => String::new(),
            "request" if request.map(str::to_owned),
            "slug" => slug.clone(),
            "created_by_actor_id" => self.envelope.actor_id.clone(),
            "created_at" => at.clone(),
        );
        new_task(writing, TaskState::Open, columns, "Reviews.start")?;
        let thread_id = writing.id::<kinds::Thread>()?;
        writing.insert(&set!("threads";
            "id" => thread_id.clone(),
            "project_id" => project.to_owned(),
            "kind" => "task".to_owned(),
            "task_id" => task_id.clone(),
            "created_at" => at.clone(),
        ))?;
        writing.insert(&set!("task_repository_requirements";
            "id" => writing.id::<kinds::TaskRequirement>()?,
            "project_id" => project.to_owned(),
            "task_id" => task_id.clone(),
            "binding_id" => self.binding.id.clone(),
            "access" => "read".to_owned(),
            "base_ref" => change.target.clone(),
        ))?;
        // A copy to read, on no branch of its own: the folder keeps the pull request's branch as its host names it.
        let folder_id = writing.id::<kinds::Folder>()?;
        let path = (self.worktree_root.join(&self.binding.project_slug))
            .join(&slug)
            .join(&self.binding.slug);
        let path = path.to_string_lossy().into_owned();
        writing.insert(&set!("folders";
            "id" => folder_id.clone(),
            "project_id" => project.to_owned(),
            "task_id" => task_id.clone(),
            "binding_id" => self.binding.id.clone(),
            "device_id" => self.device_id.clone(),
            "access" => "read".to_owned(),
            "path" => path.clone(),
            "base_ref" => change.target.clone(),
            "branch" => branch_of(&self.pull),
            "state" => "preparing".to_owned(),
            "created_at" => at.clone(),
        ))?;
        let words = &self.words;
        let on = On {
            connection_id: &self.connection_id,
            product: self.product,
            path: &self.path,
            words,
        };
        let link = link_row((project, &task_id), on, change)
            .with("id", writing.id::<kinds::ExternalLink>()?)
            .with("created_at", at.clone())
            .with("updated_at", at);
        writing.insert(&seen(link, &self.snapshot))?;
        writing.record(&Fact {
            project_id: Some(project),
            aggregate_type: AggregateType::Task,
            aggregate_id: &task_id,
            revision: 1,
            kind: "task.created",
            payload: fields! {
                "title" => self.title.as_str(),
                "reviews" => change.url.as_str(),
                "outside" => self.outside,
                "repositories" => vec![Json::from(self.binding.slug.as_str())],
            },
            actor_id: &self.envelope.actor_id,
            command_id: Some(&self.envelope.command_id),
        })?;
        Ok(Rows {
            task_id,
            slug,
            thread_id,
            folder_id,
            path,
        })
    }
}

impl Reviews {
    /// Starts a review task on a pull request, by its link or its number in the project's repository: fetches its head into a
    /// read-only copy, opens the task with the person's words, and starts its lead on it. The task reviewing it already, where
    /// there is one. `links` names the task made in what asked for it, and `also` is what else must hold of it, both in the
    /// transaction that makes it.
    pub async fn start<E>(
        &self,
        asked: Asked,
        links: impl FnOnce(&Writing<'_>, &str) -> Result<(), ActError> + Send + 'static,
        also: impl FnOnce(&Writing<'_>, &Made<'_>) -> Result<(), E> + Send + 'static,
    ) -> Result<Started, E>
    where
        E: From<ActError> + From<WriteError> + Send + 'static,
    {
        let inner = &self.0;
        let place = inner
            .projects
            .place_of(&asked.project_id, &asked.pull_request, true);
        let place = place.await.map_err(|error| refused(error.read()))?;
        let host = place.host.clone();
        if !host.capabilities().reviews {
            return Err(ActError::from(Refusal::of(Why::Unsupported)).into());
        }
        let repository = host.repository(&place.path).await.map_err(of_host)?;
        let pull = host.change_to_review(&repository, place.number).await;
        let pull = pull.map_err(of_host)?;
        let (change, words) = (&pull.change, host.words());
        let name = format!("{} {}{}", words.noun, words.prefix, change.number);
        let is_read = change.state == ChangeState::Open
            || (asked.after_merge && change.state == ChangeState::Merged);
        if !is_read {
            let state = Some(change.state.as_str().to_owned());
            let closed = Refusal::of(Why::Closed).called(&name);
            return Err(ActError::from(Refusal { state, ..closed }).into());
        }
        let outside = from_outside(pull.member, pull.fork.as_deref());
        let author = change.author.as_ref();
        let author = author.map_or("ghost", |author| author.login.as_str());
        let author = author.to_owned();
        let (project, url) = (asked.project_id.clone(), change.url.clone());
        let read = move |connection: &Connection| {
            let already = reviewing(connection, (&project, &url))?;
            Ok::<_, ReadError>((already, switches(connection)?.post_team_reviews))
        };
        let read = inner.reads.run(Lane::Interactive, read).await;
        let (already, team) = read.map_err(ActError::from)?;
        let mut started = Started {
            task_id: String::new(),
            slug: String::new(),
            thread_id: String::new(),
            name,
            title: change.title.clone(),
            author,
            outside,
            already: true,
            done: false,
            leading: Leading::No,
            // An automation's review posts itself where the person let its reviews; anyone else's, where their setting does.
            posts: !outside && asked.posts.unwrap_or(team),
        };
        if let Some((task_id, slug, thread_id)) = already {
            return Ok(Started {
                task_id,
                slug,
                thread_id,
                ..started
            });
        }
        inner.can_lead(&asked.lead.agent_id)?;
        let here = place.binding.path.clone();
        let here = here.ok_or_else(|| ActError::from(Refusal::of(Why::RepositoryUnconnected)))?;
        let from = FetchedFrom {
            git: &inner.git,
            host: host.as_ref(),
            repository: &repository,
            path: &place.path,
            here: &here,
        };
        let fetched = Box::pin(from.fetch(&pull, &started.name)).await?;
        let about = (started.author.as_str(), outside, asked.since.as_deref());
        let number = change.number.to_string();
        let making = Making {
            snapshot: reviewed(&place, (&pull, &fetched), about),
            title: title_of(&words, (&number, &change.title)),
            envelope: asked.envelope,
            project_id: asked.project_id.clone(),
            request: asked.request,
            connection_id: place.connection_id,
            product: host.product().as_str(),
            path: place.path.join("/"),
            words,
            binding: place.binding,
            outside,
            device_id: inner.instance.device_id.clone(),
            worktree_root: inner.worktree_root.clone(),
            pull,
        };
        let (actor_id, url) = (
            making.envelope.actor_id.clone(),
            making.pull.change.url.clone(),
        );
        let made = inner.ledger.write(None, move |writing| {
            // Whether this request made the task now, or its receipt answers for one made before.
            let mut fresh = false;
            let rows = writing.once(&making.envelope, Some(&making.project_id), || {
                fresh = true;
                making.make(writing, also, links)
            })?;
            Ok::<_, E>((rows, fresh))
        });
        let (rows, fresh) = made.await?;
        started.task_id.clone_from(&rows.task_id);
        started.slug.clone_from(&rows.slug);
        started.thread_id.clone_from(&rows.thread_id);
        // The same request again, whose task is over (an open one is the one reviewing it already): it stands as it ended.
        // Nothing of it is prepared again, against the head and the copy it read then; a new request makes a review of its own.
        if !fresh {
            started.done = true;
            return Ok(started);
        }
        started.already = false;
        let of = (asked.project_id.as_str(), &rows);
        if !inner.copies(of, &here, (&fetched, &started.name)).await? {
            return Ok(started);
        }
        // Planned, its lead waits for the plan to start it; else it starts now.
        started.leading = match asked.planned {
            true => Leading::Yes,
            false => {
                let of = (rows.thread_id.as_str(), url.as_str(), started.name.as_str());
                inner.leads(of, &asked.lead, &actor_id).await?
            }
        };
        Ok(started)
    }
}

/// What finding one refused with, as what starts one refuses.
pub(super) fn refused(error: crate::failed::Failed) -> ActError {
    error.into_act()
}

impl Inner {
    /// Its copy, once its task is kept: a repository of its own, detached at the head fetched, in a folder of its own. Whether
    /// it could be made; where it couldn't, its thread says so.
    async fn copies(
        &self,
        (project_id, rows): (&str, &Rows),
        here: &Path,
        (fetched, name): (&Fetched, &str),
    ) -> Result<bool, ActError> {
        let path = free_path(Path::new(&rows.path)).await;
        let copied = self.copy(here, &path, fetched).await;
        if let Err(error) = &copied {
            tracing::warn!(%error, "Could not make a copy of a pull request to read");
        }
        let done = copied.is_ok();
        let (project_id, system) = (project_id.to_owned(), self.instance.system_id.clone());
        let (rows, name) = (rows.clone(), name.to_owned());
        let (head, base) = (fetched.head.clone(), fetched.base_commit.clone());
        let ending = self.ledger.write(None, move |writing| {
            let path = path.to_string_lossy().into_owned();
            let columns = match done {
                true => set!("folders";
                    "state" => "ready".to_owned(),
                    "path" => path.clone(),
                    "base_commit" => base,
                ),
                false => set!("folders"; "state" => "failed".to_owned()),
            };
            let revision = writing.change(&rows.folder_id, &columns)?;
            writing.record(&Fact {
                project_id: Some(&project_id),
                aggregate_type: AggregateType::Folder,
                aggregate_id: &rows.folder_id,
                revision,
                kind: if done { "folder.ready" } else { "folder.failed" },
                payload: fields! { "path" => path, "head" => head, "read" => true },
                actor_id: &system,
                command_id: None,
            })?;
            if !done {
                let title = format!("Althar couldn’t make a copy of the {name}’s code to read.");
                let notice = content!(Notice; "source" => "runtime", "severity" => "error", "title" => title);
                add_item(writing, &At::of(&project_id, &rows.thread_id), &notice)?;
            }
            Ok::<_, ActError>(())
        });
        ending.await?;
        Ok(done)
    }

    /// Makes a copy to read of what was fetched, where the disk has the room for it.
    pub(super) async fn copy(
        &self,
        here: &Path,
        path: &Path,
        fetched: &Fetched,
    ) -> Result<(), ActError> {
        let commits = (fetched.head.as_str(), fetched.base_commit.as_str());
        copy_reviewed((&self.git, &self.room), here, path, commits).await
    }
}

/// The path, or the next free one after it.
pub(super) async fn free_path(path: &Path) -> PathBuf {
    let path = path.to_owned();
    let given = path.clone();
    let looked = tokio::task::spawn_blocking(move || {
        let mut free = path.clone();
        let mut n = 2;
        while free.exists() {
            let mut named = path.clone().into_os_string();
            named.push(format!("-{n}"));
            free = named.into();
            n += 1;
        }
        free
    });
    looked.await.unwrap_or(given)
}
