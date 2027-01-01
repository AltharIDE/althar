//! A task's worktrees set up as they are made (packages/runtime/src/workspace/launches/setups.ts; ADR-023), by Althar itself,
//! outside any agent's sandbox: the setup a lead recorded for the repository, replayed, else the line kept for it, else the
//! install its lockfile names. It runs once per worktree, and how it went is kept on its folder; the task's thread shows it
//! as it goes. One that fails holds nothing up: the lead starts all the same, told what failed.
//!
//! And torn down, just before they go ([`teardown`]).

pub mod again;
mod clones;
mod from_checkout;
mod lines;
pub mod lock_outside;
pub mod on_worker;
pub mod recording;
mod safely;
mod setting_up;
mod teardown;
pub mod told;
pub mod words;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use althar_agents::processes::Processes;
use althar_domain::{AggregateType, ThreadItemKind};
use althar_kit::background::{Background, Scope};
use althar_record::json::Json;
use althar_record::{Fact, Ledger, Writing, fields, set};
use althar_rt_store::items::{At, Content, add_item, update_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Instance, Lane, ReadError, Reads};
use althar_rt_workers::enrolled::WorkersHere;
use althar_rules::reach::{install_in, installed_in};
use althar_rules::system::{Machine, Platform};
use futures_util::future::join_all;
use rusqlite::Connection;

use crate::projects::on_disk;
use crate::projects::setup::{Recorded, recorded_of};
use clones::Stop;
use from_checkout::{Taken, clone_packages, copy_into};
use lines::Line;
pub use safely::Installed;
use setting_up::SettingUp;
pub use teardown::Torn;
use words::{line_of, shown_of};

/// How long a setup may run.
const WITHIN: Duration = Duration::from_secs(10 * 60);
/// How long a teardown may.
const TEARDOWN_WITHIN: Duration = Duration::from_secs(2 * 60);

/// What setups are run with.
pub struct Parts {
    pub ledger: Ledger,
    pub instance: Instance,
    /// The workers tasks run on, as the person names them.
    pub workers: Arc<dyn WorkersHere>,
    /// This launch of the runtime.
    pub launch: Arc<str>,
    pub processes: Processes,
    /// The person's login shell, as their environment names it.
    pub shell: Option<String>,
    /// How long a setup may run, and a teardown, where a test says otherwise.
    pub within: Option<Duration>,
    pub teardown_within: Option<Duration>,
    pub background: Background,
    /// Every setup runs in it: as it closes, each one's processes are stopped.
    pub scope: Scope,
}

/// Whether a folder, `w`, isn't set up, as it keeps it: never yet; or not whole (`unfinished`), as its setup is under way or
/// was cut short, or what it did is being undone. One of those is set up again when next wanted, and torn down as it goes.
pub const UNSET: &str = "(w.setup IS NULL OR json_extract(w.setup, '$.unfinished') IS 1)";

/// The setups of a workspace's tasks' folders. Cloning it shares it.
#[derive(Clone)]
pub struct Setups(Arc<Inner>);

struct Inner {
    ledger: Ledger,
    reads: Reads,
    instance: Instance,
    workers: Arc<dyn WorkersHere>,
    launch: Arc<str>,
    processes: Processes,
    shell: Option<String>,
    within: Duration,
    teardown_within: Duration,
    background: Background,
    scope: Scope,
    /// One worktree is set up at a time: a second asking waits for the first, then finds it set up.
    setting_up: SettingUp,
}

/// A folder to set up, a task's worktree mostly, with where the thread it is said in is, and what its repository has to set
/// it up with.
struct Unset {
    id: String,
    project_id: String,
    thread_id: String,
    worktree: PathBuf,
    /// The repository's folder in its clone, where it isn't its root.
    within: Option<String>,
    /// The repository's name.
    name: String,
    /// The line kept for it, run as it is.
    kept: Option<String>,
    recorded: Option<String>,
    /// The person's checkout of it on this computer, which a recorded setup copies from and its installed packages are
    /// cloned from.
    checkout: Option<PathBuf>,
}

