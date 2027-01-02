//! What a code host does its own way: what one connection's host can do, and what its product does, whichever connection.

use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::changes::ChangeRequest;
use super::kinds::Product;
use super::repositories::Repository;
use crate::errors::{ConnectorFailed, NotCalled, Reason};
use crate::json::{Fields, Num};
use crate::service_api::{ApiRequest, ServiceApi};
use crate::shape::Shape;

/// What a host calls a change, for words on screen: GitHub's "pull request #12", GitLab's "merge request !12".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct ChangeWords {
    /// `pull request`, or `merge request`.
    pub noun: &'static str,
    /// `PR`, or `MR`.
    pub short: &'static str,
    /// `#`, or `!`.
    pub prefix: &'static str,
}

/// A pull request's words.
pub const PULL_REQUEST: ChangeWords = ChangeWords {
    noun: "pull request",
    short: "PR",
    prefix: "#",
};

/// A merge request's words.
pub const MERGE_REQUEST: ChangeWords = ChangeWords {
    noun: "merge request",
    short: "MR",
    prefix: "!",
};

/// What a host can do beyond the model's floor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostCapabilities {
    /// Changes can be opened as drafts and marked ready.
    pub drafts: bool,
    /// A failed check's log can be read.
    pub check_logs: bool,
    /// Comments on lines sit in threads a reply can join.
    pub threads: bool,
    /// A change Althar didn't open can be read for review, with whether its author is one of the repository's people and the
    /// fork it comes from, and a review posted on it with comments on its lines.
    pub reviews: bool,
    /// Pictures can go in a change's conversation: uploaded to the host, which serves them to those who can see the
    /// repository, and a comment the account wrote can be edited to show them again as they change. GitHub's, not on
    /// Enterprise Server, which takes no such upload.
    pub pictures: bool,
    /// Conservative upload ceiling in bytes, before any smaller limit the server reports.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture_limit: Option<u64>,
    /// A closed change can be opened again. Not on Bitbucket Cloud, where a declined pull request is final.
    pub reopen: bool,
    /// A failed check can be run again from here: Actions' jobs, GitLab's jobs, Bitbucket Cloud's pipeline whole. Not on
    /// Bitbucket Data Center, whose builds are another service's.
    pub rerun: bool,
}

/// A picture to upload.
#[derive(Clone, PartialEq, Eq)]
pub struct PictureUpload {
    /// Its bytes.
    pub bytes: Vec<u8>,
    /// Its file's name.
    pub name: String,
    /// `image/png` and the like.
    pub media_type: String,
}

/// A repository's page on its host: its path as the host knows it, and its address.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepositoryPage {
    /// Its path.
    pub path: Vec<String>,
    /// Its address.
    pub url: String,
}

/// A repository's page where its path under the host's address is its page's: GitHub's, GitLab's, Bitbucket Cloud's.
pub fn plain_page(base: &str, path: &[String]) -> RepositoryPage {
    RepositoryPage {
        path: path.to_vec(),
        url: format!("{base}/{}", path.join("/")),
    }
}

/// The host's command line, whose sign-in a connection can take, and what the tokens only it makes start with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct HostCli {
    /// `gh`, or `glab`.
    pub tool: &'static str,
    /// What its own tokens start with, where they say.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tokens: Option<&'static str>,
}

/// What a host allows an account an hour, where it doesn't say, and whether the limit its headers say is a minute's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostAllowance {
    /// Calls an hour.
    pub hourly: u32,
    /// Whether its headers count a minute.
    pub per_minute: bool,
}

/// What a host calls its own things, and why it can't do what it can't, in words an agent or the person is told.
#[derive(Clone, Copy, Debug)]
pub struct HostWords {
    /// Its button that puts a change in its merge queue, as a change's page shows it.
    pub queue_button: &'static str,
    /// Why a check doesn't run again from Althar, where `rerun` says false of it; none where none does.
    pub not_rerun: Option<&'static str>,
    /// What a token of the account needs to push to a repository of `owner`'s, where the host's tokens say it: GitHub's
    /// fine-grained ones.
    pub token_writes: Option<fn(owner: &str) -> String>,
}

/// What an ask of a call past the model gives, or why it wasn't made.
pub type Called<'a, T> = BoxFuture<'a, Result<T, NotCalled>>;

/// The calls Althar makes of a host's API past the model, for the tools that reach further: each built as the host takes it,
/// reading first where the host replaces what it is given, and sent through the connection's `ServiceApi`, so the fallback's
/// rules hold for them too. `at` is where the change is in the API (`change`). What the host can't take is refused by Althar,
/// in words an agent can pass on; what the host answers fails as `ConnectorFailed`.
pub trait HostCalls: Send + Sync {
    /// Where a change is in the API: the path its own calls are under.
    fn change(&self, repository: &Repository, number: Num) -> String;

