//! Pull requests past what the project's own tools do: searched for across every repository a connection sees, their
//! reviewers asked for, their threads resolved, and one put back in draft (`hostIntegrationTools`). A pull request's link can
//! name one of any repository the connection sees; a number is one of the project's.

use std::sync::Arc;

use althar_connectors::errors::{CallRefused, NotCalled};
use althar_connectors::model::{ChangeRequest, ChangeState, CodeHost, Repository};
use althar_connectors::products::{LinkRef, info_of};
use althar_connectors::service_api::ServiceApi;
use althar_record::fields;
use althar_record::json::Json;
use althar_tools::failure::Failure;
use futures_util::future::BoxFuture;

use super::sending::{Write, fresh, sends, unready};
use super::{Asked, Connected, Kind, Tools, host_failed, refused};
use crate::changes::records::json_of;
use crate::errands::taking::{Fresh, Now};
use crate::failed::Failed;
use crate::pull_requests::places::Unplaced;

/// The largest whole number JavaScript counts to exactly.
const MAX_SAFE: f64 = 9_007_199_254_740_991.0;

/// A pull request as its host has it now, with how its API is reached.
#[derive(Clone)]
pub(super) struct Pull {
    pub host: Arc<dyn CodeHost>,
    pub api: Arc<dyn ServiceApi>,
    pub on: Connected,
    pub repository: Repository,
    pub change: ChangeRequest,
}

/// Whether a number is a whole one, from 1 on.
pub(super) fn is_counted(number: f64) -> bool {
    number.fract() == 0.0 && (1.0..=MAX_SAFE).contains(&number)
}

/// A call its host can't take as it was asked is refused in Althar's own words: the host said nothing.
fn not_called(error: NotCalled) -> Failure {
    match error {
        NotCalled::Failed(failed) => host_failed(failed),
        NotCalled::Refused(CallRefused { message, .. }) => refused(message),
    }
}

impl Pull {
    /// Where it is in its host's API.
    fn at(&self) -> String {
        let calls = self.host.hosting().calls;
        calls.change(&self.repository, self.change.number)
    }

    /// Reads it again, and says how it stands by `stands`, just before it is written to.
    pub fn reads(
        &self,
        stands: impl Fn(&ChangeRequest) -> Result<Fresh, Failed> + Send + Sync + 'static,
    ) -> Box<dyn FnMut() -> BoxFuture<'static, Result<Fresh, Failed>> + Send> {
        let (its, stands) = (self.clone(), Arc::new(stands));
        Box::new(move || {
            let (its, stands) = (its.clone(), stands.clone());
            Box::pin(async move {
                let now = its.host.change(&its.repository, its.change.number, false);
                stands(&now.await.map_err(unready)?)
            })
        })
    }
}

impl Tools {
    pub(super) async fn pull_at(&self, asked: &Asked, wanted: &str) -> Result<Pull, Failure> {
        let link = match wanted.starts_with("https://") {
            true => wanted.to_owned(),
            false => {
                let project = &asked.access.project_id;
                let place = self.projects.place_of(project, wanted, false).await;
                let place = place.map_err(|unplaced: Unplaced| self.failed(unplaced.act()))?;
                let repository = place.host.repository(&place.path).await;
                let repository = repository.map_err(host_failed)?;
                let change = place.host.change(&repository, place.number, false).await;
                change.map_err(host_failed)?.url
            }
        };
        let none = || {
            refused("Give a pull request link on a connected host, or its number in this project.")
        };
        let found = self.connections().resolve(&link).await;
        let found = found
            .map_err(|error| self.failed(error))?
            .ok_or_else(none)?;
        let LinkRef::Change {
            product,
            path,
            number,
            ..
        } = &found.reference
        else {
            return Err(none());
        };
        let host = found.adapters.host.clone().ok_or_else(none)?;
        let api = found.adapters.api.clone().ok_or_else(none)?;
        let repository = host.repository(path).await.map_err(host_failed)?;
        let change = host.change(&repository, *number, false).await;
        Ok(Pull {
            on: Connected {
                connection_id: found.connection_id,
                product: *product,
                adapters: found.adapters,
                api: api.clone(),
            },
            host,
            api,
            repository,
            change: change.map_err(host_failed)?,
        })
    }

