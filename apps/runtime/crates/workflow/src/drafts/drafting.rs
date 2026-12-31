//! An issue drafted by an agent (`draft`, packages/runtime/src/coordinator/issueDrafts.ts): where it goes, from what was named
//! and where the project's issues come from, asked where that isn't clear, never guessed; what it is filed with, read against
//! its tracker; and its card, in the thread it is drafted in. Nothing reaches the tracker until the person files it, or its
//! agent files it at once, where they said to.

use std::sync::Arc;

use althar_connectors::errors::ConnectorFailed;
use althar_connectors::model::{
    ChosenField, Container, IssueField, Priority, Product, Tracker, Workspace,
};
use althar_connectors::products::info_of;
use althar_domain::{AggregateType, kinds};
use althar_kit::js::{by_language, trim};
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::states::issue_drafts::new_issue_draft;
use althar_record::{Writing, fields, set};
use althar_rt_place::connections::{Connections, container_among, hostname_of};
use althar_rt_place::issues::fields::{At as FieldsAt, Choices, Read, Wanted, same};
use althar_rt_place::issues::keys::in_repositories;
use althar_rt_read::project;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Lane, ReadError};
use futures_util::stream::{self, StreamExt as _};

use super::issue::{Row, labels_of};
use super::proposing::{By, refused};
use super::{Drafts, record};
use crate::changes::records::json_of;
use crate::failed::Failed;

/// How long a list of choices may be, said to an agent.
const CHOICES: usize = 20;

/// How many trackers are asked at once where issues go.
const ASKING: usize = 4;

/// An issue as an agent drafts it.
pub(super) struct ToDraft {
    /// Where it goes: the tracker and the container named, by the names their people know.
    pub tracker: Option<String>,
    pub container: Option<String>,
    pub title: String,
    pub body: String,
    pub labels: Vec<String>,
    /// What else it is filed with, its priority among them.
    pub fields: Wanted,
    /// The task whose lead drafts it: where its own issue came from is where an unnamed draft goes.
    pub task_id: Option<String>,
}

/// A connected tracker a draft can go to, by the name it is told apart by.
struct Candidate {
    connection_id: String,
    product: Product,
    tracker: Arc<dyn Tracker>,
    /// Its product's name, and its workspace, its site, or its site and account, where another connection would share the
    /// name: Linear (FNT), Jira (acme.atlassian.net).
    label: String,
    host: String,
    login: String,
    workspace: Option<Workspace>,
}

/// The host of an address, or of one as typed: acme.atlassian.net.
fn host_of(address: &str) -> String {
    let there = match hostname_of(address) {
        host if host.is_empty() => hostname_of(&format!("https://{address}")),
        host => host,
    };
    match there.is_empty() {
        true => trim(address).to_lowercase(),
        false => there,
    }
}

impl Candidate {
    /// Whether it is the one a person named: by its product, its service, its name, the label it is told apart by, its site's
    /// address or host, its account, its workspace, or its connection.
    fn is_named(&self, typed: &str) -> bool {
        let info = info_of(self.product);
        let names = [
            self.product.as_str(),
            info.service.as_str(),
            info.name,
            &self.label,
            &self.connection_id,
            &self.login,
        ];
        let workspace = self.workspace.as_ref();
        names.iter().any(|name| same(name, typed))
            || workspace.is_some_and(|its| same(&its.key, typed) || same(&its.name, typed))
            || host_of(typed) == self.host
    }
}

/// Every ready tracker, each told apart from another of its name by its site, and its account where they share one, in the
/// order of their names, so choices read the same each time they are said.
async fn candidates(connections: &Connections) -> Result<Vec<Candidate>, ReadError> {
    let trackers = connections.trackers().await?;
    let infos = connections.list().await?;
    let mut known: Vec<Candidate> = (trackers.into_iter())
        .map(|one| {
            let info = infos.iter().find(|info| info.id == one.connection_id);
            Candidate {
                connection_id: one.connection_id,
                product: one.product,
                tracker: one.tracker,
                label: String::new(),
                host: host_of(info.map_or("", |info| &info.web_url)),
                login: info.map_or_else(String::new, |info| info.login.clone()),
                workspace: one.workspace,
            }
        })
        .collect();
    let labels: Vec<String> = known.iter().map(|one| label_among(one, &known)).collect();
    for (one, label) in known.iter_mut().zip(labels) {
        one.label = label;
    }
    known.sort_by(|a, b| by_language(&a.label, &b.label));
    Ok(known)
}