    /// Asks for reviewers beside those asked for already: people by the host's own ids, and teams where `Hosting.teams`.
    fn reviewers<'a>(
        &'a self,
        api: &'a dyn ServiceApi,
        at: &'a str,
        reviewers: &'a [String],
        teams: &'a [String],
    ) -> Called<'a, ApiRequest>;

    /// Resolves a review's thread, or opens it again, by its id; refused where the thread is on another change than `url`'s.
    fn resolve<'a>(
        &'a self,
        api: &'a dyn ServiceApi,
        at: &'a str,
        url: &'a str,
        thread: &'a str,
        resolved: bool,
    ) -> Called<'a, ApiRequest>;

    /// Puts an open change back in draft.
    fn draft<'a>(
        &'a self,
        api: &'a dyn ServiceApi,
        at: &'a str,
        change: &'a ChangeRequest,
    ) -> Called<'a, ApiRequest>;

    /// A page of the changes a search finds across every repository the connection can see, as the host answers it, with
    /// `next_page`, the page to read on from, or null; none where the host has no such search.
    fn search<'a>(
        &'a self,
        _api: &'a dyn ServiceApi,
        _query: &'a str,
        _page: u32,
        _limit: u32,
    ) -> Option<Called<'a, Fields>> {
        None
    }
}

/// A host's answer to one of its calls, read by a shape: one that doesn't read is an answer Althar can't read.
pub fn answer_of<S: Shape>(product: Product, body: &Value) -> Result<S, ConnectorFailed> {
    S::read(body).map_err(|_| {
        ConnectorFailed::new(
            product,
            Reason::InvalidResponse,
            "The host answered in a shape Althar can’t read.",
        )
    })
}

/// What a code host does its own way, the same on every connection to it, and read without one: what of the model it does
/// otherwise, its words, and its calls past the model. `capabilities` is what one connection's host can do, which two
/// connections to a product can differ in; this is the product's. Each adapter says its own, so the runtime asks this, never
/// the host's name (docs/plans/refactor.md, 3.2).
#[derive(Clone, Copy)]
pub struct Hosting {
    /// The service, as a person calls it whichever edition they connect.
    pub service: &'static str,
    /// Its command line; none where it has none.
    pub cli: Option<HostCli>,
    /// What it allows an account an hour.
    pub allowance: HostAllowance,
    /// The ref it keeps a change's head at, a fork's change's too, to fetch it by; none where it keeps none, and the head is
    /// its branch's.
    pub change_ref: fn(number: Num) -> Option<String>,
    /// That ref is there for every change, closed or not, to whoever can read the repository: GitHub's and GitLab's. Not
    /// Data Center's, whose goes with a declined change, and which its administrator can hide.
    pub refs_kept: bool,
    /// Its HTTPS addresses put `scm/` before a repository's path, which its SSH addresses and its pages don't.
    pub scm: bool,
    /// A repository's page, from its path under the host's address (`base`), as a remote says it.
    pub page: fn(base: &str, path: &[String]) -> RepositoryPage,
    /// Reviewers can be asked for as teams, beside people: GitHub's.
    pub teams: bool,
    /// `checks` reads a branch by its name as it reads a commit: not GitLab's, whose branch is read to its commit first.
    pub branch_checks: bool,
    /// A change's author may approve it, or ask for changes on it: not on GitHub, where they only comment.
    pub own_verdicts: bool,
    /// Whether a connection's conversations take a picture Althar uploads, by its API's address and its pages': what its
    /// `capabilities` say, read without making its adapter.
    pub pictures: fn(api_url: &str, web_url: &str) -> bool,
    /// A description draws HTML's `<picture>`, with a source for the dark theme: GitHub's, where a review's seal shows.
    pub themed_pictures: bool,
    /// A merge can be held to the head the person saw: not Bitbucket Cloud's, whose API merges what the branch holds.
    pub merges_at_head: bool,
    /// Its auto-merge, where `merge_ways` says it has one, is held to the head it was turned on at, to its landing: not Data
    /// Center's, which takes no version, nor GitHub's, which checks the head only as it is turned on.
    pub auto_merges_at_head: bool,
    /// A check run again runs its whole pipeline again, on the same commit: Bitbucket Cloud's.
    pub reruns_whole: bool,
    /// The commands that sign another computer's git in to it with the person's own account, in order; none where it has no
    /// command line that does.
    pub git_sign_in: Option<&'static [&'static str]>,
    /// Whether a comment's words mention an account, by its login as the host gives it, as the host reads a mention. Never in
    /// code, nor in a line quoted from someone else.
    pub mentions: fn(body: &str, login: &str) -> bool,
    /// The coding agents that answer a mention on this host with a push, by their logins as it gives them: asked on a pull
    /// request, one is at work on its failed checks. Review and triage bots aren't: asked, they comment.
    pub coding_agents: &'static [&'static str],
    /// Its words for its own things, and for what it can't do.
    pub says: HostWords,
    /// The calls Althar makes of its API past the model.
    pub calls: &'static dyn HostCalls,
}
