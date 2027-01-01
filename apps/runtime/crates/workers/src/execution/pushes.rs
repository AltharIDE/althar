//! A task's work sent back from its folder on its worker (`pushFrom`), its branch pushed to its code host from there (`pushBranch`), and
//! what the folder set aside as it opened (`takeAside`, packages/runtime/src/api/workerWorkspace/execution.ts).

use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use althar_kit::files::private_temp;
use althar_kit::js::pattern::Pattern;
use althar_kit::js::slice_to;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use tempfile::TempDir;

use super::Execution;
use super::commands::At;
use super::folders::Aside;
use super::holds::{Found, Hold, Repository, Uses};
use super::opening::{LOOKS_EVERY, TAKING_UP_FOR, plainly};
use super::said::git_said;
use crate::runs::checkout::{MOST_BUNDLE, is_object_id};
use crate::runs::commands::{Kind, Outcome, Starts};
use crate::runs::files::Ref;
use crate::runs::process::{Push, SetAside, set_aside_ref};
use crate::runs::settled::Refused;

/// The most of a send's own words kept to show where it fails.
const SAID_MOST: usize = 16_384;
/// The most a send may bring, base64 as it comes: a task's commits the workspace hasn't, not a repository's history.
const SEND_MOST: u64 = (MOST_BUNDLE * 4).div_ceil(3) + 1_048_576;
/// What a worker's send of a task's work says: the commit its checkout is at, whether its commits come as a bundle or the workspace
/// has them all already (`none`), and whether anything there isn't committed; the bundle follows, base64, to its end line.
// A pattern's `$` is the text's end alone: a line's is written out.
static SENT_LINE: LazyLock<Pattern> = LazyLock::new(|| {
    Pattern::by_lines(r"^althar-sent ([0-9a-f]{40}|[0-9a-f]{64}) (bundle|none)( dirty)?\r?(?:\n|$)")
});
static SENT_END: LazyLock<Pattern> =
    LazyLock::new(|| Pattern::by_lines(r"^althar-sent-end\r?(?:\n|$)"));

/// Why a worker didn't push a task's work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotPushed {
    /// It isn't connected.
    Away,
    /// Its release can't run a command in the task's folder.
    Old,
    /// The host refused the push, or git there did.
    Refused,
}

/// A push that didn't go, and what git said there: the host's own words where it gave them.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{said}")]
pub struct PushFailed {
    pub why: NotPushed,
    pub said: String,
}

impl PushFailed {
    fn new(why: NotPushed, said: impl Into<String>) -> Self {
        Self {
            why,
            said: said.into(),
        }
    }

    fn refused(error: Refused) -> Self {
        Self::new(NotPushed::Refused, error.message)
    }
}

/// A task's work as its worker sent it back.
#[derive(Debug)]
pub struct SentBack {
    /// The commit its checkout there is at.
    pub commit: String,
    /// Something there isn't committed, which stays there.
    pub is_dirty: bool,
    /// Its commits the workspace hasn't, as a git bundle, gone as this is let go of: none where it has them all.
    pub bundle: Option<Bundled>,
}

/// A bundle in a private file, which goes with it.
#[derive(Debug)]
pub struct Bundled {
    pub path: PathBuf,
    _folder: TempDir,
}

/// A task's branch to push from its folder on its worker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchPush {
    pub url: String,
    /// The sign-in the workspace lends for the push alone.
    pub header: Option<String>,
    pub commit: String,
    pub branch: String,
    /// The commit the branch must still be on there for this to replace it.
    pub lease: Option<String>,
}

