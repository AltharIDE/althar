//! One run's own copy of the skills it is given.

use std::path::{Component, Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use althar_kit::files::real_path;
use althar_kit::js::Pattern;
use serde::Serialize;

use crate::errors::{StoreFailed, doing};
use crate::skill::{is_name, looks_executable};
use crate::store::trees::{lock_tree, remove_tree, write_file};
use crate::store::{Listed, SkillStore, is_tree_hash};

/// A skill chosen for a run: its id, the stored version to use, and what it needs of the agent.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Chosen {
    pub id: String,
    pub tree_hash: String,
    pub needs: Vec<String>,
}

/// How a run's folder is laid out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    /// `<agent>/<id>/…`.
    #[default]
    Plain,
    /// A local plugin Claude Code loads for the session alone (`plugins: [{ type: 'local', path }]`),
    /// `<agent>/plugin/skills/<id>/…` with a manifest that names no hooks, commands, agents or servers, so nothing is
    /// written to the person's Claude home or a repository.
    ClaudePlugin,
    /// `<agent>/.agents/skills/<id>/…`, the Agent Skills folder Codex looks for in each of a session's added directories, so
    /// the folder is handed to it as one.
    Agents,
}

/// What a run's copy is made of.
#[derive(Clone, Copy, Debug)]
pub struct Run<'a> {
    pub id: &'a str,
    pub agent: &'a str,
    pub selected: &'a [Chosen],
    /// What the agent can do, for the skills that need something of it.
    pub capabilities: &'a [String],
    /// The run's repositories and worktrees: the store is refused inside any of them.
    pub keep_out_of: &'a [PathBuf],
    pub layout: Layout,
}

/// A skill left out because the agent lacks a capability it needs; shown as a parity difference, not hidden.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Omitted {
    pub id: String,
    pub missing: Vec<String>,
}

/// A skill left out of a run, and why it couldn't be read. It costs the others nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Damaged {
    pub id: String,
    pub why: String,
}

/// A run's copy, laid out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Projected {
    pub folder: PathBuf,
    pub projected: Vec<String>,
    pub omitted: Vec<Omitted>,
    /// Skills left out because their stored files don't read, or aren't the ones that were kept.
    pub damaged: Vec<Damaged>,
}

/// A path with links followed in its deepest existing part, so an alias cannot hide an overlap.
fn canonical(path: &Path) -> std::io::Result<PathBuf> {
    let mut plain = PathBuf::new();
    for part in std::path::absolute(path)?.components() {
        match part {
            Component::ParentDir => drop(plain.pop()),
            part => plain.push(part),
        }
    }
    let real = plain
        .ancestors()
        .find_map(|at| Some((at, real_path(at).ok()?)));
    Ok(match real {
        Some((at, real)) => match plain.strip_prefix(at) {
            Ok(rest) if rest.as_os_str().is_empty() => real,
            Ok(rest) => real.join(rest),
            Err(_) => plain,
        },
        None => plain,
    })
}

fn is_safe_name(name: &str) -> bool {
    static SAFE: LazyLock<Pattern> = LazyLock::new(|| Pattern::new(r"^[\w.-]+$"));
    SAFE.test(name) && name != "." && name != ".."
}

fn failed(why: impl Into<String>) -> StoreFailed {
    StoreFailed(why.into())
}

impl SkillStore {
    /// The skills a run is given: the active installs. An install whose record doesn't read is given to no run, and costs
    /// the others nothing.
    pub fn active(&self) -> Result<Vec<Chosen>, StoreFailed> {
        let chosen = |one: Listed| match one {
            Listed::Install(install) if install.active => Some(Chosen {
                id: install.id,
                tree_hash: install.tree_hash,
                needs: Vec::new(),
            }),
            _ => None,
        };
        Ok(self.listed()?.into_iter().filter_map(chosen).collect())
    }