impl Unset {
    fn folder(&self) -> PathBuf {
        let within = self.within.as_deref();
        within.map_or_else(
            || self.worktree.clone(),
            |within| self.worktree.join(within),
        )
    }
}

/// Whether how a setup went is kept: on a task's own worktree, which is then set up; not on the coordinator's copies, made
/// again for each of its turns, nor on the person's checkout, whose setup is theirs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kept {
    OnItsFolder,
    Nowhere,
}

/// How a worktree's setup went, as its folder keeps it.
#[derive(Clone)]
struct SetUp {
    at: String,
    /// What ran, or was copied; none for nothing to run.
    command: Option<String>,
    code: Option<i64>,
    timed_out: bool,
    /// Whether it could be started; none where nothing was.
    started: Option<bool>,
    last: Option<String>,
    missing: Vec<String>,
}

impl SetUp {
    fn nothing(at: String) -> Self {
        Self {
            at,
            command: None,
            code: None,
            timed_out: false,
            started: None,
            last: None,
            missing: Vec::new(),
        }
    }

    fn json(&self) -> Json {
        let mut all = vec![
            ("at".to_owned(), Json::from(self.at.clone())),
            ("command".to_owned(), self.command.clone().into()),
            ("code".to_owned(), self.code.into()),
            ("timedOut".to_owned(), self.timed_out.into()),
        ];
        if let Some(started) = self.started {
            all.push(("started".to_owned(), started.into()));
        }
        all.push(("last".to_owned(), self.last.clone().into()));
        self.with_missing(all)
    }

    /// As its item in the thread says it ended.
    fn ended(&self) -> Json {
        self.with_missing(vec![
            ("at".to_owned(), self.at.clone().into()),
            ("code".to_owned(), self.code.into()),
            ("timedOut".to_owned(), self.timed_out.into()),
            ("stopped".to_owned(), false.into()),
            ("last".to_owned(), self.last.clone().into()),
        ])
    }

    fn with_missing(&self, mut all: Vec<(String, Json)>) -> Json {
        if !self.missing.is_empty() {
            all.push(("missing".to_owned(), self.missing.clone().into()));
        }
        Json::Fields(all)
    }
}

/// What a worktree is set up with: what its thread shows runs, and the setup recorded, where one is.
struct Plan {
    command: Option<String>,
    recorded: Option<Recorded>,
}

impl Setups {
    /// This launch's setups, once those an earlier one left going are said to have stopped with it.
    pub async fn open(parts: Parts) -> Self {
        let setups = Self::new(parts);
        if let Err(error) = setups.0.ledger.write(None, close_items).await {
            tracing::warn!(%error, "Could not close the setups of an earlier launch");
        }
        setups
    }

    /// This launch's setups, with nothing looked at yet.
    pub fn new(parts: Parts) -> Self {
        Self(Arc::new(Inner {
            reads: Reads::new(parts.ledger.store().clone()),
            ledger: parts.ledger,
            instance: parts.instance,
            workers: parts.workers,
            launch: parts.launch,
            processes: parts.processes,
            shell: parts.shell,
            within: parts.within.unwrap_or(WITHIN),
            teardown_within: parts.teardown_within.unwrap_or(TEARDOWN_WITHIN),
            background: parts.background,
            scope: parts.scope,
            setting_up: SettingUp::default(),
        }))
    }

    /// Sets each of a task's worktrees up that isn't yet, without anyone waiting: as they are made, or as an aside becomes a
    /// task. An aside's copy, on Scratch, is never set up.
    pub fn begin(&self, task_id: &str) {
        let (setups, task_id) = (self.clone(), task_id.to_owned());
        let work = async move { setups.ready(&task_id).await };
        self.0.background.fork("Setups.begin", &self.0.scope, work);
    }

