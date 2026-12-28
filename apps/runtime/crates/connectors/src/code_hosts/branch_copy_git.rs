//! The real merge in a copy (`branch_copy`): git's own, in a temporary clone removed after. The clone has no hooks and none of
//! the person's git configuration, so nothing in the repository runs on their machine and no signing key or credential helper
//! is asked for. What signs git in goes by its environment, never in what it is given, where any program could read it.

use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use althar_kit::clock::SharedClock;
use althar_kit::js::trim;
use althar_kit::machine::spawner::{Command, Spawner, Stopper, reaches_remote};
use futures_util::future::BoxFuture;
use tempfile::TempDir;

use super::branch_copy::{BranchAt, CopyMerge, CopyMerged, MergeInCopy};

const NAME: &str = "Althar";
const EMAIL: &str = "althar@users.noreply.github.com";

/// How long one git command has.
const TIMEOUT: Duration = Duration::from_secs(180);

/// As much as is read of what one says.
const MOST: usize = 16 * 1024 * 1024;

/// What every command is given first: nothing of the repository's runs, and nothing is signed.
const ALWAYS: [&str; 8] = [
    "-c",
    "core.hooksPath=/dev/null",
    "-c",
    "commit.gpgsign=false",
    "-c",
    "submodule.recurse=false",
    "-c",
    "core.fsmonitor=false",
];

/// What every command's environment says over the runtime's own.
const SAYS: [(&str, &str); 8] = [
    ("GIT_CONFIG_NOSYSTEM", "1"),
    ("GIT_CONFIG_GLOBAL", "/dev/null"),
    ("GIT_TERMINAL_PROMPT", "0"),
    ("GIT_AUTHOR_NAME", NAME),
    ("GIT_AUTHOR_EMAIL", EMAIL),
    ("GIT_COMMITTER_NAME", NAME),
    ("GIT_COMMITTER_EMAIL", EMAIL),
    ("LC_ALL", "C"),
];

/// Merges in copies by git, started in the runtime's lanes.
pub struct GitCopies {
    spawner: Arc<dyn Spawner>,
    clock: SharedClock,
    environment: Vec<(OsString, OsString)>,
}

impl GitCopies {
    /// By git started here, its deadlines on this clock, from this environment but for what it says to git (`GIT_…`).
    pub fn new(
        spawner: Arc<dyn Spawner>,
        clock: SharedClock,
        environment: impl IntoIterator<Item = (OsString, OsString)>,
    ) -> Self {
        let gits = |name: &OsStr| name.as_encoded_bytes().starts_with(b"GIT_");
        let environment = environment.into_iter();
        Self {
            spawner,
            clock,
            environment: environment.filter(|(name, _)| !gits(name)).collect(),
        }
    }
}

/// How a git command ended.
struct Ran {
    /// Its exit code; none where it couldn't start, was stopped, said too much or ran out of time.
    code: Option<i64>,
    stdout: String,
    stderr: String,
}

impl Ran {
    fn is_ok(&self) -> bool {
        self.code == Some(0)
    }

    /// The first thing it said was wrong, where it said any.
    fn wrong(&self) -> Option<String> {
        let line = |line: &&str| !trim(line).is_empty();
        trim(&self.stderr).split('\n').find(line).map(str::to_owned)
    }

    fn said(&self) -> String {
        self.wrong().unwrap_or_else(|| "git failed".to_owned())
    }

    fn refused(&self) -> CopyMerged {
        CopyMerged::Refused(self.said())
    }
}

/// Stops a git command still under way as whoever waits on it leaves.
struct StopsUnlessEnded {
    stopper: Stopper,
    ended: bool,
}

impl Drop for StopsUnlessEnded {
    fn drop(&mut self) {
        if !self.ended {
            self.stopper.stop();
        }
    }
}

/// The folder a copy is in, gone with it: on a thread that may wait on the disk.
struct Folder(Option<TempDir>);

impl Drop for Folder {
    fn drop(&mut self) {
        let Some(folder) = self.0.take() else { return };
        let gone = move || {
            let at = folder.path().to_owned();
            // A git stopped as its caller left may still be writing here for a moment.
            for _ in 0..20 {
                if std::fs::remove_dir_all(&at).is_ok() || !at.exists() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        };
        match tokio::runtime::Handle::try_current() {
            Ok(runtime) => drop(runtime.spawn_blocking(gone)),
            Err(_) => gone(),
        }
    }
}

impl GitCopies {
    /// A git command in the copy, signed in to where it goes.
    async fn git(&self, copy: &Path, args: &[&str], to: Option<&BranchAt>) -> Ran {
        let mut env = self.environment.clone();
        let says = |name: &str, value: &str| (OsString::from(name), OsString::from(value));
        env.retain(|(name, _)| name != "LC_ALL");
        env.extend(SAYS.iter().map(|(name, value)| says(name, value)));
        if let Some(header) = to.and_then(|to| to.target.header.as_ref()) {
            env.push(says("GIT_CONFIG_COUNT", "1"));
            env.push(says("GIT_CONFIG_KEY_0", "http.extraHeader"));
            env.push(says("GIT_CONFIG_VALUE_0", header.told()));
        }
        let mut command = Command::new("git").args(ALWAYS).args(args);
        command.cwd = Some(copy.to_owned());
        command.env = env;
        // Stopped with the helper that reaches the remote for it. Windows has no sessions to leave.
        command.detached = !cfg!(windows);
        command.max = MOST;
        command.network = reaches_remote(args);
        let started = self.spawner.start(command);
        let mut stops = StopsUnlessEnded {
            stopper: started.stopper(),
            ended: false,
        };
        tokio::select! {
            biased;
            ended = started.ended() => {
                stops.ended = true;
                Ran {
                    code: ended.code.filter(|_| ended.error.is_none() && !ended.over),
                    stdout: ended.stdout,
                    stderr: ended.stderr,
                }
            }
            () = self.clock.sleep(TIMEOUT) => Ran {
                code: None,
                stdout: String::new(),
                stderr: String::new(),
            },
        }
    }

