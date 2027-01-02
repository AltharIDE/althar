//! A code host that says of the jobs a build ran what a vector tells it to, and is asked nothing else; and which logs it
//! was asked for.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use althar_connectors::code_hosts::releases::{
    Gate, HostReleases, NewTag, Publishing, Release, ReleaseWay, Run, Tag,
};
use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::json::Num;
use althar_connectors::model::{
    Account, Activity, Annotation, Asked, BranchUpdate, ChangeEdit, ChangeList, ChangeQuery,
    ChangeRequest, ChangeToReview, ChangeWords, Check, CodeHost, Comment, HostCapabilities,
    Hosting, ListedRepository, MergeHow, MergeWays, NewChange, NewHostRepository, NewReview,
    Person, PostedReview, Product, PushTarget, Reply, Repository, RepositoryOwner, Step,
    WorkflowFile,
};
use serde::Deserialize;

/// What it says of a check, by its id.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Says {
    log: Option<String>,
    /// Why its log can't be read.
    refuses: Option<Failure>,
    report: Option<String>,
    annotations: Vec<Annotation>,
    steps: Option<Vec<Step>>,
    workflow: Option<String>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Failure {
    reason: Reason,
    message: String,
    status: Option<u16>,
    retry_at: Option<String>,
    size_limit: Option<u64>,
}

pub fn failed(why: &Failure) -> ConnectorFailed {
    ConnectorFailed {
        status: why.status,
        retry_at: why.retry_at.clone(),
        size_limit: why.size_limit,
        ..ConnectorFailed::new(Product::GitHub, why.reason, &why.message)
    }
}

/// What it answers, or why it doesn't.
#[derive(Clone, Deserialize)]
#[serde(untagged)]
enum Answer<T> {
    Failed(Failure),
    Said(T),
}

impl<T: Clone> Answer<T> {
    fn given(&self) -> Result<T, ConnectorFailed> {
        match self {
            Self::Failed(why) => Err(failed(why)),
            Self::Said(said) => Ok(said.clone()),
        }
    }
}

#[derive(Default, Deserialize)]
pub struct Told {
    /// The checks on each commit.
    checks: HashMap<String, Answer<Vec<Check>>>,
    said: HashMap<String, Says>,
    head: Option<Answer<String>>,
}

impl Told {
    /// These checks on a commit or a branch, each with its log, or none.
    pub fn logged(
        reference: &str,
        checks: Vec<Check>,
        logs: HashMap<String, Option<String>>,
    ) -> Self {
        let annotation = Annotation {
            path: "a.ts".to_owned(),
            line: Num(4.0),
            message: "Bad “type”\n".to_owned(),
            title: None,
            level: None,
        };
        let said = logs.into_iter().map(|(id, log)| {
            let annotations = vec![annotation.clone()];
            let says = Says {
                log,
                annotations,
                ..Says::default()
            };
            (id, says)
        });
        Self {
            checks: HashMap::from([(reference.to_owned(), Answer::Said(checks))]),
            said: said.collect(),
            head: None,
        }
    }
}

pub struct Scripted {
    told: Told,
    logs: Mutex<Vec<String>>,
}

impl Scripted {
    pub fn new(told: Told) -> Self {
        Self {
            told,
            logs: Mutex::default(),
        }
    }

    pub fn saying(check: &str, says: Says) -> Self {
        Self::new(Told {
            said: HashMap::from([(check.to_owned(), says)]),
            ..Told::default()
        })
    }

    /// The logs it was asked for, in order.
    pub fn logs(&self) -> Vec<String> {
        let logs = self.logs.lock().unwrap_or_else(PoisonError::into_inner);
        logs.iter().map(|id| format!("log {id}")).collect()
    }

    fn says(&self, check: &Check) -> Says {
        self.told.said.get(&check.id).cloned().unwrap_or_default()
    }
}

fn now<'a, T: Send + 'a>(said: Result<T, ConnectorFailed>) -> Asked<'a, T> {
    Box::pin(async move { said })
}

/// What no build's reading asks of a host.
macro_rules! unasked {
    ($a:lifetime; $($name:ident($($arg:ty),*) -> $answer:ty;)*) => {
        $(fn $name<$a>(&$a self, $(_: $arg),*) -> Asked<$a, $answer> {
            panic!("{} was asked of a host", stringify!($name))
        })*
    };
}

impl HostReleases for Scripted {
    fn releasing(&self) -> ReleaseWay {
        panic!("a host's releases were asked for")
    }

