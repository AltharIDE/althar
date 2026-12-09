//! A project's repository fetched from its code host, as T3 Code and Orca make a remote task's worktree: with this
//! computer's own sign-in, never one its home lends it.
//!
//! The worker's git runs as the person set it up here, their global configuration and credential helpers included
//! (`gh auth setup-git` writes one), and never asks: with no terminal, a helper that would prompt fails, and git's own
//! words say why. A fetch only reads: nothing of the task's goes to the host from here (`install_git_guard`).

use std::{
    env, io,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use tokio::{process::Command, time::timeout};

/// How long a check of a repository may take: the home waits a little longer for its answer.
const CHECK_TIME: Duration = Duration::from_secs(30);
/// How long a fetch of a project's branches may take: a large project's first, into an empty copy, takes a while.
const FETCH_TIME: Duration = Duration::from_secs(30 * 60);
/// The most of git's words a refusal carries.
const MOST_SAID: usize = 400;

/// An address this worker fetches from: HTTPS, SSH or a folder of its own (`file:///`, as tests use), with no line
/// break, space or option in it. The home names only these (`validRemoteUrl` in the worker protocol).
pub(crate) fn valid_url(url: &str) -> bool {
    fn scp_like(url: &str) -> bool {
        let Some((user, rest)) = url.split_once('@') else {
            return false;
        };
        let Some((host, path)) = rest.split_once(':') else {
            return false;
        };
        !user.is_empty()
            && user
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
            && !host.is_empty()
            && host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
            && !path.is_empty()
            && !path.starts_with('/')
    }
    fn after_host(rest: &str) -> bool {
        rest.split_once('/')
            .is_some_and(|(host, _)| !host.is_empty() && !host.contains('@'))
    }
    !url.is_empty()
        && url.len() <= 2048
        && !url.starts_with('-')
        && !url.bytes().any(|b| b.is_ascii_whitespace() || b == 0)
        && (url.strip_prefix("https://").is_some_and(after_host)
            || url.strip_prefix("ssh://").is_some_and(|rest| {
                rest.split_once('/')
                    .is_some_and(|(host, _)| !host.is_empty())
            })
            || url.starts_with("file:///")
            || scp_like(url))
}

/// The folders git finds the person's credential helpers in (`gh` where its installer puts it), as the worker's runs do.
fn search_path() -> std::ffi::OsString {
    let mut folders: Vec<PathBuf> = Vec::new();
    if let Some(home) = env::var_os("HOME") {
        let home = Path::new(&home);
        folders.extend(
            [".local/bin", "bin", ".bun/bin", ".cargo/bin"].map(|folder| home.join(folder)),
        );
    }
    folders.extend(["/usr/local/bin", "/usr/bin", "/bin"].map(PathBuf::from));
    env::join_paths(folders.iter().filter(|folder| folder.is_absolute()))
        .unwrap_or_else(|_| "/usr/local/bin:/usr/bin:/bin".into())
}

/// Git as the person signed it in here: their own configuration and helpers, never a prompt, nothing run from a hook.
pub(crate) fn signed_in_git(directory: &Path) -> Command {
    let mut command = Command::new("/usr/bin/git");
    command.env_clear().env("PATH", search_path());
    for name in ["HOME", "LANG", "XDG_CONFIG_HOME", "SSH_AUTH_SOCK"] {
        if let Some(value) = env::var_os(name) {
            command.env(name, value);
        }
    }
    command
        .env("GIT_TERMINAL_PROMPT", "0")
        // Git Credential Manager, where the person uses it, asks no one either.
        .env("GCM_INTERACTIVE", "never")
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "protocol.file.allow=always",
            "-c",
            "credential.interactive=false",
        ])
        .current_dir(directory)
        .stdin(Stdio::null())
        .kill_on_drop(true);
    command
}

/// Git's last words on its error output, short enough to show, with nothing but what it said.
fn said(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let mut words = lines.join(" ");
    if words.len() > MOST_SAID {
        let mut from = words.len() - MOST_SAID;
        while !words.is_char_boundary(from) {
            from += 1;
        }
        words = format!("…{}", &words[from..]);
    }
    if words.is_empty() {
        "Git didn't say why.".to_owned()
    } else {
        words
    }
}

/// Runs `git` within `limit`: what it printed, or its own words for why it failed.
async fn run(mut git: Command, limit: Duration) -> Result<String, String> {
    let output = match timeout(limit, git.output()).await {
        Ok(Ok(output)) => output,
        Ok(Err(error)) => return Err(format!("Git couldn't start: {error}")),
        Err(_) => {
            return Err(format!(
                "The code host didn't answer within {} seconds.",
                limit.as_secs()
            ));
        }
    };
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(said(&output.stderr))
    }
}

/// Whether this worker can fetch `url` with its own sign-in, as its check of a project asks: the host lists its
/// branches, which needs read access and writes nothing. Where it can't, git's words.
pub(crate) async fn check(url: &str) -> Result<(), String> {
    if !valid_url(url) {
        return Err("That isn't an address a worker fetches from.".to_owned());
    }
    let home = env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from);
    let mut git = signed_in_git(&home);
    git.args(["ls-remote", "--heads", "--", url]);
    run(git, CHECK_TIME).await.map(drop)
}

/// Whether `copy` has `commit`.
async fn has(copy: &Path, commit: &str) -> bool {
    crate::agent_history::git_command(copy)
        .args(["cat-file", "-e", &format!("{commit}^{{commit}}")])
        .stderr(Stdio::null())
        .status()
        .await
        .is_ok_and(|status| status.success())
}

