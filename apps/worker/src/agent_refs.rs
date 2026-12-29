//! Refs the home brings into a run's checkout: a branch, a tag or a pull request it fetched for the task, as a lead asks
//! for one or as a conflict asks it to merge one. They come as the run's start came, a Git bundle thin against what the
//! checkout holds, and are set there under the names the home has them by (`refs/remotes/origin/main`), at the commits
//! it named.
//!
//! The bundle is read through a Git folder of the worker's own, writing objects into the checkout's store, as a
//! checkpoint reads the checkout (agent_workspace.rs): what a lead put in its checkout's configuration never runs in the
//! worker. That folder has no refs of its own but the commits the bundle builds on, so Git finds them, and never
//! tidies up, so nothing of the checkout's is let go. Then the checkout's refs are set, all of them or none.

use std::{
    fs, io,
    io::Read,
    path::{Path, PathBuf},
};

use crate::{
    agent_history::{git_command, object_id, run_git},
    wire::AgentRef,
};

/// As many refs as one bring sets.
const MAX_REFS: usize = 16;
/// How much of a bundle's start its header may take: its refs and the commits it builds on.
const MAX_HEADER: u64 = 1024 * 1024;
const INCOMING: &str = "refs/althar/incoming/";
const HAVE: &str = "refs/althar/have/";
/// Where a ref may be set: never a name that moves what a lead works on, as HEAD or its own branch does.
const PLACES: [&str; 4] = ["refs/remotes/", "refs/tags/", "refs/heads/", "refs/althar/"];

