//! A host's and a tracker's calls as the model asks them, each made of the adapter's own `async fn` of its name: an adapter
//! writes what a call does, and these what every adapter would write alike.

/// `CodeHost`'s calls that every host has.
macro_rules! host_calls {
    () => {
        host_calls!(|it| it.http.product());
    };
    (|$it:ident| $product:expr) => {
        fn product(&self) -> crate::model::Product {
            let $it = self;
            $product
        }

        fn account(&self) -> Asked<'_, crate::model::Account> {
            Box::pin(self.account())
        }

        fn repository<'a>(&'a self, path: &'a [String]) -> Asked<'a, Repository> {
            Box::pin(self.repository(path))
        }

        fn find_change<'a>(
            &'a self,
            repository: &'a Repository,
            source: &'a str,
            from: Option<&'a Repository>,
        ) -> Asked<'a, Option<ChangeRequest>> {
            Box::pin(self.find_change(repository, source, from))
        }

        fn find_changes<'a>(
            &'a self,
            repository: &'a Repository,
            source: &'a str,
            from: Option<&'a Repository>,
        ) -> Asked<'a, Vec<ChangeRequest>> {
            Box::pin(self.find_changes(repository, source, from))
        }

        fn open_change<'a>(
            &'a self,
            repository: &'a Repository,
            change: &'a crate::model::NewChange,
        ) -> Asked<'a, ChangeRequest> {
            Box::pin(self.open_change(repository, change))
        }

        fn change<'a>(
            &'a self,
            repository: &'a Repository,
            number: Num,
            queue: bool,
        ) -> Asked<'a, ChangeRequest> {
            Box::pin(self.change(repository, number, queue))
        }

        fn list_changes<'a>(
            &'a self,
            repository: &'a Repository,
            query: &'a crate::model::ChangeQuery,
        ) -> Asked<'a, crate::model::ChangeList> {
            Box::pin(self.list_changes(repository, query))
        }

        fn mark_ready<'a>(
            &'a self,
            repository: &'a Repository,
            change: &'a ChangeRequest,
        ) -> Asked<'a, ChangeRequest> {
            Box::pin(self.mark_ready(repository, change))
        }

        fn merge<'a>(
            &'a self,
            repository: &'a Repository,
            change: &'a ChangeRequest,
            how: crate::model::MergeHow,
        ) -> Asked<'a, ChangeRequest> {
            Box::pin(self.merge(repository, change, how))
        }

        fn merge_ways<'a>(
            &'a self,
            repository: &'a Repository,
            target: &'a str,
        ) -> Asked<'a, crate::model::MergeWays> {
            Box::pin(self.merge_ways(repository, target))
        }

        fn enqueue<'a>(
            &'a self,
            repository: &'a Repository,
            change: &'a ChangeRequest,
            how: crate::model::MergeHow,
        ) -> Asked<'a, ChangeRequest> {
            Box::pin(self.enqueue(repository, change, how))
        }

        fn leave_queue<'a>(
            &'a self,
            repository: &'a Repository,
            change: &'a ChangeRequest,
        ) -> Asked<'a, ChangeRequest> {
            Box::pin(self.leave_queue(repository, change))
        }

        fn branch_head<'a>(
            &'a self,
            repository: &'a Repository,
            branch: &'a str,
        ) -> Asked<'a, String> {
            Box::pin(self.branch_head(repository, branch))
        }

        fn contains<'a>(
            &'a self,
            repository: &'a Repository,
            change: &'a ChangeRequest,
            sha: &'a str,
        ) -> Asked<'a, bool> {
            Box::pin(self.contains(repository, change, sha))
        }

        fn made_by<'a>(
            &'a self,
            repository: &'a Repository,
            sha: &'a str,
        ) -> Asked<'a, Option<crate::model::Person>> {
            Box::pin(self.made_by(repository, sha))
        }

        fn close_change<'a>(
            &'a self,
            repository: &'a Repository,
            change: &'a ChangeRequest,
        ) -> Asked<'a, ChangeRequest> {
            Box::pin(self.close_change(repository, change))
        }

        fn delete_branch<'a>(
            &'a self,
            repository: &'a Repository,
            change: &'a ChangeRequest,
        ) -> Asked<'a, ()> {
            Box::pin(self.delete_branch(repository, change))
        }

        fn reopen_change<'a>(
            &'a self,
            repository: &'a Repository,
            change: &'a ChangeRequest,
        ) -> Asked<'a, ChangeRequest> {
            Box::pin(self.reopen_change(repository, change))
        }

        fn edit_change<'a>(
            &'a self,
            repository: &'a Repository,
            change: &'a ChangeRequest,
            edit: &'a crate::model::ChangeEdit,
        ) -> Asked<'a, ChangeRequest> {
            Box::pin(self.edit_change(repository, change, edit))
        }

        fn update_branch<'a>(
            &'a self,
            repository: &'a Repository,
            change: &'a ChangeRequest,
            expected_head: &'a str,
        ) -> Asked<'a, crate::model::BranchUpdate> {
            Box::pin(self.update_branch(repository, change, expected_head))
        }

        fn checks<'a>(
            &'a self,
            repository: &'a Repository,
            sha: &'a str,
            strict: bool,
        ) -> Asked<'a, Vec<Check>> {
            Box::pin(self.checks(repository, sha, strict))
        }

        fn check_log<'a>(
            &'a self,
            repository: &'a Repository,
            check: &'a Check,
            whole: bool,
        ) -> Asked<'a, Option<String>> {
            Box::pin(self.check_log(repository, check, whole))
        }

        fn rerun<'a>(&'a self, repository: &'a Repository, check: &'a Check) -> Asked<'a, bool> {
            Box::pin(self.rerun(repository, check))
        }

        fn activity<'a>(
            &'a self,
            repository: &'a Repository,
            number: Num,
            cursor: Option<&'a str>,
        ) -> Asked<'a, crate::model::Activity> {
            Box::pin(self.activity(repository, number, cursor))
        }

        fn reply<'a>(
            &'a self,
            repository: &'a Repository,
            number: Num,
            reply: &'a crate::model::Reply,
        ) -> Asked<'a, crate::model::Comment> {
            Box::pin(self.reply(repository, number, reply))
        }

        fn push_target<'a>(
            &'a self,
            repository: &'a Repository,
        ) -> Asked<'a, crate::model::PushTarget> {
            Box::pin(self.push_target(repository))
        }

        fn repositories(&self) -> Asked<'_, Vec<crate::model::ListedRepository>> {
            Box::pin(self.repositories())
        }

        fn owners(&self) -> Asked<'_, Vec<crate::model::RepositoryOwner>> {
            Box::pin(self.owners())
        }

        fn create_repository<'a>(
            &'a self,
            repository: &'a crate::model::NewHostRepository,
        ) -> Asked<'a, Repository> {
            Box::pin(self.create_repository(repository))
        }

        fn change_to_review<'a>(
            &'a self,
            repository: &'a Repository,
            number: Num,
        ) -> Asked<'a, crate::model::ChangeToReview> {
            Box::pin(self.change_to_review(repository, number))
        }

        fn post_review<'a>(
            &'a self,
            repository: &'a Repository,
            number: Num,
            review: &'a crate::model::NewReview,
        ) -> Asked<'a, crate::model::PostedReview> {
            Box::pin(self.post_review(repository, number, review))
        }
    };
}
pub(crate) use host_calls;