/// Fetches the project's branches from its code host into `copy`, a bare repository, as `origin`'s, and makes sure it
/// has each of `have`, fetching by its id any of them a branch no longer brings. Where it can't, why, with git's words,
/// for the task's card.
pub(crate) async fn fetch(copy: &Path, url: &str, have: &[String]) -> io::Result<()> {
    let refuse = |words: String| io::Error::new(io::ErrorKind::PermissionDenied, words);
    if !valid_url(url)
        || have
            .iter()
            .any(|commit| !crate::agent_history::object_id(commit))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "The home named a repository the worker can't fetch from",
        ));
    }
    let branches = || {
        let mut git = signed_in_git(copy);
        git.args([
            "fetch",
            "--quiet",
            "--prune",
            "--no-tags",
            "--no-write-fetch-head",
            "--no-recurse-submodules",
            "--",
            url,
            "+refs/heads/*:refs/remotes/origin/*",
        ]);
        git
    };
    // Another start of the same project may be fetching into the copy at the same moment, and hold a ref's lock: once more.
    if let Err(first) = run(branches(), FETCH_TIME).await {
        tokio::time::sleep(Duration::from_secs(2)).await;
        run(branches(), FETCH_TIME)
            .await
            .map_err(|_| refuse(format!("This worker couldn't fetch {url}: {first}")))?;
    }
    for commit in have {
        if has(copy, commit).await {
            continue;
        }
        // On no branch now (pushed over since the home fetched, say): the host may still have it by its id.
        let mut git = signed_in_git(copy);
        git.args([
            "fetch",
            "--quiet",
            "--no-tags",
            "--no-write-fetch-head",
            "--no-recurse-submodules",
            "--",
            url,
            commit,
        ]);
        let fetched = run(git, FETCH_TIME).await;
        if !has(copy, commit).await {
            let why = fetched
                .err()
                .map_or_else(String::new, |words| format!(" ({words})"));
            return Err(refuse(format!(
                "The code host no longer has commit {commit}, which this task's copy on its home builds on{why}. Fetch on the home, and start the task again."
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn git(directory: &Path, args: &[&str]) -> String {
        let output = Command::new("/usr/bin/git")
            .args([
                "-c",
                "user.name=T",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgSign=false",
            ])
            .args(args)
            .current_dir(directory)
            .output()
            .await
            .unwrap();
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    /// A repository on a "code host": a folder, with a branch and a commit on it.
    async fn host() -> (tempfile::TempDir, String, String) {
        let temp = tempfile::tempdir().unwrap();
        let work = temp.path().join("work");
        std::fs::create_dir(&work).unwrap();
        git(&work, &["init", "--quiet", "-b", "main"]).await;
        std::fs::write(work.join("a.txt"), "one").unwrap();
        git(&work, &["add", "a.txt"]).await;
        git(&work, &["commit", "--quiet", "-m", "one"]).await;
        let head = git(&work, &["rev-parse", "HEAD"]).await;
        let url = format!("file://{}", work.canonicalize().unwrap().display());
        (temp, url, head)
    }

    #[test]
    fn names_only_addresses_a_worker_fetches_from() {
        for good in [
            "https://github.com/AltharIDE/althar.git",
            "ssh://git@github.com/AltharIDE/althar.git",
            "git@github.com:AltharIDE/althar.git",
            "file:///srv/repo",
        ] {
            assert!(valid_url(good), "{good}");
        }
        for bad in [
            "",
            "--upload-pack=touch /tmp/x",
            "https://github.com/a b",
            "https://x@/",
            "http://github.com/a",
            "ext::sh -c touch",
            "/srv/repo",
            "git@github.com:/etc",
            "https://github.com/a\nb",
        ] {
            assert!(!valid_url(bad), "{bad}");
        }
    }

    #[tokio::test]
    async fn checks_a_repository_it_can_read_and_says_why_where_it_cannot() {
        let (_temp, url, _) = host().await;
        assert_eq!(check(&url).await, Ok(()));
        let missing = format!("{url}-gone");
        let refused = check(&missing).await.unwrap_err();
        assert!(
            !refused.is_empty() && refused != "Git didn't say why.",
            "{refused}"
        );
        assert!(check("ext::sh").await.is_err());
    }

    #[tokio::test]
    async fn fetches_the_branches_and_each_commit_a_send_builds_on() {
        let (temp, url, head) = host().await;
        let copy = temp.path().join("copy.git");
        std::fs::create_dir(&copy).unwrap();
        git(&copy, &["init", "--quiet", "--bare"]).await;
        fetch(&copy, &url, std::slice::from_ref(&head))
            .await
            .unwrap();
        assert_eq!(
            git(&copy, &["rev-parse", "refs/remotes/origin/main"]).await,
            head
        );
        // A commit no branch has any more, still on the host: fetched by its id.
        let work = temp.path().join("work");
        std::fs::write(work.join("a.txt"), "two").unwrap();
        git(&work, &["commit", "--quiet", "-am", "two"]).await;
        let dropped = git(&work, &["rev-parse", "HEAD"]).await;
        git(&work, &["reset", "--quiet", "--hard", &head]).await;
        git(&work, &["config", "uploadpack.allowAnySHA1InWant", "true"]).await;
        fetch(&copy, &url, std::slice::from_ref(&dropped))
            .await
            .unwrap();
        assert!(has(&copy, &dropped).await);
        // One the host hasn't: refused, saying which.
        let unknown = "1".repeat(40);
        let refused = fetch(&copy, &url, std::slice::from_ref(&unknown))
            .await
            .unwrap_err();
        assert!(refused.to_string().contains(&unknown), "{refused}");
        // A host it can't reach: git's words, and the address.
        let refused = fetch(&copy, &format!("{url}-gone"), &[]).await.unwrap_err();
        assert!(
            refused
                .to_string()
                .starts_with("This worker couldn't fetch"),
            "{refused}"
        );
    }
}
