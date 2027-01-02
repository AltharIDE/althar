//! Opening a repository's pull request once its branch is pushed, and keeping it (`publishOne`, `linkIssues`, packages/
//! runtime/src/workflow/changes/changePublishing.ts). Its host gives back one already open from the branch rather than open a
//! second, so asked again after a stop, or after an answer that was lost, there is still one; what it gave is then kept in one
//! transaction.

use althar_connectors::model::{ChangeRequest, ChangeState, NewChange, NewLink, Product};
use althar_domain::{AggregateType, kinds};
use althar_kit::js::trim;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::states::links::{Seen, keep_snapshot, seen as with_snapshot};
use althar_record::{Fact, Writing, fields, set};
use althar_rt_place::code_hosts::pull_request_words::Issue;
use althar_rt_place::policy::conventions::{TitleIssue, conventions_at, rule_of, title_for};
use althar_rt_place::policy::names::NameKind;
use althar_rt_store::cards::touch_card;
use althar_rt_store::plan_parameters::TaskEnd;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::search_rows::index_task;
use althar_rt_store::{ActError, ReadError};

use super::describing::Describing;
use super::publishing::{After, Going, Of, Row};
use super::records::{Snapshot, word_of};
use super::review_record;
use super::turns::Listening;
use crate::drafts::Came;
use crate::failed::Failed;
use crate::outward::Action;

/// Whose write it is.
const BY: &str = "changePublishing.publishOne";

/// What a pull request opens from.
pub(super) struct Opening<'a> {
    pub going: &'a Going,
    /// What came after the repository's last one, for a next.
    pub next: Option<&'a After>,
    /// What was pushed, and the head it was before it was credited.
    pub head: &'a str,
    pub end: &'a str,
    /// Whether the task changes several repositories.
    pub several: bool,
}

/// A pull request opened, as the task keeps it.
pub(super) struct Opened {
    pub seen: Snapshot,
    pub link_id: String,
    pub product: Product,
    pub listening: bool,
    /// One the task was attached to, which its work went to.
    pub attached: bool,
}

impl Opened {
    /// As the step that opened it shows it.
    pub fn shown(&self) -> Json {
        let mut shown = self.seen.clone();
        shown.set("linkId", self.link_id.as_str());
        shown.set("product", self.product.as_str());
        shown.set("listening", self.listening);
        shown.json().clone()
    }
}

/// An issue a task came from.
pub struct IssueLink {
    pub id: String,
    pub project_id: String,
    pub product: String,
    pub key: String,
    pub url: String,
    pub reference: String,
    pub connection_id: Option<String>,
    pub part_of: bool,
}

impl IssueLink {
    /// Whether what was typed names it: its key, its page, or what its tracker calls it, in any case, or its tie's id.
    pub fn is_named(&self, typed: &str) -> bool {
        let wanted = trim(typed).to_lowercase();
        let its = [&self.key, &self.url, &self.reference, &self.id];
        !wanted.is_empty() && its.into_iter().any(|one| one.to_lowercase() == wanted)
    }
}

/// Each issue a task came from, as a pull request names and links it, in the order they were tied to it.
pub fn issues_of(connection: &Connection, task_id: &str) -> Result<Vec<IssueLink>, ReadError> {
    rows(
        connection,
        "SELECT id, product, key, url, ref, connection_id, part_of = 1, project_id FROM external_links WHERE task_id = ?1 AND kind = 'issue'
            ORDER BY created_at, rowid",
        [task_id],
        |row| {
            Ok(IssueLink {
                id: row.get(0)?,
                product: row.get(1)?,
                key: row.get(2)?,
                url: row.get(3)?,
                reference: row.get(4)?,
                connection_id: row.get(5)?,
                part_of: row.get(6)?,
                project_id: row.get(7)?,
            })
        },
    )
}

/// Whether an issue lives on a pull request's own host and repository, which links its key by itself; case aside, as hosts
/// don't mind it.
pub(super) fn is_there(issue: &IssueLink, product: Product, repository: &[String]) -> bool {
    let there = format!("{}#", repository.join("/")).to_lowercase();
    issue.product == product.as_str() && issue.reference.to_lowercase().starts_with(&there)
}

/// A pull request to keep, and the repository's work it is of.
struct Keeping {
    project_id: String,
    task_id: String,
    run_id: String,
    system_id: String,
    connection_id: String,
    product: Product,
    prefix: String,
    row: Row,
    head: String,
    opened: ChangeRequest,
    seen: Snapshot,
}

