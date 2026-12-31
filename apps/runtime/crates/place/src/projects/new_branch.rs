//! A branch the person makes from a branch list (packages/runtime/src/workspace/projects/newBranch.ts; ADR-093): Run's, the
//! plan card's or Work toward's, by typing a name it doesn't have. It is made on the code host, on the remote the
//! repository's tasks start from (a fork's upstream, where its work goes there), from that remote's default branch, pushed
//! by Althar with its own sign-in. It is never forced: only where the host has no such branch as it takes the push (an empty
//! lease). A branch there already, which the list didn't have because this computer hadn't fetched it, is left as it is and
//! is the one the person gets.

use std::path::Path;

use althar_domain::ChangeTarget;
use althar_git::redact::redacted;
use althar_git::remotes::{BranchOn, PUSHED, Push, Which};
use althar_kit::errors::{BranchRefusedWhy, ErrorCode};
use althar_kit::js;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Instance, ReadError};
use rusqlite::Connection;

use super::Projects;
use crate::connections::{ConnectionError, Connections};
use crate::connections::{HostOf, git_target};
use crate::starts_from::start_of;

/// Why it wasn't made, with what its words name.
#[derive(Default)]
struct About {
    repository: Option<String>,
    branch: Option<String>,
    r#where: Option<String>,
    said: Option<String>,
}

fn refused(why: BranchRefusedWhy, about: About) -> ConnectionError {
    let About {
        repository,
        branch,
        r#where,
        said,
    } = about;
    ActError::from(ErrorCode::BranchRefused {
        why,
        repository,
        branch,
        r#where,
        said,
    })
    .into()
}

struct Bound {
    name: String,
    path: Option<String>,
    base: Option<String>,
    change_target: Option<ChangeTarget>,
}

fn bound(
    connection: &Connection,
    instance: &Instance,
    (project_id, repository_id): (&str, &str),
) -> Result<Bound, ReadError> {
    let found = first(
        connection,
        "SELECT b.display_name, l.path, b.default_base_ref, b.change_target FROM repository_bindings b
        LEFT JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?1
        WHERE b.id = ?2 AND b.project_id = ?3 AND b.detached_at IS NULL",
        [&instance.device_id, repository_id, project_id],
        |row| {
            let target: Option<String> = row.get(3)?;
            Ok(Bound {
                name: row.get(0)?,
                path: row.get(1)?,
                base: row.get(2)?,
                change_target: target.as_deref().and_then(ChangeTarget::from_word),
            })
        },
    )?;
    found.ok_or_else(|| ReadError::not_found("repository", repository_id))
}

impl Projects {
    /// Makes a branch on the host of a repository of the project's: its name as made.
    pub async fn make_branch(
        &self,
        connections: &Connections,
        project_id: &str,
        repository_id: &str,
        asked: &str,
    ) -> Result<String, ConnectionError> {
        let git = &self.git;
        let (project, repository) = (project_id.to_owned(), repository_id.to_owned());
        let read = move |connection: &Connection, instance: &Instance| {
            bound(connection, instance, (&project, &repository))
        };
        let binding = self.read(read).await?;
        let named = || Some(binding.name.clone());
        let Some(clone) = &binding.path else {
            let about = About {
                repository: named(),
                ..About::default()
            };
            return Err(refused(BranchRefusedWhy::NoClone, about));
        };
        let clone = Path::new(clone);
        let asked = js::trim(asked);
        let branch = asked.strip_prefix("refs/heads/").unwrap_or(asked);
        let format = ["check-ref-format", "--branch", branch];
        let reads = git.outcome(clone, format).await.code == 0;
        if branch.is_empty() || branch.starts_with('-') || !reads {
            let about = About {
                branch: Some(asked.to_owned()),
                ..About::default()
            };
            return Err(refused(BranchRefusedWhy::BadName, about));
        }

        let (base, target) = (binding.base.as_deref(), binding.change_target);
        let start = start_of(git, clone, base, target, None).await;
        let remotes = git.named_remotes(clone, Which::Fetch).await;
        let remotes = remotes.unwrap_or_default().into_iter();
        let url = { remotes }.find(|one| one.name == start.remote);
        let found = match url {
            None => None,
            Some(remote) => {
                let remotes = [remote.url];
                let found = connections.host_of(&remotes, HostOf::default());
                found.await.ok().flatten()
            }
        };
        let Some(found) = found else {
            let about = About {
                repository: named(),
                ..About::default()
            };
            return Err(refused(BranchRefusedWhy::NotConnected, about));
        };
        let host = found.host.as_ref();
        let place = found.path.join("/");
        let r#where = || Some(place.clone());
        let reached = async {
            let repository = host.repository(&found.path).await?;
            host.push_target(&repository).await
        };
        let target = reached.await.map(git_target).map_err(|error| {
            tracing::debug!(%error, "A repository's host didn't answer for a new branch");
            let about = About {
                r#where: r#where(),
                ..About::default()
            };
            refused(BranchRefusedWhy::Unreachable, about)
        })?;

        let there = match git.branch_on(clone, &target, branch).await {
            BranchOn::At(commit) => Some(commit),
            BranchOn::NotThere => None,
            BranchOn::Unasked => {
                let about = About {
                    r#where: r#where(),
                    ..About::default()
                };
                return Err(refused(BranchRefusedWhy::BranchesUnread, about));
            }
        };
        let held = format!("refs/althar/start/{branch}");
        let let_go = async || {
            let _ = git.git(clone, ["update-ref", "-d", &held]).await;
        };
        // From the default branch as the host has it now; or the one there already, which the person gets.
        let from = if there.is_none() { &start.base } else { branch };
        let Some(starts) = git.fetch_into(clone, &target, from, &held).await else {
            let about = About {
                branch: Some(from.to_owned()),
                r#where: r#where(),
                ..About::default()
            };
            return Err(refused(BranchRefusedWhy::Unread, about));
        };
        let at = match there {
            Some(there) => there,
            None => {
                let push = Push {
                    commit: Some(&starts),
                    lease: Some(""),
                    onto: None,
                };
                match git.push_to(clone, &target, branch, push).await {
                    Ok(_) => {
                        let pushed = format!("{PUSHED}{branch}");
                        let _ = git.git(clone, ["update-ref", "-d", &pushed]).await;
                        starts
                    }
                    Err(failed) => {
                        // Refused: by one made there meanwhile, left as it is and the person's now, where the host has it;
                        // otherwise, as a hook or the host's rules refusing it, said as git said it.
                        let stderr = js::trim(&failed.stderr);
                        let said = if stderr.is_empty() {
                            redacted(&failed.to_string())
                        } else {
                            redacted(stderr)
                        };
                        let_go().await;
                        let Some(made) = git.fetch_into(clone, &target, branch, &held).await else {
                            let_go().await;
                            let about = About {
                                r#where: r#where(),
                                said: Some(said),
                                ..About::default()
                            };
                            return Err(refused(BranchRefusedWhy::NotTaken, about));
                        };
                        made
                    }
                }
            }
        };
        let_go().await;
        // Fetched, so the branch lists have it and Work toward finds it there; where the remote can't be fetched as the
        // person's git reaches it, the branch where Althar saw it there last.
        if !git.fetch_branch(clone, branch, &start.remote).await {
            let seen = format!("refs/remotes/{}/{branch}", start.remote);
            let _ = git.git(clone, ["update-ref", &seen, &at]).await;
        }
        Ok(branch.to_owned())
    }
}