    /// Waits until each of a task's worktrees is set up, setting up any that isn't yet: before its lead's first turn, or
    /// anything runs from them. Never fails: one that doesn't set up says so in the thread, and to the lead. An aside's
    /// copy is never set up: an aside answers from what it reads.
    pub async fn ready(&self, task_id: &str) {
        let (device_id, task_id) = (self.0.instance.device_id.clone(), task_id.to_owned());
        let read = move |connection: &Connection| unset_of(connection, &device_id, &task_id);
        let unset = match self.0.reads.run(Lane::Interactive, read).await {
            Ok(unset) => unset,
            Err(error) => {
                return tracing::warn!(%error, "Could not set up a task's worktrees");
            }
        };
        // Each a piece of work of Althar's own, side by side: one that stops waiting doesn't stop its worktree's setup.
        let each = unset.into_iter().map(|folder_id| {
            let inner = self.0.clone();
            let settling = async move {
                let settling = async |stops: &Scope| inner.settle(&folder_id, stops).await;
                let within = &inner.scope;
                let settled = inner.setting_up.set_up(&folder_id, within, settling).await;
                if let Some(Err(error)) = settled {
                    tracing::warn!(%error, "Could not set up a task's worktree");
                }
            };
            let (background, scope) = (&self.0.background, &self.0.scope);
            background.finish("Setups.settle", scope, settling).join()
        });
        join_all(each).await;
    }
}

impl Inner {
    /// Sets up a worktree that isn't yet, as it is now: another asking may have done it meanwhile. It stops as `stops`
    /// closes.
    async fn settle(&self, folder_id: &str, stops: &Scope) -> Result<(), ActError> {
        let (id, device_id) = (folder_id.to_owned(), self.instance.device_id.clone());
        let read = move |connection: &Connection| unset(connection, &id, &device_id);
        match self.reads.run(Lane::Interactive, read).await? {
            Some(unset) if !stops.is_closed() => {
                self.set_up(unset, stops, Kept::OnItsFolder).await?;
            }
            _ => {}
        }
        Ok(())
    }

