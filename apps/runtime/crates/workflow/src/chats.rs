//! The person's chats with no project, on a workspace that is their own computer
//! (packages/runtime/src/workflow/tasks/computerChats.ts): a place of this device's, a project to the store, which is none
//! of the person's projects. Its repository is one Althar makes in the profile, an empty first commit on main and no
//! remote, so each chat is an aside in a copy of it, a folder of its own that nothing fetches into. Its rules allow
//! everything, as the person works on their own computer: what can't be undone still asks, and secrets are refused.
//!
//! Its chats have no board: they stay on Scratch whatever they do, are given only the tools about no project (the tools'
//! guards), and once one has been quiet a week, unpinned, its lead at no turn and nothing of it waiting on the person, it is
//! settled as Done ([`Course::put_away`]). Writing to it again brings it back, as it brings back any task settled so.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use althar_domain::kinds;
use althar_git::Git;
use althar_kit::background::{Background, First, Scope, contained};
use althar_kit::clock::iso_of_millis;
use althar_record::json::Json;
use althar_record::{Cause, Envelope, Ledger, fields};
use althar_rt_place::projects::new_repository::make_repository;
use althar_rt_place::projects::opening::Open;
use althar_rt_place::projects::{By, Projects};
use althar_rt_read::Queries;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Instance, Lane};

use crate::course::{Course, quiet_chat};

/// How long a chat with no project is quiet before it is put away: seven days.
const QUIET: i64 = 7 * 24 * 60 * 60 * 1000;

/// How often the chats are looked at for one that has been quiet that long.
const EVERY: Duration = Duration::from_secs(60 * 60);

/// When they are first looked at, once Althar has started.
const FIRST: Duration = Duration::from_secs(5 * 60);

/// The longest making the place may hold the runtime's start.
const MAKING: Duration = Duration::from_secs(10);

/// What the chats' place is made and kept with.
#[derive(Clone)]
pub struct Parts {
    pub ledger: Ledger,
    pub queries: Queries,
    pub instance: Instance,
    pub git: Git,
    pub projects: Projects,
    pub course: Arc<Course>,
    /// The profile's folder, where the place's repository goes, beside the store.
    pub profile: PathBuf,
    /// What the person calls this computer, where it is theirs alone; none where it isn't, whose chats would have the run of
    /// a computer others are on.
    pub computer: Option<String>,
}

/// This device's place as the store has it, with where its repository is.
struct Kept {
    id: String,
    name: String,
    path: Option<String>,
}

/// The place where the person's chats with no project go. Cloning it shares it.
#[derive(Clone)]
pub struct Chats(Arc<Parts>);

impl Chats {
    /// Makes the place, where this computer is the person's own and has none yet. What fails is said in the log and starts
    /// nothing less: the workspace has no place for chats until a launch makes it. Nor does it hold the start for long: what
    /// it waits on past a few seconds leaves it for the next.
    pub async fn begin(parts: Parts) -> Self {
        let chats = Self(Arc::new(parts));
        if let Some(computer) = &chats.0.computer {
            let made = tokio::time::timeout(MAKING, Box::pin(chats.make(computer))).await;
            let failed = match made {
                Ok(Ok(())) => None,
                Ok(Err(error)) => Some(error.to_string()),
                Err(_) => Some("it took too long".to_owned()),
            };
            if let Some(error) = failed {
                tracing::warn!(error, "Could not make the place for chats with no project");
            }
        }
        chats
    }

    /// Puts away what has been quiet for a week, every hour, one at a time.
    pub fn put_away_quiet(&self, background: &Background, scope: &Scope) {
        let (chats, clock) = (self.clone(), background.clock().clone());
        let round = move || {
            let (chats, before) = (chats.clone(), clock.now_millis() - QUIET);
            // On the heap: all that settling a task does is in it.
            Box::pin(async move {
                if let Err(error) = chats.sweep(&iso_of_millis(before)).await {
                    tracing::warn!(place = "ComputerChats.archive", %error, "Could not look for chats with no project to put away");
                }
            })
        };
        let first = First::After(FIRST);
        background.every("ComputerChats.archive", scope, EVERY, first, round);
    }