/// `HostReleases`'s calls.
macro_rules! release_calls {
    ($host:ty, $way:path) => {
        release_calls!($host, |_it| $way);
    };
    ($host:ty, |$it:ident| $way:expr) => {
        impl crate::code_hosts::releases::HostReleases for $host {
            fn releasing(&self) -> crate::code_hosts::releases::ReleaseWay {
                let $it = self;
                $way
            }

            fn commit_of<'a>(
                &'a self,
                repository: &'a Repository,
                reference: &'a str,
            ) -> Asked<'a, String> {
                Box::pin(self.commit_of(repository, reference))
            }

            fn tag<'a>(
                &'a self,
                repository: &'a Repository,
                name: &'a str,
            ) -> Asked<'a, Option<Tag>> {
                Box::pin(self.tag(repository, name))
            }

            fn push_tag<'a>(
                &'a self,
                repository: &'a Repository,
                tag: &'a NewTag,
            ) -> Asked<'a, Tag> {
                Box::pin(self.push_tag(repository, tag))
            }

            fn delete_tag<'a>(
                &'a self,
                repository: &'a Repository,
                name: &'a str,
            ) -> Asked<'a, ()> {
                Box::pin(self.delete_tag(repository, name))
            }

            fn release<'a>(
                &'a self,
                repository: &'a Repository,
                tag: &'a str,
            ) -> Asked<'a, Option<Release>> {
                Box::pin(self.release(repository, tag))
            }

            fn publish_release<'a>(
                &'a self,
                repository: &'a Repository,
                tag: &'a str,
                release: &'a Publishing,
            ) -> Asked<'a, Release> {
                Box::pin(self.publish_release(repository, tag, release))
            }

            fn runs<'a>(
                &'a self,
                repository: &'a Repository,
                reference: &'a str,
            ) -> Asked<'a, Vec<Run>> {
                Box::pin(self.runs(repository, reference))
            }

            fn approve_run<'a>(
                &'a self,
                repository: &'a Repository,
                run: &'a Run,
                gate: &'a Gate,
            ) -> Asked<'a, Run> {
                Box::pin(self.approve_run(repository, run, gate))
            }

            fn rerun_failed<'a>(
                &'a self,
                repository: &'a Repository,
                run: &'a Run,
            ) -> Asked<'a, bool> {
                Box::pin(self.rerun_failed(repository, run))
            }
        }
    };
}
pub(crate) use release_calls;

