//! Installing and updating a skill from GitHub as a person reviews it. A fetch stages an immutable version and returns a
//! review card; nothing is installed until the person approves that card, and an update never replaces the active version by
//! itself. Nothing in a skill is run.

use serde::Serialize;

use super::diff::{FileChange, changes_between};
use super::service::GitHub;
use crate::errors::{SkillError, StoreFailed, refused};
use crate::skill::{Files, Finding, Level, looks_executable, sha256, text_of, validate_skill};
use crate::store::{Install, Past, Review, SkillStore, Source, in_order, version_of};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ReviewFile {
    pub path: String,
    pub bytes: usize,
    pub sha256: String,
    /// A script or other file an agent could run. Althar never runs it.
    pub executable: bool,
}

/// Where a skill is on GitHub: `owner/name`, the directory in it, and the branch, tag or commit to take it from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillSource {
    pub repo: String,
    pub subpath: String,
    pub r#ref: String,
}

/// Where a card's version is from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename = "github")]
pub struct CardSource {
    pub repo: String,
    pub r#ref: String,
    pub sha: String,
    pub subpath: String,
}

/// The version installed under a card's name now, and where it is from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Installed {
    pub source: Source,
    pub tree_hash: String,
    pub review: Review,
    pub active: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subpath: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha: Option<String>,
}

/// What a person reads before a version of a skill is installed: where it is from, what it holds, what changes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewCard {
    pub id: String,
    pub source: CardSource,
    pub tree_hash: String,
    pub name: Option<String>,
    pub description: Option<String>,
    pub license: Option<String>,
    /// The `SKILL.md` text, which is what the agent will be told.
    pub instructions: String,
    pub files: Vec<ReviewFile>,
    pub findings: Vec<Finding>,
    /// Whether it may be installed: nothing in it is refused.
    pub installable: bool,
    /// The version installed under the same name now, if any.
    pub installed: Option<Installed>,
    /// Against the installed version; every file is added when none is.
    pub changes: Vec<FileChange>,
}

/// What the person approved: the card's identity, so the version installed is the one they read, not a refetch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Approval {
    pub id: String,
    pub repo: String,
    pub r#ref: String,
    pub sha: String,
    pub subpath: String,
    pub tree_hash: String,
    /// Put it in place of an install of the same name from somewhere else, which the person was shown.
    pub replace: bool,
}

/// One installed GitHub skill's update check: a card when its ref names a newer commit, or why it couldn't be checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateCheck {
    Current {
        id: String,
        sha: String,
    },
    Available {
        id: String,
        card: Box<ReviewCard>,
    },
    Failed {
        id: String,
        /// In words for the person.
        error: String,
        /// Where it failed for no reason of the person's or GitHub's: the failure, for whoever reports it (ADR-047).
        unexpected: Option<StoreFailed>,
    },
}

/// The name a skill installs under: its directory's, as Agent Skills requires `name` to match, or its repository's where it
/// is the whole of one.
fn id_of(repo: &str, subpath: &str) -> String {
    let named = subpath.rsplit('/').next().filter(|name| !name.is_empty());
    let named = named.or_else(|| repo.split('/').nth(1));
    named.unwrap_or(repo).to_owned()
}

fn install_of(installs: &[Install], id: &str) -> Option<Install> {
    installs.iter().find(|install| install.id == id).cloned()
}

fn installed(was: Install) -> Installed {
    Installed {
        source: was.source,
        tree_hash: was.tree_hash,
        review: was.review,
        active: was.active,
        repo: was.repo,
        subpath: was.subpath,
        sha: was.sha,
    }
}

/// Does work on the store's disk, off the threads that answer.
async fn on_disk<T: Send + 'static>(
    store: &SkillStore,
    work: impl FnOnce(&SkillStore) -> Result<T, SkillError> + Send + 'static,
) -> Result<T, SkillError> {
    let store = store.clone();
    let done = tokio::task::spawn_blocking(move || work(&store)).await;
    done.unwrap_or_else(|_| Err(StoreFailed("the skill store's work stopped".to_owned()).into()))
}