    /// Sets a folder up: its item in the thread first, then the setup, kept where it is, then the item saying how it ended.
    /// How it went; none where it was stopped part way: it is left unfinished, its item saying it stopped, and as Althar
    /// stops, that is for the next launch to say.
    async fn set_up(
        &self,
        unset: Unset,
        stops: &Scope,
        kept: Kept,
    ) -> Result<Option<SetUp>, ActError> {
        let keeps = kept == Kept::OnItsFolder;
        let unset = Arc::new(unset);
        let looked = unset.clone();
        let plan = on_disk(move || plan_of(&looked)).await?;
        let Some(command) = plan.command else {
            let done = SetUp::nothing(self.ledger.making().timestamp()?);
            if keeps {
                self.keep(&unset, &done).await?;
            }
            return Ok(Some(done));
        };
        let started_at = self.ledger.making().timestamp()?;
        let recorded = plan.recorded;
        // A recorded setup installs what the repository needs, as the lockfile's would: the card says so, as for that.
        let mut shown = Content::made(
            ThreadItemKind::Setup,
            fields! {
                "repository" => unset.name.clone(),
                "command" => command.clone(),
                "kept" => recorded.is_none() && unset.kept.is_some(),
                "startedAt" => started_at.clone(),
                "ended" => Json::Null,
            },
        );
        if keeps {
            self.begun(&unset, started_at, &command).await?;
        }
        let (at, said) = (At::of(&unset.project_id, &unset.thread_id), shown.clone());
        let post = move |writing: &Writing<'_>| add_item(writing, &at, &said);
        let item = self.ledger.write(None, post).await?.id;

        let Some((mut said, taken)) = self.take(&unset, recorded.as_ref(), stops).await? else {
            self.stopped(&unset, &item, shown).await?;
            return Ok(None);
        };
        // The thread says what it cloned and copied as soon as it has, before the install, so a slow one says why.
        if !taken.cloned.is_empty() {
            shown.set("cloned", taken.cloned.clone());
        }
        if !taken.copied.is_empty() {
            shown.set("copied", taken.copied.clone());
        }
        if !taken.cloned.is_empty() || !taken.copied.is_empty() {
            self.say(&unset, &item, &shown).await?;
        }

        let line = match &recorded {
            Some(recorded) if recorded.commands.is_empty() => None,
            Some(recorded) => Some(line_of(&recorded.commands, Platform::here())),
            None => Some(command.clone()),
        };
        let ran = match line {
            None => None,
            Some(line) => {
                let asked = Line {
                    project_id: &unset.project_id,
                    folder: &unset.folder(),
                    line: &line,
                    within: self.within,
                    // A task's own folder names its stack; the coordinator's copies and the person's checkout keep
                    // Compose's own name.
                    task_folder: unset.worktree.parent().filter(|_| keeps),
                    env: &[],
                };
                match self.run_line(asked, stops).await? {
                    Some(ran) => Some(ran),
                    None => {
                        self.stopped(&unset, &item, shown).await?;
                        return Ok(None);
                    }
                }
            }
        };
        // What it copied, then the end of what it printed, kept either way: the thread shows it folded.
        said.extend(
            (ran.iter())
                .map(|ran| ran.printed.clone())
                .filter(|one| !one.is_empty()),
        );
        let at = self.ledger.making().timestamp()?;
        let done = SetUp {
            at,
            command: Some(command),
            code: ran.as_ref().map_or(Some(0), |ran| ran.code),
            timed_out: ran.as_ref().is_some_and(|ran| ran.timed_out),
            started: ran.as_ref().map(|ran| ran.started),
            last: (!said.is_empty()).then(|| said.join("\n")),
            missing: taken.missing,
        };
        shown.set("ended", done.ended());
        if keeps {
            self.keep(&unset, &done).await?;
        }
        self.say(&unset, &item, &shown).await?;
        Ok(Some(done))
    }

    /// What it takes from the person's checkout: the files a recorded setup names, then, before what installs, the packages
    /// the checkout has installed where its lockfile is the same, for the install to find and check. Not before a line kept
    /// for runs, which skips its install where `node_modules` is there, so nothing would check them. None where it is stopped
    /// meanwhile.
    async fn take(
        &self,
        unset: &Arc<Unset>,
        recorded: Option<&Recorded>,
        stops: &Scope,
    ) -> Result<Option<(Vec<String>, Taken)>, ActError> {
        let copy = recorded.map(|recorded| recorded.copy.clone());
        let installs = recorded.map_or(unset.kept.is_none(), |one| !one.commands.is_empty());
        let stop = Arc::new(Stop::new(false));
        let (unset, told) = (unset.clone(), stop.clone());
        let taking = on_disk(move || {
            let checkout = unset.checkout.as_deref();
            let copy = copy.unwrap_or_default();
            let mut taken = copy_into(checkout, &unset.worktree, &copy, &told);
            if installs && !told.load(Ordering::Relaxed) {
                let folder = unset.folder();
                let (folder, root) = (folder.to_string_lossy(), unset.worktree.to_string_lossy());
                let installed = installed_in(&folder, &root, &Machine::local());
                let packages = clone_packages(checkout, &unset.worktree, installed, &told);
                taken.said.extend(packages.said);
                taken.cloned.extend(packages.cloned);
            }
            taken
        });
        let mut taking = std::pin::pin!(taking);
        let mut taken = tokio::select! {
            biased;
            taken = &mut taking => taken?,
            () = stops.closing() => {
                // Waited for, so what it had half made is gone before Althar, or its folder, is.
                stop.store(true, Ordering::Relaxed);
                taking.await?;
                return Ok(None);
            }
        };
        Ok(Some((std::mem::take(&mut taken.said), taken)))
    }

