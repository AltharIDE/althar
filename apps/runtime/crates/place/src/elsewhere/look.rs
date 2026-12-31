//! What other tools left for a project's repositories on this computer (packages/runtime/src/workspace/elsewhere/look.ts):
//! every worktree git knows for each repository that isn't its checkout or Althar's own, with what it holds; the setups other
//! tools keep in it; and the conversations Claude Code and Codex had in it or its worktrees.
//!
//! Worktrees are found through git, not through the tools: `git worktree list` names every one, whoever made it, and each
//! tool's records only say whose it is and what it's called. Reading changes nothing: git reads a worktree's state with its
//! optional locks off, so it neither takes the index's lock nor writes a refreshed index back, and the tool that has the
//! folder open never sees its index rewritten.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use althar_agents::dates::{date_parse, iso};
use althar_domain::OtherTool;
use althar_git::{Git, GitFailed};
use althar_kit::js::{patterns, trim};
use althar_rt_store::ReadError;
use futures_util::StreamExt as _;
use futures_util::future::BoxFuture;
use futures_util::stream::iter;

use super::conversations::{Agent, Conversation, claude_sessions, codex_threads};
use super::places::{Made, Places, made_by, real, within};
use super::setups::{FoundSetup, setups_in};
use super::stores::{PullRequest, Recorded, read_stores};
use crate::projects::on_disk;

patterns! {
    AHEAD = new(r"ahead (\d+)");
    GIT_DIR = by_lines(r"^gitdir:\s*(.+)");
}

/// How many worktrees are asked what they hold at once.
const AT_ONCE: usize = 12;

/// A repository that is looked in.
#[derive(Clone, Debug)]
pub struct Repository {
    pub binding_id: String,
    pub name: String,
    /// Its checkout on this computer.
    pub path: String,
    pub default_branch: Option<String>,
}

/// A worktree found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundWorktree {
    pub key: String,
    pub tool: OtherTool,
    pub binding_id: String,
    pub repository: String,
    pub path: String,
    /// Its branch; none where it is detached, as Codex makes them.
    pub branch: Option<String>,
    pub head: String,
    /// What its tool calls it, else its folder's name.
    pub name: String,
    pub asked: Option<String>,
    /// Files changed and not committed, new ones too.
    pub uncommitted: i64,
    /// Commits no remote has; none where git couldn't say.
    pub unpushed: Option<i64>,
    /// Commits its default branch doesn't have; none where git couldn't say.
    pub ahead: Option<i64>,
    pub pull_request: Option<PullRequest>,
    /// Its tool archived it, though its folder stays.
    pub archived: bool,
    pub last_at: Option<String>,
}

/// A setup found, and the repository it is of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundSetupItem {
    pub key: String,
    pub binding_id: String,
    pub repository: String,
    pub setup: FoundSetup,
}

/// A conversation found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundConversation {
    pub key: String,
    /// The worktree it ran in, by its key; none where it ran in the repository's checkout or a folder inside it.
    pub worktree: Option<String>,
    pub said: Conversation,
}

/// What was found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub worktrees: Vec<FoundWorktree>,
    pub setups: Vec<FoundSetupItem>,
    pub conversations: Vec<FoundConversation>,
}

/// What is Althar's own, never offered.
#[derive(Clone, Debug, Default)]
pub struct Ours {
    /// Where Althar makes its folders, and those it made elsewhere, as the file system has them.
    pub root: String,
    pub folders: Vec<String>,
    /// The agent sessions Althar itself started, by the agent's own id: its leads' and coordinator's.
    pub sessions: Vec<String>,
}

impl Ours {
    fn has(&self, path: &str) -> bool {
        within(path, &self.root) || self.folders.iter().any(|folder| folder == path)
    }
}

pub fn worktree_key(path: &str) -> String {
    format!("worktree:{path}")
}

/// A setup's key, by its tool and its repository's checkout: the same before its project is made and after.
pub fn setup_key(tool: OtherTool, repository: &str) -> String {
    format!("setup:{}:{repository}", tool.as_str())
}

pub fn conversation_key(agent: Agent, id: &str) -> String {
    format!("{}:{id}", agent.as_str())
}

pub(super) fn real_text(path: &str) -> String {
    real(Path::new(path)).to_string_lossy().into_owned()
}

/// A worktree as git lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Listed {
    path: String,
    head: String,
    branch: Option<String>,
}

