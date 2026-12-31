//! A folder set up again as an agent asks (`install_dependencies`, packages/runtime/src/workspace/launches/setups.ts): a
//! task's worktrees, or the coordinator's copies of the project's repositories. Only the setup runs, as it did as the folder
//! was made, and never a command the agent names.

use std::path::{Path, PathBuf};

use althar_kit::background::Scope;
use althar_kit::js;
use althar_record::Writing;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Lane, ReadError};
use rusqlite::Connection;

use super::told::{Told, how_it_failed};
use super::{Kept, SetUp, Setups, Unset, on_a_worker};
use crate::projects::on_disk;
use crate::scratch::{BuildsAs, become_task, builds_as};
use crate::task_kinds::ASIDE_BUILDS;
use crate::worktrees::coordinator_folder::coordinator_folder_at;

/// Why an agent's setup, or its recording, isn't done.
#[derive(Debug)]
pub enum NotSetUp {
    /// Refused, in words for the agent.
    Refused(String),
    Act(ActError),
}

impl<E: Into<ActError>> From<E> for NotSetUp {
    fn from(error: E) -> Self {
        Self::Act(error.into())
    }
}

pub(super) fn refused<T>(words: impl Into<String>) -> Result<T, NotSetUp> {
    Err(NotSetUp::Refused(words.into()))
}

/// What an agent's folder is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Folder {
    /// A task's own.
    Worktree,
    /// The person's own checkout, a Local task's: set up again only when its lead asks.
    Checkout,
    /// A copy of the coordinator's.
    Copy,
}

impl Folder {
    fn word(self) -> &'static str {
        match self {
            Self::Worktree => "worktree",
            Self::Checkout => "checkout",
            Self::Copy => "copy",
        }
    }

    /// Where how its setup went is kept.
    fn kept(self) -> Kept {
        match self {
            Self::Worktree => Kept::OnItsFolder,
            Self::Checkout | Self::Copy => Kept::Nowhere,
        }
    }
}

/// A folder of a repository an agent works in, set up already or not.
pub(super) struct Again {
    pub unset: Unset,
    pub binding_id: String,
    binding_slug: String,
    pub folder: Folder,
}

/// The names of these repositories.
pub(super) fn names_of(all: &[Again]) -> String {
    let names: Vec<&str> = all.iter().map(|one| one.unset.name.as_str()).collect();
    names.join(", ")
}

/// Of these, the ones of the repository named, by its name or its slug: refused, `whose` said, where none is.
fn only(all: Vec<Again>, named: Option<&str>, whose: &str) -> Result<Vec<Again>, NotSetUp> {
    let Some(named) = named else {
        return Ok(all);
    };
    let wanted = js::trim(named).to_lowercase();
    let is_it = |one: &Again| one.unset.name.to_lowercase() == wanted || one.binding_slug == wanted;
    if !all.iter().any(is_it) {
        let there = match all.is_empty() {
            true => "none".to_owned(),
            false => names_of(&all),
        };
        return refused(format!(
            "{whose} called {named}. Its repositories: {there}."
        ));
    }
    Ok(all.into_iter().filter(is_it).collect())
}

/// The task's worktrees here a lead can set up again; set up already or not.
fn worktrees_of(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
) -> Result<Vec<Again>, ReadError> {
    rows(
        connection,
        "SELECT w.id, w.project_id, t.id, w.path, b.folder, b.display_name, b.run_setup, b.recorded_setup,
          (SELECT l.path FROM repository_locations l WHERE l.binding_id = b.id AND l.device_id = ?2),
          b.id, b.slug, w.kind IS 'checkout'
        FROM folders w
        JOIN repository_bindings b ON b.id = w.binding_id
        JOIN threads t ON t.task_id = w.task_id AND t.kind = 'task'
        WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.state = 'ready' AND w.access = 'write'
          AND (w.kind IS NULL OR w.kind = 'checkout')
        ORDER BY b.created_at, b.rowid",
        [task_id, device_id],
        |row| {
            Ok(Again {
                unset: Unset {
                    id: row.get(0)?,
                    project_id: row.get(1)?,
                    thread_id: row.get(2)?,
                    worktree: PathBuf::from(row.get::<_, String>(3)?),
                    within: row.get(4)?,
                    name: row.get(5)?,
                    kept: row.get(6)?,
                    recorded: row.get(7)?,
                    checkout: row.get::<_, Option<String>>(8)?.map(PathBuf::from),
                },
                binding_id: row.get(9)?,
                binding_slug: row.get(10)?,
                folder: match row.get(11)? {
                    true => Folder::Checkout,
                    false => Folder::Worktree,
                },
            })
        },
    )
}

