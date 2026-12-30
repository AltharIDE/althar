//! Commits, read from their objects and made without touching a branch or an index (packages/runtime/src/kit/git/
//! git.ts, `commitRecord` and its like).

use std::collections::HashMap;
use std::path::Path;

use crate::environment::Variables;
use crate::failure::GitFailed;
use crate::js;
use crate::runner::{Git, MAX_OUTPUT, Run};

/// The address Althar commits with, where it does as itself: no person's.
pub const ALTHAR_EMAIL: &str = "althar@localhost";

/// Where Althar keeps, by its id, a commit it made itself of what was left in a folder, so it is known for one of its own:
/// made as the person, and between turns, it would read as theirs by hand.
pub const OWN: &str = "refs/althar/own/";

/// Who Althar commits as: its snapshots, and a new repository's first commit where git doesn't know who the person is.
pub(crate) fn althar_identity() -> Variables {
    variables([
        ("GIT_AUTHOR_NAME", "Althar"),
        ("GIT_AUTHOR_EMAIL", ALTHAR_EMAIL),
        ("GIT_COMMITTER_NAME", "Althar"),
        ("GIT_COMMITTER_EMAIL", ALTHAR_EMAIL),
    ])
}

/// Variables of these names and values.
pub(crate) fn variables<const N: usize>(all: [(&str, &str); N]) -> Variables {
    all.into_iter()
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect()
}

/// Who made a commit, and when, as git keeps it: `1760000000 +0200` for a date.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signature {
    /// Their name.
    pub name: String,
    /// Their address.
    pub email: String,
    /// The seconds since 1970, and the time zone.
    pub date: String,
}

/// A commit as git keeps it: its tree, its parents, who made it and committed it, and its message exactly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitRecord {
    /// Its tree's id.
    pub tree: String,
    /// Its parents' ids, in order.
    pub parents: Vec<String>,
    /// Who made it.
    pub author: Signature,
    /// Who committed it.
    pub committer: Signature,
    /// Its message, as written.
    pub message: String,
    /// It has what making it again would lose: a message in an encoding other than UTF-8, which reads here as UTF-8, or
    /// a signed tag it merged.
    pub keeps: bool,
    /// It was signed, whatever git does by default here now.
    pub signed: bool,
}

/// What a signature ends in, `> 1760000000 +0200`: the text before it, and the date.
pub(crate) fn before_date(line: &str) -> Option<(&str, &str)> {
    let digits = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
    let (rest, zone) = line.split_at_checked(line.len().checked_sub(4)?)?;
    let rest = rest.strip_suffix(['+', '-'])?.strip_suffix(' ')?;
    let start = rest.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    if !digits(zone) || start == rest.len() {
        return None;
    }
    let who = rest.get(..start)?.strip_suffix("> ")?;
    Some((who, line.get(start..)?))
}

/// `^(.*) <(.*)> (\d+ [+-]\d{4})$`.
fn signature_of(line: &str) -> Option<Signature> {
    if js::line(line) != line {
        return None;
    }
    let (who, date) = before_date(line)?;
    let (name, email) = who.rsplit_once(" <")?;
    Some(Signature {
        name: name.to_owned(),
        email: email.to_owned(),
        date: date.to_owned(),
    })
}

/// Reads a commit's object; none where it isn't one.
pub fn read_commit(raw: &str) -> Option<CommitRecord> {
    let (headers, message) = raw.split_once("\n\n").unwrap_or((raw, ""));
    let headers: Vec<&str> = headers.split('\n').collect();
    let field = |name: &str| -> Vec<&str> {
        headers
            .iter()
            .filter_map(|line| line.strip_prefix(name)?.strip_prefix(' '))
            .collect()
    };
    let first = |name: &str| field(name).first().copied();
    let encoding = first("encoding").map(str::to_lowercase);
    Some(CommitRecord {
        tree: first("tree")?.to_owned(),
        parents: field("parent").into_iter().map(str::to_owned).collect(),
        author: signature_of(first("author")?)?,
        committer: signature_of(first("committer")?)?,
        message: message.to_owned(),
        keeps: encoding.is_some_and(|encoding| encoding != "utf-8" && encoding != "utf8")
            || first("mergetag").is_some(),
        signed: first("gpgsig").is_some() || first("gpgsig-sha256").is_some(),
    })
}

impl Git {
    /// Keeps the commit a folder is on as one Althar made itself ([`OWN`]).
    pub async fn made_by_althar(&self, cwd: &Path) {
        let keeping = async {
            let commit = self.git(cwd, ["rev-parse", "HEAD"]).await?;
            let own = format!("{OWN}{commit}");
            self.git(cwd, ["update-ref", &own, &commit]).await
        };
        if let Err(error) = keeping.await {
            tracing::warn!(%error, "Could not keep a commit as one Althar made");
        }
    }