    /// Each host searches its own way, where it can: GitHub within its thousand matches, GitLab page by page.
    pub(super) async fn searches(self, asked: Asked) -> Result<String, Failure> {
        let on = self.connected(asked.text("connection"), Kind::Host).await?;
        let page = asked.number("page").unwrap_or(1.0);
        let limit = asked.number("limit").unwrap_or(100.0).clamp(1.0, 100.0);
        if !is_counted(page) {
            return Err(refused("page must be a positive integer."));
        }
        let query = asked.text("query").unwrap_or_default();
        let hosting = info_of(on.product).hosting;
        let searching = hosting.and_then(|hosting| {
            (hosting.calls).search(on.api.as_ref(), query, page as u32, limit as u32)
        });
        let searching = searching.ok_or_else(|| {
            refused(
                "Use code_host_api to page this host’s repositories and pull requests; global search is available on GitHub and GitLab.",
            )
        })?;
        let found = searching.await.map_err(not_called)?;
        Ok(json_of(&found).text())
    }

    /// Asked for beside those asked for already, where the host replaces its list.
    pub(super) async fn asks_reviewers(self, asked: Asked) -> Result<String, Failure> {
        let (reviewers, teams) = (asked.list("reviewers"), asked.list("teams"));
        if reviewers.is_empty() && teams.is_empty() {
            return Err(refused("Name at least one reviewer or team."));
        }
        let wanted = asked.pull_request().unwrap_or_default();
        let pull = self.pull_at(&asked, &wanted).await?;
        let hosting = pull.host.hosting();
        if !hosting.teams && !teams.is_empty() {
            return Err(refused(
                "Team review requests are supported on GitHub; name individual reviewers on this host.",
            ));
        }
        let (at, api) = (pull.at(), pull.api.as_ref());
        let request = hosting.calls.reviewers(api, &at, &reviewers, &teams).await;
        let request = request.map_err(not_called)?;
        let write = Write {
            tool: "request_pull_request_reviewers",
            target: pull.change.url.clone(),
            request: fields! { "reviewers" => reviewers, "teams" => teams },
            reads: pull.reads(|_| Ok(fresh(Now::Ready))),
            acts: sends(&pull.on, request),
        };
        self.write(&asked, write).await
    }

    /// A thread named by an id the host reads anywhere is read first, to be this pull request's.
    pub(super) async fn resolves(self, asked: Asked) -> Result<String, Failure> {
        let Some(thread) = asked.text("thread") else {
            return Err(refused("Name the review thread ID."));
        };
        let wanted = asked.pull_request().unwrap_or_default();
        let pull = self.pull_at(&asked, &wanted).await?;
        let resolved = asked.given.get("resolved") != Some(&Json::Bool(false));
        let (at, api, url) = (pull.at(), pull.api.as_ref(), pull.change.url.as_str());
        let calls = pull.host.hosting().calls;
        let request = calls.resolve(api, &at, url, thread, resolved).await;
        let request = request.map_err(not_called)?;
        let write = Write {
            tool: "resolve_review_thread",
            target: format!("{url} thread {thread}"),
            request: fields! { "thread" => thread, "resolved" => resolved },
            reads: pull.reads(|_| Ok(fresh(Now::Ready))),
            acts: sends(&pull.on, request),
        };
        self.write(&asked, write).await
    }

    pub(super) async fn puts_in_draft(self, asked: Asked) -> Result<String, Failure> {
        let wanted = asked.pull_request().unwrap_or_default();
        let pull = self.pull_at(&asked, &wanted).await?;
        if pull.change.state != ChangeState::Open {
            return Err(refused("Only an open pull request can become a draft."));
        }
        if !pull.host.capabilities().drafts {
            return Err(refused("This host’s version does not support drafts."));
        }
        let (at, api) = (pull.at(), pull.api.as_ref());
        let calls = pull.host.hosting().calls;
        let request = calls.draft(api, &at, &pull.change).await;
        let request = request.map_err(not_called)?;
        let write = Write {
            tool: "mark_pull_request_draft",
            target: pull.change.url.clone(),
            request: fields! { "draft" => true },
            reads: pull.reads(|now| {
                Ok(match now.draft {
                    false => fresh(Now::Ready),
                    true => Fresh {
                        answer: Some("The pull request is already a draft.".to_owned()),
                        ..fresh(Now::Done)
                    },
                })
            }),
            acts: sends(&pull.on, request),
        };
        self.write(&asked, write).await
    }
}