    /// Says on a worktree's folder that its setup began: cut short, it is set up again, and torn down for what it started.
    async fn begun(&self, unset: &Unset, at: String, command: &str) -> Result<(), ActError> {
        let (id, project_id) = (unset.id.clone(), unset.project_id.clone());
        let (system_id, command) = (self.instance.system_id.clone(), command.to_owned());
        let write = move |writing: &Writing<'_>| {
            let begun = fields! {
                "at" => at, "command" => command.clone(), "code" => Json::Null, "timedOut" => false, "last" => Json::Null,
                "unfinished" => true,
            };
            let revision = writing.change(&id, &set!("folders"; "setup" => begun.text()))?;
            writing.record(&Fact {
                project_id: Some(&project_id),
                aggregate_type: AggregateType::Folder,
                aggregate_id: &id,
                revision,
                kind: "folder.setting_up",
                payload: fields! { "command" => command },
                actor_id: &system_id,
                command_id: None,
            })?;
            Ok::<_, ActError>(())
        };
        self.ledger.write(None, write).await
    }

    /// Says in the thread that a setup was stopped, where it alone was: its folder goes, or its task settled.
    async fn stopped(&self, unset: &Unset, item: &str, mut shown: Content) -> Result<(), ActError> {
        if self.scope.is_closed() {
            return Ok(());
        }
        shown.set("ended", stopped_at(self.ledger.making().timestamp()?));
        self.say(unset, item, &shown).await
    }

    /// Keeps how a worktree's setup went on its folder, as a fact of its own.
    async fn keep(&self, unset: &Unset, done: &SetUp) -> Result<(), ActError> {
        let (id, project_id) = (unset.id.clone(), unset.project_id.clone());
        let (system_id, done) = (self.instance.system_id.clone(), done.clone());
        let write = move |writing: &Writing<'_>| {
            let kept = set!("folders"; "setup" => done.json().text());
            let revision = writing.change(&id, &kept)?;
            writing.record(&Fact {
                project_id: Some(&project_id),
                aggregate_type: AggregateType::Folder,
                aggregate_id: &id,
                revision,
                kind: "folder.set_up",
                payload: fields! {
                    "command" => done.command,
                    "code" => done.code,
                    "timedOut" => done.timed_out,
                },
                actor_id: &system_id,
                command_id: None,
            })?;
            Ok::<_, ActError>(())
        };
        self.ledger.write(None, write).await
    }

    /// Keeps its item in the thread in step with it.
    async fn say(&self, unset: &Unset, item: &str, shown: &Content) -> Result<(), ActError> {
        let (project_id, item, shown) = (unset.project_id.clone(), item.to_owned(), shown.clone());
        let write = move |writing: &Writing<'_>| {
            update_item(writing, &project_id, &item, &shown).map(|_| ())
        };
        self.ledger.write(None, write).await
    }
}

/// How a setup that was stopped ended, as its item says it.
fn stopped_at(at: String) -> Json {
    fields! {
        "at" => at, "code" => Json::Null, "timedOut" => false, "stopped" => true, "last" => Json::Null,
    }
}

/// A setup an earlier launch left going was stopped with it: its item says so, and its worktree is set up again when next
/// wanted.
fn close_items(writing: &Writing<'_>) -> Result<(), ActError> {
    let open: Vec<(String, String, String)> = writing.read(|connection| {
        let open = "SELECT id, project_id, content FROM thread_items
            WHERE kind = 'setup' AND json_extract(content, '$.ended') IS NULL";
        let row = |row: &rusqlite::Row<'_>| Ok((row.get(0)?, row.get(1)?, row.get(2)?));
        rows(connection, open, [], row).map_err(ActError::from)
    })?;
    let at = writing.timestamp()?;
    for (id, project_id, content) in open {
        let Some(mut shown) = Content::read(ThreadItemKind::Setup, &content) else {
            continue;
        };
        shown.set("ended", stopped_at(at.clone()));
        update_item(writing, &project_id, &id, &shown)?;
    }
    Ok(())
}