/// The coordinator's copies of the project's repositories (ADR-058), to set up as a worktree is: where its folder keeps
/// them. The copies themselves are made for each of its turns.
fn copies_of(
    connection: &Connection,
    device_id: &str,
    worktree_root: &Path,
    (project_id, thread_id): (&str, &str),
) -> Result<Vec<Again>, ReadError> {
    let slug = "SELECT slug FROM projects WHERE id = ?1";
    let slug: Option<String> = first(connection, slug, [project_id], |row| row.get(0))?;
    let Some(slug) = slug else {
        return Ok(Vec::new());
    };
    let folder = coordinator_folder_at(worktree_root, &slug);
    rows(
        connection,
        "SELECT b.id, b.folder, b.display_name, b.run_setup, b.recorded_setup, b.slug,
          (SELECT l.path FROM repository_locations l WHERE l.binding_id = b.id AND l.device_id = ?2)
        FROM repository_bindings b WHERE b.project_id = ?1 AND b.detached_at IS NULL
        ORDER BY b.created_at, b.rowid",
        [project_id, device_id],
        |row| {
            let binding_slug: String = row.get(5)?;
            let worktree = folder.join(&binding_slug);
            Ok(Again {
                unset: Unset {
                    // One at a time in a copy, as in a worktree, by where it is.
                    id: format!("copy:{}", worktree.to_string_lossy()),
                    project_id: project_id.to_owned(),
                    thread_id: thread_id.to_owned(),
                    worktree,
                    within: row.get(1)?,
                    name: row.get(2)?,
                    kept: row.get(3)?,
                    recorded: row.get(4)?,
                    checkout: row.get::<_, Option<String>>(6)?.map(PathBuf::from),
                },
                binding_id: row.get(0)?,
                binding_slug,
                folder: Folder::Copy,
            })
        },
    )
}

/// How a setup an agent asked for went, in words for it, with the end of what it printed either way; none where it was
/// stopped.
fn said_of(name: &str, several: bool, ran: Option<SetUp>, folder: Folder) -> String {
    let word = folder.word();
    let place = match several {
        true => format!("{name}'s {word}"),
        false => format!("the {word}"),
    };
    let ran = ran.and_then(|ran| ran.command.clone().map(|command| (command, ran)));
    let Some((command, ran)) = ran else {
        let of = if several { name } else { "The repository" };
        let own = match folder {
            Folder::Checkout => "",
            _ => {
                " If it needs one, get the folder ready yourself and record what worked with record_setup."
            }
        };
        return format!(
            "{of} has no setup recorded, and nothing Althar can tell to install: there is no lockfile or manifest it knows.{own}"
        );
    };
    let told = Told {
        command: Some(command.clone()),
        code: ran.code,
        timed_out: ran.timed_out,
        missing: ran.missing,
        ..Told::default()
    };
    let ended = how_it_failed(&told).unwrap_or_else(|| "it went through".to_owned());
    let printed = ran.last.map_or_else(String::new, |printed| {
        format!(" The end of what it printed:\n```\n{printed}\n```")
    });
    format!("Althar ran `{command}` in {place}, outside your sandbox, and {ended}.{printed}")
}

impl Setups {
    /// The task's worktrees here, the repository named alone, for its lead.
    pub(super) async fn again_of(
        &self,
        task_id: &str,
        named: Option<&str>,
    ) -> Result<Vec<Again>, NotSetUp> {
        let (device_id, task_id) = (self.0.instance.device_id.clone(), task_id.to_owned());
        let read = move |connection: &Connection| worktrees_of(connection, &device_id, &task_id);
        let all = self.0.reads.run(Lane::Background, read).await?;
        only(all, named, "This task has no worktree of a repository")
    }

    /// Whether the task works on a worker.
    pub async fn works_away(&self, task_id: &str) -> Result<bool, ReadError> {
        let task_id = task_id.to_owned();
        let read = move |connection: &Connection| on_a_worker(connection, &task_id);
        self.0.reads.run(Lane::Background, read).await
    }

    /// Sets a folder up again, one at a time in it: one being set up as it was made is waited for, then this runs after it.
    /// How it went; none where the folder's going stopped it.
    async fn again(&self, one: Again) -> Result<Option<SetUp>, ActError> {
        let inner = self.0.clone();
        let work = async move {
            let (id, kept) = (one.unset.id.clone(), one.folder.kept());
            let setting = async |stops: &Scope| inner.set_up(one.unset, stops, kept).await;
            let set = inner.setting_up.set_up(&id, &inner.scope, setting).await;
            set.transpose().map(Option::flatten)
        };
        // Althar's own work, as a setup is as the folder is made: an agent that leaves doesn't cut it short.
        let (background, scope) = (&self.0.background, &self.0.scope);
        let done = background.finish("Setups.again", scope, work).join().await;
        done.done().unwrap_or(Ok(None))
    }

