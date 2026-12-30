//! Whether a task's conflict is its lead's to resolve now, unasked (`askable`, packages/runtime/src/workflow/conflicts/
//! changeConflicts.ts).

use std::path::Path;

use althar_domain::TaskState;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_rt_store::ReadError;
use althar_rt_store::reads::first;

use super::turns::Listening;
use crate::conflicts::rounds::worktree_of;
use crate::failed::Failed;

/// Why a conflict is the person's though Althar would have asked, as its card says it.
const OFF_FOR_TASK: &str = "“Resolve conflicts automatically” is off for this task.";
const OFF_FOR_PROJECT: &str =
    "“Resolve merge conflicts automatically” is off in the project’s settings.";

/// How a round that ended as Althar stopped failed.
const STOPPED_MIDWAY: &str = "Althar stopped while the lead was resolving it.";

/// What a task's conflict waits for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Askable {
    /// Its lead can be asked.
    Yes,
    /// The task isn't one a lead is on.
    Off,
    /// A round of its lead's is under way.
    Resolving,
    /// One waits for the checks of the merge it pushed.
    Checking,
    /// Its lead couldn't resolve it, and nothing moved since.
    Handed,
    /// The person's, for this; `shown` where its card says so, `off` where they turned it off.
    Why {
        why: &'static str,
        shown: bool,
        off: bool,
    },
}

/// How it is asked: as the person's Resolve now, past the rules, a stop and a round handed back; and where what it conflicts with
/// is now, where that is known.
#[derive(Clone, Copy, Default)]
pub(super) struct Asking<'a> {
    pub force: bool,
    pub targets: Option<&'a [String]>,
}

/// A task as the question reads it.
struct Task {
    project_id: String,
    state: String,
    resolves: Option<bool>,
    thread_id: Option<String>,
    /// How its last run stands.
    run: Option<String>,
}

/// Its last round.
struct Latest {
    id: String,
    url: Option<String>,
    state: String,
    conflicts: String,
    ended: Option<String>,
    failure: Option<String>,
}

fn task_of(connection: &Connection, task_id: &str) -> Result<Option<Task>, ReadError> {
    first(
        connection,
        "SELECT k.project_id, k.state, k.resolve_conflicts,
              (SELECT id FROM threads WHERE task_id = k.id AND kind = 'task' LIMIT 1) AS thread_id,
              (SELECT state FROM runs WHERE task_id = k.id ORDER BY created_at DESC, rowid DESC LIMIT 1) AS run
            FROM tasks k WHERE k.id = ?1",
        [task_id],
        |row| {
            let resolves: Option<i64> = row.get(2)?;
            Ok(Task {
                project_id: row.get(0)?,
                state: row.get(1)?,
                resolves: resolves.map(|resolves| resolves != 0),
                thread_id: row.get(3)?,
                run: row.get(4)?,
            })
        },
    )
}

fn latest_of(connection: &Connection, task_id: &str) -> Result<Option<Latest>, ReadError> {
    first(
        connection,
        "SELECT id, pull_request_url AS url, state, conflicts, ended, failure FROM conflict_resolutions WHERE task_id = ?1
            ORDER BY created_at DESC, rowid DESC LIMIT 1",
        [task_id],
        |row| {
            Ok(Latest {
                id: row.get(0)?,
                url: row.get(1)?,
                state: row.get(2)?,
                conflicts: row.get(3)?,
                ended: row.get(4)?,
                failure: row.get(5)?,
            })
        },
    )
}

impl Latest {
    /// Of each repository in `kept`, its slug and its `field`.
    fn pairs(&self, kept: &str, field: &str) -> Result<Vec<(String, String)>, ReadError> {
        let unread =
            || ReadError::unreadable(format!("the round {}", self.id), "not as it is kept");
        let Ok(Json::List(all)) = Json::parse(kept) else {
            return Err(unread());
        };
        let of = |one: &Json| {
            let named = one.text_of("repository")?.to_owned();
            Some((named, one.text_of(field)?.to_owned()))
        };
        all.iter().map(|one| of(one).ok_or_else(unread)).collect()
    }

    fn targets(&self) -> Result<Vec<(String, String)>, ReadError> {
        self.pairs(&self.conflicts, "target")
    }
}