impl SkillStore {
    /// Fetches a skill from GitHub at the commit its ref names now, keeps that version in the store (inert: a stored version
    /// is not installed), and returns its review card. A version with something refused is still shown, so the person sees
    /// why, but cannot be approved. A skill that names no licence of its own shows its repository's.
    pub async fn stage(
        &self,
        github: &GitHub,
        source: &SkillSource,
    ) -> Result<ReviewCard, SkillError> {
        let SkillSource {
            repo,
            subpath,
            r#ref,
        } = source;
        let sha = github.resolve_ref(repo, r#ref).await?;
        let subpath = subpath.trim_matches('/');
        let id = id_of(repo, subpath);
        let files = github.fetch_skill(repo, &sha, subpath).await?;
        let (kept, named) = (files.clone(), id.clone());
        let (tree_hash, was, before, own) = on_disk(self, move |store| {
            let tree_hash = store.put(&kept)?;
            let was = install_of(&store.installs()?, &named);
            let before = match &was {
                // One that is damaged is what this may be put in place of: the card has nothing to compare it to.
                Some(was) => store.read(&was.tree_hash).unwrap_or_default(),
                None => Files::default(),
            };
            let own = validate_skill(&named, &kept).license;
            Ok((tree_hash, was, before, own))
        })
        .await?;
        // Asked only where the skill says nothing; a repository GitHub won't describe leaves the licence unknown, not the
        // card unshown.
        let license = match own {
            Some(own) => Some(own),
            None => github.repository_license(repo).await.unwrap_or_default(),
        };
        let source = CardSource {
            repo: repo.clone(),
            r#ref: r#ref.clone(),
            sha,
            subpath: subpath.to_owned(),
        };
        // Comparing two versions of a long file takes a while.
        on_disk(self, move |_| {
            let checked = validate_skill(&id, &files);
            let file = |(path, bytes): (&str, &[u8])| ReviewFile {
                path: path.to_owned(),
                bytes: bytes.len(),
                sha256: sha256(bytes),
                executable: looks_executable(path),
            };
            Ok(ReviewCard {
                source,
                tree_hash,
                name: checked.name,
                description: checked.description,
                license,
                instructions: files
                    .get("SKILL.md")
                    .and_then(text_of)
                    .unwrap_or_default()
                    .to_owned(),
                files: files.by_path().into_iter().map(file).collect(),
                findings: checked.findings,
                installable: checked.ok,
                installed: was.map(installed),
                changes: changes_between(&before, &files),
                id,
            })
        })
        .await
    }

    /// Installs the version a person approved, active. The stored version is read back and checked again, so a card cannot
    /// install other files than it showed. An install of the same name from another source is replaced only when the person
    /// said so; the version replaced is kept in its history, to roll back to.
    pub fn approve(&self, approval: Approval) -> Result<Install, SkillError> {
        let _changing = self.changing();
        let id = &approval.id;
        if !self.has(&approval.tree_hash).unwrap_or(false) {
            let why = "you reviewed isn't in the store any more; review it again";
            return Err(refused(format!("The version of {id} {why}")));
        }
        let checked = validate_skill(id, &self.read(&approval.tree_hash)?);
        if !checked.ok {
            let findings = checked.findings.iter();
            let rejected = findings.filter(|finding| finding.level == Level::Reject);
            let codes: Vec<_> = rejected.map(|finding| finding.code).collect();
            let codes = codes.join(", ");
            return Err(refused(format!("{id} cannot be installed: {codes}")));
        }
        let all = self.installs()?;
        let was = install_of(&all, id);
        let same = |was: &Install| {
            was.source == Source::Github
                && was.repo.as_ref() == Some(&approval.repo)
                && was.subpath.as_ref() == Some(&approval.subpath)
        };
        let mut history = Vec::new();
        // An update keeps it off if the person turned it off; a new one, or one put in place of another, is on.
        let mut active = true;
        if let Some(was) = was {
            if same(&was) {
                active = was.active;
            } else if !approval.replace {
                let from = was.repo.as_deref().unwrap_or(was.source.name());
                let why = format!("is already installed from {from}");
                let needs = "replacing it needs the person's say-so";
                return Err(refused(format!("{id} {why}; {needs}")));
            }
            let past = (was.tree_hash != approval.tree_hash).then(|| version_of(&was));
            history = was.history.unwrap_or_default();
            history.extend(past);
        }
        let install = Install {
            id: approval.id,
            source: Source::Github,
            repo: Some(approval.repo),
            sha: Some(approval.sha),
            subpath: Some(approval.subpath),
            r#ref: Some(approval.r#ref),
            tree_hash: approval.tree_hash,
            review: Review::Reviewed,
            active,
            history: Some(history).filter(|history| !history.is_empty()),
        };
        self.write(&in_order(all, install.clone()))?;
        Ok(install)
    }

    /// Checks each skill installed from GitHub for a newer commit on the ref it was installed from, only when the person
    /// asks, that changed the skill's files. A newer one is staged and returned as a card to review; the installed version
    /// stays active until approved. One that can't be checked says so on its own, and the rest are checked.
    pub async fn check_updates(&self, github: &GitHub) -> Result<Vec<UpdateCheck>, SkillError> {
        let installs = on_disk(self, |store| Ok(store.installs()?)).await?;
        let mut checks = Vec::new();
        for install in installs {
            let (Source::Github, Some(repo), Some(subpath)) =
                (install.source, &install.repo, &install.subpath)
            else {
                continue;
            };
            let named = install.r#ref.as_ref().or(install.sha.as_ref());
            let source = SkillSource {
                repo: repo.clone(),
                subpath: subpath.clone(),
                r#ref: named.map_or("HEAD", String::as_str).to_owned(),
            };
            let id = install.id.clone();
            checks.push(match self.updated(github, &install, &source).await {
                Ok(check) => check,
                Err(SkillError::Refused(error)) => UpdateCheck::Failed {
                    id,
                    error,
                    unexpected: None,
                },
                Err(SkillError::Store(failed)) => UpdateCheck::Failed {
                    id,
                    error: "Althar couldn't check it. Its log has the details.".to_owned(),
                    unexpected: Some(failed),
                },
            });
        }
        Ok(checks)
    }

    async fn updated(
        &self,
        github: &GitHub,
        install: &Install,
        source: &SkillSource,
    ) -> Result<UpdateCheck, SkillError> {
        let id = install.id.clone();
        let sha = github.resolve_ref(&source.repo, &source.r#ref).await?;
        if install.sha.as_ref() == Some(&sha) {
            return Ok(UpdateCheck::Current { id, sha });
        }
        // A newer commit that left the skill's own files as they were is no update: there is nothing to review.
        let card = Box::new(self.stage(github, source).await?);
        Ok(match card.tree_hash == install.tree_hash {
            true => UpdateCheck::Current { id, sha },
            false => UpdateCheck::Available { id, card },
        })
    }

    /// Puts an install back to the version it had before its last update. The newer version stays stored.
    pub fn roll_back(&self, id: &str) -> Result<Install, SkillError> {
        let _changing = self.changing();
        let all = self.installs()?;
        let was = install_of(&all, id);
        let back = was.and_then(|mut was| {
            let mut history = was.history.take().unwrap_or_default();
            let previous = history.pop()?;
            Some((was, previous, history))
        });
        let Some((was, previous, history)) = back else {
            let why = "has no earlier version to go back to";
            return Err(refused(format!("{id} {why}")));
        };
        self.read(&previous.tree_hash)?;
        let Past {
            tree_hash,
            sha,
            source,
            repo,
            subpath,
            r#ref,
            review,
        } = previous;
        // An entry that says where it was from is put back whole; one without is from the source the install has now.
        let (repo, subpath, r#ref) = match source {
            Some(_) => (repo, subpath, r#ref),
            None => (was.repo, was.subpath, was.r#ref),
        };
        let restored = Install {
            id: was.id,
            source: source.unwrap_or(was.source),
            repo,
            sha,
            subpath,
            r#ref,
            tree_hash,
            review: review.unwrap_or(was.review),
            active: was.active,
            history: Some(history).filter(|history| !history.is_empty()),
        };
        self.write(&in_order(all, restored.clone()))?;
        Ok(restored)
    }

    /// Turns an install on or off for later runs. One never reviewed cannot be turned on.
    pub fn set_active(&self, id: &str, active: bool) -> Result<Install, SkillError> {
        let _changing = self.changing();
        let all = self.installs()?;
        let Some(was) = install_of(&all, id) else {
            return Err(refused(format!("{id} is not installed")));
        };
        if active && was.review == Review::NotReviewed {
            let why = "hasn't been reviewed, so it can't be turned on";
            return Err(refused(format!("{id} {why}")));
        }
        let install = Install { active, ..was };
        self.write(&in_order(all, install.clone()))?;
        Ok(install)
    }

    /// Removes an install from later runs, and says what it was; nothing where none is installed. Its stored versions are
    /// kept.
    pub fn uninstall(&self, id: &str) -> Result<Option<Install>, SkillError> {
        let _changing = self.changing();
        let mut all = self.installs()?;
        let Some(was) = install_of(&all, id) else {
            return Ok(None);
        };
        all.retain(|install| install.id != id);
        self.write(&all)?;
        Ok(Some(was))
    }
}
