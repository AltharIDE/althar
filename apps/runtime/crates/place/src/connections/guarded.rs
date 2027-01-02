//! An adapter whose every call refused as unauthorized has its connection's sign-in looked at again (`looks`). Found to
//! work, the call is made once more, with the token as it is now; found no good, the refusal stands, and the connection
//! needs signing in again. Where Althar couldn't tell, the connection stays as it was, and the call failed as one to try
//! again: a caller hears `unauthorized` only of a connection that needs its person.

use std::sync::{Arc, Weak};

use althar_connectors::code_hosts::releases::{
    Gate, HostReleases, NewTag, Publishing, Release, ReleaseWay, Run, Tag,
};
use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::http::Allowance;
use althar_connectors::json::Num;
use althar_connectors::model::*;
use althar_connectors::service_api::{ApiPlan, ApiRequest, ApiResponse, ServiceApi};
use althar_rt_store::redact::redact_in_prose;

use super::looks::Look;
use super::{Connections, Shared};
use crate::code_hosts::credit::set_anew;

/// Watches the calls of a connection's adapters.
#[derive(Clone)]
pub(super) struct Watch {
    connections: Weak<Shared>,
    connection_id: Arc<str>,
}

/// An adapter, its calls watched.
struct Guarded<T: ?Sized> {
    watch: Watch,
    inner: Arc<T>,
}

/// A refusal a second look didn't bear out: the connection still works, and the call can be tried again.
fn unconfirmed(refused: ConnectorFailed) -> ConnectorFailed {
    ConnectorFailed::new(refused.product, Reason::Unreachable, refused.message)
}

impl Watch {
    pub fn new(connections: Weak<Shared>, connection_id: &str) -> Self {
        Self {
            connections,
            connection_id: connection_id.into(),
        }
    }

    fn guard<T: ?Sized>(&self, inner: Arc<T>) -> Arc<Guarded<T>> {
        let watch = self.clone();
        Arc::new(Guarded { watch, inner })
    }

    pub fn host(&self, host: Arc<dyn CodeHost>) -> Arc<dyn CodeHost> {
        self.guard(host)
    }

    pub fn tracker(&self, tracker: Arc<dyn Tracker>) -> Arc<dyn Tracker> {
        self.guard(tracker)
    }

    pub fn api(&self, api: Arc<dyn ServiceApi>) -> Arc<dyn ServiceApi> {
        self.guard(api)
    }

    /// What a call gives, and where it is refused as unauthorized, what a second look found of it.
    async fn looked<T>(
        &self,
        call: Asked<'_, T>,
    ) -> Result<Result<T, ConnectorFailed>, (Look, ConnectorFailed)> {
        // None where the runtime is stopping: then there is nothing to look with.
        let connections = || self.connections.upgrade().map(Connections);
        let seen = connections().map_or(0, |all| all.looks_begun(&self.connection_id));
        match call.await {
            Err(refused) if refused.reason == Reason::Unauthorized => {
                let found = match connections() {
                    Some(all) => all.confirm(&self.connection_id, &refused, seen).await,
                    None => Look::Unsure,
                };
                Err((found, refused))
            }
            said => Ok(said),
        }
    }

    /// A call, made once more by `again` where a second look found its sign-in to work.
    async fn over<'a, T>(
        &self,
        first: Asked<'a, T>,
        again: impl FnOnce() -> Option<Asked<'a, T>> + Send,
    ) -> Result<T, ConnectorFailed> {
        let (found, refused) = match self.looked(first).await {
            Ok(said) => return said,
            Err(looked) => looked,
        };
        let next = (found == Look::Works).then(again).flatten();
        match (found, next) {
            (Look::Out, _) => Err(refused),
            (_, None) => Err(unconfirmed(refused)),
            (_, Some(next)) => match self.looked(next).await {
                Ok(said) => said,
                Err((Look::Out, refused)) => Err(refused),
                Err((_, refused)) => Err(unconfirmed(refused)),
            },
        }
    }
}

/// The model's calls, each made of the adapter behind and watched: those every adapter has, and after `maybe`, those only
/// some do.
macro_rules! watched {
    ($($name:ident($($arg:ident: $of:ty),*) -> $gives:ty;)*) => {
        $(fn $name<'a>(&'a self, $($arg: $of),*) -> Asked<'a, $gives> {
            let first = self.inner.$name($($arg),*);
            Box::pin(self.watch.over(first, move || Some(self.inner.$name($($arg),*))))
        })*
    };
    (maybe $($name:ident($($arg:ident: $of:ty),*) -> $gives:ty;)*) => {
        $(fn $name<'a>(&'a self, $($arg: $of),*) -> Option<Asked<'a, $gives>> {
            let first = self.inner.$name($($arg),*)?;
            Some(Box::pin(self.watch.over(first, move || self.inner.$name($($arg),*))))
        })*
    };
}