/// The script a worker sends a task's work back with, in the task's folder there: its checkout's commits the workspace doesn't have
/// (`known` are what it has), as a git bundle, base64 so a terminal between carries it as it is; nothing where the workspace has its
/// head already. Nothing goes to the code host: what the person hasn't let go up stays between the worker and the workspace, and the
/// workspace publishes it after what holds it. `at` is another of its refs, sent under its name: what the folder set aside.
pub fn send_script(known: &[String], at: &str) -> String {
    let at = at.replace('\'', "");
    let known: Vec<&str> = known
        .iter()
        .map(String::as_str)
        .filter(|one| is_object_id(one))
        .collect();
    let known = known.join(" ");
    [
        "set -e",
        &format!("h=$(git rev-parse --verify '{at}^{{commit}}')"),
        "d=$(git status --porcelain | head -c 1)",
        "not=\"\"",
        &format!("for c in {known}; do"),
        "  git cat-file -e \"$c^{commit}\" 2>/dev/null || continue",
        "  if git merge-base --is-ancestor \"$h\" \"$c\"; then echo \"althar-sent $h none${d:+ dirty}\"; exit 0; fi",
        "  not=\"$not ^$c\"",
        "done",
        // Where the worker's own temporary folder is, as a sandboxed or macOS login has it: not always /tmp.
        "t=$(mktemp -d \"${TMPDIR:-/tmp}/althar-send.XXXXXX\")",
        "trap 'rm -rf \"$t\"' EXIT",
        &format!("git bundle create \"$t/b\" '{at}' $not 2>\"$t/e\" || {{ cat \"$t/e\"; exit 1; }}"),
        "echo \"althar-sent $h bundle${d:+ dirty}\"",
        "base64 < \"$t/b\"",
        "echo althar-sent-end",
    ]
    .join("\n")
}

/// What it printed, up to what a send may bring.
#[derive(Default)]
struct Printed {
    bytes: Vec<u8>,
    is_too_big: bool,
}

/// What a send printed, read: its commit, whether anything there isn't committed, and its bundle.
struct Read {
    commit: String,
    is_dirty: bool,
    bundle: Option<Vec<u8>>,
}

/// None where it says nothing of a send; an error where it stops within one.
fn read_of(said: &str) -> Option<Result<Read, ()>> {
    let [whole, commit, kind, dirty] = SENT_LINE.exec::<4>(said)?;
    let (whole, commit) = (whole?, commit?.to_owned());
    let is_dirty = dirty.is_some();
    if kind == Some("none") {
        let bundle = None;
        return Some(Ok(Read {
            commit,
            is_dirty,
            bundle,
        }));
    }
    let from = said.find(whole)? + whole.len();
    let rest = &said[from..];
    let Some([Some(end)]) = SENT_END.exec::<1>(rest) else {
        return Some(Err(()));
    };
    let text: String = rest[..rest.find(end)?].split_ascii_whitespace().collect();
    let bundle = STANDARD.decode(text).map_err(drop);
    Some(bundle.map(|bundle| Read {
        commit,
        is_dirty,
        bundle: Some(bundle),
    }))
}

impl Bundled {
    /// Those bytes, in a private file.
    pub fn of(bytes: &[u8]) -> std::io::Result<Self> {
        let folder = private_temp("althar-sent-")?;
        let path = folder.path().join("work.bundle");
        std::fs::write(&path, bytes)?;
        Ok(Self {
            path,
            _folder: folder,
        })
    }
}