/// Why a bring didn't go, in words the home shows.
fn refused(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

/// What a bundle's header says: the commits it builds on, which its checkout must hold already, and the refs it carries.
/// Git leaves out of it a ref whose commit the bundle builds on already (bundle.c): one the checkout holds.
fn header(bundle: &Path) -> io::Result<(Vec<String>, Vec<String>)> {
    // The header is text up to a blank line; the pack after it isn't.
    let mut bytes = Vec::new();
    fs::File::open(bundle)?
        .take(MAX_HEADER)
        .read_to_end(&mut bytes)?;
    let end = bytes
        .windows(2)
        .position(|pair| pair == b"\n\n")
        .ok_or_else(|| refused("The home sent a bundle Git can't read."))?;
    let header = String::from_utf8_lossy(&bytes[..end]);
    let mut lines = header.lines();
    if !matches!(lines.next(), Some("# v2 git bundle" | "# v3 git bundle")) {
        return Err(refused("The home sent a bundle Git can't read."));
    }
    let mut found = Vec::new();
    let mut carried = Vec::new();
    for line in lines.take_while(|line| !line.is_empty()) {
        if let Some(rest) = line.strip_prefix('-') {
            let commit = rest.split(' ').next().unwrap_or_default();
            if !object_id(commit) {
                return Err(refused("The home sent a bundle Git can't read."));
            }
            found.push(commit.to_owned());
        } else if !line.starts_with('@')
            && let Some((object, name)) = line.split_once(' ')
            && object_id(object)
        {
            carried.push(name.to_owned());
        }
    }
    Ok((found, carried))
}

/// Whether each ref is one the home may set here, at a commit, and none twice.
async fn checked(checkout: &Path, refs: &[AgentRef]) -> io::Result<()> {
    if refs.is_empty() || refs.len() > MAX_REFS {
        return Err(refused("The home sent no refs to set, or too many."));
    }
    let current = git_command(checkout)
        .args(["symbolic-ref", "-q", "HEAD"])
        .output()
        .await?;
    let current = String::from_utf8_lossy(&current.stdout).trim().to_owned();
    for (at, one) in refs.iter().enumerate() {
        let placed = PLACES.iter().any(|place| one.name.starts_with(place))
            && !one.name.starts_with(INCOMING)
            && !one.name.starts_with(HAVE)
            && one.name.len() <= 255;
        if !placed
            || !object_id(&one.commit)
            || refs[..at].iter().any(|other| other.name == one.name)
        {
            return Err(refused(format!(
                "The home can't set {} on the worker.",
                one.name
            )));
        }
        if one.name == current {
            return Err(refused(format!(
                "{} is the branch checked out on the worker: it stays as the lead has it.",
                one.name
            )));
        }
        if !git_command(checkout)
            .args(["check-ref-format", &one.name])
            .status()
            .await?
            .success()
        {
            return Err(refused(format!(
                "The home can't set {} on the worker.",
                one.name
            )));
        }
    }
    Ok(())
}

/// Sets `refs` in the checkout from `bundle`, all of them or none, working in `scratch`, a private folder of its own.
pub(crate) async fn bring(
    checkout: &Path,
    bundle: &Path,
    refs: &[AgentRef],
    scratch: &Path,
) -> io::Result<()> {
    checked(checkout, refs).await?;
    let objects = checkout.join(".git").join("objects");
    if objects.canonicalize()? != objects {
        return Err(refused(
            "The checkout's Git objects aren't where the worker keeps them.",
        ));
    }
    let sha256 = refs.first().is_some_and(|one| one.commit.len() == 64);
    let folder = scratch.join("git");
    fs::create_dir(&folder)?;
    run_git(
        &folder,
        &[
            "init",
            "--quiet",
            "--bare",
            "--template=",
            if sha256 {
                "--object-format=sha256"
            } else {
                "--object-format=sha1"
            },
        ],
    )
    .await?;
    // The worker's own Git folder over the checkout's objects: what it fetches lands there, and it never tidies them up.
    let git = || {
        let mut git = git_command(&folder);
        git.env("GIT_DIR", &folder)
            .env("GIT_OBJECT_DIRECTORY", &objects)
            .args(["-c", "gc.auto=0", "-c", "maintenance.auto=false"]);
        git
    };
    let (prerequisites, carried) = header(bundle)?;
    for (at, commit) in prerequisites.iter().enumerate() {
        if !git()
            .args(["update-ref", &format!("{HAVE}{at}"), commit])
            .status()
            .await?
            .success()
        {
            return Err(refused(format!(
                "The worker's checkout lacks {}, which the home's send builds on.",
                &commit[..12]
            )));
        }
    }
    // Those the bundle carries are fetched from it; one it leaves out, as the checkout holds its commit already, is that
    // commit, which the checkout must have.
    let mut specs = Vec::new();
    for (at, one) in refs.iter().enumerate() {
        if carried.contains(&one.name) {
            specs.push(format!("+{}:{INCOMING}{at}", one.name));
        } else if !git()
            .args(["update-ref", &format!("{INCOMING}{at}"), &one.commit])
            .status()
            .await?
            .success()
        {
            return Err(refused(format!(
                "The worker's checkout lacks {}, and the home's send doesn't carry it.",
                one.name
            )));
        }
    }
    let bundle_path = bundle
        .to_str()
        .ok_or_else(|| refused("The worker's workspace folder must be UTF-8"))?;
    let fetched = specs.is_empty()
        || git()
            .args([
                "fetch",
                "--quiet",
                "--no-tags",
                "--no-write-fetch-head",
                "--no-recurse-submodules",
                "--no-auto-gc",
                bundle_path,
            ])
            .args(&specs)
            .status()
            .await?
            .success();
    if !fetched {
        return Err(refused(
            "The worker couldn't take in what the home sent: its checkout lacks what the send builds on.",
        ));
    }
    // Each at the commit the home named, a tag as itself, which names that commit: each name itself, never a branch it is
    // a symbolic ref to. The branch checked out is checked to be where it was, in the same transaction, so nothing of it
    // moves.
    let mut updates = String::new();
    let current = git_command(checkout)
        .args(["symbolic-ref", "-q", "HEAD"])
        .output()
        .await?;
    let current = String::from_utf8_lossy(&current.stdout).trim().to_owned();
    if !current.is_empty() {
        let at = git_command(checkout)
            .args(["rev-parse", "--verify", "--quiet", &current])
            .output()
            .await?;
        let at = String::from_utf8_lossy(&at.stdout).trim().to_owned();
        if object_id(&at) {
            updates.push_str(&format!("verify {current} {at}\n"));
        }
    }
    for (at, one) in refs.iter().enumerate() {
        let read = |what: String| {
            let mut git = git();
            git.args(["rev-parse", "--verify", "--quiet", &what]);
            git
        };
        let object = read(format!("{INCOMING}{at}")).output().await?;
        let peeled = read(format!("{INCOMING}{at}^{{commit}}")).output().await?;
        let object = String::from_utf8_lossy(&object.stdout).trim().to_owned();
        let peeled = String::from_utf8_lossy(&peeled.stdout).trim().to_owned();
        if !object_id(&object) || peeled != one.commit {
            return Err(refused(format!(
                "The home sent {} at another commit than it said.",
                one.name
            )));
        }
        updates.push_str(&format!("option no-deref\nupdate {} {object}\n", one.name));
    }
    let mut setting = git_command(checkout)
        .args(["update-ref", "--stdin"])
        .stdin(std::process::Stdio::piped())
        .spawn()?;
    if let Some(mut input) = setting.stdin.take() {
        use tokio::io::AsyncWriteExt;
        input.write_all(updates.as_bytes()).await?;
    }
    if !setting.wait().await?.success() {
        return Err(refused("The worker couldn't set the refs in its checkout."));
    }
    Ok(())
}

/// A bring under way: its bundle arriving, a frame at a time, into a private folder beside the checkout.
#[cfg(target_os = "linux")]
pub(crate) struct RefsTransfer {
    file: Option<crate::wire::AgentFileRef>,
    checkout: Option<PathBuf>,
    refs: Vec<AgentRef>,
    scratch: Option<PathBuf>,
    archive: Option<io::BufWriter<fs::File>>,
    digest: ring::digest::Context,
    sha256: Vec<u8>,
    remaining: u64,
    /// Why it can't go, found as it began: its bytes are still taken, and its answer says so.
    problem: Option<String>,
}

#[cfg(target_os = "linux")]
impl RefsTransfer {
    /// Begins a bring into the checkout of `checkout`, none where the run has no such repository.
    pub(crate) fn new(checkout: Option<PathBuf>, request: crate::wire::AgentRefsPut) -> Self {
        use std::os::unix::fs::OpenOptionsExt;
        let mut made = Self {
            file: request.file,
            checkout: None,
            refs: request.refs,
            scratch: None,
            archive: None,
            digest: ring::digest::Context::new(&ring::digest::SHA256),
            sha256: request.sha256,
            remaining: u64::from(request.size),
            problem: None,
        };
        let Some(checkout) = checkout else {
            made.problem = Some("The run has no such repository on the worker.".into());
            return made;
        };
        if made.remaining == 0 || made.sha256.len() != 32 {
            made.problem = Some("The home sent an empty bundle.".into());
            return made;
        }
        let Some(parent) = checkout.parent() else {
            made.problem = Some("The run's checkout has no folder around it.".into());
            return made;
        };
        let id = made.file.as_ref().map_or("", |file| file.file_id.as_str());
        let scratch = parent.join(format!(".{id}.refs"));
        let opened = crate::agent_workspace::private_directory(&scratch).and_then(|()| {
            fs::OpenOptions::new()
                .mode(0o600)
                .create_new(true)
                .write(true)
                .open(scratch.join("refs.bundle"))
        });
        match opened {
            Ok(file) => {
                made.archive = Some(io::BufWriter::new(file));
                made.scratch = Some(scratch);
                made.checkout = Some(checkout);
            }
            Err(error) => {
                let _ = fs::remove_dir_all(&scratch);
                made.problem = Some(format!(
                    "The worker couldn't make room for what the home sent: {error}"
                ));
            }
        }
        made
    }

    pub(crate) fn is(&self, file: Option<&crate::wire::AgentFileRef>) -> bool {
        self.file.as_ref() == file
    }

    /// Takes a piece of its bytes: whether they have all come. More than it said is the home's mistake.
    pub(crate) fn take(&mut self, data: &[u8]) -> io::Result<bool> {
        use std::io::Write;
        let count = data.len() as u64;
        if count == 0 || count > crate::agent::CHUNK_BYTES as u64 || count > self.remaining {
            return Err(refused("The home sent more of the bundle than it said."));
        }
        self.remaining -= count;
        self.digest.update(data);
        if let Some(archive) = self.archive.as_mut()
            && let Err(error) = archive.write_all(data)
        {
            self.archive = None;
            self.problem = Some(format!(
                "The worker couldn't keep what the home sent: {error}"
            ));
        }
        Ok(self.complete())
    }

    pub(crate) fn complete(&self) -> bool {
        self.remaining == 0
    }

    /// The file it answers for.
    pub(crate) fn file(&self) -> Option<crate::wire::AgentFileRef> {
        self.file.clone()
    }

    /// Sets the refs, once all of the bundle has come: why not, in words to show, where it didn't.
    pub(crate) async fn finish(mut self) -> Result<(), String> {
        use std::io::Write;
        if let Some(problem) = self.problem.take() {
            return Err(problem);
        }
        if self.digest.clone().finish().as_ref() != self.sha256.as_slice() {
            return Err("The bundle the home sent didn't arrive whole.".into());
        }
        let (Some(mut archive), Some(scratch), Some(checkout)) = (
            self.archive.take(),
            self.scratch.clone(),
            self.checkout.clone(),
        ) else {
            return Err("The worker couldn't keep what the home sent.".into());
        };
        archive.flush().map_err(|error| error.to_string())?;
        drop(archive);
        bring(
            &checkout,
            &scratch.join("refs.bundle"),
            &self.refs,
            &scratch,
        )
        .await
        .map_err(|error| error.to_string())
    }
}

#[cfg(target_os = "linux")]
impl Drop for RefsTransfer {
    fn drop(&mut self) {
        if let Some(scratch) = &self.scratch
            && let Err(error) = fs::remove_dir_all(scratch)
            && error.kind() != io::ErrorKind::NotFound
        {
            eprintln!(
                "Could not remove the refs the home brought ({})",
                error.kind()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn commit(repo: &Path, file: &str, text: &str, message: &str) -> io::Result<String> {
        fs::write(repo.join(file), text)?;
        run_git(repo, &["add", "-A"]).await?;
        run_git(
            repo,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@localhost",
                "commit",
                "--quiet",
                "--no-gpg-sign",
                "-m",
                message,
            ],
        )
        .await?;
        Ok(run_git(repo, &["rev-parse", "HEAD"])
            .await?
            .trim()
            .to_owned())
    }

    fn one(name: &str, commit: &str) -> AgentRef {
        AgentRef {
            name: name.into(),
            commit: commit.into(),
        }
    }

    /// A home with main ahead of where the task started, and the task's checkout on the worker, made from its start.
    async fn fixture(temp: &Path) -> io::Result<(PathBuf, PathBuf, String, String)> {
        let home = temp.join("home");
        fs::create_dir(&home)?;
        run_git(
            &home,
            &["init", "--quiet", "--template=", "--object-format=sha1"],
        )
        .await?;
        let start = commit(&home, "README.md", "# Meridian\n", "Start").await?;
        let checkout = temp.join("checkout");
        fs::create_dir(&checkout)?;
        run_git(
            &checkout,
            &["init", "--quiet", "--template=", "--object-format=sha1"],
        )
        .await?;
        run_git(
            &checkout,
            &[
                "fetch",
                "--quiet",
                home.to_str().unwrap_or_default(),
                &start,
            ],
        )
        .await?;
        run_git(&checkout, &["checkout", "--quiet", "-b", "task", &start]).await?;
        let main = commit(&home, "CHANGELOG.md", "On main\n", "Main moved on").await?;
        run_git(&home, &["update-ref", "refs/remotes/origin/main", &main]).await?;
        run_git(
            &home,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@localhost",
                "tag",
                "-a",
                "-m",
                "First",
                "v1",
                &main,
            ],
        )
        .await?;
        Ok((home, checkout, start, main))
    }

    async fn bundle(home: &Path, at: &Path, refs: &[&str], not: &str) -> io::Result<()> {
        let mut args = vec!["bundle", "create", at.to_str().unwrap_or_default()];
        args.extend(refs);
        let excluded = format!("^{not}");
        args.push(&excluded);
        run_git(home, &args).await.map(drop)
    }

    #[tokio::test]
    async fn sets_the_refs_the_home_fetched_from_a_send_of_only_what_the_checkout_lacks()
    -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        // Where the checkout really is, as the worker's own folders are: a temporary folder may be reached by a link.
        let root = temp.path().canonicalize()?;
        let (home, checkout, start, main) = fixture(&root).await?;
        let sent = root.join("refs.bundle");
        bundle(
            &home,
            &sent,
            &["refs/remotes/origin/main", "refs/tags/v1"],
            &start,
        )
        .await?;
        let scratch = root.join("scratch");
        fs::create_dir(&scratch)?;
        bring(
            &checkout,
            &sent,
            &[
                one("refs/remotes/origin/main", &main),
                one("refs/tags/v1", &main),
            ],
            &scratch,
        )
        .await?;
        assert_eq!(
            run_git(&checkout, &["rev-parse", "origin/main"])
                .await?
                .trim(),
            main
        );
        // The tag as itself, an annotated tag that names the commit.
        assert_eq!(
            run_git(&checkout, &["cat-file", "-t", "v1"]).await?.trim(),
            "tag"
        );
        assert_eq!(
            run_git(&checkout, &["rev-parse", "v1^{commit}"])
                .await?
                .trim(),
            main
        );
        // The lead merges it, as a conflict asks: its branch and files are its own still.
        assert_eq!(
            run_git(&checkout, &["symbolic-ref", "HEAD"]).await?.trim(),
            "refs/heads/task"
        );
        run_git(
            &checkout,
            &[
                "-c",
                "user.name=Lead",
                "-c",
                "user.email=lead@localhost",
                "merge",
                "--quiet",
                "--no-edit",
                "origin/main",
            ],
        )
        .await?;
        assert_eq!(
            fs::read_to_string(checkout.join("CHANGELOG.md"))?,
            "On main\n"
        );
        // Nothing of the worker's own Git folder is left in the checkout.
        let refs = run_git(&checkout, &["for-each-ref", "--format=%(refname)"]).await?;
        assert!(!refs.contains(INCOMING) && !refs.contains(HAVE), "{refs}");
        Ok(())
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn takes_a_bundle_a_frame_at_a_time_then_sets_its_refs_or_says_why_it_cant()
    -> io::Result<()> {
        use crate::{agent::CHUNK_BYTES, wire::AgentFileRef, wire::AgentRefsPut};
        let temp = tempfile::tempdir()?;
        // Where the checkout really is, as the worker's own folders are: a temporary folder may be reached by a link.
        let root = temp.path().canonicalize()?;
        let (home, checkout, start, main) = fixture(&root).await?;
        let sent = root.join("refs.bundle");
        bundle(&home, &sent, &["refs/remotes/origin/main"], &start).await?;
        let bytes = fs::read(&sent)?;
        let file = AgentFileRef {
            run_id: "run_1".into(),
            file_id: "file_1".into(),
        };
        let digest = ring::digest::digest(&ring::digest::SHA256, &bytes);
        let put = |sha256: &[u8]| AgentRefsPut {
            file: Some(file.clone()),
            size: bytes.len() as u32,
            sha256: sha256.to_vec(),
            refs: vec![one("refs/remotes/origin/main", &main)],
            ..Default::default()
        };
        let take_all = |transfer: &mut RefsTransfer| {
            bytes
                .chunks(CHUNK_BYTES)
                .map(|piece| transfer.take(piece))
                .collect::<io::Result<Vec<_>>>()
                .map(|taken| taken.ends_with(&[true]))
        };
        let mut whole = RefsTransfer::new(Some(checkout.clone()), put(digest.as_ref()));
        assert!(whole.is(Some(&file)));
        assert_eq!(whole.file(), Some(file.clone()));
        assert!(take_all(&mut whole)?);
        // More than it said is the home's mistake.
        assert!(whole.take(b"more").is_err());
        assert_eq!(whole.finish().await, Ok(()));
        assert_eq!(
            run_git(&checkout, &["rev-parse", "origin/main"])
                .await?
                .trim(),
            main
        );
        // Nothing of it is left beside the checkout.
        assert!(!root.join(".file_1.refs").exists());

        // What can't go is still taken, a frame at a time, then said in words the home shows.
        let mut changed = RefsTransfer::new(Some(checkout.clone()), put(&[0; 32]));
        assert!(take_all(&mut changed)?);
        assert_eq!(
            changed.finish().await,
            Err("The bundle the home sent didn't arrive whole.".into())
        );
        let mut nowhere = RefsTransfer::new(None, put(digest.as_ref()));
        assert!(take_all(&mut nowhere)?);
        assert_eq!(
            nowhere.finish().await,
            Err("The run has no such repository on the worker.".into())
        );
        let empty = RefsTransfer::new(
            Some(checkout.clone()),
            AgentRefsPut {
                size: 0,
                ..put(digest.as_ref())
            },
        );
        assert!(empty.complete());
        assert_eq!(
            empty.finish().await,
            Err("The home sent an empty bundle.".into())
        );
        let unrooted = RefsTransfer::new(Some(PathBuf::from("/")), put(digest.as_ref()));
        assert_eq!(
            unrooted.finish().await,
            Err("The run's checkout has no folder around it.".into())
        );
        // Where its bundle would go is taken.
        fs::write(root.join(".file_1.refs"), "")?;
        let crowded = RefsTransfer::new(Some(checkout), put(digest.as_ref()));
        let Err(problem) = crowded.finish().await else {
            panic!("It brought refs it had no room for");
        };
        assert!(
            problem.starts_with("The worker couldn't make room for what the home sent"),
            "{problem}"
        );
        Ok(())
    }

    #[tokio::test]
    async fn refuses_a_send_it_lacks_the_start_of_and_refs_it_may_not_set() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        // Where the checkout really is, as the worker's own folders are: a temporary folder may be reached by a link.
        let root = temp.path().canonicalize()?;
        let (home, checkout, start, main) = fixture(&root).await?;
        // Built on a commit the checkout never had: it says so, and sets nothing.
        let later = commit(&home, "NOTES.md", "Later\n", "Later").await?;
        run_git(&home, &["update-ref", "refs/remotes/origin/later", &later]).await?;
        let thin = root.join("thin.bundle");
        bundle(&home, &thin, &["refs/remotes/origin/later"], &main).await?;
        let scratch = root.join("one");
        fs::create_dir(&scratch)?;
        let Err(lacking) = bring(
            &checkout,
            &thin,
            &[one("refs/remotes/origin/later", &later)],
            &scratch,
        )
        .await
        else {
            panic!("It took a send its checkout lacks the start of");
        };
        assert!(lacking.to_string().contains("lacks"), "{lacking}");
        assert!(
            run_git(
                &checkout,
                &["rev-parse", "--verify", "--quiet", "origin/later"]
            )
            .await
            .is_err()
        );

        let whole = root.join("whole.bundle");
        bundle(&home, &whole, &["refs/remotes/origin/main"], &start).await?;
        for (name, commit, why) in [
            ("refs/heads/task", main.as_str(), "checked out"),
            ("HEAD", main.as_str(), "can't set"),
            ("refs/althar/incoming/0", main.as_str(), "can't set"),
            ("refs/remotes/origin/main", start.as_str(), "another commit"),
        ] {
            let scratch = root.join(format!("s-{}", why.replace(' ', "-")));
            fs::create_dir_all(&scratch)?;
            let given = [one(name, commit)];
            // The ref the bundle carries, named as asked where it has it.
            let Err(error) = bring(&checkout, &whole, &given, &scratch).await else {
                panic!("It set {name}");
            };
            assert!(error.to_string().contains(why), "{name}: {error}");
        }
        assert_eq!(
            run_git(&checkout, &["rev-parse", "HEAD"]).await?.trim(),
            start
        );
        Ok(())
    }

    #[tokio::test]
    async fn sets_a_name_that_was_another_for_the_task_branch_itself_and_leaves_the_branch()
    -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let (home, checkout, start, main) = fixture(&root).await?;
        // A name in the checkout that is the task's own branch by another: set, it is itself, and the branch stays.
        run_git(
            &checkout,
            &[
                "symbolic-ref",
                "refs/remotes/origin/main",
                "refs/heads/task",
            ],
        )
        .await?;
        let sent = root.join("refs.bundle");
        bundle(&home, &sent, &["refs/remotes/origin/main"], &start).await?;
        let scratch = root.join("scratch");
        fs::create_dir(&scratch)?;
        bring(
            &checkout,
            &sent,
            &[one("refs/remotes/origin/main", &main)],
            &scratch,
        )
        .await?;
        assert_eq!(
            run_git(&checkout, &["rev-parse", "refs/heads/task"])
                .await?
                .trim(),
            start
        );
        assert_eq!(
            run_git(&checkout, &["rev-parse", "HEAD"]).await?.trim(),
            start
        );
        assert_eq!(
            run_git(&checkout, &["rev-parse", "origin/main"])
                .await?
                .trim(),
            main
        );
        assert!(
            run_git(
                &checkout,
                &["symbolic-ref", "-q", "refs/remotes/origin/main"]
            )
            .await
            .is_err()
        );
        Ok(())
    }

    /// The whole way on the worker: main brought as the home's remote-tracking branch, the lead's merge of it settling a
    /// conflict, and the checkpoint that takes the merge home, which the home then holds with main in it.
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn a_merge_of_what_was_brought_goes_home_with_the_checkpoint() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let (home, checkout, start, main) = fixture(&root).await?;
        // The task's own change to the file main changed too: merging conflicts.
        let task = commit(&checkout, "CHANGELOG.md", "On the task\n", "Task").await?;
        let base_tree = run_git(&checkout, &["rev-parse", "HEAD^{tree}"])
            .await?
            .trim()
            .to_owned();
        run_git(
            &home,
            &[
                "fetch",
                "--quiet",
                checkout.to_str().unwrap_or_default(),
                "task",
            ],
        )
        .await?;
        let sent = root.join("refs.bundle");
        bundle(&home, &sent, &["refs/remotes/origin/main"], &start).await?;
        let scratch = root.join("scratch");
        fs::create_dir(&scratch)?;
        bring(
            &checkout,
            &sent,
            &[one("refs/remotes/origin/main", &main)],
            &scratch,
        )
        .await?;
        let lead = |args: &'static [&'static str]| {
            let mut all = vec!["-c", "user.name=Lead", "-c", "user.email=lead@localhost"];
            all.extend(args);
            all
        };
        assert!(
            run_git(
                &checkout,
                &lead(&["merge", "--quiet", "--no-edit", "origin/main"])
            )
            .await
            .is_err()
        );
        fs::write(checkout.join("CHANGELOG.md"), "On the task\nOn main\n")?;
        run_git(&checkout, &["add", "-A"]).await?;
        run_git(&checkout, &lead(&["commit", "--quiet", "--no-edit"])).await?;
        let merged = run_git(&checkout, &["rev-parse", "HEAD"])
            .await?
            .trim()
            .to_owned();
        let checkpoint = crate::agent_workspace::workspace_patch(
            &checkout,
            "check",
            &base_tree,
            &task,
            false,
            crate::agent_checkpoint::CheckpointLimits::of(true),
            crate::agent_workspace::HomeHolds::default(),
        )
        .await?;
        assert_eq!(checkpoint.head, merged);
        let commits = checkpoint
            .commits
            .path
            .clone()
            .ok_or_else(|| refused("No commits came"))?;
        run_git(
            &home,
            &[
                "fetch",
                "--quiet",
                commits.to_str().unwrap_or_default(),
                "refs/althar/worker-head:refs/heads/merged",
            ],
        )
        .await?;
        run_git(&home, &["merge-base", "--is-ancestor", &main, "merged"]).await?;
        run_git(&home, &["merge-base", "--is-ancestor", &task, "merged"]).await?;
        Ok(())
    }

    /// Bytes Git can't pack smaller, as a build's output is.
    fn noise(bytes: usize, seed: u64) -> Vec<u8> {
        let mut state = 0x9e37_79b9_7f4a_7c15_u64 ^ seed;
        (0..bytes)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state >> 32) as u8
            })
            .collect()
    }

    /// A task far behind main, whose lead merges main in: the checkpoint that takes the merge home carries what the home
    /// lacks alone, not main's history again in its commits or its patch, and lands there whole (DEV-329).
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn a_merge_of_a_large_main_comes_home_without_main_in_it() -> io::Result<()> {
        use crate::{
            agent_checkpoint::CheckpointLimits, agent_history::git_command,
            agent_workspace::HomeHolds,
        };
        const MIB: u64 = 1024 * 1024;
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let (home, checkout, start, _) = fixture(&root).await?;
        let task = commit(&checkout, "task.txt", "On the task\n", "Task").await?;
        let base_tree = run_git(&checkout, &["rev-parse", "HEAD^{tree}"])
            .await?
            .trim()
            .to_owned();
        run_git(
            &home,
            &[
                "fetch",
                "--quiet",
                checkout.to_str().unwrap_or_default(),
                "task",
            ],
        )
        .await?;
        // Main goes far on at home meanwhile, 24 MB of it.
        let mut main = String::new();
        for each in 0..3_u64 {
            fs::write(
                home.join(format!("large-{each}.bin")),
                noise(8 * MIB as usize, each),
            )?;
            main = commit(&home, "CHANGELOG.md", &format!("Main, {each}\n"), "Main").await?;
        }
        run_git(&home, &["update-ref", "refs/remotes/origin/main", &main]).await?;
        let sent = root.join("refs.bundle");
        bundle(&home, &sent, &["refs/remotes/origin/main"], &start).await?;
        let scratch = root.join("scratch");
        fs::create_dir(&scratch)?;
        bring(
            &checkout,
            &sent,
            &[one("refs/remotes/origin/main", &main)],
            &scratch,
        )
        .await?;
        run_git(
            &checkout,
            &[
                "-c",
                "user.name=Lead",
                "-c",
                "user.email=lead@localhost",
                "merge",
                "--quiet",
                "--no-edit",
                "origin/main",
            ],
        )
        .await?;
        let merged = run_git(&checkout, &["rev-parse", "HEAD"])
            .await?
            .trim()
            .to_owned();
        fs::write(checkout.join("draft.txt"), "Not committed yet\n")?;

        // As an older home asks: main's history in both parts, more than a home of 0.12 takes.
        let whole = crate::agent_workspace::workspace_patch(
            &checkout,
            "whole",
            &base_tree,
            &task,
            false,
            CheckpointLimits::of(true),
            HomeHolds::default(),
        )
        .await?;
        assert!(whole.patch.size > 20 * MIB && whole.commits.size > 20 * MIB);
        assert!(!whole.from_head);
        drop(whole);
        let refused_whole = match crate::agent_workspace::workspace_patch(
            &checkout,
            "older",
            &base_tree,
            &task,
            false,
            CheckpointLimits::of(false),
            HomeHolds::default(),
        )
        .await
        {
            Ok(_) => panic!("An older home takes at most 16 MB of uncommitted changes"),
            Err(error) => error,
        };
        assert_eq!(refused_whole.kind(), io::ErrorKind::FileTooLarge);
        assert!(
            refused_whole
                .to_string()
                .contains("this home takes at most 16 MB of them at once")
        );

        // As this home asks, naming main as a commit it holds: the merge alone, and the file not yet committed.
        let holds = vec![main.clone()];
        let lean = crate::agent_workspace::workspace_patch(
            &checkout,
            "lean",
            &base_tree,
            &task,
            false,
            CheckpointLimits::of(false),
            HomeHolds {
                commits: &holds,
                patch_from_head: true,
            },
        )
        .await?;
        assert_eq!(lean.head, merged);
        assert!(lean.from_head);
        assert!(lean.patch.size < 64 * 1024, "{}", lean.patch.size);
        assert!(lean.commits.size < 64 * 1024, "{}", lean.commits.size);

        // It comes home: its commits onto what the home holds, its patch onto the merge's tree.
        let commits = lean
            .commits
            .path
            .clone()
            .ok_or_else(|| refused("No commits came"))?;
        run_git(
            &home,
            &[
                "fetch",
                "--quiet",
                commits.to_str().unwrap_or_default(),
                "refs/althar/worker-head:refs/heads/merged",
            ],
        )
        .await?;
        run_git(&home, &["merge-base", "--is-ancestor", &main, "merged"]).await?;
        run_git(&home, &["merge-base", "--is-ancestor", &task, "merged"]).await?;
        let patch = lean
            .patch
            .path
            .clone()
            .ok_or_else(|| refused("No patch came"))?;
        let index = root.join("home.index");
        let in_index = |args: &[&str]| {
            let mut git = git_command(&home);
            git.env("GIT_INDEX_FILE", &index).args(args);
            git
        };
        assert!(
            in_index(&["read-tree", "merged^{tree}"])
                .status()
                .await?
                .success()
        );
        assert!(
            in_index(&["apply", "--cached", patch.to_str().unwrap_or_default()])
                .status()
                .await?
                .success()
        );
        let landed = in_index(&["write-tree"]).output().await?;
        assert_eq!(String::from_utf8_lossy(&landed.stdout).trim(), lean.tree);
        drop(lean);

        // Where the home holds its head already, as once it fetched the merge itself: no commits come at all.
        let held = vec![merged.clone()];
        let none = crate::agent_workspace::workspace_patch(
            &checkout,
            "held",
            &base_tree,
            &task,
            false,
            CheckpointLimits::of(false),
            HomeHolds {
                commits: &held,
                patch_from_head: true,
            },
        )
        .await?;
        assert_eq!(
            (none.head.as_str(), none.commits.size),
            (merged.as_str(), 0)
        );
        Ok(())
    }

    #[tokio::test]
    async fn sets_a_ref_the_checkout_holds_already_beside_one_the_bundle_carries() -> io::Result<()>
    {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let (home, checkout, start, main) = fixture(&root).await?;
        // A ref fetched long ago, at the commit the task started from, beside main, new since: Git leaves the old one out of
        // a bundle built on that commit.
        run_git(
            &home,
            &["update-ref", "refs/remotes/origin/feature", &start],
        )
        .await?;
        let sent = root.join("refs.bundle");
        bundle(
            &home,
            &sent,
            &["refs/remotes/origin/main", "refs/remotes/origin/feature"],
            &start,
        )
        .await?;
        let heads = run_git(
            &home,
            &["bundle", "list-heads", sent.to_str().unwrap_or_default()],
        )
        .await?;
        assert!(!heads.contains("origin/feature"), "{heads}");
        let scratch = root.join("scratch");
        fs::create_dir(&scratch)?;
        bring(
            &checkout,
            &sent,
            &[
                one("refs/remotes/origin/main", &main),
                one("refs/remotes/origin/feature", &start),
            ],
            &scratch,
        )
        .await?;
        assert_eq!(
            run_git(&checkout, &["rev-parse", "origin/main"])
                .await?
                .trim(),
            main
        );
        assert_eq!(
            run_git(&checkout, &["rev-parse", "origin/feature"])
                .await?
                .trim(),
            start
        );
        // One it leaves out whose commit the checkout doesn't hold: nothing is set.
        let other = root.join("other");
        fs::create_dir(&other)?;
        let Err(lacking) = bring(
            &checkout,
            &sent,
            &[
                one("refs/remotes/origin/main", &main),
                one("refs/remotes/origin/elsewhere", &"e".repeat(40)),
            ],
            &other,
        )
        .await
        else {
            panic!("It set a ref the checkout lacks and the send doesn't carry");
        };
        assert!(
            lacking.to_string().contains("doesn't carry it"),
            "{lacking}"
        );
        assert!(
            run_git(
                &checkout,
                &["rev-parse", "--verify", "--quiet", "origin/elsewhere"]
            )
            .await
            .is_err()
        );
        Ok(())
    }
}