    /// Commits a tree on top of its parents without touching any branch, as Althar: a snapshot a worktree can check out.
    pub async fn commit_tree(
        &self,
        cwd: &Path,
        tree: &str,
        parents: &[&str],
        message: &str,
    ) -> Result<String, GitFailed> {
        let mut args = vec!["commit-tree", tree];
        args.extend(parents.iter().flat_map(|parent| ["-p", parent]));
        args.extend(["-m", message]);
        let run = Run::new(args);
        self.run(cwd, run.with(althar_identity())).await
    }

    /// A commit's record, read from its object, so its message is what was written.
    pub async fn commit_record(&self, cwd: &Path, commit: &str) -> Result<CommitRecord, GitFailed> {
        let args = ["cat-file", "commit", commit];
        let raw = self.exactly(cwd, args).await?;
        read_commit(&raw)
            .ok_or_else(|| GitFailed::telling(&args, cwd, "A commit git could not be read."))
    }

    /// Whether the person has git sign every commit here (`commit.gpgSign`), which `commit-tree` doesn't do by itself.
    pub async fn signs_commits(&self, cwd: &Path) -> bool {
        let args = ["config", "--type=bool", "--get", "commit.gpgsign"];
        self.outcome(cwd, args).await.stdout == "true"
    }

    /// The same commit made again with another message, or other parents: its tree, its author and committer and their
    /// dates kept, so only what changed differs. The message goes in as written. With `sign`, signed with the person's
    /// key, as `git commit` would.
    pub async fn recommit(
        &self,
        cwd: &Path,
        record: &CommitRecord,
        parents: &[&str],
        message: &str,
        sign: bool,
    ) -> Result<String, GitFailed> {
        let mut args = vec!["commit-tree", &record.tree];
        for parent in parents {
            args.extend(["-p", parent]);
        }
        if sign {
            args.push("-S");
        }
        args.extend(["-F", "-"]);
        let who = variables([
            ("GIT_AUTHOR_NAME", &record.author.name),
            ("GIT_AUTHOR_EMAIL", &record.author.email),
            ("GIT_AUTHOR_DATE", &format!("@{}", record.author.date)),
            ("GIT_COMMITTER_NAME", &record.committer.name),
            ("GIT_COMMITTER_EMAIL", &record.committer.email),
            ("GIT_COMMITTER_DATE", &format!("@{}", record.committer.date)),
        ]);
        self.run(cwd, Run::new(args).with(who).reading(message))
            .await
    }

    /// Exact patch identities by commit, including whitespace, for matching a copied commit sequence after a branch
    /// move. The repository's own diff programs and text conversions never run.
    pub async fn patch_ids_of(
        &self,
        cwd: &Path,
        commits: &[&str],
    ) -> Result<HashMap<String, String>, GitFailed> {
        if commits.is_empty() {
            return Ok(HashMap::new());
        }
        let mut args = vec![
            "show",
            "--format=commit %H",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--binary",
            "--full-index",
        ];
        args.extend(commits);
        let patches = self.exactly(cwd, args).await?;
        let run = Run::new(["patch-id", "--verbatim"]).reading(patches);
        let listed = self.run(cwd, run).await?;
        Ok(patch_ids(&listed))
    }

    /// A blob's bytes, as base64, every byte as it was: a picture at a commit, which text would spoil. `most` is how
    /// many bytes it may have, where it may have more than any other answer of git's.
    pub async fn blob_base64(
        &self,
        cwd: &Path,
        object: &str,
        most: Option<usize>,
    ) -> Result<String, GitFailed> {
        let args = ["cat-file", "blob", object];
        let max = most.map_or(MAX_OUTPUT, |most| {
            most.div_ceil(3).saturating_mul(4).max(MAX_OUTPUT)
        });
        let run = Run {
            base64: true,
            max,
            ..Run::new(args)
        };
        let answer = self.run_process(cwd, &run).await;
        match answer.failure {
            None => Ok(answer.stdout),
            Some(_) => Err(GitFailed::telling(&args, cwd, js::trim(&answer.stderr))),
        }
    }
}

/// `git patch-id`'s lines, `<patch> <commit>`, by commit.
pub fn patch_ids(listed: &str) -> HashMap<String, String> {
    listed
        .split('\n')
        .filter(|line| !line.is_empty())
        .map(|line| {
            let mut words = line.split(' ').map(str::to_owned);
            let patch = words.next().unwrap_or_default();
            (words.next().unwrap_or_default(), patch)
        })
        .collect()
}