/// `git worktree list --porcelain -z`, its first, the checkout itself, left out, and those git says are gone or bare.
fn listed_in(out: &str) -> Vec<Listed> {
    let mut records: Vec<Vec<&str>> = vec![Vec::new()];
    for field in out.split('\0') {
        if field.is_empty() {
            records.push(Vec::new());
        } else if let Some(record) = records.last_mut() {
            record.push(field);
        }
    }
    records.retain(|record| !record.is_empty());
    let listed = records.into_iter().skip(1).filter_map(|fields| {
        let value = |key: &str| {
            fields.iter().find_map(|field| {
                let rest = field.strip_prefix(key)?;
                rest.strip_prefix(' ').or(rest.is_empty().then_some(""))
            })
        };
        if value("prunable").is_some() || value("bare").is_some() {
            return None;
        }
        let branch = value("branch");
        let branch = branch.map(|branch| branch.strip_prefix("refs/heads/").unwrap_or(branch));
        Some(Listed {
            path: value("worktree")
                .filter(|path| !path.is_empty())?
                .to_owned(),
            head: value("HEAD").unwrap_or_default().to_owned(),
            branch: branch.map(str::to_owned),
        })
    });
    listed.collect()
}

fn count(out: &str) -> Option<i64> {
    trim(out).parse().ok()
}

/// How many entries `git status --porcelain -z` lists: a rename's or copy's second path is its own.
fn status_count(out: &str) -> i64 {
    let mut fields = out.split('\0').filter(|field| !field.is_empty());
    let mut entries = 0;
    while let Some(field) = fields.next() {
        entries += 1;
        if field.starts_with(['R', 'C']) {
            fields.next();
        }
    }
    entries
}

/// What git says of a branch: how far it is past its upstream and its default branch, and when it was last committed to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct BranchFacts {
    /// None with no upstream, or one gone from the remote.
    past_upstream: Option<i64>,
    ahead: Option<i64>,
    at: Option<String>,
}

fn iso_time(at: &str) -> Option<String> {
    iso(date_parse(at)?)
}

fn facts_in(out: &str) -> HashMap<String, BranchFacts> {
    let mut facts = HashMap::new();
    for line in out.split('\n') {
        let mut fields = line.split('\0');
        let name = fields.next().unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        let mut field = || fields.next().unwrap_or_default();
        let (upstream, track, at) = (field(), field(), field());
        // `%(upstream:track,nobracket)`: "ahead 2, behind 1", "gone", or nothing where the branch is level with it.
        let past_upstream = (!upstream.is_empty() && track != "gone").then(|| {
            let ahead = AHEAD.exec::<2>(track).and_then(|[_, ahead]| ahead);
            ahead.and_then(|ahead| ahead.parse().ok()).unwrap_or(0)
        });
        let ahead = fields.next();
        let ahead = ahead.and_then(|ahead| count(ahead.split(' ').next().unwrap_or_default()));
        let one = BranchFacts {
            past_upstream,
            ahead,
            at: iso_time(at),
        };
        facts.insert(name.to_owned(), one);
    }
    facts
}

/// Every local branch's facts in one git command, as many worktrees as a repository has: each worktree's own commands are
/// then only what can't be read for all at once. A git older than `ahead-behind` (2.41) says the rest without how far past the
/// default branch each is.
async fn branch_facts_of(
    git: &Git,
    root: &Path,
    default_branch: Option<&str>,
) -> Result<HashMap<String, BranchFacts>, GitFailed> {
    if let Some(branch) = default_branch {
        for against in [format!("origin/{branch}"), branch.to_owned()] {
            if let Ok(out) = branches_against(git, root, Some(&against)).await {
                return Ok(facts_in(&out));
            }
        }
    }
    Ok(facts_in(&branches_against(git, root, None).await?))
}

async fn branches_against(
    git: &Git,
    root: &Path,
    against: Option<&str>,
) -> Result<String, GitFailed> {
    let ahead = against.map(|against| format!("%00%(ahead-behind:{against})"));
    let format = format!(
        "--format=%(refname:short)%00%(upstream)%00%(upstream:track,nobracket)%00%(committerdate:iso-strict){}",
        ahead.unwrap_or_default()
    );
    git.git(root, ["for-each-ref", &format, "refs/heads"]).await
}

/// What a worktree holds.
#[derive(Clone, Debug, Default)]
struct Holds {
    uncommitted: i64,
    unpushed: Option<i64>,
    ahead: Option<i64>,
    last_at: Option<String>,
}

/// A repository's worktrees that are other tools', and what git says of all its branches.
struct Theirs {
    repository: Repository,
    root: PathBuf,
    branches: HashMap<String, BranchFacts>,
    has_remotes: bool,
    worktrees: Vec<Listed>,
}