    /// The place, and what the person calls this computer: none where it isn't theirs alone, or has no place yet.
    pub async fn place(&self) -> Result<Option<(String, String)>, ActError> {
        let Some(computer) = self.0.computer.clone() else {
            return Ok(None);
        };
        let device = self.0.instance.device_id.clone();
        let found = self.0.queries.read(Lane::Interactive, move |connection, _| {
            first(
                connection,
                "SELECT id FROM projects WHERE kind = 'computer' AND device_id = ?1 AND archived_at IS NULL",
                [&device],
                |row| row.get(0),
            )
        });
        Ok(found.await?.map(|id| (id, computer)))
    }

    async fn kept(&self) -> Result<Option<Kept>, ActError> {
        let device = self.0.instance.device_id.clone();
        let kept = self.0.queries.read(Lane::Interactive, move |connection, _| {
            first(
                connection,
                "SELECT p.id, p.name, (SELECT l.path FROM repository_locations l WHERE l.project_id = p.id AND l.device_id = ?1
                    ORDER BY l.created_at LIMIT 1) AS path
                  FROM projects p WHERE p.kind = 'computer' AND p.device_id = ?1",
                [&device],
                |row| {
                    Ok(Kept {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        path: row.get(2)?,
                    })
                },
            )
        });
        Ok(kept.await?)
    }

    /// Made once: its repository, unless it is there, and the place through [`Projects::open`]. A folder the person took
    /// away is made again where it was, and a computer they renamed renames it.
    async fn make(&self, computer: &str) -> Result<(), ActError> {
        let Parts {
            ledger,
            instance,
            git,
            projects,
            profile,
            ..
        } = &*self.0;
        let before = self.kept().await?;
        let folder = before
            .as_ref()
            .and_then(|kept| kept.path.as_ref())
            .map_or_else(|| profile.join("computer"), PathBuf::from);
        if !folder.join(".git").exists() {
            let said = |part: Option<&Path>| part.unwrap_or(&folder).to_string_lossy().into_owned();
            let name = said(folder.file_name().map(Path::new));
            make_repository(git, &said(folder.parent()), &name).await?;
        }
        let Some(before) = before else {
            let payload = fields! { "place" => "computer" };
            let open = Open {
                envelope: self.saying("project.open", payload).await?,
                path: folder.to_string_lossy().into_owned(),
                name: Some(computer.to_owned()),
                repositories: None,
                project_id: None,
                bring_back: false,
                ink: None,
                computer: true,
            };
            // No command of a client's makes it, as the change feed would name it.
            let cause = Cause {
                actor_id: open.envelope.actor_id.clone(),
                command_id: None,
            };
            projects.open(&cause, open).await?;
            return Ok(());
        };
        if before.name == computer {
            return Ok(());
        }
        let (instance, name) = (instance.clone(), computer.to_owned());
        let renamed = ledger.write(None, move |writing| {
            let by = By {
                instance: &instance,
                command_id: None,
            };
            by.rename(writing, &before.id, &name)
        });
        renamed.await
    }

    /// A command of Althar's own.
    async fn saying(
        &self,
        command_type: &'static str,
        payload: Json,
    ) -> Result<Envelope, ActError> {
        let instance = self.0.instance.clone();
        let saying = self.0.ledger.write(None, move |writing| {
            Ok(Envelope {
                command_id: writing.id::<kinds::Command>()?,
                command_type,
                actor_id: instance.system_id,
                on_behalf_of: None,
                device_id: instance.device_id,
                aggregate_id: None,
                payload,
            })
        });
        saying.await
    }

    /// Puts away each open chat of this device's place quiet since before `before` and at rest, each read again as it goes:
    /// one that fails stays for the next round.
    async fn sweep(&self, before: &str) -> Result<(), ActError> {
        let (device, since) = (self.0.instance.device_id.clone(), before.to_owned());
        let quiet = self.0.queries.read(Lane::Background, move |connection, _| {
            let sql = format!(
                "SELECT k.id FROM tasks k JOIN projects p ON p.id = k.project_id AND p.kind = 'computer' AND p.device_id = ?1
                  WHERE {} < ?2",
                quiet_chat()
            );
            rows(connection, &sql, [&device, &since], |row| row.get::<_, String>(0))
        });
        for chat in quiet.await? {
            let putting = async {
                let payload = fields! { "taskId" => chat.as_str() };
                let said = self.saying("task.mark_done", payload).await?;
                self.0.course.put_away(said, &chat, before).await
            };
            if let Some(Err(error)) = contained(Box::pin(putting)).await {
                tracing::warn!(place = "ComputerChats.archive", %error, "Could not put a chat with no project away");
            }
        }
        Ok(())
    }
}