/// `Tracker`'s calls.
macro_rules! tracker_calls {
    ($tracker:ty, & $capabilities:path) => {
        tracker_calls!($tracker, |it| it.http.product(), |_it| &$capabilities);
    };
    ($tracker:ty, |$it:ident| $product:expr, |$of:ident| $capabilities:expr) => {
        impl crate::model::Tracker for $tracker {
            fn product(&self) -> crate::model::Product {
                let $it = self;
                $product
            }

            fn capabilities(&self) -> &crate::model::TrackerCapabilities {
                let $of = self;
                $capabilities
            }

            fn account(&self) -> crate::model::Asked<'_, crate::model::Account> {
                Box::pin(self.account())
            }

            fn issue<'a>(
                &'a self,
                reference: &'a str,
            ) -> crate::model::Asked<'a, crate::model::Issue> {
                Box::pin(self.issue(reference))
            }

            fn mine<'a>(
                &'a self,
                which: &'a crate::model::Mine,
            ) -> crate::model::Asked<'a, Vec<crate::model::Issue>> {
                Box::pin(self.mine(which))
            }

            fn find<'a>(
                &'a self,
                query: &'a crate::model::IssueQuery,
            ) -> crate::model::Asked<'a, crate::model::IssuePage> {
                Box::pin(self.find(query))
            }

            fn comments<'a>(
                &'a self,
                issue: &'a crate::model::Issue,
                limit: usize,
            ) -> crate::model::Asked<'a, Vec<crate::model::IssueComment>> {
                Box::pin(self.comments(issue, limit))
            }

            fn comment<'a>(
                &'a self,
                issue: &'a crate::model::Issue,
                body: &'a str,
            ) -> crate::model::Asked<'a, ()> {
                Box::pin(self.comment(issue, body))
            }

            fn link<'a>(
                &'a self,
                issue: &'a crate::model::Issue,
                link: &'a crate::model::NewLink,
            ) -> crate::model::Asked<'a, ()> {
                Box::pin(self.link(issue, link))
            }

            fn start<'a>(
                &'a self,
                issue: &'a crate::model::Issue,
            ) -> crate::model::Asked<'a, crate::model::Started> {
                Box::pin(self.start(issue))
            }

            fn containers(&self) -> crate::model::Asked<'_, Vec<crate::model::Container>> {
                Box::pin(self.containers())
            }

            fn create<'a>(
                &'a self,
                container: &'a str,
                issue: &'a crate::model::NewIssue,
            ) -> crate::model::Asked<'a, crate::model::Issue> {
                Box::pin(self.create(container, issue))
            }

            fn choices<'a>(
                &'a self,
                issue: &'a crate::model::Issue,
                field: crate::model::ChosenField,
                wanted: Option<&'a str>,
            ) -> crate::model::Asked<'a, Vec<crate::model::Choice>> {
                Box::pin(self.choices(issue, field, wanted))
            }

            fn choices_in<'a>(
                &'a self,
                container: &'a str,
                field: crate::model::ChosenField,
                wanted: Option<&'a str>,
            ) -> crate::model::Asked<'a, Vec<crate::model::Choice>> {
                Box::pin(self.choices_in(container, field, wanted))
            }

            fn update<'a>(
                &'a self,
                issue: &'a crate::model::Issue,
                change: &'a crate::model::IssueChange,
            ) -> crate::model::Asked<'a, crate::model::Issue> {
                Box::pin(self.update(issue, change))
            }
        }
    };
}
pub(crate) use tracker_calls;