impl CodeHost for Guarded<dyn CodeHost> {
    fn product(&self) -> Product {
        self.inner.product()
    }

    fn words(&self) -> ChangeWords {
        self.inner.words()
    }

    fn capabilities(&self) -> HostCapabilities {
        self.inner.capabilities()
    }

    fn hosting(&self) -> &'static Hosting {
        self.inner.hosting()
    }

    fn allowance(&self) -> Option<Allowance> {
        self.inner.allowance()
    }

    // What Althar and its agents say on a pull request goes to its host through these, whatever it is made of, a finding's
    // words, a commit's or a task's title: none of it with what looks like a credential. What a person wrote goes as they wrote
    // it: a description around what an edit sets, and a review they had before them (`typed`).

    fn open_change<'a>(
        &'a self,
        repository: &'a Repository,
        change: &'a NewChange,
    ) -> Asked<'a, ChangeRequest> {
        let sent = NewChange {
            title: redact_in_prose(&change.title),
            body: redact_in_prose(&change.body),
            ..change.clone()
        };
        Box::pin(async move {
            let ask = || self.inner.open_change(repository, &sent);
            self.watch.over(ask(), || Some(ask())).await
        })
    }

    fn edit_change<'a>(
        &'a self,
        repository: &'a Repository,
        change: &'a ChangeRequest,
        edit: &'a ChangeEdit,
    ) -> Asked<'a, ChangeRequest> {
        let sent = ChangeEdit {
            title: edit.title.as_deref().map(redact_in_prose),
            body: (edit.body.as_deref()).map(|body| set_anew(&change.body, body)),
            ..edit.clone()
        };
        Box::pin(async move {
            let ask = || self.inner.edit_change(repository, change, &sent);
            self.watch.over(ask(), || Some(ask())).await
        })
    }

    fn reply<'a>(
        &'a self,
        repository: &'a Repository,
        number: Num,
        reply: &'a Reply,
    ) -> Asked<'a, Comment> {
        let sent = Reply {
            body: redact_in_prose(&reply.body),
            ..reply.clone()
        };
        Box::pin(async move {
            let ask = || self.inner.reply(repository, number, &sent);
            self.watch.over(ask(), || Some(ask())).await
        })
    }

    fn edit_comment<'a>(
        &'a self,
        repository: &'a Repository,
        number: Num,
        comment_id: &'a str,
        body: &'a str,
    ) -> Option<Asked<'a, Comment>> {
        // Whether the host has it is said before anything is asked.
        drop((self.inner).edit_comment(repository, number, comment_id, body)?);
        let sent = redact_in_prose(body);
        Some(Box::pin(async move {
            let ask = || (self.inner).edit_comment(repository, number, comment_id, &sent);
            match ask() {
                Some(first) => self.watch.over(first, ask).await,
                None => Err(no_pictures(self.inner.product())),
            }
        }))
    }

    fn post_review<'a>(
        &'a self,
        repository: &'a Repository,
        number: Num,
        review: &'a NewReview,
    ) -> Asked<'a, PostedReview> {
        let mut sent = review.clone();
        if !std::mem::take(&mut sent.typed) {
            sent.body = redact_in_prose(&review.body);
            for comment in &mut sent.comments {
                comment.body = redact_in_prose(&comment.body);
            }
        }
        Box::pin(async move {
            let ask = || self.inner.post_review(repository, number, &sent);
            self.watch.over(ask(), || Some(ask())).await
        })
    }

    watched! {
        account() -> Account;
        repository(path: &'a [String]) -> Repository;
        find_change(repository: &'a Repository, source: &'a str, from: Option<&'a Repository>) -> Option<ChangeRequest>;
        find_changes(repository: &'a Repository, source: &'a str, from: Option<&'a Repository>) -> Vec<ChangeRequest>;
        change(repository: &'a Repository, number: Num, queue: bool) -> ChangeRequest;
        list_changes(repository: &'a Repository, query: &'a ChangeQuery) -> ChangeList;
        mark_ready(repository: &'a Repository, change: &'a ChangeRequest) -> ChangeRequest;
        merge(repository: &'a Repository, change: &'a ChangeRequest, how: MergeHow) -> ChangeRequest;
        merge_ways(repository: &'a Repository, target: &'a str) -> MergeWays;
        enqueue(repository: &'a Repository, change: &'a ChangeRequest, how: MergeHow) -> ChangeRequest;
        leave_queue(repository: &'a Repository, change: &'a ChangeRequest) -> ChangeRequest;
        branch_head(repository: &'a Repository, branch: &'a str) -> String;
        contains(repository: &'a Repository, change: &'a ChangeRequest, sha: &'a str) -> bool;
        made_by(repository: &'a Repository, sha: &'a str) -> Option<Person>;
        close_change(repository: &'a Repository, change: &'a ChangeRequest) -> ChangeRequest;
        delete_branch(repository: &'a Repository, change: &'a ChangeRequest) -> ();
        reopen_change(repository: &'a Repository, change: &'a ChangeRequest) -> ChangeRequest;
        update_branch(repository: &'a Repository, change: &'a ChangeRequest, expected_head: &'a str) -> BranchUpdate;
        checks(repository: &'a Repository, sha: &'a str, strict: bool) -> Vec<Check>;
        check_log(repository: &'a Repository, check: &'a Check, whole: bool) -> Option<String>;
        rerun(repository: &'a Repository, check: &'a Check) -> bool;
        activity(repository: &'a Repository, number: Num, cursor: Option<&'a str>) -> Activity;
        push_target(repository: &'a Repository) -> PushTarget;
        repositories() -> Vec<ListedRepository>;
        owners() -> Vec<RepositoryOwner>;
        create_repository(repository: &'a NewHostRepository) -> Repository;
        change_to_review(repository: &'a Repository, number: Num) -> ChangeToReview;
    }

    watched! { maybe
        merge_rules(repository: &'a Repository, change: &'a ChangeRequest) -> MergeRules;
        open_changes(repository: &'a Repository) -> Vec<ListedChange>;
        merge_without_queue(repository: &'a Repository, change: &'a ChangeRequest) -> ChangeRequest;
        is_protected(repository: &'a Repository, branch: &'a str) -> bool;
        made_from(repository: &'a Repository, change: &'a ChangeRequest, from: &'a str, base: Option<&'a str>) -> bool;
        check_annotations(repository: &'a Repository, check: &'a Check) -> Vec<Annotation>;
        check_steps(repository: &'a Repository, check: &'a Check) -> Option<Vec<Step>>;
        check_workflow(repository: &'a Repository, check: &'a Check) -> Option<WorkflowFile>;
        check_artifacts(repository: &'a Repository, check: &'a Check) -> Vec<Artifact>;
        check_artifact(repository: &'a Repository, id: &'a str, max_bytes: usize) -> Vec<u8>;
        check_report(repository: &'a Repository, check: &'a Check) -> Option<String>;
        reach() -> RepositoryReach;
        upload_picture(repository: &'a Repository, picture: &'a PictureUpload) -> String;
    }
}

impl HostReleases for Guarded<dyn CodeHost> {
    fn releasing(&self) -> ReleaseWay {
        self.inner.releasing()
    }

    watched! {
        commit_of(repository: &'a Repository, reference: &'a str) -> String;
        tag(repository: &'a Repository, name: &'a str) -> Option<Tag>;
        push_tag(repository: &'a Repository, tag: &'a NewTag) -> Tag;
        delete_tag(repository: &'a Repository, name: &'a str) -> ();
        release(repository: &'a Repository, tag: &'a str) -> Option<Release>;
        publish_release(repository: &'a Repository, tag: &'a str, release: &'a Publishing) -> Release;
        runs(repository: &'a Repository, reference: &'a str) -> Vec<Run>;
        approve_run(repository: &'a Repository, run: &'a Run, gate: &'a Gate) -> Run;
        rerun_failed(repository: &'a Repository, run: &'a Run) -> bool;
    }
}

impl Tracker for Guarded<dyn Tracker> {
    fn product(&self) -> Product {
        self.inner.product()
    }

    fn capabilities(&self) -> &TrackerCapabilities {
        self.inner.capabilities()
    }

    watched! {
        account() -> Account;
        issue(reference: &'a str) -> Issue;
        mine(which: &'a Mine) -> Vec<Issue>;
        find(query: &'a IssueQuery) -> IssuePage;
        comments(issue: &'a Issue, limit: usize) -> Vec<IssueComment>;
        comment(issue: &'a Issue, body: &'a str) -> ();
        link(issue: &'a Issue, link: &'a NewLink) -> ();
        start(issue: &'a Issue) -> Started;
        containers() -> Vec<Container>;
        create(container: &'a str, issue: &'a NewIssue) -> Issue;
        choices(issue: &'a Issue, field: ChosenField, wanted: Option<&'a str>) -> Vec<Choice>;
        choices_in(container: &'a str, field: ChosenField, wanted: Option<&'a str>) -> Vec<Choice>;
        update(issue: &'a Issue, change: &'a IssueChange) -> Issue;
    }
}

impl ServiceApi for Guarded<dyn ServiceApi> {
    fn prepare(&self, request: &ApiRequest) -> Result<ApiPlan, ConnectorFailed> {
        self.inner.prepare(request)
    }

    watched! {
        request(request: &'a ApiRequest) -> ApiResponse;
        upload_attachment(issue: &'a str, filename: &'a str, media_type: &'a str, bytes: &'a [u8]) -> ApiResponse;
    }
}
