//! What a test makes a fake with: all left out, it is GitHub's, signed in as `you`, and does everything.

use std::collections::BTreeMap;
use std::sync::Arc;

use futures_util::future::BoxFuture;

use crate::errors::ConnectorFailed;
use crate::model::{
    Account, CheckState, FindBy, Hosting, IssueField, IssueFilter, MergeRules, Product,
};
use althar_web::Secret;

/// What a test says of a change, by its number, asked each time it is read.
pub type Said<T> = Arc<dyn Fn(u64) -> T + Send + Sync>;

/// Where a push to a repository goes, by its path.
pub type PushUrl = Arc<dyn Fn(&[String]) -> String + Send + Sync>;

/// The commit a branch is at in the repository a push goes to, by where that is and the branch's name.
pub type BranchAt = Arc<dyn Fn(&str, &str) -> Option<String> + Send + Sync>;

/// The checks of a change's commit, by its number and the commit; none leaves it to those `set_checks` gave.
pub type ChecksFor = Arc<dyn Fn(u64, &str) -> Option<Vec<FakeCheck>> + Send + Sync>;

/// The checks of a commit that is no change's head.
pub type ChecksOn = Arc<dyn Fn(&str) -> Option<Vec<FakeCheck>> + Send + Sync>;

/// What a call waits for before it answers, by its method.
pub type WaitsFor = Arc<dyn Fn(&str) -> BoxFuture<'static, ()> + Send + Sync>;

/// Who a test acts as, beside their login: one of the repository's people unless it says not.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct By {
    /// Whether they are a bot.
    pub bot: bool,
    /// Whether they can't write to the repository, as a passer-by on a public one.
    pub outsider: bool,
}

/// Why a check doesn't run again when asked.
#[derive(Clone, Debug, PartialEq)]
pub enum CheckRerun {
    /// It is another CI service's.
    Not,
    /// The host refuses, with why.
    Refused(ConnectorFailed),
}

/// A check as a fake host runs it: its log, or the refusal reading it meets, and its page.
#[derive(Clone, Debug)]
pub struct FakeCheck {
    /// Its name.
    pub name: String,
    /// Where it stands.
    pub state: CheckState,
    /// When it started.
    pub started_at: Option<Option<String>>,
    /// When it ended.
    pub completed_at: Option<Option<String>>,
    /// Its log, or why it can't be read; none where the host keeps none.
    pub log: Option<Result<String, ConnectorFailed>>,
    /// Its page.
    pub url: Option<String>,
    /// Why it doesn't run again when asked: it does, unless said, or the service says none do.
    pub rerun: Option<CheckRerun>,
}

impl FakeCheck {
    /// One with nothing more to say.
    pub fn new(name: impl Into<String>, state: CheckState) -> Self {
        Self {
            name: name.into(),
            state,
            started_at: None,
            completed_at: None,
            log: None,
            url: None,
            rerun: None,
        }
    }
}

/// How a fake is made.
#[derive(Clone)]
pub struct FakeServiceOptions {
    /// The product it is.
    pub product: Product,
    /// Who the connection signs in as.
    pub account: Option<Account>,
    /// Where its repositories' pages are, as a connection to a host of the company's own says: github.com's or gitlab.com's
    /// unless said.
    pub web_url: Option<String>,
    /// Where a push to a repository goes. Without it, a push target that fails.
    pub push_url: Option<PushUrl>,
    /// The commit a branch is at where pushes to its repository go (`push_url`), as the host has it once pushed; none where it
    /// can't be read or isn't there. An open change's head follows its branch there, from a name of the fake's own on, until a
    /// test or a call puts it at another. Without it, no push moves one.
    pub branch_at: Option<BranchAt>,
    /// The header that signs a push or a fetch there in, as a host's sign-in does.
    pub push_header: Option<Secret>,
    /// The commit a change's branch is at on the host, as the host reads it now; without it, a name of the fake's own.
    pub head_of: Option<Said<Option<String>>>,
    /// Whether a change conflicts with its target, as the host works it out now; without it, the host doesn't say.
    pub conflicts_of: Option<Said<Option<bool>>>,
    /// What merging a change needs, as the host says now (DEV-204); without it, the host doesn't read it at all.
    pub rules_of: Option<Said<MergeRules>>,
    /// Whether the viewer may merge past GitHub's queue, as it is asked.
    pub can_bypass_queue: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
    /// The checks a change's commit has, as a host runs them on each.
    pub checks_for: Option<ChecksFor>,
    /// The checks a commit that is no change's head has, such as its default branch's latest.
    pub checks_on: Option<ChecksOn>,
    /// Whether it lists changes, as every host Althar knows does.
    pub lists: bool,
    /// A scope the connection lacks, which listing changes needs: listing is refused for it, as a host refuses a token
    /// without it.
    pub list_lacks: Option<String>,
    /// How many of the newest it reads before narrowing them, as a host that narrows a page at a time stops: all unless said.
    pub list_reads: Option<usize>,
    /// Whether the host can run a check again. A check run again is in `reruns`.
    pub reruns: bool,
    /// Whether it reads and posts reviews: every code host does unless said.
    pub reviews: Option<bool>,
    /// Whether it takes pictures in its conversations: as GitHub and GitLab do, unless said, and no other.
    pub pictures: Option<bool>,
    /// Whether reading a change says the repository its branch is on.
    pub says_head: bool,
    /// What of an issue it updates: as its product's adapter does, unless said.
    pub changes: Option<Vec<IssueField>>,
    /// What of those it sets as it files an issue, the rest left to `update` right after: as its product's adapter does,
    /// unless said.
    pub creates: Option<Vec<IssueField>>,
    /// What it narrows a search by: as its product's adapter does, unless said.
    pub finds: Option<BTreeMap<IssueFilter, FindBy>>,
    /// What each call waits for before it answers, by method, as a host far away takes its time: a gate the test opens when
    /// it has seen what it looks for meanwhile, never a time of the fake's. At once unless said.
    pub waits_for: Option<WaitsFor>,
    /// Whether the host merges a change by itself once asked to and its checks pass: as GitLab and Data Center do, unless
    /// said.
    pub auto_merge: Option<bool>,
    /// GitHub's: whether its rules still wait on something for a change (a required check that hasn't reported, a review), so
    /// auto-merge turns on for it. Where nothing waits, GitHub merges it at once, as `gh pr merge --auto` does: unless said.
    pub rules_wait: Option<Said<bool>>,
    /// Its hosting facts in place of its product's, as a host whose auto-merge holds the head it was turned on at (GitLab's).
    pub hosting: Option<&'static Hosting>,
}

impl FakeServiceOptions {
    /// A product's, with nothing more said.
    pub fn of(product: Product) -> Self {
        Self {
            product,
            account: None,
            web_url: None,
            push_url: None,
            branch_at: None,
            push_header: None,
            head_of: None,
            conflicts_of: None,
            rules_of: None,
            can_bypass_queue: None,
            checks_for: None,
            checks_on: None,
            lists: true,
            list_lacks: None,
            list_reads: None,
            reruns: true,
            reviews: None,
            pictures: None,
            says_head: true,
            changes: None,
            creates: None,
            finds: None,
            waits_for: None,
            auto_merge: None,
            rules_wait: None,
            hosting: None,
        }
    }
}

impl Default for FakeServiceOptions {
    fn default() -> Self {
        Self::of(Product::GitHub)
    }
}
