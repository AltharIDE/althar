//! Finding a skill on GitHub and fetching its files. A symlink, a submodule or a tree too large to hold is refused before
//! any file is read, and every file is checked against the git blob hash the commit's tree names, so what is stored is what
//! the commit holds.

use std::sync::LazyLock;

use althar_kit::js::{Pattern, by_units, encode_uri_component, trim};
use serde::{Deserialize, Serialize};
use sha1::{Digest as _, Sha1};

use super::service::{GitHub, missing};
use crate::errors::{SkillError, refused};
use crate::skill::{Files, LIMITS, hex, is_safe_path};
use crate::store::is_hex;

/// A repository a person named, with what follows `/tree/` in a URL: a ref and then a path, which only GitHub can split, as
/// a branch's name may hold a slash (`GitHub::resolve_tree`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Source {
    /// `owner/name`.
    pub repo: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tree: Option<String>,
}

/// A GitHub URL or `owner/name`, as a person would paste it.
pub fn parse_source(text: &str) -> Option<Source> {
    static URL: LazyLock<Pattern> = LazyLock::new(|| {
        Pattern::new(
            r"^(?:https?:\/\/)?(?:www\.)?github\.com\/([\w.-]+\/[\w.-]+)(?:\/tree\/(.+))?$",
        )
    });
    let text = trim(text);
    let text = text.strip_suffix(".git").unwrap_or(text);
    let text = text.trim_end_matches('/');
    if let Some([_, repo, tree]) = URL.exec::<3>(text) {
        return Some(Source {
            repo: repo?.to_owned(),
            tree: tree.map(str::to_owned),
        });
    }
    is_repo(text).then(|| Source {
        repo: text.to_owned(),
        tree: None,
    })
}

fn is_repo(repo: &str) -> bool {
    static REPO: LazyLock<Pattern> = LazyLock::new(|| Pattern::new(r"^[\w.-]+\/[\w.-]+$"));
    REPO.test(repo)
}

/// A ref, the commit it names now, and the path that followed it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RefAt {
    pub r#ref: String,
    pub sha: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subpath: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum EntryKind {
    Blob,
    Tree,
    Commit,
}

#[derive(Deserialize)]
struct Entry {
    path: String,
    mode: String,
    r#type: EntryKind,
    sha: String,
    #[serde(default)]
    size: u64,
}

fn repo_path(repo: &str) -> Result<String, SkillError> {
    match is_repo(repo) {
        true => Ok(format!("/repos/{repo}")),
        false => Err(refused(format!("not a GitHub repository: {repo}"))),
    }
}

/// A file's git blob hash, as a tree names it.
pub(super) fn git_blob_sha(bytes: &[u8]) -> String {
    let mut hash = Sha1::new();
    hash.update(format!("blob {}\0", bytes.len()));
    hash.update(bytes);
    hex(&hash.finalize())
}