impl Keeping {
    /// The run's record of this repository's pull request, on this branch: adopted again, as publishing again does. A next
    /// pull request, on a branch of its own, is another, in a change set of the run's without this repository's, else a new one.
    fn repository_change(&self, writing: &Writing<'_>, at: &str) -> Result<(), ActError> {
        let (run, binding, row) = (&self.run_id, &self.row.binding_id, &self.row);
        let opened = &self.opened;
        let state = match opened.state {
            ChangeState::Open if opened.draft => "draft",
            ChangeState::Open => "ready",
            state => word_of(state),
        };
        let before: Option<String> = writing.read(|connection| {
            first(
                connection,
                "SELECT c.id FROM repository_changes c JOIN change_sets s ON s.id = c.change_set_id
                WHERE s.run_id = ?1 AND c.binding_id = ?2 AND c.branch = ?3",
                (run, binding, &row.branch),
                |row| row.get(0),
            )
            .map_err(ActError::from)
        })?;
        if let Some(before) = before {
            let set = set!("repository_changes";
                "head_commit" => self.head.clone(),
                "pull_request_url" => opened.url.clone(),
                "pull_request_state" => state.to_owned(),
                "updated_at" => at.to_owned(),
            );
            writing.change(&before, &set)?;
            return Ok(());
        }
        let set: Option<String> = writing.read(|connection| {
            first(
                connection,
                "SELECT s.id FROM change_sets s WHERE s.run_id = ?1
                        AND NOT EXISTS (SELECT 1 FROM repository_changes c WHERE c.change_set_id = s.id AND c.binding_id = ?2)
                      ORDER BY s.created_at LIMIT 1",
                (run, binding),
                |row| row.get(0),
            )
            .map_err(ActError::from)
        })?;
        let set = match set {
            Some(set) => set,
            None => self.change_set(writing, at)?,
        };
        writing.insert(&set!("repository_changes";
            "id" => writing.id::<kinds::RepositoryChange>()?,
            "project_id" => self.project_id.clone(),
            "change_set_id" => set,
            "binding_id" => binding.clone(),
            "folder_id" => row.folder_id.clone(),
            "base_commit" => row.base_commit.clone(),
            "head_commit" => self.head.clone(),
            "branch" => row.branch.clone(),
            "pull_request_url" => opened.url.clone(),
            "pull_request_state" => state.to_owned(),
            "created_at" => at.to_owned(),
            "updated_at" => at.to_owned(),
        ))?;
        Ok(())
    }

    fn change_set(&self, writing: &Writing<'_>, at: &str) -> Result<String, ActError> {
        let id = writing.id::<kinds::ChangeSet>()?;
        writing.insert(&set!("change_sets";
            "id" => id.clone(),
            "project_id" => self.project_id.clone(),
            "task_id" => self.task_id.clone(),
            "run_id" => self.run_id.clone(),
            "state" => "published".to_owned(),
            "created_at" => at.to_owned(),
        ))?;
        writing.record(&Fact {
            project_id: Some(&self.project_id),
            aggregate_type: AggregateType::ChangeSet,
            aggregate_id: &id,
            revision: 1,
            kind: "change_set.published",
            payload: Json::Fields(Vec::new()),
            actor_id: &self.system_id,
            command_id: None,
        })?;
        Ok(id)
    }

    /// Its link, which its host is listened to by.
    fn link(&self, writing: &Writing<'_>, at: &str) -> Result<String, ActError> {
        let (opened, product) = (&self.opened, self.product.as_str());
        let existing: Option<String> = writing.read(|connection| {
            first(
                connection,
                "SELECT id FROM external_links WHERE task_id = ?1 AND kind = 'change' AND product = ?2 AND external_id = ?3",
                (&self.task_id, product, &opened.id),
                |row| row.get(0),
            )
            .map_err(ActError::from)
        })?;
        if let Some(existing) = existing {
            let seen = Seen {
                snapshot: self.seen.json().clone(),
                set: set!("external_links"; "listening" => 1, "updated_at" => at.to_owned()),
                by: BY,
            };
            keep_snapshot(writing, &existing, seen)?;
            return Ok(existing);
        }
        let id = writing.id::<kinds::ExternalLink>()?;
        let number = format!("{}{}", self.prefix, opened.number);
        let columns = set!("external_links";
            "id" => id.clone(),
            "project_id" => self.project_id.clone(),
            "task_id" => self.task_id.clone(),
            "connection_id" => self.connection_id.clone(),
            "product" => product.to_owned(),
            "kind" => "change".to_owned(),
            "external_id" => opened.id.clone(),
            "ref" => format!("{}{number}", self.seen.repository().join("/")),
            "key" => number,
            "url" => opened.url.clone(),
        );
        let columns = with_snapshot(columns, self.seen.json());
        writing.insert(
            &columns
                .with("listening", 1)
                .with("created_at", at.to_owned())
                .with("updated_at", at.to_owned()),
        )?;
        Ok(id)
    }