/// Reads what a worktree holds without touching its index: changes not committed, commits no remote has, commits past its
/// default branch.
async fn holds(git: &Git, of: &Theirs, one: &Listed) -> Holds {
    let path = Path::new(&one.path);
    let status = ["status", "--porcelain=v1", "-z", "--untracked-files=normal"];
    let uncommitted = git.git(path, status).await;
    let branch = one
        .branch
        .as_ref()
        .and_then(|branch| of.branches.get(branch));

    // Past its upstream; else on no remote at all; with no remote to push to, nothing is said.
    let unpushed = match branch.and_then(|branch| branch.past_upstream) {
        Some(past) => Some(past),
        None if !of.has_remotes => None,
        None => {
            let nowhere = ["rev-list", "--count", "HEAD", "--not", "--remotes"];
            let counted = git.git(path, nowhere).await;
            counted.ok().and_then(|out| count(&out))
        }
    };
    let ahead = match (
        branch.and_then(|branch| branch.ahead),
        &of.repository.default_branch,
    ) {
        (Some(ahead), _) => Some(ahead),
        (None, None) => None,
        (None, Some(base)) => {
            let past = |from: String| ["rev-list".to_owned(), "--count".to_owned(), from];
            let there = git.git(path, past(format!("origin/{base}..HEAD"))).await;
            let counted = match there {
                Ok(counted) => Ok(counted),
                Err(_) => git.git(path, past(format!("{base}..HEAD"))).await,
            };
            counted.ok().and_then(|out| count(&out))
        }
    };
    let last_at = match branch {
        Some(branch) => branch.at.clone(),
        None => {
            let last = git.git(path, ["log", "-1", "--format=%cI", "HEAD"]).await;
            last.ok().and_then(|at| iso_time(&at))
        }
    };
    Holds {
        uncommitted: uncommitted.map_or(0, |out| status_count(&out)),
        unpushed,
        ahead,
        last_at,
    }
}

async fn theirs(git: &Git, repository: Repository, ours: &Ours) -> Result<Theirs, ReadError> {
    let at = repository.path.clone();
    let root = on_disk(move || real(Path::new(&at))).await?;
    let base = repository.default_branch.as_deref();
    let (listed, branches, remotes) = futures_util::join!(
        git.git(&root, ["worktree", "list", "--porcelain", "-z"]),
        branch_facts_of(git, &root, base),
        git.git(&root, ["remote"])
    );
    let listed = listed_in(&listed.unwrap_or_default());
    let there = on_disk(move || {
        let there = listed
            .into_iter()
            .filter(|one| Path::new(&one.path).exists());
        let real = there.map(|one| Listed {
            path: real_text(&one.path),
            ..one
        });
        real.collect::<Vec<_>>()
    });
    let mut worktrees = there.await?;
    let is_root = root.to_string_lossy();
    worktrees.retain(|one| {
        one.path != is_root && !ours.has(&one.path) && one.branch != repository.default_branch
    });
    drop(is_root);
    Ok(Theirs {
        branches: branches.unwrap_or_default(),
        has_remotes: remotes.is_ok_and(|remotes| !remotes.is_empty()),
        repository,
        root,
        worktrees,
    })
}

/// Whether Codex left its mark in the git folder of a worktree's own, which its `.git` file names.
fn is_codex_marked(path: &str) -> bool {
    let path = Path::new(path);
    let Ok(pointer) = std::fs::read_to_string(path.join(".git")) else {
        return false;
    };
    let named = GIT_DIR.exec::<2>(&pointer).and_then(|[_, named]| named);
    named.is_some_and(|named| {
        let folder = althar_git::resolve(path, trim(named));
        folder.join("codex-thread.json").exists()
    })
}

/// What the disk says beside git: the tools' stores, their setups and the conversations in the folders found.
struct OnDisk {
    recorded: HashMap<String, Recorded>,
    setups: Vec<Vec<FoundSetup>>,
    said: Vec<Conversation>,
    /// Each worktree's tool, by where it is, in the order they were found.
    made: Vec<OtherTool>,
}