    /// Lays one run's chosen skills out for one agent, as read-only copies under `runs/<run-id>/<agent>/`, folders and files
    /// alike. The copy is Althar's, outside every project: a store inside any of `keep_out_of` is refused, so a mistaken
    /// path cannot put skill files in a checkout. Which folder an agent reads this from is the adapter's job.
    pub fn project(&self, run: &Run<'_>) -> Result<Projected, StoreFailed> {
        if !is_safe_name(run.id) || !is_safe_name(run.agent) {
            return Err(failed("unsafe run or agent name"));
        }
        let base = self.root().join("runs").join(run.id).join(run.agent);
        let folder = match run.layout {
            Layout::ClaudePlugin => base.join("plugin"),
            Layout::Plain | Layout::Agents => base.clone(),
        };
        let skills = match run.layout {
            Layout::ClaudePlugin => folder.join("skills"),
            Layout::Agents => folder.join(".agents").join("skills"),
            Layout::Plain => folder.clone(),
        };
        kept_out(&base, run.keep_out_of)?;
        for (at, chosen) in run.selected.iter().enumerate() {
            let id = &chosen.id;
            if run.selected.iter().take(at).any(|other| other.id == *id) {
                return Err(failed(format!("the skill {id} is selected twice")));
            }
            if !is_tree_hash(&chosen.tree_hash) {
                return Err(failed(format!("the skill {id} has no valid tree hash")));
            }
        }
        lock(&self.laid).insert(run.id.to_owned());
        // A copy laid out before is read-only, folders too: opened up first, so it can be replaced.
        remove_tree(&base)?;
        std::fs::create_dir_all(&skills).map_err(doing("making the run folder"))?;
        if run.layout == Layout::ClaudePlugin {
            const MANIFEST: &str = "{\n  \"name\": \"althar\",\n  \"description\": \"Skills Althar selected for this run\",\n  \"version\": \"0.0.0\"\n}\n";
            write_file(
                &folder,
                ".claude-plugin/plugin.json",
                MANIFEST.as_bytes(),
                false,
            )
            .map_err(doing("writing the plugin manifest"))?;
        }
        let (mut projected, mut omitted, mut damaged) = (Vec::new(), Vec::new(), Vec::new());
        for skill in run.selected {
            let id = &skill.id;
            if !is_name(id) {
                return Err(failed(format!("unsafe skill id: {id}")));
            }
            let mut missing = skill.needs.clone();
            missing.retain(|need| !run.capabilities.contains(need));
            if !missing.is_empty() {
                omitted.push(Omitted {
                    id: id.clone(),
                    missing,
                });
                continue;
            }
            let files = match self.read(&skill.tree_hash) {
                Ok(files) => files,
                Err(StoreFailed(why)) => {
                    let id = id.clone();
                    damaged.push(Damaged { id, why });
                    continue;
                }
            };
            let at = skills.join(id);
            files
                .iter()
                .try_for_each(|(path, bytes)| write_file(&at, path, bytes, looks_executable(path)))
                .map_err(doing(format_args!("copying {id}")))?;
            projected.push(id.clone());
        }
        lock_tree(&base)?;
        Ok(Projected {
            folder,
            projected,
            omitted,
            damaged,
        })
    }

    /// Removes a finished run's copy, its read-only folders opened up first.
    pub fn release(&self, run: &str) -> Result<(), StoreFailed> {
        if !is_safe_name(run) {
            return Err(failed("unsafe run name"));
        }
        remove_tree(&self.root().join("runs").join(run))?;
        lock(&self.laid).remove(run);
        Ok(())
    }

    /// Removes the copies of runs that are over: those an Althar before this one laid out, which stopped before it could.
    /// One that can't be removed is said, once the others are.
    pub fn sweep(&self) -> Result<(), StoreFailed> {
        let runs = self.root().join("runs");
        let entries = match std::fs::read_dir(&runs) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            entries => entries.map_err(doing("reading the runs' folder"))?,
        };
        let mut left = Ok(());
        for entry in entries.flatten() {
            // Held as it goes, so no run is laid out as its old copy is taken away.
            let laid = lock(&self.laid);
            if !laid.contains(&*entry.file_name().to_string_lossy()) {
                left = left.and(remove_tree(&entry.path()));
            }
        }
        left
    }
}

fn lock<T>(held: &Mutex<T>) -> MutexGuard<'_, T> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Refuses a run's folder inside a repository, or one with a repository inside it.
fn kept_out(base: &Path, repositories: &[PathBuf]) -> Result<(), StoreFailed> {
    let place = canonical(base).map_err(doing("resolving the run folder"))?;
    for repository in repositories {
        let there = canonical(repository).map_err(doing("resolving a repository"))?;
        let (base, repository) = (base.display(), repository.display());
        if place.starts_with(&there) {
            let why = format!("{base} is inside the repository {repository}");
            return Err(failed(why));
        }
        if there.starts_with(&place) {
            let why =
                format!("the repository {repository} is inside {base}, which is removed first");
            return Err(failed(why));
        }
    }
    Ok(())
}
