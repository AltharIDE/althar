//! A project's repository fetched from its code host, as T3 Code and Orca make a remote task's worktree there: with the
//! sign-in its home lends for that one command, so a worker needs none of its own, or else this computer's own.
//!
//! What the home lends is one HTTP header git sends (`http.extraHeader`), its code host connection's or its own git's,
//! given to git in its environment for the one command and never written down here. Without it, the worker's git runs
//! as the person set it up here, their global configuration and credential helpers included (`gh auth setup-git` writes
//! one). Either way it never asks: with no terminal, a helper that would prompt fails, and git's own words say why.
//!
//! The task's branch goes up from here too, from the folder the worker keeps for the task, as its home says once the
//! person ships it (`push`): its lead can't push it itself (`install_git_guard`).

use std::{
    env, io,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use tokio::{
    process::Command,
    time::{Instant, timeout_at},
};

/// How long a check of a repository may take: the home waits a little longer for its answer.
const CHECK_TIME: Duration = Duration::from_secs(30);
/// How long a repository's whole fetch may take, its branches, a second try and the commits no branch brings by their
/// ids together: a large project's first, into an empty copy, takes a while. The home waits a minute more for a start
/// (`REMOTE_FETCH_MS` in the worker protocol), so it never gives up on one still within this.
const FETCH_TIME: Duration = Duration::from_secs(60 * 60);
/// How long a push of a task's branch may take: the home waits a little longer for its answer (`BRANCH_PUSH_MS` in the
/// worker protocol).
const PUSH_TIME: Duration = Duration::from_secs(10 * 60);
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

/// A header the home lends, as git sends it: one line, `Name: value`, no longer than any host's token needs.
pub(crate) fn valid_header(header: &str) -> bool {
    header.is_empty()
        || (header.len() <= 8192
            && header.split_once(':').is_some_and(|(name, _)| {
                !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
            && !header.bytes().any(|b| matches!(b, b'\r' | b'\n' | 0)))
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

/// Where a repository's branches go in its project's copy of the history, which every repository of the project shares:
/// a namespace of their own, by the address it fetches from, so two repositories' never mix. FNV-1a's 64 bits of the
/// address, written out: the same in every release.
pub(crate) fn host_refs(url: &str) -> String {
    let key = url.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    });
    format!("refs/althar/hosts/{key:016x}/")
}

/// Where a header the home lends may go: the scheme and host of the HTTP(S) address it was lent for, as git scopes its
/// `http.<url>.*` settings. None for any other address, which it is never sent to.
fn lent_origin(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if scheme != "https" && scheme != "http" {
        return None;
    }
    let host = rest
        .split('/')
        .next()
        .filter(|host| !host.is_empty() && !host.contains('@'))?;
    Some(format!("{scheme}://{host}/"))
}

/// Git for `url`, signed in with what the home lends (`header`) or as the person signed it in here, never a prompt and
/// nothing run from a hook. Lent, the header goes in git's environment, never on its command line or on disk, scoped to
/// the address's own host, with no redirect followed and none of this computer's git configuration read, so no rewrite
/// (`url.insteadOf`) or helper here sends it anywhere else. Not lent, git runs with the person's own configuration and
/// helpers here, rewrites included.
pub(crate) fn signed_in_git(directory: &Path, url: &str, header: &str) -> Command {
    let mut command = Command::new("/usr/bin/git");
    command.env_clear().env("PATH", search_path());
    for name in ["HOME", "LANG", "XDG_CONFIG_HOME", "SSH_AUTH_SOCK"] {
        if let Some(value) = env::var_os(name) {
            command.env(name, value);
        }
    }
    if let Some(origin) = lent_origin(url).filter(|_| !header.is_empty()) {
        command
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_COUNT", "2")
            .env("GIT_CONFIG_KEY_0", format!("http.{origin}.extraHeader"))
            .env("GIT_CONFIG_VALUE_0", header)
            .env("GIT_CONFIG_KEY_1", "http.followRedirects")
            .env("GIT_CONFIG_VALUE_1", "false");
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
async fn run(git: Command, limit: Duration) -> Result<String, String> {
    run_until(git, Instant::now() + limit, limit).await
}

/// Runs `git` until `deadline`, the end of `budget`: what it printed, or its own words for why it failed.
async fn run_until(
    mut git: Command,
    deadline: Instant,
    budget: Duration,
) -> Result<String, String> {
    let late = || {
        format!(
            "The code host didn't answer within {} seconds.",
            budget.as_secs()
        )
    };
    if Instant::now() >= deadline {
        return Err(late());
    }
    let output = match timeout_at(deadline, git.output()).await {
        Ok(Ok(output)) => output,
        Ok(Err(error)) => return Err(format!("Git couldn't start: {error}")),
        Err(_) => return Err(late()),
    };
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(said(&output.stderr))
    }
}

/// Whether this worker can fetch `url`, with the sign-in its home lends (`header`) or else its own, as its check of a
/// project asks: the host lists its branches, which needs read access and writes nothing. Where it can't, git's words.
pub(crate) async fn check(url: &str, header: &str) -> Result<(), String> {
    if !valid_url(url) {
        return Err("That isn't an address a worker fetches from.".to_owned());
    }
    if !valid_header(header) {
        return Err("That isn't a sign-in git sends.".to_owned());
    }
    check_at(url, header).await
}

/// `check`, of an address taken as it is.
async fn check_at(url: &str, header: &str) -> Result<(), String> {
    // From no repository's folder, whose own configuration might rewrite the address.
    let mut git = signed_in_git(Path::new("/"), url, header);
    git.args(["ls-remote", "--heads", "--", url]);
    run(git, CHECK_TIME).await.map(drop)
}

/// A branch the home pushes to: a name git takes as one, and no option.
pub(crate) fn valid_branch(branch: &str) -> bool {
    !branch.is_empty()
        && branch.len() <= 255
        && !branch.starts_with(['-', '/', '.'])
        && !branch.ends_with(['/', '.'])
        && !branch.ends_with(".lock")
        && !branch.contains("..")
        && !branch.contains("//")
        && !branch.contains("@{")
        && !branch.contains("/.")
        && !branch
            .bytes()
            .any(|b| b.is_ascii_control() || b" ~^:?*[\\".contains(&b))
}

/// Pushes `commit` of a task's folder (`folder`, one repository's checkout) to `branch` of `url`, signed in as a fetch
/// is, never forced, unless `lease` names the commit the branch must still be on there (empty for none at all): then it
/// replaces only that, so what someone else pushed meanwhile is never lost. Pushed from `scratch`, a repository of its
/// own made beside the folder, which reads the folder's objects and nothing of its configuration: its lead may have
/// written that, and nothing it wrote sends the header anywhere. Where it can't, git's words.
pub(crate) async fn push(
    scratch: &Path,
    folder: &Path,
    url: &str,
    header: &str,
    commit: &str,
    branch: &str,
    lease: Option<&str>,
) -> Result<(), String> {
    if !valid_url(url)
        || !valid_header(header)
        || !crate::agent_history::object_id(commit)
        || !valid_branch(branch)
        || lease.is_some_and(|lease| !lease.is_empty() && !crate::agent_history::object_id(lease))
    {
        return Err("The home asked for a push this worker can't make.".to_owned());
    }
    let made = async {
        let objects = folder.join(".git/objects").canonicalize()?;
        let objects = objects
            .to_str()
            .filter(|path| !path.contains(['\n', '\r']))
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Its folder's path can't be read",
                )
            })?
            .to_owned();
        std::os::unix::fs::DirBuilderExt::mode(&mut std::fs::DirBuilder::new(), 0o700)
            .create(scratch)?;
        let format = if commit.len() == 64 {
            "--object-format=sha256"
        } else {
            "--object-format=sha1"
        };
        crate::agent_history::run_git(
            scratch,
            &["init", "--quiet", "--bare", "--template=", format],
        )
        .await?;
        std::fs::write(scratch.join("objects/info/alternates"), objects + "\n")?;
        io::Result::Ok(())
    };
    let pushed = match made.await {
        Err(error) => Err(format!("This worker couldn't ready its push: {error}")),
        Ok(()) if !has(scratch, commit).await => {
            Err("The task's folder on this worker doesn't have the commit to push.".to_owned())
        }
        Ok(()) => {
            let mut git = signed_in_git(scratch, url, header);
            git.args(["push", "--quiet", "--no-verify"]);
            if let Some(lease) = lease {
                git.arg(format!("--force-with-lease=refs/heads/{branch}:{lease}"));
            }
            git.args(["--", url, &format!("{commit}:refs/heads/{branch}")]);
            run(git, PUSH_TIME).await.map(drop)
        }
    };
    if let Err(error) = std::fs::remove_dir_all(scratch)
        && error.kind() != io::ErrorKind::NotFound
    {
        eprintln!("Couldn't remove {}: {error}", scratch.display());
    }
    pushed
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

/// Fetches the project's branches from its code host into `copy`, a bare repository, under the address's own namespace
/// there (`host_refs`), with the sign-in its
/// home lends (`header`) or else its own, and makes sure it has each of `have`, fetching by its id any of them a branch
/// no longer brings. Where it can't, why, with git's words, for the task's card.
pub(crate) async fn fetch(copy: &Path, url: &str, have: &[String], header: &str) -> io::Result<()> {
    if !valid_url(url)
        || !valid_header(header)
        || have
            .iter()
            .any(|commit| !crate::agent_history::object_id(commit))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "The home named a repository the worker can't fetch from",
        ));
    }
    fetch_at(copy, url, have, header, FETCH_TIME).await
}

