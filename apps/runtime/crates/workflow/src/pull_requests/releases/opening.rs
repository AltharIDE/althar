//! `open_pull_request` (`openPullRequest`, packages/runtime/src/workflow/pullRequests/coordinatorReleases.ts; ADR-093): a pull
//! request from one of the repository's branches into another, on the person's word: a release branch back into main, as its
//! fixes go there too. One open from that branch already is done.

use std::sync::Arc;

use althar_connectors::errors::Reason;
use althar_connectors::model::{ChangeRequest, CodeHost, NewChange, Repository};
use althar_kit::js::trim;
use althar_record::fields;
use althar_record::json::Json;
use althar_rt_place::code_hosts::said_words::name_of;
use futures_util::future::BoxFuture;

use super::super::acting::refused;
use super::super::places::{Projects, says};
use super::asked::{Wanted, done, fresh, told};
use super::branching::branch_name;
use crate::errands::taking::{Answer, Fresh, NotTaken, Now, Sending, Takes};
use crate::failed::Failed;

struct Opening {
    host: Arc<dyn CodeHost>,
    repository: Repository,
    change: NewChange,
}

impl Opening {
    fn named(&self, change: &ChangeRequest) -> String {
        let words = self.host.words();
        let name = name_of(words.short, words.prefix, change.number);
        format!("{name} ({})", change.url)
    }

    async fn look(&self) -> Result<Fresh, Failed> {
        let (host, repository) = (&self.host, &self.repository);
        let (from, into) = (&self.change.source, &self.change.target);
        let head = match host.branch_head(repository, from).await {
            Ok(head) => Some(head),
            Err(failed) if failed.reason == Reason::NotFound => {
                let place = repository.path.join("/");
                return refused(format!("{place} has no branch {from}."));
            }
            Err(failed) => return Err(says(failed)),
        };
        let branch = Some(into.clone());
        let open = host.find_change(repository, from, None).await;
        let read = match open.map_err(says)? {
            None => fresh(Now::Absent),
            Some(open) => done(format!(
                "{} is open from {from} already, into {}.",
                self.named(&open),
                open.target
            )),
        };
        Ok(Fresh {
            head,
            branch,
            ..read
        })
    }
}

impl Takes for Opening {
    fn read(&mut self) -> BoxFuture<'_, Result<Fresh, Failed>> {
        Box::pin(self.look())
    }

    fn act<'a>(
        &'a mut self,
        _: &'a Fresh,
        sending: Sending<'a>,
    ) -> BoxFuture<'a, Result<Answer, NotTaken>> {
        Box::pin(async {
            let calling = async {
                let opened = self.host.open_change(&self.repository, &self.change).await;
                let opened = opened.map_err(told)?;
                let draft = if self.change.draft { " as a draft" } else { "" };
                let (from, into) = (&self.change.source, &self.change.target);
                Ok(Answer::Done(format!(
                    "Opened {}{draft}: {from} into {into}. Its checks run on it; merging it is the person's word, as any merge.",
                    self.named(&opened)
                )))
            };
            sending.send(Box::new(|_| Ok(())), calling).await
        })
    }
}

impl Projects {
    pub(super) async fn open_pull_request(
        &self,
        project_id: &str,
        given: &Json,
    ) -> Result<Wanted, Failed> {
        let from = branch_name(given.text_of("from").unwrap_or_default())?;
        let named = given.text_of("repository");
        let (host, repository) = self.repository_of(project_id, named).await?;
        let into = given
            .text_of("into")
            .map(trim)
            .filter(|into| !into.is_empty());
        let into = into.unwrap_or(&repository.default_branch).to_owned();
        if from == into {
            return refused(format!(
                "A pull request goes from one branch into another: {from} is both."
            ));
        }
        let title = trim(given.text_of("title").unwrap_or_default()).to_owned();
        if title.is_empty() {
            return refused("Give it a title.".to_owned());
        }
        let draft = given.get("draft") == Some(&Json::Bool(true)) && host.capabilities().drafts;
        let request = fields! {
            "from" => from.as_str(),
            "into" => into.as_str(),
            "title" => title.as_str(),
            "draft" if draft.then_some(true),
        };
        Ok(Wanted {
            target: format!("{} pull {from} into {into}", repository.path.join("/")),
            branch: Some(into.clone()),
            request,
            recurs: false,
            by: Box::new(Opening {
                host,
                repository,
                change: NewChange {
                    title,
                    body: trim(given.text_of("body").unwrap_or_default()).to_owned(),
                    source: from,
                    target: into,
                    draft,
                    from: None,
                },
            }),
        })
    }
}