fn label_among(one: &Candidate, known: &[Candidate]) -> String {
    let name = info_of(one.product).name;
    let named = || (known.iter()).filter(|other| info_of(other.product).name == name);
    if named().count() == 1 {
        return name.to_owned();
    }
    if let Some(workspace) = &one.workspace {
        let shares = |other: &&Candidate| {
            (other.workspace.as_ref()).is_some_and(|other| other.name == workspace.name)
        };
        if named().filter(shares).count() == 1 {
            return format!("{name} ({})", workspace.name);
        }
    }
    let (host, login) = (&one.host, &one.login);
    match named().filter(|other| other.host == *host).count() {
        1 => format!("{name} ({host})"),
        _ => format!("{name} ({host}, {login})"),
    }
}

/// A container as it is named to an agent: its key, and its name where that says more.
fn container_words(container: &Container) -> String {
    match &container.key {
        Some(key) if *key != container.name => format!("{key} ({})", container.name),
        _ => container.name.clone(),
    }
}

fn listed(mut choices: Vec<String>) -> String {
    if choices.len() > CHOICES {
        let more = choices.len() - CHOICES;
        choices.truncate(CHOICES);
        choices.push(format!("and {more} more"));
    }
    choices.join(", ")
}

/// Where a project's issues have come from, or gone: a connection, and where on it by its name.
type Before = (String, String);

