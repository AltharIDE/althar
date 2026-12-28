//! What can't be undone from a task, stopped where it happens, at git itself (ADR-071): a push to the default branch, a
//! force push, deleting a branch that isn't the task's, on the remote or here, and moving one so it loses commits. The
//! rules read a command for these, but a script or a loop hides them, and inside its sandbox a lead's command isn't read
//! at all. So every lead's git takes its hooks from a folder of Althar's (`core.hooksPath`, by the environment), whose
//! `pre-push` and `reference-transaction` stop them, saying what and how to ask for it, and whose every hook then runs the
//! repository's own, as it would have run.
//!
//! Where the person allows a request that is one of these, Althar writes the session a pass naming the git commands they
//! allowed ([`crate::git_runs`]), for the next two minutes, each with the repository it runs in and, for a push, the URL
//! it pushes to. The guard lets through only a git whose own words, repository and URL are one of those, once.
//!
//! It holds against a mistake, not an agent set on getting past it: one that changes its environment or git's config gets
//! past it, as one outside its sandbox could anyway.
//!
//! What git says of a repository comes through [`Git`]: running it is for the crate that runs git.

mod scripts;

use std::io;
use std::path::{Path, PathBuf};

pub use scripts::{GUARD, HOOK};

use crate::git_runs::GitRun;
use crate::js;
use crate::system::{Machine, Platform};

/// The hooks git runs on the client side, and on a repository on this computer pushed to, all handed over to the
/// repository's own.
pub const HOOKS: [&str; 22] = [
    "applypatch-msg",
    "pre-applypatch",
    "post-applypatch",
    "pre-commit",
    "pre-merge-commit",
    "prepare-commit-msg",
    "commit-msg",
    "post-commit",
    "pre-rebase",
    "post-checkout",
    "post-merge",
    "pre-push",
    "pre-receive",
    "update",
    "proc-receive",
    "post-receive",
    "post-update",
    "reference-transaction",
    "pre-auto-gc",
    "post-rewrite",
    "sendemail-validate",
    "post-index-change",
];

/// What the guard asks git.
pub trait Git {
    /// What a git command prints in a repository, without the space around it, or none where it fails or takes longer than
    /// five seconds.
    fn says(&self, repository: &str, args: &[&str]) -> Option<String>;
}

/// The guard's folder: its hooks, and each session's pass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Guard {
    /// The folder git takes its hooks from.
    pub hooks: PathBuf,
    /// The folder the passes are in.
    pub passes: PathBuf,
}

/// Whether a lead's git runs the guard on a system. Not on Windows: there is no sandbox there, so the project's rules ask
/// before what the guard stops, and Git for Windows' `ps` can't show git's own words, so a pass would never let through
/// what the person allowed.
pub fn holds_on(platform: Platform) -> bool {
    platform != Platform::Windows
}