impl Listening {
    /// Whether a conflict is the lead's to resolve now, unasked: the task says so, or its project does where the task says
    /// nothing, as both do unless the person turned it off; the task is open, its lead idle, and no round is under way. One
    /// waiting on the checks of the merge it pushed is under way, unless the branch it merged has moved on and conflicts again
    /// (`targets`). A run that ended otherwise than succeeded, failed or cancelled, leaves its lead idle all the same. Not while
    /// its run still goes, nor where the person stopped it, where starting its lead would go against them. One the lead couldn't
    /// resolve stays the person's while its branches are as it left them and what they conflicted with is where it was. Forced,
    /// neither the rules, a stop nor a round handed back holds it.
    pub(super) async fn askable(
        &self,
        task_id: &str,
        url: Option<&str>,
        how: Asking<'_>,
    ) -> Result<Askable, Failed> {
        let id = task_id.to_owned();
        let read = self
            .read(move |connection| Ok((task_of(connection, &id)?, latest_of(connection, &id)?)));
        let (Some(task), latest) = read.await? else {
            return Ok(Askable::Off);
        };
        if task.state != TaskState::Open.as_str() {
            return Ok(Askable::Off);
        }
        let waits = |why, shown| {
            Ok(Askable::Why {
                why,
                shown,
                off: false,
            })
        };
        // Turned off, it is the person's, and its card says why, with Resolve now beside it.
        if !how.force {
            let rules = self.policies.current(&task.project_id).await?.rules;
            if !rules.resolves_conflicts_for(task.resolves) {
                let off = match task.resolves {
                    Some(false) => OFF_FOR_TASK,
                    _ => OFF_FOR_PROJECT,
                };
                return Ok(Askable::Why {
                    why: off,
                    shown: true,
                    off: true,
                });
            }
        }
        let moved = |latest: &Latest, targets: &[String]| {
            let conflicts = latest.targets()?.into_iter();
            Ok::<_, ReadError>(
                conflicts
                    .map(|(_, target)| target)
                    .any(|one| !targets.contains(&one)),
            )
        };
        if let Some(latest) = &latest {
            // Waiting on the checks of the merge it pushed, the round is under way, unless what that merge brought in has moved
            // on and conflicts again: then it is a new conflict, the lead's at once. Not yet known, it is looked for.
            match (latest.state.as_str(), how.targets) {
                ("resolving", _) => return Ok(Askable::Resolving),
                ("checking", None) => return Ok(Askable::Checking),
                ("checking", Some(targets)) if !moved(latest, targets)? => {
                    return Ok(Askable::Resolving);
                }
                _ => {}
            }
        }
        match task.run.as_deref() {
            // Its run still going, its lead is at work: looked at again once it ends.
            Some("admitted" | "running") => return waits("Its run is still going.", false),
            None => return waits("It has no lead yet.", true),
            _ if how.force => return Ok(Askable::Yes),
            Some("suspended") => {
                // Told to go on without its run carried on, its lead is at work all the same: nothing for the person to resolve
                // now.
                let at_turn = |thread: &String| self.going.at_turn(thread);
                if task.thread_id.as_ref().is_some_and(at_turn) {
                    return waits("Its lead is at work.", false);
                }
                // Whoever stopped it, the person, a command they declined, or Althar: its card says which.
                return waits("It’s stopped.", true);
            }
            Some(_) => {}
        }
        // One that ended as Althar stopped, as an earlier launch settled it, wasn't the lead's to fail.
        if let Some(latest) = &latest
            && latest.state == "failed"
            && latest.url.as_deref() == url
            && let Some(ended) = &latest.ended
            && !latest
                .failure
                .as_deref()
                .is_some_and(|why| why.starts_with(STOPPED_MIDWAY))
        {
            let left = latest.pairs(ended, "head")?;
            let slugs = latest
                .targets()?
                .into_iter()
                .map(|(slug, _)| slug)
                .collect();
            let now = self.heads_of(task_id, slugs).await?;
            let still = left.iter().all(|one| now.contains(one));
            // What it conflicted with moved on since: a conflict of its own, the lead's to try again.
            let moved = match how.targets {
                Some(targets) => moved(latest, targets)?,
                None => false,
            };
            if still && !moved {
                return Ok(Askable::Handed);
            }
        }
        Ok(Askable::Yes)
    }

    /// Where the task's branch of each of these repositories is now; empty where that can't be read.
    async fn heads_of(
        &self,
        task_id: &str,
        slugs: Vec<String>,
    ) -> Result<Vec<(String, String)>, Failed> {
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let read = self.read(move |connection| {
            let found = slugs.into_iter().map(|slug| {
                let path = worktree_of(connection, &device, &task, &slug)?;
                Ok((slug, path))
            });
            found.collect::<Result<Vec<_>, ReadError>>()
        });
        let mut heads = Vec::new();
        for (slug, path) in read.await? {
            let head = match path {
                Some(path) => self.git.commit_of(Path::new(&path), "HEAD").await,
                None => Ok(String::new()),
            };
            heads.push((slug, head.unwrap_or_default()));
        }
        Ok(heads)
    }
}