impl Execution {
    /// Has a folder on its worker send the task's work back over the worker's own connection. Nothing goes to the code host. What it
    /// sent; else why not, in what git said there. The caller counts it as pushing from there.
    async fn sends_back(
        &self,
        hold: &Arc<Hold>,
        repository: &Repository,
        known: &[String],
        at: &str,
    ) -> Result<SentBack, PushFailed> {
        let name = self.name_of(&hold.worker_id);
        let name = name.starts();
        let printed = Arc::new(Mutex::new(Printed::default()));
        let hears = printed.clone();
        let id = crate::new_id("proc")
            .map_err(|error| PushFailed::new(NotPushed::Refused, error.message))?;
        let starts = Starts {
            id,
            directory: repository.directory.clone(),
            kind: Kind::Command(send_script(known, at)),
            hears: Arc::new(move |bytes| {
                let mut printed = hears.lock().unwrap_or_else(PoisonError::into_inner);
                printed.is_too_big |= (printed.bytes.len() + bytes.len()) as u64 > SEND_MOST;
                if !printed.is_too_big {
                    printed.bytes.extend_from_slice(bytes);
                }
            }),
        };
        // A move bars the folder before it sends from there: the send is how the move takes the task's work along.
        let started = self.starts_in(hold, starts, None, true).await;
        let (process, held) = started.map_err(|error| {
            let why = match error.message.contains("Update ") {
                true => NotPushed::Old,
                false => NotPushed::Refused,
            };
            let said = format!(
                "{name} couldn’t run git in the task’s folder there: {}",
                error.message
            );
            PushFailed::new(why, said)
        })?;
        let exit = process.exit.known_then().await;
        held.close().await;
        let printed = std::mem::take(&mut *printed.lock().unwrap_or_else(PoisonError::into_inner));
        let Some(exit) = exit.ok().filter(|exit| exit.outcome == Outcome::Exited) else {
            let said = format!("{name} stopped before it sent the task’s work.");
            return Err(PushFailed::new(NotPushed::Away, said));
        };
        if printed.is_too_big {
            let said = format!(
                "The task’s commits there are more than {} MB that this computer doesn’t have.",
                MOST_BUNDLE / 1_048_576
            );
            return Err(PushFailed::new(NotPushed::Refused, said));
        }
        let read = tokio::task::spawn_blocking(move || {
            let said = String::from_utf8_lossy(&printed.bytes).into_owned();
            let read = read_of(&said).filter(|_| exit.code == Some(0));
            let read = read.ok_or_else(|| git_said(&slice_to(&said, SAID_MOST)))?;
            Ok::<_, String>(read.map(|read| {
                let bundle = read.bundle.map(|bytes| Bundled::of(&bytes)).transpose();
                (read.commit, read.is_dirty, bundle)
            }))
        });
        let couldnt = |error: &dyn std::fmt::Display| {
            let said = format!("This computer couldn’t keep what came of the task’s work: {error}");
            PushFailed::new(NotPushed::Refused, said)
        };
        let read = read.await.map_err(|error| couldnt(&error))?;
        let read = read.map_err(|said| PushFailed::new(NotPushed::Refused, said))?;
        let (commit, is_dirty, bundle) = read.map_err(|()| {
            let said = format!("{name} stopped before it sent all of the task’s work.");
            PushFailed::new(NotPushed::Away, said)
        })?;
        Ok(SentBack {
            commit,
            is_dirty,
            bundle: bundle.map_err(|error| couldnt(&error))?,
        })
    }

    /// Sends a task's work back from its folder on its worker, `known` what the workspace has: none where the workspace has it all, as
    /// nothing of the task is on a worker.
    pub async fn pushes_from(
        &self,
        at: At<'_>,
        known: &[String],
    ) -> Result<Option<SentBack>, PushFailed> {
        let find = || self.hold_at(at.worker_id, at.project_id, at.worktree);
        let is_there = |found: &Found| !found.hold.process.is_away();
        let mut found = find();
        // Kept there while its stream comes back, as after a dropped connection or a restart: waited for, a reconnect's time.
        let until = tokio::time::Instant::now() + TAKING_UP_FOR;
        while tokio::time::Instant::now() < until {
            let is_waited_for = match &found {
                Some(found) => !is_there(found),
                None => self.is_kept_at(at.worktree),
            };
            if !is_waited_for {
                break;
            }
            tokio::time::sleep(LOOKS_EVERY).await;
            found = find();
        }
        if found.is_none() && !self.is_kept_at(at.worktree) {
            return Ok(None);
        }
        let Some(Found { hold, repository }) = found.filter(is_there) else {
            let name = self.name_of(at.worker_id);
            let said = format!(
                "{} isn’t connected, so the lead’s work there can’t be reached.",
                name.starts()
            );
            return Err(PushFailed::new(NotPushed::Away, said));
        };
        let _pushing = self.uses(&hold, Uses::Push);
        let sent = self.sends_back(&hold, &repository, known, "HEAD").await?;
        self.was_pushed(&hold, at.worktree, &sent.commit, sent.is_dirty);
        Ok(Some(sent))
    }