/// `fetch`, from an address taken as it is, all of it within `budget`.
async fn fetch_at(
    copy: &Path,
    url: &str,
    have: &[String],
    header: &str,
    budget: Duration,
) -> io::Result<()> {
    let deadline = Instant::now() + budget;
    let refuse = |words: String| io::Error::new(io::ErrorKind::PermissionDenied, words);
    let branches = || {
        let mut git = signed_in_git(copy, url, header);
        git.args([
            "fetch",
            "--quiet",
            "--prune",
            "--no-tags",
            "--no-write-fetch-head",
            "--no-recurse-submodules",
            "--",
            url,
            &format!("+refs/heads/*:{}*", host_refs(url)),
        ]);
        git
    };
    // Another start of the same project may be fetching into the copy at the same moment, and hold a ref's lock: once more.
    if let Err(first) = run_until(branches(), deadline, budget).await {
        tokio::time::sleep_until(deadline.min(Instant::now() + Duration::from_secs(2))).await;
        run_until(branches(), deadline, budget)
            .await
            .map_err(|_| refuse(format!("This worker couldn't fetch {url}: {first}")))?;
    }
    let mut missing = Vec::new();
    for commit in have {
        if !has(copy, commit).await {
            missing.push(commit.as_str());
        }
    }
    if missing.is_empty() {
        return Ok(());
    }
    // On no branch now (pushed over since the home fetched, say): the host may still have them by their ids, all
    // fetched at once in what is left of the repository's time.
    let mut git = signed_in_git(copy, url, header);
    git.args([
        "fetch",
        "--quiet",
        "--no-tags",
        "--no-write-fetch-head",
        "--no-recurse-submodules",
        "--",
        url,
    ])
    .args(&missing);
    let fetched = run_until(git, deadline, budget).await;
    for commit in missing {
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
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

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
        assert_eq!(check(&url, "").await, Ok(()));
        let missing = format!("{url}-gone");
        let refused = check(&missing, "").await.unwrap_err();
        assert!(
            !refused.is_empty() && refused != "Git didn't say why.",
            "{refused}"
        );
        assert!(check("ext::sh", "").await.is_err());
    }

    #[tokio::test]
    async fn fetches_the_branches_and_each_commit_a_send_builds_on() {
        let (temp, url, head) = host().await;
        let copy = temp.path().join("copy.git");
        std::fs::create_dir(&copy).unwrap();
        git(&copy, &["init", "--quiet", "--bare"]).await;
        fetch(
            &copy,
            &url,
            std::slice::from_ref(&head),
            "Authorization: Basic eDp5",
        )
        .await
        .unwrap();
        assert_eq!(
            git(&copy, &["rev-parse", &format!("{}main", host_refs(&url))]).await,
            head
        );
        // A commit no branch has any more, still on the host: fetched by its id.
        let work = temp.path().join("work");
        std::fs::write(work.join("a.txt"), "two").unwrap();
        git(&work, &["commit", "--quiet", "-am", "two"]).await;
        let dropped = git(&work, &["rev-parse", "HEAD"]).await;
        git(&work, &["reset", "--quiet", "--hard", &head]).await;
        git(&work, &["config", "uploadpack.allowAnySHA1InWant", "true"]).await;
        fetch(&copy, &url, std::slice::from_ref(&dropped), "")
            .await
            .unwrap();
        assert!(has(&copy, &dropped).await);
        // One the host hasn't: refused, saying which.
        let unknown = "1".repeat(40);
        let refused = fetch(&copy, &url, std::slice::from_ref(&unknown), "")
            .await
            .unwrap_err();
        assert!(refused.to_string().contains(&unknown), "{refused}");
        // A host it can't reach: git's words, and the address.
        let refused = fetch(&copy, &format!("{url}-gone"), &[], "")
            .await
            .unwrap_err();
        assert!(
            refused
                .to_string()
                .starts_with("This worker couldn't fetch"),
            "{refused}"
        );
    }

    #[test]
    fn lends_git_the_homes_sign_in_in_its_environment_alone_and_only_a_header() {
        let lent = "Authorization: Basic eDp5";
        let git = signed_in_git(Path::new("/"), "https://github.com/o/r.git", lent);
        let envs: Vec<(String, String)> = git
            .as_std()
            .get_envs()
            .filter_map(|(key, value)| {
                Some((key.to_str()?.to_owned(), value?.to_str()?.to_owned()))
            })
            .collect();
        for pair in [
            // Only to the repository's own host, never on a redirect, with nothing of this computer's configuration.
            ("GIT_CONFIG_KEY_0", "http.https://github.com/.extraHeader"),
            ("GIT_CONFIG_VALUE_0", lent),
            ("GIT_CONFIG_KEY_1", "http.followRedirects"),
            ("GIT_CONFIG_VALUE_1", "false"),
            ("GIT_CONFIG_GLOBAL", "/dev/null"),
            ("GIT_CONFIG_NOSYSTEM", "1"),
        ] {
            assert!(
                envs.contains(&(pair.0.to_owned(), pair.1.to_owned())),
                "{pair:?}"
            );
        }
        // Never on its command line, which anyone on the computer can read.
        assert!(
            !git.as_std()
                .get_args()
                .any(|arg| arg.to_string_lossy().contains("eDp5"))
        );
        // None lent: the worker's own sign-in, nothing set.
        let own = signed_in_git(Path::new("/"), "https://github.com/o/r.git", "");
        assert!(
            !own.as_std()
                .get_envs()
                .any(|(key, _)| key == "GIT_CONFIG_COUNT")
        );
        assert!(valid_header(""));
        assert!(valid_header(lent));
        for bad in [
            "Authorization: Basic eDp5\r\nX-Other: 1",
            "no colon",
            ": empty name",
            "Bad Name: x",
        ] {
            assert!(!valid_header(bad), "{bad}");
        }
        assert!(!valid_header(&format!(
            "Authorization: {}",
            "a".repeat(9000)
        )));
    }

    /// A code host that serves a bare repository over plain HTTP, git's "dumb" protocol, only to a request carrying
    /// `Authorization: Basic eDp5`, and counts the requests that came without it.
    async fn host_needing_sign_in(repository: PathBuf) -> (String, Arc<AtomicUsize>) {
        slow_host(repository, Duration::ZERO, usize::MAX).await
    }

    /// `host_needing_sign_in`, taking `delay` over each answer, and answering only the first `fetches` fetches: each
    /// later one's first request (its list of refs) never gets an answer.
    async fn slow_host(
        repository: PathBuf,
        delay: Duration,
        fetches: usize,
    ) -> (String, Arc<AtomicUsize>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let refused = Arc::new(AtomicUsize::new(0));
        let counted = refused.clone();
        let listed = Arc::new(AtomicUsize::new(0));
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let repository = repository.clone();
                let counted = counted.clone();
                let listed = listed.clone();
                tokio::spawn(async move {
                    let mut asked = Vec::new();
                    let mut buffer = [0u8; 4096];
                    while !asked.windows(4).any(|w| w == b"\r\n\r\n") {
                        match socket.read(&mut buffer).await {
                            Ok(0) | Err(_) => return,
                            Ok(read) => asked.extend_from_slice(&buffer[..read]),
                        }
                    }
                    let asked = String::from_utf8_lossy(&asked).into_owned();
                    let path = asked
                        .split_whitespace()
                        .nth(1)
                        .unwrap_or("/")
                        .split('?')
                        .next()
                        .unwrap_or("/")
                        .to_owned();
                    let signed = asked
                        .lines()
                        .any(|line| line.eq_ignore_ascii_case("authorization: basic eDp5"));
                    let file = repository.join(path.trim_start_matches("/repo.git/"));
                    if signed
                        && path.ends_with("/info/refs")
                        && listed.fetch_add(1, Ordering::SeqCst) >= fetches
                    {
                        std::future::pending::<()>().await;
                    }
                    tokio::time::sleep(delay).await;
                    let answer = if !signed {
                        counted.fetch_add(1, Ordering::SeqCst);
                        b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"host\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
                    } else if let Ok(bytes) = std::fs::read(&file).map_err(drop).and_then(|bytes| {
                        if path.contains("..") {
                            Err(())
                        } else {
                            Ok(bytes)
                        }
                    }) {
                        let mut answer = format!("HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", bytes.len()).into_bytes();
                        answer.extend_from_slice(&bytes);
                        answer
                    } else {
                        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            .to_vec()
                    };
                    let _ = socket.write_all(&answer).await;
                    let _ = socket.shutdown().await;
                });
            }
        });
        (format!("http://127.0.0.1:{port}/repo.git"), refused)
    }

    #[tokio::test]
    async fn fetches_from_a_host_that_wants_a_sign_in_with_the_one_its_home_lends() {
        let fixture = tempfile::tempdir().unwrap();
        let work = fixture.path().join("work");
        std::fs::create_dir(&work).unwrap();
        git(&work, &["init", "--quiet", "-b", "main"]).await;
        git(
            &work,
            &["commit", "--quiet", "--allow-empty", "-m", "Published"],
        )
        .await;
        let head = git(&work, &["rev-parse", "HEAD"]).await;
        let bare = fixture.path().join("repo.git");
        git(
            fixture.path(),
            &["clone", "--quiet", "--bare", "work", "repo.git"],
        )
        .await;
        git(&bare, &["update-server-info"]).await;
        let (url, refused) = host_needing_sign_in(bare).await;
        let lent = "Authorization: Basic eDp5";

        // Without it, the host turns the worker away, and git says so rather than asking.
        assert!(check_at(&url, "").await.is_err());
        let before = refused.load(Ordering::SeqCst);
        assert!(before > 0);
        // With it, the check and the fetch get in, each request signed.
        assert_eq!(check_at(&url, lent).await, Ok(()));
        let copy = fixture.path().join("copy.git");
        git(fixture.path(), &["init", "--quiet", "--bare", "copy.git"]).await;
        fetch_at(&copy, &url, std::slice::from_ref(&head), lent, FETCH_TIME)
            .await
            .unwrap();
        assert_eq!(
            git(&copy, &["rev-parse", &format!("{}main", host_refs(&url))]).await,
            head
        );
        assert_eq!(refused.load(Ordering::SeqCst), before);
        // Nothing of it written down in the copy.
        let config = std::fs::read_to_string(copy.join("config")).unwrap();
        assert!(!config.contains("eDp5"), "{config}");
    }

    #[tokio::test]
    async fn gives_a_repository_s_whole_fetch_one_deadline_commits_fetched_by_id_included() {
        let fixture = tempfile::tempdir().unwrap();
        let work = fixture.path().join("work");
        std::fs::create_dir(&work).unwrap();
        git(&work, &["init", "--quiet", "-b", "main"]).await;
        for message in ["One", "Two", "Three"] {
            git(
                &work,
                &["commit", "--quiet", "--allow-empty", "-m", message],
            )
            .await;
        }
        let bare = fixture.path().join("repo.git");
        git(
            fixture.path(),
            &["clone", "--quiet", "--bare", "work", "repo.git"],
        )
        .await;
        git(&bare, &["update-server-info"]).await;
        // Slow over the branches, then never answering the fetch of a commit no branch brings (the home's base, from a
        // branch pushed over since it fetched).
        let (url, _) = slow_host(bare, Duration::from_millis(150), 1).await;
        let copy = fixture.path().join("copy.git");
        git(fixture.path(), &["init", "--quiet", "--bare", "copy.git"]).await;
        let gone = "1".repeat(40);
        let budget = Duration::from_secs(4);
        let started = Instant::now();
        let fetched = fetch_at(
            &copy,
            &url,
            &[gone.clone(), "2".repeat(40)],
            "Authorization: Basic eDp5",
            budget,
        )
        .await;
        let took = started.elapsed();
        // The branches came, slowly...
        assert!(
            !git(&copy, &["for-each-ref", &host_refs(&url)])
                .await
                .is_empty(),
            "no branches fetched"
        );
        // ...and the commit by its id gets only what was left of the time, never a whole budget of its own.
        let refused = fetched.unwrap_err().to_string();
        assert!(refused.contains(&gone), "{refused}");
        assert!(
            refused.contains("didn't answer within 4 seconds"),
            "{refused}"
        );
        assert!(took >= budget, "{took:?}");
        assert!(took < budget + Duration::from_secs(1), "{took:?}");
    }

    #[test]
    fn pushes_only_to_a_branch_git_takes_as_one() {
        for good in ["althar/fix-the-thing", "main", "feature/a.b_c-d"] {
            assert!(valid_branch(good), "{good}");
        }
        for bad in [
            "", "-f", "/a", "a/", "a..b", "a.lock", "a b", "a:b", "a~1", "a^", "a@{1}", ".a",
            "a/.b", "a//b",
        ] {
            assert!(!valid_branch(bad), "{bad}");
        }
    }

    #[tokio::test]
    async fn pushes_a_task_s_branch_from_its_folder_never_forced_unless_leased() {
        let (temp, url, base) = host().await;
        let host = temp.path().join("work");
        // The host takes pushes to its checked-out branch's neighbours only: a bare copy of it is the code host here.
        let bare = temp.path().join("host.git");
        git(
            temp.path(),
            &[
                "clone",
                "--quiet",
                "--bare",
                host.to_str().unwrap(),
                bare.to_str().unwrap(),
            ],
        )
        .await;
        let url_bare = format!("file://{}", bare.canonicalize().unwrap().display());
        drop(url);
        // The task's folder: the host's commit, and two of the task's own on it.
        let folder = temp.path().join("folder");
        git(
            temp.path(),
            &["clone", "--quiet", &url_bare, folder.to_str().unwrap()],
        )
        .await;
        std::fs::write(folder.join("b.txt"), "two").unwrap();
        git(&folder, &["add", "b.txt"]).await;
        git(&folder, &["commit", "--quiet", "-m", "two"]).await;
        let first = git(&folder, &["rev-parse", "HEAD"]).await;
        // What its lead may write in the folder's own configuration is never read: here, an address that goes nowhere.
        git(
            &folder,
            &["config", "url.file:///nowhere.insteadOf", &url_bare],
        )
        .await;
        let scratch = temp.path().join(".scratch");
        let pushed = |commit: String, lease: Option<String>| {
            let (scratch, folder, url) = (scratch.clone(), folder.clone(), url_bare.clone());
            async move {
                push(
                    &scratch,
                    &folder,
                    &url,
                    "",
                    &commit,
                    "althar/task",
                    lease.as_deref(),
                )
                .await
            }
        };
        pushed(first.clone(), Some(String::new())).await.unwrap();
        assert_eq!(
            git(&bare, &["rev-parse", "refs/heads/althar/task"]).await,
            first
        );
        assert!(!scratch.exists(), "its scratch goes once it pushed");
        // Rewritten (its commits credited, say), it goes only as a lease on what the host has.
        git(
            &folder,
            &["commit", "--quiet", "--amend", "-m", "two, credited"],
        )
        .await;
        let credited = git(&folder, &["rev-parse", "HEAD"]).await;
        // A branch that must not be there yet, there: refused.
        assert!(pushed(credited.clone(), Some(String::new())).await.is_err());
        let refused = pushed(credited.clone(), None).await.unwrap_err();
        assert!(!refused.is_empty());
        assert!(
            pushed(credited.clone(), Some(base.clone())).await.is_err(),
            "a lease on what isn't there"
        );
        pushed(credited.clone(), Some(first)).await.unwrap();
        assert_eq!(
            git(&bare, &["rev-parse", "refs/heads/althar/task"]).await,
            credited
        );
        // A commit the folder hasn't: said so.
        let missing = "1".repeat(40);
        assert!(
            pushed(missing, None)
                .await
                .unwrap_err()
                .contains("doesn't have")
        );
        // Nothing it can't take as git's own.
        assert!(
            push(&scratch, &folder, &url_bare, "", &credited, "--force", None)
                .await
                .is_err()
        );
    }
}