impl GitHub {
    /// The commit a ref names now, or none where it names none.
    async fn commit_of(&self, repo: &str, r#ref: &str) -> Result<Option<String>, SkillError> {
        if r#ref.is_empty() || r#ref.contains("..") {
            return Err(refused(format!("not a ref: {}", r#ref)));
        }
        let at = encode_uri_component(r#ref);
        let path = format!("{}/commits/{at}", repo_path(repo)?);
        let Some(said) = self.commit(&path).await? else {
            return Ok(None);
        };
        let sha = trim(&said);
        match is_hex(sha, 40) {
            true => Ok(Some(sha.to_owned())),
            false => Err(refused(format!(
                "GitHub named no commit for {repo}@{}",
                r#ref
            ))),
        }
    }

    /// The full commit a branch, tag or commit names now. A moving branch is read once, here, and never followed.
    pub async fn resolve_ref(&self, repo: &str, r#ref: &str) -> Result<String, SkillError> {
        let sha = self.commit_of(repo, r#ref).await?;
        sha.ok_or_else(|| missing(&format!("{repo}@{}", r#ref)))
    }

    /// Splits what follows `/tree/` in a URL into the ref and the path in it, by asking GitHub for each ref it could start
    /// with, shortest first. Git can't hold both `feature` and `feature/new` as branches, so at most one is a ref.
    pub async fn resolve_tree(&self, repo: &str, tree: &str) -> Result<RefAt, SkillError> {
        let slashes = tree.match_indices('/').map(|(at, _)| at);
        for end in slashes.chain([tree.len()]) {
            let (r#ref, rest) = tree.split_at(end);
            let Some(sha) = self.commit_of(repo, r#ref).await? else {
                continue;
            };
            let subpath = rest.strip_prefix('/').filter(|rest| !rest.is_empty());
            return Ok(RefAt {
                r#ref: r#ref.to_owned(),
                sha,
                subpath: subpath.map(str::to_owned),
            });
        }
        let why = format!("no branch, tag or commit starts {tree}");
        Err(refused(format!("GitHub {repo}: {why}")))
    }

    async fn tree_of(&self, repo: &str, sha: &str) -> Result<Vec<Entry>, SkillError> {
        #[derive(Deserialize)]
        struct Tree {
            tree: Vec<Entry>,
            truncated: bool,
        }
        let path = format!("{}/git/trees/{sha}?recursive=1", repo_path(repo)?);
        let tree: Option<Tree> = self.json(&path).await?;
        let at = path.split('?').next().unwrap_or_default();
        let tree = tree.ok_or_else(|| missing(at))?;
        if tree.truncated {
            let why =
                "is too large for GitHub to list in one go; install from a smaller repository";
            return Err(refused(format!("{repo} {why}")));
        }
        Ok(tree.tree)
    }

    /// Every directory in the repository at a commit that holds a `SKILL.md`, to offer when the person names a repository
    /// and no path.
    pub async fn find_skills(&self, repo: &str, sha: &str) -> Result<Vec<String>, SkillError> {
        let tree = self.tree_of(repo, sha).await?;
        let blobs = tree
            .into_iter()
            .filter(|entry| matches!(entry.r#type, EntryKind::Blob));
        let directory = |entry: Entry| match entry.path.as_str() {
            "SKILL.md" => Some(String::new()),
            path => path.strip_suffix("/SKILL.md").map(str::to_owned),
        };
        let mut found: Vec<String> = blobs.filter_map(directory).collect();
        found.sort_by(|a, b| by_units(a, b));
        Ok(found)
    }

    /// The licence GitHub detects for a repository, by its SPDX id, for a skill that names none of its own; none where it
    /// detects none, one it can't name, or GitHub won't say.
    pub async fn repository_license(&self, repo: &str) -> Result<Option<String>, SkillError> {
        let said: Option<serde_json::Value> = self.json(&repo_path(repo)?).await?;
        let spdx = said.and_then(|said| Some(said["license"]["spdx_id"].as_str()?.to_owned()));
        Ok(spdx.filter(|spdx| !spdx.is_empty() && spdx != "NOASSERTION"))
    }

    /// The files of one skill directory at a commit, by their path inside it. Only that subtree is read: nothing outside it
    /// (a repository's hooks, plugin manifests, package.json) is fetched. Refuses a symlink or submodule in it, and a tree
    /// over the limits, before downloading a file.
    pub async fn fetch_skill(
        &self,
        repo: &str,
        sha: &str,
        subpath: &str,
    ) -> Result<Files, SkillError> {
        if !is_hex(sha, 40) {
            return Err(refused("a skill is fetched at a full commit SHA"));
        }
        let directory = subpath.trim_matches('/');
        if !directory.is_empty() && !is_safe_path(directory) {
            return Err(refused(format!("not a path in the repository: {subpath}")));
        }
        let prefix = match directory {
            "" => String::new(),
            directory => format!("{directory}/"),
        };
        let mut blobs: Vec<(Entry, String)> = Vec::new();
        for entry in self.tree_of(repo, sha).await? {
            let Some(path) = entry.path.strip_prefix(&prefix).map(str::to_owned) else {
                continue;
            };
            let at = &entry.path;
            if matches!(entry.r#type, EntryKind::Commit) {
                return Err(refused(format!("{at} is a submodule")));
            }
            if entry.mode == "120000" {
                return Err(refused(format!("{at} is a symlink")));
            }
            if matches!(entry.r#type, EntryKind::Blob) {
                if !is_safe_path(&path) {
                    return Err(refused(format!("unsafe path: {at}")));
                }
                blobs.push((entry, path));
            }
        }
        if !blobs.iter().any(|(_, path)| path == "SKILL.md") {
            let at = Some(directory).filter(|at| !at.is_empty());
            let at = at.unwrap_or("its root");
            return Err(refused(format!("{repo} has no SKILL.md at {at}")));
        }
        within_limits(&blobs)?;
        let mut files = Files::default();
        for (entry, path) in blobs {
            let parts: Vec<String> = entry.path.split('/').map(encode_uri_component).collect();
            let raw = format!("/{repo}/{sha}/{}", parts.join("/"));
            let bytes = self.file(&raw, LIMITS.file_bytes).await?;
            if git_blob_sha(&bytes) != entry.sha {
                let why = "did not match the commit's tree";
                return Err(refused(format!("{} {why}", entry.path)));
            }
            files.set(path, bytes);
        }
        Ok(files)
    }
}

fn within_limits(blobs: &[(Entry, String)]) -> Result<(), SkillError> {
    let (count, most) = (blobs.len(), LIMITS.files);
    if count > most {
        return Err(refused(format!("{count} files; at most {most}")));
    }
    let total = blobs
        .iter()
        .fold(0, |sum: u64, (entry, _)| sum.saturating_add(entry.size));
    let most = LIMITS.bytes;
    if total > most as u64 {
        return Err(refused(format!("{total} bytes in all; at most {most}")));
    }
    let most = LIMITS.file_bytes;
    let large = blobs.iter().find(|(entry, _)| entry.size > most as u64);
    match large {
        Some((entry, _)) => {
            let path = &entry.path;
            Err(refused(format!("{path} is larger than {most} bytes")))
        }
        None => Ok(()),
    }
}