    /// What a task's folder on its worker has set aside that the workspace hasn't taken yet: what it had that the workspace never did as
    /// a run opened it, this run's and any earlier one's that never came. Each is sent here under the same ref, into the repository's
    /// worktree, written to disk, and only then deleted there, so one a stop or a failure kept from coming is said again as the folder
    /// next opens. The task's thread says where each is, or why it stays there; one here already is only deleted there.
    pub(super) async fn takes_aside(&self, hold: &Arc<Hold>, all: &[SetAside]) {
        for one in all {
            let mut its = hold.repositories.iter();
            let Some(repository) = its.find(|its| its.folder_id == one.folder_id) else {
                continue;
            };
            let at = set_aside_ref(&one.run_id);
            let worktree = Path::new(&repository.worktree);
            let named = format!("{at}^{{commit}}");
            let here = self
                .git()
                .outcome(worktree, ["rev-parse", "--verify", "--quiet", &named])
                .await;
            let had = here.is_ok() && here.stdout == one.commit;
            let came = match had {
                true => Ok(()),
                false => self.takes_one(hold, repository, &one.commit, &at).await,
            };
            match &came {
                Ok(()) => self.drops_there(hold, repository, &at, &one.commit).await,
                Err(why) => {
                    tracing::warn!(
                        why,
                        "What a task’s folder set aside on its worker stays there"
                    );
                }
            }
            if let Some(folders) = self.folders().filter(|_| !had) {
                let aside = Aside {
                    worker_id: hold.worker_id.clone(),
                    worktree: repository.worktree.clone(),
                    directory: repository.directory.clone(),
                    at,
                    came,
                };
                folders.set_aside(aside).await;
            }
        }
    }

    async fn takes_one(
        &self,
        hold: &Arc<Hold>,
        repository: &Repository,
        commit: &str,
        at: &str,
    ) -> Result<(), String> {
        let base = self
            .stood(hold, &repository.worktree)
            .map(|stood| stood.base.head);
        let known: Vec<String> = base.into_iter().collect();
        let sent = self.sends_back(hold, repository, &known, at).await;
        let sent = sent.map_err(|failed| failed.said)?;
        if sent.commit != commit {
            return Err("What it sent wasn’t what it set aside.".to_owned());
        }
        // On disk before it goes there: deleted there, this is the only copy.
        let durable = ["-c", "core.fsync=all"];
        let (git, worktree) = (self.git(), Path::new(&repository.worktree));
        let taken = match &sent.bundle {
            None => {
                let args = durable.into_iter().chain(["update-ref", at, commit]);
                git.git(worktree, args).await
            }
            Some(bundle) => {
                let bundle = bundle.path.to_string_lossy();
                let refs = format!("+{at}:{at}");
                let quietly = ["fetch", "--quiet", "--no-tags", "--no-write-fetch-head"];
                let args = durable.into_iter().chain(quietly).chain([&*bundle, &refs]);
                git.git(worktree, args).await
            }
        };
        taken.map(drop).map_err(|failed| {
            let stderr = failed.stderr.trim();
            let said = if stderr.is_empty() {
                "git failed"
            } else {
                stderr
            };
            failed.reason.clone().unwrap_or_else(|| said.to_owned())
        })
    }

    /// Deletes a ref a task's folder on its worker set aside, once the workspace has what it names: only where it still names that commit.
    /// Where it can't, the folder says it again as it next opens, and the workspace, which has it, deletes it then.
    async fn drops_there(&self, hold: &Arc<Hold>, repository: &Repository, at: &str, commit: &str) {
        let Ok(id) = crate::new_id("proc") else {
            return;
        };
        let commit = if is_object_id(commit) { commit } else { "" };
        let starts = Starts {
            id,
            directory: repository.directory.clone(),
            kind: Kind::Command(format!(
                "git update-ref -d '{}' {commit}",
                at.replace('\'', "")
            )),
            hears: Arc::new(|_| {}),
        };
        if let Ok((process, held)) = self.starts_in(hold, starts, None, true).await {
            drop(process.exit.known_then().await);
            held.close().await;
        }
    }