/// Where the issue a task came from is, then where the project's do: the newest issue a task came from, or a draft filed.
fn came_from(
    connection: &Connection,
    project_id: &str,
    task_id: Option<&str>,
) -> Result<Vec<Before>, ReadError> {
    let own = "SELECT connection_id, coalesce(json_extract(snapshot, '$.container'), '') AS container
              FROM external_links WHERE task_id = ?1 AND kind = 'issue' AND connection_id IS NOT NULL
            ORDER BY created_at LIMIT 1";
    let usual = "SELECT connection_id, coalesce(json_extract(snapshot, '$.container'), '') AS container, created_at AS at
              FROM external_links WHERE project_id = ?1 AND kind = 'issue' AND connection_id IS NOT NULL
            UNION ALL
            SELECT connection_id, container_name AS container, decided_at AS at
              FROM issue_drafts WHERE project_id = ?1 AND state = 'filed'
            ORDER BY at DESC LIMIT 20";
    let mut before: Vec<Before> = Vec::new();
    if let Some(task_id) = task_id {
        let own = first(connection, own, [task_id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
        before.extend(own);
    }
    before.extend(rows(connection, usual, [project_id], |row| {
        Ok((row.get(0)?, row.get(1)?))
    })?);
    Ok(before)
}

fn couldnt_ask(failed: ConnectorFailed) -> Failed {
    let said = failed.message;
    refused(format!(
        "Althar couldn't ask the tracker where issues go: {said}"
    ))
}

/// Text as typed, where there is any.
fn typed(text: &Option<String>) -> Option<&str> {
    let text = text.as_deref().map(trim);
    text.filter(|text| !text.is_empty())
}

/// The trackers there are to name, said after what is wrong with the one there is.
fn or_named(labels: &str) -> String {
    match labels {
        "" => String::new(),
        labels => format!(", as tracker: {labels}"),
    }
}

impl Drafts {
    /// The tracker and container a draft goes to. A container named without a tracker, or with one several connections answer
    /// to, is looked for on each; found on more than one, which is asked.
    async fn place_for(
        &self,
        project_id: &str,
        draft: &ToDraft,
    ) -> Result<(Candidate, Container), Failed> {
        let connections = &self.0.connections;
        let mut trackers = candidates(connections).await?;
        let home = connections.project_repository(project_id).await;
        let home = home.unwrap_or_default();
        let (id, task) = (project_id.to_owned(), draft.task_id.clone());
        let read = (self.0.reads).run(Lane::Background, move |connection| {
            let bound = project::tracker(connection, &id)?;
            Ok((bound, came_from(connection, &id, task.as_deref())?))
        });
        let (bound, before) = read.await?;
        let labels: Vec<String> = trackers.iter().map(|one| one.label.clone()).collect();
        let labels = labels.join(", ");
        let named = typed(&draft.tracker);
        // Bound to a workspace no longer connected, or needing sign-in again, it waits for that one, never going to another
        // unasked.
        if let (Some(bound), None) = (&bound, named)
            && !(trackers.iter()).any(|one| one.connection_id == bound.connection_id)
        {
            return Err(self.waits_for(bound, &labels).await?);
        }
        if let Some(named) = named {
            trackers.retain(|one| one.is_named(named));
        }
        if trackers.is_empty() {
            return Err(refused(match (labels.is_empty(), named) {
                (true, _) => "The person has no tracker connected to Althar, so there is nowhere to draft an issue. They connect one in Settings.".to_owned(),
                (_, named) => {
                    let named = named.unwrap_or_default();
                    format!("No tracker called {named} is connected. Connected: {labels}.")
                }
            }));
        }
        if let Some(wanted) = typed(&draft.container) {
            return within(trackers, wanted).await;
        }
        // Of several, the one the project is bound to or its issues come from, then the one its repository is on.
        let mut order = Vec::new();
        order.extend(bound.as_ref().map(|bound| bound.connection_id.as_str()));
        order.extend(before.iter().map(|(id, _)| id.as_str()));
        order.extend(home.as_ref().map(|home| home.connection_id.as_str()));
        let at = |id: &str| trackers.iter().position(|one| one.connection_id == id);
        let chosen = match trackers.len() {
            1 => Some(0),
            _ => order.into_iter().find_map(at),
        };
        let Some(chosen) = chosen else {
            let choices: Vec<&str> = trackers.iter().map(|one| one.label.as_str()).collect();
            let choices = choices.join(", ");
            return Err(refused(format!(
                "Say which tracker it goes on, as tracker: {choices}."
            )));
        };
        let chosen = trackers.swap_remove(chosen);
        let containers = chosen.tracker.containers().await.map_err(couldnt_ask)?;
        let is_its = |id: &str| id == chosen.connection_id;
        let its_own = || {
            let bound = bound.as_ref().filter(|bound| is_its(&bound.connection_id));
            let container = bound?.container.as_ref()?;
            let by_id = containers.iter().find(|one| one.id == container.id);
            by_id.or_else(|| container_among(&containers, &container.name))
        };
        let of_home = || {
            let home = home.as_ref().filter(|home| is_its(&home.connection_id))?;
            container_among(&containers, &home.path.join("/"))
        };
        let as_before = || {
            let there = before
                .iter()
                .filter(|(id, name)| is_its(id) && !name.is_empty());
            there
                .filter_map(|(_, name)| container_among(&containers, name))
                .next()
        };
        let only = || containers.first().filter(|_| containers.len() == 1);
        let found = its_own().or_else(of_home).or_else(as_before).or_else(only);
        if let Some(found) = found {
            let found = found.clone();
            return Ok((chosen, found));
        }
        let tracker = &chosen.label;
        Err(refused(match containers.is_empty() {
            true => format!("This account can't file issues anywhere on {tracker}."),
            false => {
                let choices = listed(containers.iter().map(container_words).collect());
                format!("Say where on {tracker} it goes, as container: {choices}.")
            }
        }))
    }

    /// Why a project's drafts wait for the tracker it is bound to: gone, or signed out.
    async fn waits_for(
        &self,
        bound: &althar_wire::generated::ProjectTracker,
        labels: &str,
    ) -> Result<Failed, ReadError> {
        let gone = bound.gone.as_ref().and_then(Option::as_ref);
        let (product, workspace) = match gone {
            Some(gone) => (gone.product.clone(), gone.workspace.clone()),
            None => {
                let infos = self.0.connections.list().await?;
                let info = infos.into_iter().find(|one| one.id == bound.connection_id);
                info.map_or_else(Default::default, |info| {
                    let workspace = info.workspace.map(|workspace| workspace.name);
                    (info.product, workspace)
                })
            }
        };
        let name = Product::from_text(&product).map_or(product.as_str(), |its| info_of(its).name);
        let tracker = match workspace {
            Some(workspace) => format!("{name} ({workspace})"),
            None => name.to_owned(),
        };
        let or = or_named(labels);
        Ok(refused(match gone {
            Some(_) => format!(
                "This project's issues go to {tracker}, which is no longer connected. The person connects it again in Settings, or binds the project to another in its settings; or name another tracker for this one{or}."
            ),
            None => format!(
                "This project's issues go to {tracker}, which needs signing in again. The person signs in to it again in Settings; or name another tracker for this one{or}."
            ),
        }))
    }

    /// Drafts an issue, and posts its card in its thread; filed at once where `by` says to. Its row then, and what of what was
    /// asked was left off, and why. The same title for the same place, waiting in the same thread, is the same draft: an agent
    /// that calls again, unsure the first worked, gets the first.
    pub(super) async fn draft(&self, by: By, draft: ToDraft) -> Result<(Row, Vec<String>), Failed> {
        let title = trim(&draft.title).to_owned();
        if title.is_empty() {
            return Err(refused("Give the issue a title."));
        }
        let (at, container) = self.place_for(&by.project_id, &draft).await?;
        let of = [
            by.thread_id.clone(),
            title.to_lowercase(),
            at.connection_id.clone(),
            container.id.clone(),
        ];
        let waiting = (self.0.reads).run(Lane::Background, move |connection| {
            let waiting = "SELECT id, title FROM issue_drafts
              WHERE thread_id = ?1 AND state = 'pending' AND lower(title) = ?2
                AND connection_id = ?3 AND container = ?4";
            first(connection, waiting, of, |row| row.get::<_, String>(0))
        });
        let waiting = waiting.await?;
        if let Some(id) = waiting.as_ref().filter(|_| !by.direct) {
            return Ok((self.row(id).await?, Vec::new()));
        }
        let (read, labels) = fields_for(&at, &container, &draft).await;
        // A tracker without priorities files it at its own default: none is kept to show.
        let can = at.tracker.capabilities();
        let priority = draft.fields.priority.filter(|priority| {
            *priority != Priority::None && can.changes.contains(&IssueField::Priority)
        });
        let kept = Kept {
            title,
            body: trim(&draft.body).to_owned(),
            labels,
            priority: priority.map(|priority| priority.as_str().to_owned()),
            fields: json_of(&read.change),
        };
        let (direct, actor) = (by.direct, by.actor_id.clone());
        let keeping = move |writing: &Writing<'_>| match waiting {
            Some(id) => kept.over(writing, &by, id),
            None => kept.insert(writing, &by, (&at, &container)),
        };
        let id = self.0.ledger.write(None, keeping).await?;
        if direct {
            self.file_issue(&actor, &id, None).await?;
        }
        Ok((self.row(&id).await?, read.left))
    }

    async fn row(&self, id: &str) -> Result<Row, Failed> {
        let id = id.to_owned();
        let read = (self.0.reads).run(Lane::Background, move |connection| {
            Ok(Row::read(connection, &id))
        });
        Ok(read.await??)
    }
}

/// The container of one of these trackers named so.
async fn within(
    mut trackers: Vec<Candidate>,
    wanted: &str,
) -> Result<(Candidate, Container), Failed> {
    let alone = trackers.len() == 1;
    let asking: Vec<_> = (trackers.iter())
        .map(|one| one.tracker.containers())
        .collect();
    let asked: Vec<_> = stream::iter(asking).buffered(ASKING).collect().await;
    // One tracker's failure to say stands where it is the only one asked; of several, those that answer are enough.
    let mut all = Vec::new();
    for containers in asked {
        all.push(match containers {
            Err(failed) if alone => return Err(couldnt_ask(failed)),
            containers => containers.unwrap_or_default(),
        });
    }
    let found = |(at, containers): (usize, &Vec<Container>)| {
        let container = container_among(containers, wanted)?;
        Some((at, container.clone()))
    };
    let mut found: Vec<(usize, Container)> = all.iter().enumerate().filter_map(found).collect();
    if found.len() > 1 {
        let choices: Vec<&str> = (found.iter())
            .filter_map(|(at, _)| Some(trackers.get(*at)?.label.as_str()))
            .collect();
        let choices = choices.join(", ");
        return Err(refused(format!(
            "Say which tracker it goes on, as tracker: {choices}."
        )));
    }
    if let Some((at, container)) = found.pop() {
        return Ok((trackers.swap_remove(at), container));
    }
    let named = |(one, containers): (&Candidate, &Vec<Container>)| {
        let words = |container: &Container| match alone {
            true => container_words(container),
            false => format!("{}: {}", one.label, container_words(container)),
        };
        containers.iter().map(words).collect::<Vec<_>>()
    };
    let choices: Vec<String> = trackers.iter().zip(&all).flat_map(named).collect();
    let nowhere = choices.is_empty();
    let choices = listed(choices);
    Err(refused(match trackers.first().filter(|_| alone) {
        None => format!(
            "No connected tracker has anywhere called {wanted} for issues. They have: {choices}."
        ),
        Some(one) if nowhere => {
            format!("This account can't file issues anywhere on {}.", one.label)
        }
        Some(one) => format!(
            "{} has nowhere called {wanted} for issues. It has: {choices}.",
            one.label
        ),
    }))
}

/// What else a draft is filed with, read against where it goes, and its labels. A label is left off here where the tracker
/// makes none it hasn't, rather than dropped without a word as it files.
async fn fields_for(at: &Candidate, container: &Container, draft: &ToDraft) -> (Read, Vec<String>) {
    let kept = Choices::default();
    let fields = FieldsAt {
        tracker: &*at.tracker,
        issue: None,
        container: &container.id,
        // A repository's issues are its own: the repository is where they are filed.
        repository: in_repositories(at.product).then(|| container.id.clone()),
        read: &kept,
        connection_id: &at.connection_id,
    };
    // Its priority is a draft's own, apart from what else it is filed with.
    let wanted = Wanted {
        priority: None,
        ..draft.fields.clone()
    };
    let mut read = fields.read(&wanted).await;
    let mut labels = labels_of(&draft.labels);
    let makes_none = matches!(
        at.product,
        Product::Linear | Product::Trello | Product::ClickUp
    );
    if labels.is_empty() || !makes_none {
        return (read, labels);
    }
    let known = at
        .tracker
        .choices_in(&container.id, ChosenField::Labels, None);
    let Ok(known) = known.await else {
        return (read, labels);
    };
    let has = |label: &String| known.iter().any(|choice| same(&choice.name, label));
    let missing = labels.iter().filter(|label| !has(label));
    let missing: Vec<String> = missing.map(|label| format!("“{label}”")).collect();
    if !missing.is_empty() {
        let (missing, name) = (missing.join(", "), info_of(at.product).name);
        let known = known.iter().take(CHOICES);
        let known: Vec<&str> = known.map(|choice| choice.name.as_str()).collect();
        let known = known.join(", ");
        read.left.push(format!(
            "{missing}: {name} makes no label it hasn’t. It has: {known}"
        ));
    }
    labels.retain(has);
    (read, labels)
}

/// What a draft says as it is kept.
struct Kept {
    title: String,
    body: String,
    labels: Vec<String>,
    priority: Option<String>,
    fields: Json,
}

impl Kept {
    /// A draft of its own: its id.
    fn insert(
        self,
        writing: &Writing<'_>,
        by: &By,
        (at, container): (&Candidate, &Container),
    ) -> Result<String, ActError> {
        let (id, now) = (writing.id::<kinds::IssueDraft>()?, writing.timestamp()?);
        let columns = set!("issue_drafts";
            "id" => id.clone(),
            "project_id" => by.project_id.clone(),
            "thread_id" => by.thread_id.clone(),
            "connection_id" => at.connection_id.clone(),
            "product" => at.product.as_str().to_owned(),
            "tracker_name" => at.label.clone(),
            "container" => container.id.clone(),
            "container_name" => container.name.clone(),
            "title" => self.title.clone(),
            "body" => self.body,
            "labels" => Json::from(self.labels.clone()).text(),
            "priority" => self.priority.clone(),
            "fields" => self.fields.text(),
            "direct" => i64::from(by.direct),
            "drafted_by_actor_id" => by.actor_id.clone(),
            "created_at" => now.clone(),
            "updated_at" => now,
        );
        new_issue_draft(writing, columns, "IssueDrafts.draft")?;
        let set: Vec<String> = (self.fields.fields().unwrap_or_default().iter())
            .map(|(field, _)| field.clone())
            .collect();
        let payload = fields! {
            "product" => at.product.as_str(),
            "tracker" => at.label.as_str(),
            "container" => container.name.as_str(),
            "title" => self.title,
            "labels" => self.labels,
            "priority" => self.priority,
            "fields" if (!set.is_empty()).then_some(set),
            "direct" if by.direct.then_some(true),
        };
        let of = (AggregateType::IssueDraft, id.as_str(), 1);
        let who = (by.project_id.as_str(), by.actor_id.as_str());
        record(writing, who, of, "issue_draft.drafted", payload)?;
        let place = At::of(&by.project_id, &by.thread_id);
        add_item(writing, &place, &Row::load(writing, &id)?.card())?;
        Ok(id)
    }

    /// Asked to file at once, one waiting for the person is filed as this call drafts it: its body, labels and fields.
    fn over(self, writing: &Writing<'_>, by: &By, id: String) -> Result<String, ActError> {
        let row = Row::load(writing, &id)?;
        if row.state != althar_domain::IssueDraftState::Pending {
            return Ok(id);
        }
        let set = set!("issue_drafts";
            "body" => self.body,
            "fields" => self.fields.text(),
            "labels" => Json::from(self.labels).text(),
            "priority" => self.priority,
            "direct" => 1,
            "updated_at" => writing.timestamp()?,
        );
        let revision = writing.change(&id, &set)?;
        let kind = ("issue_draft.changed", revision);
        row.became(writing, &by.actor_id, kind, |after| {
            fields! { "title" => after.title.as_str() }
        })?;
        Ok(id)
    }
}