    unasked! { 'a;
        commit_of(&'a Repository, &'a str) -> String;
        tag(&'a Repository, &'a str) -> Option<Tag>;
        push_tag(&'a Repository, &'a NewTag) -> Tag;
        delete_tag(&'a Repository, &'a str) -> ();
        release(&'a Repository, &'a str) -> Option<Release>;
        publish_release(&'a Repository, &'a str, &'a Publishing) -> Release;
        runs(&'a Repository, &'a str) -> Vec<Run>;
        approve_run(&'a Repository, &'a Run, &'a Gate) -> Run;
        rerun_failed(&'a Repository, &'a Run) -> bool;
    }
}

impl CodeHost for Scripted {
    fn product(&self) -> Product {
        Product::GitHub
    }

    fn words(&self) -> ChangeWords {
        panic!("a host's words were asked for")
    }

    fn capabilities(&self) -> HostCapabilities {
        panic!("what a host can do was asked for")
    }

    fn hosting(&self) -> &'static Hosting {
        panic!("a host's own ways were asked for")
    }

    unasked! { 'a;
        account() -> Account;
        repository(&'a [String]) -> Repository;
        find_change(&'a Repository, &'a str, Option<&'a Repository>) -> Option<ChangeRequest>;
        find_changes(&'a Repository, &'a str, Option<&'a Repository>) -> Vec<ChangeRequest>;
        open_change(&'a Repository, &'a NewChange) -> ChangeRequest;
        change(&'a Repository, Num, bool) -> ChangeRequest;
        list_changes(&'a Repository, &'a ChangeQuery) -> ChangeList;
        mark_ready(&'a Repository, &'a ChangeRequest) -> ChangeRequest;
        merge(&'a Repository, &'a ChangeRequest, MergeHow) -> ChangeRequest;
        merge_ways(&'a Repository, &'a str) -> MergeWays;
        enqueue(&'a Repository, &'a ChangeRequest, MergeHow) -> ChangeRequest;
        leave_queue(&'a Repository, &'a ChangeRequest) -> ChangeRequest;
        contains(&'a Repository, &'a ChangeRequest, &'a str) -> bool;
        made_by(&'a Repository, &'a str) -> Option<Person>;
        close_change(&'a Repository, &'a ChangeRequest) -> ChangeRequest;
        delete_branch(&'a Repository, &'a ChangeRequest) -> ();
        reopen_change(&'a Repository, &'a ChangeRequest) -> ChangeRequest;
        edit_change(&'a Repository, &'a ChangeRequest, &'a ChangeEdit) -> ChangeRequest;
        update_branch(&'a Repository, &'a ChangeRequest, &'a str) -> BranchUpdate;
        rerun(&'a Repository, &'a Check) -> bool;
        activity(&'a Repository, Num, Option<&'a str>) -> Activity;
        reply(&'a Repository, Num, &'a Reply) -> Comment;
        push_target(&'a Repository) -> PushTarget;
        repositories() -> Vec<ListedRepository>;
        owners() -> Vec<RepositoryOwner>;
        create_repository(&'a NewHostRepository) -> Repository;
        change_to_review(&'a Repository, Num) -> ChangeToReview;
        post_review(&'a Repository, Num, &'a NewReview) -> PostedReview;
    }

    fn branch_head<'a>(&'a self, _: &'a Repository, _: &'a str) -> Asked<'a, String> {
        now(self.told.head.as_ref().unwrap().given())
    }

    fn checks<'a>(&'a self, _: &'a Repository, sha: &'a str, _: bool) -> Asked<'a, Vec<Check>> {
        let there = self.told.checks.get(sha);
        now(there.map_or_else(|| Ok(Vec::new()), Answer::given))
    }

    fn check_log<'a>(
        &'a self,
        _: &'a Repository,
        check: &'a Check,
        _: bool,
    ) -> Asked<'a, Option<String>> {
        let mut logs = self.logs.lock().unwrap_or_else(PoisonError::into_inner);
        logs.push(check.id.clone());
        let says = self.says(check);
        now(says.refuses.map_or(Ok(says.log), |why| Err(failed(&why))))
    }

    fn check_annotations<'a>(
        &'a self,
        _: &'a Repository,
        check: &'a Check,
    ) -> Option<Asked<'a, Vec<Annotation>>> {
        Some(now(Ok(self.says(check).annotations)))
    }

    fn check_steps<'a>(
        &'a self,
        _: &'a Repository,
        check: &'a Check,
    ) -> Option<Asked<'a, Option<Vec<Step>>>> {
        Some(now(Ok(self.says(check).steps)))
    }

    fn check_workflow<'a>(
        &'a self,
        _: &'a Repository,
        check: &'a Check,
    ) -> Option<Asked<'a, Option<WorkflowFile>>> {
        let workflow = self.says(check).workflow;
        let path = ".github/workflows/queue.yml".to_owned();
        Some(now(Ok(workflow.map(|text| WorkflowFile { path, text }))))
    }

    fn check_report<'a>(
        &'a self,
        _: &'a Repository,
        check: &'a Check,
    ) -> Option<Asked<'a, Option<String>>> {
        Some(now(Ok(self.says(check).report)))
    }
}