    /// Fetches a branch into the copy, under a name of its own there: the commit it is on.
    async fn fetch(&self, copy: &Path, at: &BranchAt, name: &str) -> Result<String, CopyMerged> {
        let refs = format!("+refs/heads/{}:refs/althar/{name}", at.branch);
        let args = ["fetch", "--quiet", "--no-tags", &at.target.url, &refs];
        let fetched = self.git(copy, &args, Some(at)).await;
        if !fetched.is_ok() {
            let (branch, said) = (&at.branch, fetched.said());
            let message = format!("Althar could not read the branch {branch}: {said}");
            return Err(CopyMerged::Refused(message));
        }
        let commit = format!("refs/althar/{name}^{{commit}}");
        let commit = self
            .git(copy, &["rev-parse", "--verify", &commit], None)
            .await;
        Ok(trim(&commit.stdout).to_owned())
    }

    /// The commit a branch of a remote is on now, by its address; none where there is none or it can't be asked.
    async fn tip_of(&self, copy: &Path, at: &BranchAt) -> Option<String> {
        let branch = format!("refs/heads/{}", at.branch);
        let args = ["ls-remote", "--heads", &at.target.url, &branch];
        let listed = self.git(copy, &args, Some(at)).await;
        let said = trim(&listed.stdout);
        let hex = |one: &u8| matches!(one, b'0'..=b'9' | b'a'..=b'f');
        let long = said.bytes().take(64).take_while(hex).count();
        (listed.is_ok() && long >= 40).then(|| said.chars().take(long).collect())
    }

    async fn merging(&self, copy: &Path, merge: &CopyMerge) -> Result<CopyMerged, CopyMerged> {
        let started = self.git(copy, &["init", "--quiet"], None).await;
        if !started.is_ok() {
            return Err(started.refused());
        }
        let read = self.fetch(copy, &merge.into, "branch").await?;
        if read != merge.head {
            return Ok(CopyMerged::Moved(Some(read)));
        }
        let target = self.fetch(copy, &merge.from, "target").await?;
        let has = ["merge-base", "--is-ancestor", &target, &read];
        if self.git(copy, &has, None).await.is_ok() {
            return Ok(CopyMerged::Current);
        }
        let out = ["checkout", "--quiet", "--detach", &read];
        let out = self.git(copy, &out, None).await;
        if !out.is_ok() {
            return Err(out.refused());
        }
        // A merge commit, as a person's `git merge` makes: never a rebase, and never fast-forwarded past the branch's own
        // commits.
        let (from, into) = (&merge.from.branch, &merge.into.branch);
        let words = format!("Merge branch '{from}' into {into}");
        let args = [
            "merge",
            "--no-edit",
            "--no-ff",
            "--quiet",
            "-m",
            &words,
            &target,
        ];
        let merged = self.git(copy, &args, None).await;
        if !merged.is_ok() {
            let args = ["diff", "--name-only", "--diff-filter=U", "-z"];
            let conflicted = self.git(copy, &args, None).await;
            let files = conflicted.stdout.split('\0').map(str::to_owned);
            let files: Vec<String> = files.filter(|file| !file.is_empty()).collect();
            if files.is_empty() {
                let said = || trim(&merged.stdout).to_owned();
                return Err(CopyMerged::Refused(merged.wrong().unwrap_or_else(said)));
            }
            return Ok(CopyMerged::Conflict(files));
        }
        let head = self.git(copy, &["rev-parse", "HEAD"], None).await;
        let head = trim(&head.stdout).to_owned();
        if !merge.push {
            return Ok(CopyMerged::Updated(head));
        }
        // Plain: git refuses it unless it adds to the branch as the host has it, so another push meanwhile is never
        // overwritten.
        let refs = format!("{head}:refs/heads/{into}");
        let args = [
            "push",
            "--quiet",
            "--no-verify",
            &merge.into.target.url,
            &refs,
        ];
        let pushed = self.git(copy, &args, Some(&merge.into)).await;
        if pushed.is_ok() {
            return Ok(CopyMerged::Updated(head));
        }
        let now = self.tip_of(copy, &merge.into).await;
        match now.filter(|now| *now != read) {
            Some(now) => Ok(CopyMerged::Moved(Some(now))),
            None => Err(pushed.refused()),
        }
    }
}

impl MergeInCopy for GitCopies {
    fn merge(&self, merge: CopyMerge) -> BoxFuture<'_, CopyMerged> {
        Box::pin(async move {
            let made = || tempfile::Builder::new().prefix("althar-update-").tempdir();
            let made = tokio::task::spawn_blocking(made).await;
            let made = made.map_err(std::io::Error::other).flatten();
            let made = match made {
                Ok(made) => made,
                Err(error) => {
                    let message = format!("Althar could not make a folder to merge in: {error}");
                    return CopyMerged::Refused(message);
                }
            };
            let at = made.path().to_owned();
            let _gone_after = Folder(Some(made));
            self.merging(&at, &merge)
                .await
                .unwrap_or_else(|refused| refused)
        })
    }
}
