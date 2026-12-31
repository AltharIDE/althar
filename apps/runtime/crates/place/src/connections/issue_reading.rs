//! An issue read by its link or its key (`readOf`, packages/runtime/src/connections/issues/issues.ts), on whichever connected
//! tracker has it: for tools, and for a task that comes from one. Not found is said only where no tracker has it; a tracker
//! that couldn't be read is said so, never taken for not having it.

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::model::{Issue, IssueComment, Product};
use althar_connectors::products::{LinkRef, hosted, looks_like_jira, parse_link};
use althar_kit::js::{patterns, trim};
use althar_rt_store::ReadError;
use althar_rt_store::reads::first;
use futures_util::stream::{self, StreamExt as _};

use super::Connections;
use crate::issues::keys::in_repositories;
use crate::issues::words::{COMMENTS, failed_words, issue_words};

patterns! {
    AN_ADDRESS = new(r"^https?://");
    A_NUMBER = new(r"^#?(\d+)$");
}

/// How many issues one read asks of the trackers at once.
const READING: usize = 4;

/// An issue as a read finds it, with where it is read through.
#[derive(Clone, Debug)]
pub struct IssueRead {
    pub connection_id: String,
    pub product: Product,
    pub issue: Issue,
}

/// Why an issue couldn't be read.
#[derive(Debug, thiserror::Error)]
pub enum Unread {
    /// No tracker has it.
    #[error("no issue {0}")]
    NotFound(String),
    /// It is on a tracker nobody connected, of this product as far as its address tells.
    #[error("not connected to {}", .0.as_str())]
    NotConnected(Product),
    /// A link to something else: what, in its host's words.
    #[error("a link to a {0}")]
    NotAnIssue(String),
    #[error(transparent)]
    Tracker(#[from] ConnectorFailed),
    #[error(transparent)]
    Read(#[from] ReadError),
}

impl Unread {
    /// Why, said to an agent that asked for `wanted`: not on any connected tracker, or its tracker's failure, never one for
    /// the other.
    pub fn refusal(&self, wanted: &str) -> String {
        let why = match self {
            Self::NotFound(_) | Self::NotConnected(_) | Self::NotAnIssue(_) => None,
            Self::Tracker(failed) if failed.reason == Reason::NotFound => None,
            Self::Tracker(failed) => Some(failed_words(failed)),
            // A connection removed since is no tracker that has it.
            Self::Read(ReadError::NotFound { .. }) => None,
            Self::Read(_) => Some("something went wrong".to_owned()),
        };
        match (why, wanted) {
            (None, "") => "Althar can’t read that issue: no connected tracker has it.".to_owned(),
            (None, wanted) => format!("Althar can’t read {wanted}: no connected tracker has it."),
            (Some(why), "") => {
                format!("Reading it failed: {why}. Try again, or tell the person.")
            }
            (Some(why), wanted) => {
                format!("Reading {wanted} failed: {why}. Try again, or tell the person.")
            }
        }
    }
}

impl Connections {
    /// An issue by its link, or its key: in the project's own repository (`#12`), on the tracker the project is bound to
    /// (`bound`, by its connection), or on whichever has it.
    pub async fn read_issue(
        &self,
        text: &str,
        project_id: &str,
        bound: Option<&str>,
    ) -> Result<IssueRead, Unread> {
        let wanted = trim(text);
        if AN_ADDRESS.test(wanted) {
            return self.read_linked(wanted).await;
        }
        if let Some(read) = self.read_filed(wanted, project_id).await? {
            return Ok(read);
        }
        // #12: an issue in the project's repository.
        if let Some([_, Some(number)]) = A_NUMBER.exec::<2>(wanted) {
            let host = self.project_repository(project_id).await?;
            let Some(host) = host else {
                return Err(Unread::NotConnected(Product::GitHub));
            };
            let (info, adapters) = self.adapters(&host.connection_id).await?;
            let Some(tracker) = adapters.tracker else {
                return Err(Unread::NotConnected(Product::GitHub));
            };
            let reference = format!("{}#{number}", host.path.join("/"));
            return Ok(IssueRead {
                connection_id: info.id,
                product: tracker.product(),
                issue: tracker.issue(&reference).await?,
            });
        }
        // MER-231, or a Trello card's short link: the project's own tracker first, then whichever has it, each reading its own
        // keys as typed.
        let mut trackers = self.trackers().await?;
        trackers.sort_by_key(|one| Some(one.connection_id.as_str()) != bound);
        let mut unread = None;
        for one in trackers.iter().filter(|one| !in_repositories(one.product)) {
            match one.tracker.issue(wanted).await {
                Ok(issue) => {
                    return Ok(IssueRead {
                        connection_id: one.connection_id.clone(),
                        product: one.product,
                        issue,
                    });
                }
                Err(failed) if matches!(failed.reason, Reason::NotFound | Reason::Rejected) => {}
                Err(failed) => unread = unread.or(Some(failed)),
            }
        }
        Err(unread.map_or_else(|| Unread::NotFound(wanted.to_owned()), Unread::Tracker))
    }

    async fn read_linked(&self, link: &str) -> Result<IssueRead, Unread> {
        let Some(found) = self.resolve(link).await? else {
            // A link to a tracker not connected names it where its address can, or its path.
            let product = match parse_link(link, &hosted()) {
                Some(LinkRef::Issue { product, .. } | LinkRef::Change { product, .. }) => product,
                None if looks_like_jira(link) => Product::JiraCloud,
                None => Product::Linear,
            };
            return Err(Unread::NotConnected(product));
        };
        let LinkRef::Issue {
            product, reference, ..
        } = found.reference
        else {
            let noun = found.adapters.host.map(|host| host.words().noun.to_owned());
            let noun = noun.unwrap_or_else(|| "pull request".to_owned());
            return Err(Unread::NotAnIssue(noun));
        };
        let tracker = found.adapters.tracker;
        let tracker = tracker.ok_or(Unread::NotConnected(product))?;
        Ok(IssueRead {
            connection_id: found.connection_id,
            product,
            issue: tracker.issue(&reference).await?,
        })
    }

    /// One an agent drafted here and the person filed, by its key: through the connection that filed it. A repository's #12 is
    /// the project's own repository's; another's is read by its link.
    async fn read_filed(
        &self,
        wanted: &str,
        project_id: &str,
    ) -> Result<Option<IssueRead>, Unread> {
        if wanted.starts_with('#') {
            return Ok(None);
        }
        let (project, key) = (project_id.to_owned(), wanted.to_uppercase());
        let filed = self.read(move |connection| {
            let filed = "SELECT connection_id, issue_ref AS ref FROM issue_drafts
              WHERE project_id = ?1 AND state = 'filed' AND upper(issue_key) = ?2
              ORDER BY decided_at DESC LIMIT 1";
            first(connection, filed, [project, key], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
        });
        let Some((connection_id, reference)) = filed.await? else {
            return Ok(None);
        };
        // Its connection is gone: whichever has it reads it.
        let adapters = match self.adapters(&connection_id).await {
            Ok((_, adapters)) => adapters,
            Err(ReadError::NotFound { .. }) => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let Some(tracker) = adapters.tracker else {
            return Ok(None);
        };
        Ok(Some(IssueRead {
            connection_id,
            product: tracker.product(),
            issue: tracker.issue(&reference).await?,
        }))
    }

    /// An issue read for an agent, in words, its description cut at `length`: with its latest comments, or why they couldn't be
    /// read, where asked.
    async fn issue_said(
        &self,
        text: &str,
        (project_id, bound): (&str, Option<&str>),
        (comments, length): (bool, usize),
    ) -> Result<String, Unread> {
        let read = self.read_issue(text, project_id, bound).await?;
        let comments = match comments {
            true => Some(self.latest_comments(&read).await),
            false => None,
        };
        Ok(issue_words(&read.issue, comments, length))
    }

    async fn latest_comments(&self, read: &IssueRead) -> Result<Vec<IssueComment>, String> {
        let tracker = match self.adapters(&read.connection_id).await {
            Ok((_, adapters)) => adapters.tracker,
            Err(_) => None,
        };
        let tracker = tracker.ok_or("its tracker isn’t connected")?;
        let comments = tracker.comments(&read.issue, COMMENTS).await;
        comments.map_err(|failed| failed_words(&failed))
    }

    /// Issues read for an agent, each in words: one that can't be read says why, and the others are read. Alone, it fails as
    /// it does.
    pub async fn issues_said(
        &self,
        wanted: &[String],
        of: (&str, Option<&str>),
        (comments, length): (bool, usize),
    ) -> Result<String, Unread> {
        if let [one] = wanted {
            return self.issue_said(one, of, (comments, length)).await;
        }
        // Made first: a stream that made each as it is read would hold what makes them across its waits.
        let reading: Vec<_> = (wanted.iter())
            .map(|one| async move {
                let said = self.issue_said(one, of, (comments, length)).await;
                said.unwrap_or_else(|unread| unread.refusal(one))
            })
            .collect();
        let said: Vec<String> = stream::iter(reading).buffered(READING).collect().await;
        Ok(said.join("\n\n---\n\n"))
    }
}