    fn keep(&self, writing: &Writing<'_>) -> Result<String, ActError> {
        let at = writing.timestamp()?;
        self.repository_change(writing, &at)?;
        let id = self.link(writing, &at)?;
        writing.record(&Fact {
            project_id: Some(&self.project_id),
            aggregate_type: AggregateType::ExternalLink,
            aggregate_id: &id,
            revision: 1,
            kind: "external_link.change_opened",
            payload: fields! {
                "url" => self.opened.url.as_str(),
                "number" => self.opened.number.0,
                "draft" => self.opened.draft,
            },
            actor_id: &self.system_id,
            command_id: None,
        })?;
        index_task(writing, &self.task_id)?;
        Ok(id)
    }
}

impl Listening {
    /// Opens a repository's pull request from the branch pushed, or takes the one already open from it.
    pub(super) async fn open(
        &self,
        of: Of<'_>,
        row: &Row,
        opening: Opening<'_>,
    ) -> Result<Opened, Failed> {
        let going = opening.going;
        let (host, path) = (going.found.host.as_ref(), &going.repository.path);
        let (product, words) = (host.product(), host.words());
        let task = of.task_id.to_owned();
        let issues = self.read(move |connection| issues_of(connection, &task));
        let issues = issues.await?;
        let change = self.written(of, row, &opening, &issues).await?;
        let prefix = &words.prefix;
        let suffix = opening.several.then(|| format!(":{}", row.binding_id));
        let asking = Action {
            project_id: of.project_id.to_owned(),
            subject: ("task", of.task_id.to_owned()),
            target: format!("{}:{}", product.as_str(), path.join("/")),
            operation: "open_change",
            // One per repository: in a task of several, each opens its own; alone, the key it always had.
            key: format!(
                "open_change:{}:{}{}",
                of.task_id,
                row.branch,
                suffix.unwrap_or_default()
            ),
            request: fields! {
                "title" => change.title.as_str(),
                "source" => change.source.as_str(),
                "target" => change.target.as_str(),
                "draft" => change.draft,
            },
            retryable: true,
            again: None,
        };
        let performing = host.open_change(&going.repository, &change);
        let opened: ChangeRequest = (self.outside)
            .act(asking, None, |_| true, performing)
            .await?;
        let seen = Snapshot::of(&opened, path, &words, None, None);
        let keeping = Keeping {
            project_id: of.project_id.to_owned(),
            task_id: of.task_id.to_owned(),
            run_id: of.run_id.to_owned(),
            system_id: self.instance.system_id.clone(),
            connection_id: going.found.connection_id.clone(),
            product,
            prefix: prefix.to_string(),
            row: row.clone(),
            head: opening.head.to_owned(),
            opened: opened.clone(),
            seen: seen.clone(),
        };
        let keep = move |writing: &Writing<'_>| keeping.keep(writing);
        let link_id = self.ledger.write(None, keep).await?;
        // Each issue the task came from gets a link to it, where its tracker has links: one on its own host links itself.
        let link = NewLink {
            url: opened.url.clone(),
            title: format!("{}: {}", seen.name(), opened.title),
        };
        let elsewhere = issues
            .iter()
            .filter(|issue| !is_there(issue, product, path));
        self.link_issues(of.project_id, elsewhere, &link).await?;
        // And is moved on to review.
        self.issues_follow(of.task_id, Came::Opened, &seen);
        let task = of.task_id.to_owned();
        let touching = move |writing: &Writing<'_>| touch_card(writing, &task);
        self.ledger.write(None, touching).await?;
        self.pace.news(of.task_id, self.now() as f64);
        Ok(Opened {
            seen,
            link_id,
            product,
            listening: true,
            attached: false,
        })
    }