    /// Sets a task's worktrees up again, or the one named, for its lead: how each went, in words for it.
    pub async fn install_for_lead(
        &self,
        task_id: &str,
        named: Option<&str>,
    ) -> Result<String, NotSetUp> {
        let id = task_id.to_owned();
        let read = move |connection: &Connection| builds_as(connection, &id);
        if self.0.reads.run(Lane::Background, read).await? == BuildsAs::Never {
            return refused(ASIDE_BUILDS);
        }
        if self.works_away(task_id).await? {
            return refused("This task’s setup runs on its worker before the agent starts.");
        }
        let all = self.again_of(task_id, named).await?;
        if all.is_empty() {
            return refused(
                "The task's worktree isn't on this computer, so Althar can't set it up. Tell the person.",
            );
        }
        let (instance, id) = (self.0.instance.clone(), task_id.to_owned());
        let becomes = move |writing: &Writing<'_>| become_task(writing, &instance, &id);
        self.0.ledger.write(None, becomes).await?;
        let several = all.len() > 1;
        let mut said = Vec::new();
        for one in all {
            let (name, folder) = (one.unset.name.clone(), one.folder);
            let Some(ran) = self.again(one).await? else {
                return refused(format!(
                    "{name}'s folder is going, so Althar stopped its setup. Tell the person."
                ));
            };
            said.push(said_of(&name, several, Some(ran), folder));
        }
        Ok(said.join("\n\n"))
    }

    /// Sets the coordinator's copies up, or the one named, for it, with nothing kept of it: they are made again for each of
    /// its turns.
    pub async fn install_for_coordinator(
        &self,
        worktree_root: &Path,
        (project_id, thread_id): (&str, &str),
        named: Option<&str>,
    ) -> Result<String, NotSetUp> {
        let (device_id, root) = (self.0.instance.device_id.clone(), worktree_root.to_owned());
        let (project_id, thread_id) = (project_id.to_owned(), thread_id.to_owned());
        let read = move |connection: &Connection| {
            copies_of(connection, &device_id, &root, (&project_id, &thread_id))
        };
        let all = self.0.reads.run(Lane::Background, read).await?;
        let all = only(all, named, "The project has no repository")?;
        if all.is_empty() {
            return refused("The project has no repository on this computer to set up.");
        }
        // Made as its turn starts: outside one, there is nothing to set up yet.
        let looked = on_disk(move || {
            let away = all.iter().filter(|one| !one.unset.worktree.exists());
            let away: Vec<String> = away.map(|one| one.unset.name.clone()).collect();
            (all, away)
        });
        let (all, away) = looked.await?;
        if !away.is_empty() {
            return refused(format!(
                "Your copy of {} isn't on this computer: your copies are made as each of your turns starts.",
                away.join(" and ")
            ));
        }
        let several = all.len() > 1;
        let mut said = Vec::new();
        for one in all {
            let name = one.unset.name.clone();
            let ran = self.again(one).await?;
            said.push(said_of(&name, several, ran, Folder::Copy));
        }
        Ok(said.join("\n\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ran(code: Option<i64>, last: Option<&str>) -> SetUp {
        SetUp {
            command: Some("bun install".to_owned()),
            code,
            started: Some(true),
            last: last.map(str::to_owned),
            ..SetUp::nothing(String::new())
        }
    }

    #[test]
    fn says_how_each_went() {
        assert_eq!(
            said_of(
                "ledger",
                false,
                Some(ran(Some(0), Some("done"))),
                Folder::Worktree
            ),
            "Althar ran `bun install` in the worktree, outside your sandbox, and it went through. The end of what it printed:\n```\ndone\n```"
        );
        assert_eq!(
            said_of("ledger", true, Some(ran(Some(3), None)), Folder::Copy),
            "Althar ran `bun install` in ledger's copy, outside your sandbox, and it failed with exit code 3."
        );
        let nothing = || Some(SetUp::nothing(String::new()));
        assert_eq!(
            said_of("ledger", true, nothing(), Folder::Checkout),
            "ledger has no setup recorded, and nothing Althar can tell to install: there is no lockfile or manifest it knows."
        );
        assert!(
            said_of("ledger", false, None, Folder::Copy)
                .ends_with("record what worked with record_setup.")
        );
    }
}