fn write_script(path: &Path, text: &str) -> io::Result<()> {
    std::fs::write(path, text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

impl Guard {
    /// Writes the guard in a folder, new and Althar's own, outside any agent's sandbox: a runtime makes one as it first
    /// needs it, and keeps it.
    pub fn make(folder: &Path) -> io::Result<Guard> {
        let guard = Guard {
            hooks: folder.join("hooks"),
            passes: folder.join("passes"),
        };
        std::fs::create_dir(&guard.hooks)?;
        std::fs::create_dir(&guard.passes)?;
        write_script(&folder.join("guard"), GUARD)?;
        for hook in HOOKS {
            write_script(&guard.hooks.join(hook), HOOK)?;
        }
        Ok(guard)
    }

    /// The pass of a session: a file whose age says whether it still holds.
    pub fn pass_of(&self, session: &str) -> PathBuf {
        // Each UTF-16 unit that isn't a word's character or a dash is a `_`, so one outside the BMP is two.
        let mut name = String::with_capacity(session.len());
        for c in session.chars() {
            if js::is_word(c) || c == '-' {
                name.push(c);
            } else {
                name.extend(std::iter::repeat_n('_', c.len_utf16()));
            }
        }
        self.passes.join(name)
    }

    /// Lets past the guard, for the next two minutes, the one run of git that is one of `runs`, in its repository and to
    /// its URL: the person allowed what it stops. A new pass takes the place of the one before, spent or not. A git whose
    /// repository Althar can't tell gets none, and where none has one, the pass before stays as it is.
    pub fn pass(
        &self,
        session: &str,
        runs: &[GitRun],
        git: &impl Git,
        machine: &Machine,
    ) -> io::Result<()> {
        self.let_past(session, &pass_lines(runs, git, machine))
    }

    /// Writes a session's pass of the lines [`pass_lines`] gave, for a caller that asked git before it had what it allows
    /// kept.
    pub fn let_past(&self, session: &str, lines: &str) -> io::Result<()> {
        if lines.is_empty() {
            return Ok(());
        }
        // Its file's own time is what the hook reads, so writing it again starts the two minutes again.
        std::fs::write(self.pass_of(session), lines)
    }
}

/// What a session's guard is told.
#[derive(Clone, Debug, Default)]
pub struct Guarding<'a> {
    /// The session's id.
    pub session: &'a str,
    /// The task's branch, which the agent may push to and delete.
    pub task_branch: Option<&'a str>,
    /// Its repositories' default branches.
    pub default_branches: &'a [String],
    /// The branches its work goes into where they aren't the default (ADR-093): stopped as the default is, and said so.
    pub towards: &'a [String],
    /// The task's worktrees. The guard reads only their repositories; with none it can find, every one.
    pub repositories: &'a [String],
    /// How many of git's settings the environment gives already.
    pub settings: usize,
}

/// The git folder a repository's worktrees share, as the hook finds it from any of them; none where git can't say.
fn common_folder_of(repository: &str, git: &impl Git, machine: &Machine) -> Option<String> {
    let said = git.says(repository, &["rev-parse", "--git-common-dir"])?;
    let paths = machine.system(None, None).paths;
    machine.disk.real_path(&paths.resolve(&[repository, &said]))
}

/// Where a repository's remotes fetch and push, as its config has them, which is what git hands `pre-push`.
fn remotes_of(repository: &str, git: &impl Git) -> Vec<String> {
    let asked = ["config", "--get-regexp", r"^remote\..*\.(url|pushurl)$"];
    let said = git.says(repository, &asked).unwrap_or_default();
    said.split('\n')
        .filter_map(|line| line.split_once(' '))
        .filter(|(_, url)| !url.is_empty())
        .map(|(_, url)| url.to_owned())
        .collect()
}

/// What a lead's environment adds so its git runs Althar's hooks: git's config by the environment, after the settings
/// already there, and what the guard reads.
pub fn guard_env(
    guarding: &Guarding<'_>,
    guard: &Guard,
    git: &impl Git,
    machine: &Machine,
) -> Vec<(String, String)> {
    let words = |names: &[String]| js::once(names.iter().map(String::as_str)).join(" ");
    let text = |path: &Path| path.to_string_lossy().into_owned();
    let at = guarding.settings;
    let mut env = vec![
        ("GIT_CONFIG_COUNT".to_owned(), (at + 1).to_string()),
        (format!("GIT_CONFIG_KEY_{at}"), "core.hooksPath".to_owned()),
        (format!("GIT_CONFIG_VALUE_{at}"), text(&guard.hooks)),
        (
            "ALTHAR_TASK_BRANCH".to_owned(),
            guarding.task_branch.unwrap_or("").to_owned(),
        ),
        (
            "ALTHAR_DEFAULT_BRANCHES".to_owned(),
            words(guarding.default_branches),
        ),
    ];
    if !guarding.towards.is_empty() {
        env.push(("ALTHAR_TOWARD_BRANCHES".to_owned(), words(guarding.towards)));
    }
    env.push((
        "ALTHAR_GUARD_PASS".to_owned(),
        text(&guard.pass_of(guarding.session)),
    ));
    let repositories = guarding.repositories.iter();
    let guarded = js::once(
        repositories
            .clone()
            .filter_map(|repository| common_folder_of(repository, git, machine)),
    );
    if !guarded.is_empty() {
        let remotes = js::once(repositories.flat_map(|repository| remotes_of(repository, git)));
        env.push(("ALTHAR_GUARD_REPOSITORIES".to_owned(), guarded.join("\n")));
        env.push(("ALTHAR_GUARD_REMOTES".to_owned(), remotes.join("\n")));
    }
    env
}

/// What a pass says: a line for each git, its repository, the URL it pushes to and its words, a tab between them.
pub fn pass_lines(runs: &[GitRun], git: &impl Git, machine: &Machine) -> String {
    runs.iter()
        .filter_map(|run| {
            Some(format!(
                "{}\t{}\n",
                where_runs(run, git, machine)?,
                run.words
            ))
        })
        .collect()
}

/// Where a git runs, as its hook sees it: the repository's top folder, and for a push the URL it pushes to; none where git
/// can't say.
fn where_runs(run: &GitRun, git: &impl Git, machine: &Machine) -> Option<String> {
    let folder = run.folder.as_deref()?;
    let said = git.says(folder, &["rev-parse", "--show-toplevel"])?;
    let top = machine
        .disk
        .real_path(&said)
        .filter(|top| !top.is_empty())?;
    let Some(push) = &run.push else {
        return Some(format!("{top}\t"));
    };
    let remote = push.remote.clone().unwrap_or_else(|| {
        // Where it names no remote, git pushes to the branch's, as its config says, or origin.
        let branch = git.says(folder, &["symbolic-ref", "--short", "HEAD"]);
        let branch = branch.unwrap_or_default();
        [
            format!("branch.{branch}.pushRemote"),
            "remote.pushDefault".to_owned(),
            format!("branch.{branch}.remote"),
        ]
        .iter()
        .find_map(|key| {
            git.says(folder, &["config", "--get", key])
                .filter(|said| !said.is_empty())
        })
        .unwrap_or_else(|| "origin".to_owned())
    });
    // A remote's URL as its config has it, which is what git hands the hook; a URL or a path named itself.
    let url = git.says(folder, &["remote", "get-url", "--push", &remote]);
    let url = url.filter(|url| !url.is_empty()).unwrap_or(remote);
    Some(format!("{top}\t{url}"))
}