/// What a worktree is set up with: its repository's recorded setup, else the line kept for it, else the install itself, not
/// one that skips a `node_modules` there already: one an install cut short left isn't set up. It waits on the disk.
fn plan_of(unset: &Unset) -> Plan {
    let recorded = recorded_of(unset.recorded.as_deref());
    let command = match &recorded {
        // A recorded setup with nothing in it says the repository needs nothing.
        Some(one) if one.commands.is_empty() && one.copy.is_empty() => None,
        Some(recorded) => Some(shown_of(recorded)),
        None => unset.kept.clone().or_else(|| {
            let folder = unset.folder();
            let (folder, root) = (folder.to_string_lossy(), unset.worktree.to_string_lossy());
            install_in(&folder, &root, &Machine::local())
        }),
    };
    Plan { command, recorded }
}

/// Whether a task's accepted plan puts it on a worker.
fn on_a_worker(connection: &Connection, task_id: &str) -> Result<bool, ReadError> {
    let plan = "SELECT json_extract(parameters, '$.workerId') FROM task_plans WHERE state = 'accepted' AND task_id = ?1
        ORDER BY decided_at DESC, rowid DESC LIMIT 1";
    let worker: Option<Option<String>> = first(connection, plan, [task_id], |row| row.get(0))?;
    Ok(worker.flatten().is_some())
}

/// The worktrees of a task on this computer that aren't set up yet: none for one on a worker, or for an aside,
/// which never installs or builds.
fn unset_of(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
) -> Result<Vec<String>, ReadError> {
    if on_a_worker(connection, task_id)? {
        return Ok(Vec::new());
    }
    rows(
        connection,
        &format!("SELECT w.id FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
        WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.state = 'ready' AND (w.access = 'write' OR w.trust = 'full') AND w.kind IS NULL AND {UNSET}
          AND coalesce((SELECT k.shelf FROM tasks k WHERE k.id = w.task_id), '') <> 'scratch'
        ORDER BY b.created_at, b.rowid"),
        (task_id, device_id),
        |row| row.get(0),
    )
}

/// A worktree still to be set up: not an abandoned task's, unless its folder came back once it was removed (ADR-056), nor
/// one whose project was removed.
fn unset(
    connection: &Connection,
    folder_id: &str,
    device_id: &str,
) -> Result<Option<Unset>, ReadError> {
    first(
        connection,
        &format!("SELECT w.id, w.project_id, t.id, w.path, b.folder, b.display_name, b.run_setup, b.recorded_setup,
          (SELECT l.path FROM repository_locations l WHERE l.binding_id = b.id AND l.device_id = ?2)
        FROM folders w
        JOIN repository_bindings b ON b.id = w.binding_id
        JOIN tasks k ON k.id = w.task_id AND (k.state <> 'abandoned' OR w.cleaned_at IS NOT NULL)
        JOIN projects p ON p.id = w.project_id AND p.archived_at IS NULL
        JOIN threads t ON t.task_id = w.task_id AND t.kind = 'task'
        WHERE w.id = ?1 AND w.state = 'ready' AND (w.access = 'write' OR w.trust = 'full') AND w.kind IS NULL AND {UNSET}"),
        (folder_id, device_id),
        |row| {
            Ok(Unset {
                id: row.get(0)?,
                project_id: row.get(1)?,
                thread_id: row.get(2)?,
                worktree: PathBuf::from(row.get::<_, String>(3)?),
                within: row.get(4)?,
                name: row.get(5)?,
                kept: row.get(6)?,
                recorded: row.get(7)?,
                checkout: row.get::<_, Option<String>>(8)?.map(PathBuf::from),
            })
        },
    )
}