    /// Pushes a task's branch to its code host from its folder on its worker, opened there for it where it isn't (true); false where the
    /// workspace pushes its own copy, as for an older worker, whose folder is a run's.
    pub async fn pushes_branch(&self, at: At<'_>, push: BranchPush) -> Result<bool, PushFailed> {
        if !self.keeps_folders(at.worker_id) {
            return Ok(false);
        }
        let name = self.name_of(at.worker_id);
        let found = self.hold_at(at.worker_id, at.project_id, at.worktree);
        if found
            .as_ref()
            .is_some_and(|found| found.hold.process.is_away())
        {
            let said = format!(
                "{} isn’t connected, so the task’s branch can’t go up from there now.",
                name.starts()
            );
            return Err(PushFailed::new(NotPushed::Away, said));
        }
        let (Found { hold, repository }, _using) = match found {
            Some(found) => {
                let using = found
                    .hold
                    .is_shared
                    .then(|| self.uses(&found.hold, Uses::Push));
                (found, using)
            }
            None => {
                // Nothing of the task open there: its folder, which the worker keeps, opens for the push, as a command's would.
                let opening = match self.folders() {
                    Some(folders) => folders.opening_on(at.worktree).await,
                    None => None,
                };
                let Some(opening) = opening else {
                    return Ok(false);
                };
                let (using, _) = self
                    .shared(&opening, Uses::Push)
                    .await
                    .map_err(PushFailed::refused)?;
                let hold = using.hold.clone();
                let Some(repository) = hold.repository(at.worktree).cloned() else {
                    let said = format!(
                        "{} opened the task’s folder without this repository.",
                        name.starts()
                    );
                    return Err(PushFailed::new(NotPushed::Refused, said));
                };
                (Found { hold, repository }, Some(using))
            }
        };
        let Some(stood) = self
            .stood(&hold, at.worktree)
            .filter(|_| hold.process.facts.offers.pushes)
        else {
            return Ok(false);
        };
        // What the workspace made of the work since it came (its commits credited) goes there first; what it has already, doesn't.
        let (git, worktree) = (self.git(), Path::new(at.worktree));
        let mut has = vec![stood.base.head];
        if let Some(came) = stood.came {
            let named = format!("{came}^{{commit}}");
            if git
                .outcome(worktree, ["cat-file", "-e", &named])
                .await
                .is_ok()
            {
                has.push(came);
            }
        }
        let mut is_there = false;
        for one in &has {
            let within = ["merge-base", "--is-ancestor", &push.commit, one];
            is_there |= git.outcome(worktree, within).await.is_ok();
        }
        if !is_there {
            let one = Ref {
                name: format!("refs/althar/pushing/{}", push.branch),
                commit: push.commit.clone(),
            };
            let brought = self
                .brings_into(&hold.process, &repository, &[one], &has)
                .await;
            brought.map_err(PushFailed::refused)?;
        }
        let BranchPush {
            url,
            header,
            commit,
            branch,
            lease,
        } = push;
        let push = Push {
            folder_id: repository.folder_id.unwrap_or_default(),
            url,
            header,
            commit,
            branch,
            lease,
        };
        hold.process
            .push_branch(push)
            .await
            .map_err(PushFailed::refused)?;
        Ok(true)
    }
}

/// So a git failure is said as a push's is.
impl From<&althar_git::GitFailed> for PushFailed {
    fn from(failed: &althar_git::GitFailed) -> Self {
        Self::new(NotPushed::Refused, plainly(failed))
    }
}

#[cfg(test)]
mod tests {
    use super::read_of;

    #[test]
    fn a_send_is_read_whatever_is_said_around_it() {
        let commit = "a".repeat(40);
        let whole = format!(
            "Welcome\r\nalthar-sent {commit} bundle dirty\r\naGVs\r\nbG8=\r\nalthar-sent-end\r\nbye\n"
        );
        let read = read_of(&whole).unwrap().unwrap();
        assert_eq!(
            (read.commit.as_str(), read.is_dirty),
            (commit.as_str(), true)
        );
        assert_eq!(read.bundle.as_deref(), Some(&b"hello"[..]));
        let none = read_of(&format!("althar-sent {commit} none"))
            .unwrap()
            .unwrap();
        assert_eq!((none.is_dirty, none.bundle), (false, None));
        // Cut within its bundle, and nothing of a send at all.
        assert!(
            read_of(&format!("althar-sent {commit} bundle\naGVs\n"))
                .unwrap()
                .is_err()
        );
        assert!(read_of(&format!("said althar-sent {commit} none\n")).is_none());
    }
}