    /// What it says: its title by the person's own rule, else the team's conventions, as the task's worktree has them now; and
    /// its description.
    async fn written(
        &self,
        of: Of<'_>,
        row: &Row,
        opening: &Opening<'_>,
        issues: &[IssueLink],
    ) -> Result<NewChange, Failed> {
        let Opening {
            going, next, end, ..
        } = *opening;
        let (host, path) = (going.found.host.as_ref(), &going.repository.path);
        let product = host.product();
        let conventions = conventions_at(&self.git, &row.path, end).await;
        let rules = self.policies.current(of.project_id).await?.rules;
        let rule = rule_of(NameKind::Title, rules.title_pattern.as_deref());
        let pattern = conventions.title.as_ref();
        let pattern = rule.or(pattern.map(|title| title.pattern.as_str()));
        // Its title carries the first issue's key, as its branch does; its description names each.
        let first = issues.first();
        let following = match next {
            None => None,
            Some(next) => {
                let key = first.map(|issue| issue.key.as_str());
                self.follow_up_of(row, next, key).await?
            }
        };
        // After its last merged or closed, it says which it follows, and then what it does.
        let title = match next.and_then(|next| next.change.as_ref()) {
            None => row.title.clone(),
            Some(last) => {
                let words = following.as_ref().and_then(|its| its.words.as_ref());
                format!("After {}: {}", last.called().1, words.unwrap_or(&row.title))
            }
        };
        let issue = first.map(|issue| TitleIssue {
            key: &issue.key,
            same_host: is_there(issue, product, path),
        });
        let named: Vec<_> = (issues.iter())
            .map(|issue| Issue {
                key: issue.key.clone(),
                url: issue.url.clone(),
                same_host: is_there(issue, product, path),
                part_of: issue.part_of,
            })
            .collect();
        let review = self.review_for(review_record::Of {
            run_id: of.run_id,
            folder_id: &row.folder_id,
            path: &row.path,
            end,
            seal: host.hosting().themed_pictures,
        });
        let review = review.await;
        let describing = Describing {
            issues: &named,
            template: conventions.template.as_ref().map(|doc| doc.text.as_str()),
            since: next.and_then(|next| next.opened_at.as_deref()),
            review: review.as_ref(),
            follow_up: following.as_ref().map(|its| &its.body),
        };
        Ok(NewChange {
            title: title_for(pattern, &title, issue),
            body: self.body_for(row, describing).await?,
            source: row.branch.clone(),
            target: going.target.clone(),
            draft: of.end == TaskEnd::Draft && host.capabilities().drafts,
            from: going.from().cloned(),
        })
    }

    /// Links a pull request on issues elsewhere, each once, by this or its lead's link_pull_request, which shares its key; one
    /// tracker that can't leaves the others linked. Not where the project's rules say not to link issues.
    pub(super) async fn link_issues<'a>(
        &self,
        project_id: &str,
        issues: impl Iterator<Item = &'a IssueLink>,
        link: &NewLink,
    ) -> Result<(), Failed> {
        let rules = self.policies.current(project_id).await?.rules;
        if !rules.links_issues() {
            return Ok(());
        }
        for issue in issues {
            if let Err(error) = self.link_issue(project_id, issue, link).await {
                tracing::warn!(%error, "Could not link the pull request to its issue");
            }
        }
        Ok(())
    }

    async fn link_issue(
        &self,
        project_id: &str,
        linked: &IssueLink,
        link: &NewLink,
    ) -> Result<(), Failed> {
        let Some(connection_id) = &linked.connection_id else {
            return Ok(());
        };
        let (_, adapters) = self.connections.adapters(connection_id).await?;
        let Some(tracker) = adapters.tracker else {
            return Ok(());
        };
        if !tracker.capabilities().links {
            return Ok(());
        }
        let issue = tracker.issue(&linked.reference).await?;
        let linking = Action {
            project_id: project_id.to_owned(),
            subject: ("external_link", linked.id.clone()),
            target: format!("{}:{}", tracker.product().as_str(), linked.key),
            operation: "link_issue",
            key: format!("link_issue:{}:{}", linked.id, link.url),
            request: fields! { "url" => link.url.as_str() },
            retryable: true,
            again: None,
        };
        let asking = async { tracker.link(&issue, link).await.map(|()| true) };
        self.outside.act(linking, None, |_| true, asking).await?;
        Ok(())
    }
}