fn look_on_disk(places: &Places, all: &[(PathBuf, String, Vec<String>)]) -> OnDisk {
    let folders: Vec<String> = (all
        .iter()
        .map(|(root, ..)| root.to_string_lossy().into_owned()))
    .chain(
        all.iter()
            .flat_map(|(_, _, worktrees)| worktrees.iter().cloned()),
    )
    .collect();
    let read = read_stores(places);
    let roots = read.roots.real();
    let recorded: HashMap<String, Recorded> = (read.worktrees.into_iter())
        .map(|one| (real_text(&one.path), one))
        .collect();
    let mut made = Vec::new();
    for (root, _, worktrees) in all {
        for path in worktrees {
            let by_place = || {
                let made = Made {
                    path,
                    repository: root,
                    codex_marked: is_codex_marked(path),
                };
                made_by(made, places, &roots)
            };
            made.push(recorded.get(path).map_or_else(by_place, |one| one.tool));
        }
    }
    let mut said = claude_sessions(places, &folders);
    said.extend(codex_threads(places, &folders));
    for one in &mut said {
        one.cwd = real_text(&one.cwd);
    }
    OnDisk {
        recorded,
        setups: (all.iter())
            .map(|(root, base, _)| setups_in(root, base))
            .collect(),
        said,
        made,
    }
}

/// A folder's name, or its parent's.
fn name_of(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// What other tools left for these repositories. Each source is read on its own: one that fails finds nothing, and the rest
/// are read.
pub async fn look_at(
    git: &Git,
    repositories: Vec<Repository>,
    places: &Places,
    ours: &Ours,
) -> Result<Found, ReadError> {
    let mut lists = Vec::with_capacity(repositories.len());
    for repository in repositories {
        lists.push(theirs(git, repository, ours).await?);
    }
    let looking = git.looking();
    let mut asked: Vec<BoxFuture<'_, Holds>> = Vec::new();
    for of in &lists {
        for one in &of.worktrees {
            asked.push(Box::pin(holds(&looking, of, one)));
        }
    }
    let states = iter(asked).buffered(AT_ONCE).collect::<Vec<_>>();
    let all: Vec<_> = lists
        .iter()
        .map(|of| {
            let base = of.repository.default_branch.as_deref().unwrap_or("main");
            let worktrees = of.worktrees.iter().map(|one| one.path.clone()).collect();
            (of.root.clone(), base.to_owned(), worktrees)
        })
        .collect();
    let given = places.clone();
    // Side by side, what each holds and what the disk says beside it, neither of which waits on the other.
    let beside = on_disk(move || look_on_disk(&given.real(), &all));
    let (states, beside) = futures_util::join!(states, beside);
    let beside = beside?;
    let mut found = Found::default();
    let mut states = states.into_iter().zip(beside.made);
    for of in &lists {
        for one in &of.worktrees {
            let Some((holds, tool)) = states.next() else {
                break;
            };
            let record = beside.recorded.get(&one.path);
            let path = Path::new(&one.path);
            // Codex names its worktree folders after the repository, in a folder of its own named by an id: its parent says which.
            let named = match tool {
                OtherTool::Codex => path.parent().map(name_of).unwrap_or_default(),
                _ => name_of(path),
            };
            found.worktrees.push(FoundWorktree {
                key: worktree_key(&one.path),
                tool,
                binding_id: of.repository.binding_id.clone(),
                repository: of.repository.name.clone(),
                path: one.path.clone(),
                branch: one.branch.clone(),
                head: one.head.clone(),
                name: record.and_then(|one| one.name.clone()).unwrap_or(named),
                asked: record.and_then(|one| one.asked.clone()),
                uncommitted: holds.uncommitted,
                unpushed: holds.unpushed,
                ahead: holds.ahead,
                pull_request: record.and_then(|one| one.pull_request.clone()),
                archived: record.is_some_and(|one| one.archived),
                last_at: (holds.last_at).or_else(|| record.and_then(|one| one.created_at.clone())),
            });
        }
    }
    for (of, setups) in lists.iter().zip(beside.setups) {
        let root = of.root.to_string_lossy();
        found
            .setups
            .extend(setups.into_iter().map(|setup| FoundSetupItem {
                key: setup_key(setup.tool, &root),
                binding_id: of.repository.binding_id.clone(),
                repository: of.repository.name.clone(),
                setup,
            }));
    }
    let mut by_length: Vec<&FoundWorktree> = found.worktrees.iter().collect();
    by_length.sort_by_key(|worktree| std::cmp::Reverse(worktree.path.len()));
    let is_theirs = |one: &Conversation| !ours.sessions.contains(&one.id) && !ours.has(&one.cwd);
    let mut conversations: Vec<FoundConversation> = (beside.said.into_iter())
        .filter(is_theirs)
        .map(|said| {
            let ran_in = by_length
                .iter()
                .find(|worktree| within(&said.cwd, &worktree.path));
            FoundConversation {
                key: conversation_key(said.agent, &said.id),
                worktree: ran_in.map(|worktree| worktree.key.clone()),
                said,
            }
        })
        .collect();
    conversations.sort_by(|a, b| b.said.last_at.cmp(&a.said.last_at));
    found.conversations = conversations;
    Ok(found)
}
