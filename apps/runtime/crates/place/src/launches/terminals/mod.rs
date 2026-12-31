//! The person's own terminals (packages/runtime/src/workspace/launches/terminals.ts; docs/decisions/folders-and-runs.md): a
//! shell in a pseudo-terminal, as an editor's terminal is, in the folder a run ran in, a task's worktree or the project's
//! repository. Althar owns the process and nothing reads it: what it prints goes to the windows attached, as it comes, and
//! the end of it is kept, so a window that attaches again shows it as it was.
//!
//! What runs in front of a shell is read every second, for its name and to say that closing it stops something; on Windows,
//! where no terminal says it, it is found among the processes once the terminal has moved. None outlives Althar: each is
//! hung up as Althar stops, and by the system where Althar is killed (`kit::machine::terminal`). A shell that ends well is
//! gone, as it is in an editor; one that ends badly stays to say how.

mod folder;
mod kept;
mod line;
mod shell;
mod terminal;
mod there;

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_agents::system::Variables;
use althar_kit::background::{Background, First, KeyedLock, Scope};
use althar_kit::clock::iso_of_millis;
use althar_kit::errors::LaunchRefusedWhy;
use althar_kit::machine::terminal::{self as pty, Starts};
use althar_rt_store::{ActError, ReadError};
use althar_rules::system::Platform;
use althar_wire::generated::{ShownTerminal as WireTerminal, ShownTerminalExited};
use futures_util::future::{BoxFuture, join_all};

use super::launch::locked;
use super::places::refused;
use super::told::{Since, Told};
use crate::projects::on_disk;

pub use kept::{KEPT, Kept};
pub use line::Line;
pub use shell::{PersonsShell, env_of, is_shell, name_of, shell_of};
pub use terminal::{Attached, Chunk, ShownTerminal};
pub use there::There;

use terminal::{Facts, Held, Terminal};

/// How often what runs in front of each shell is read.
const LOOKS_EVERY: Duration = Duration::from_secs(1);
/// How long whoever closes a project's terminals, or a task's, waits for their shells to be gone, past the time they have
/// to go by themselves.
const GONE_WITHIN: Duration = Duration::from_secs(10);

/// Opens pseudo-terminals: the computer's, or a test's own.
pub trait OpensTerminals: Send + Sync {
    /// Opens one and starts its shell. It waits on the computer.
    fn open(&self, starts: &Starts) -> io::Result<pty::Terminal>;
    /// Whether a terminal says itself what runs in front of its shell.
    fn says_front(&self) -> bool;
    /// What each shell runs, by its pid, where its terminal can't say; none where it couldn't be read. It waits on the
    /// computer.
    fn programs_in(&self, shells: &[u32]) -> Option<BTreeMap<u32, String>>;
}

/// This computer's.
pub struct Computers;

impl OpensTerminals for Computers {
    fn open(&self, starts: &Starts) -> io::Result<pty::Terminal> {
        pty::open(starts)
    }

    fn says_front(&self) -> bool {
        pty::SAYS_FRONT
    }

    fn programs_in(&self, shells: &[u32]) -> Option<BTreeMap<u32, String>> {
        pty::programs_in(shells)
    }
}

/// Where a terminal opens.
pub struct Opens {
    pub path: PathBuf,
    /// Where that is, in words: the run's, the task's title, or the repository's name.
    pub at: String,
    /// What its shell is told beside what it inherits: in a task's own worktree, the stack its folder names.
    pub env: Variables,
    /// On its task's worker, in the task's folder there, whose worktree here is `path`.
    pub there: Option<There>,
}

/// Says where terminals open: the runs, or a test.
pub trait PlacesTerminals: Send + Sync {
    /// Where the one asked for does.
    fn place(&self, asked: &ToOpen) -> BoxFuture<'static, Result<Opens, ActError>>;
    /// Runs `work` while nothing removes, moves or brings back the folders of the task the one asked for opens in.
    fn while_folders_stay<'a>(
        &'a self,
        asked: &'a ToOpen,
        work: BoxFuture<'a, ()>,
    ) -> BoxFuture<'a, ()>;
    /// Whether its project is there still.
    fn is_there(&self, project_id: &str) -> BoxFuture<'static, Result<bool, ReadError>>;
}

/// What the terminals stand on.
pub struct Parts {
    pub places: Arc<dyn PlacesTerminals>,
    pub opens: Arc<dyn OpensTerminals>,
    /// The environment Althar runs in.
    pub env: Variables,
    pub background: Background,
    /// Every terminal lives in it: closed, as Althar stops, each is hung up.
    pub scope: Scope,
}

/// A terminal to open.
#[derive(Clone, Debug)]
pub struct ToOpen {
    /// The id the client gave it, so it shows it at once.
    pub id: String,
    pub project_id: String,
    pub task_id: Option<String>,
    /// The run to open it beside.
    pub launch_id: Option<String>,
    pub cols: u16,
    pub rows: u16,
}

/// The terminals there are. Cloning it shares it.
#[derive(Clone)]
pub struct Terminals(Arc<Inner>);

struct Inner {
    parts: Parts,
    /// In the order they opened.
    open: Mutex<Vec<Arc<Terminal>>>,
    /// One of an id opens at a time: a second asking is given the first.
    opening: KeyedLock,
    told: Arc<Told>,
}

/// The projects' terminals as they change, for one who watches.
pub struct Changes {
    terminals: Terminals,
    since: Since,
}

impl Changes {
    /// The projects whose terminals changed since it was last asked, each with all its terminals now, what changed longest
    /// ago first, once there are any.
    pub async fn next(&mut self) -> Vec<(String, Vec<ShownTerminal>)> {
        let changed = self.since.next().await.into_iter();
        let shown = changed.map(|project| {
            let terminals = self.terminals.of_project(&project);
            (project, terminals)
        });
        shown.collect()
    }
}

fn gone(id: &str) -> ActError {
    ActError::not_found("terminal", id)
}

impl Terminals {
    /// The terminals of a runtime that starts: none yet.
    pub fn begin(parts: Parts) -> Self {
        let this = Self(Arc::new(Inner {
            parts,
            open: Mutex::default(),
            opening: KeyedLock::new(),
            told: Arc::default(),
        }));
        let (parts, looking) = (&this.0.parts, Arc::downgrade(&this.0));
        let looks = move || {
            let inner = looking.upgrade();
            async move {
                if let Some(inner) = inner {
                    Self(inner).look().await;
                }
            }
        };
        let (name, scope) = ("Terminals.front", &parts.scope);
        let looks = parts
            .background
            .every(name, scope, LOOKS_EVERY, First::Now, looks);
        drop(looks);
        this
    }

    fn get(&self, id: &str) -> Option<Arc<Terminal>> {
        let open = locked(&self.0.open);
        open.iter().find(|one| one.facts.id == id).cloned()
    }

    fn is_open(&self, terminal: &Arc<Terminal>) -> bool {
        let open = locked(&self.0.open);
        open.iter().any(|one| Arc::ptr_eq(one, terminal))
    }

    fn forget(&self, terminal: &Arc<Terminal>) {
        locked(&self.0.open).retain(|one| !Arc::ptr_eq(one, terminal));
    }

    /// Opens one by the id the client gave it; one of that id already open is the one given.
    pub async fn open(&self, asked: ToOpen) -> Result<ShownTerminal, ActError> {
        let id = asked.id.clone();
        self.0.opening.with_lock(&id, self.opened(asked)).await
    }

    async fn opened(&self, asked: ToOpen) -> Result<ShownTerminal, ActError> {
        if let Some(there) = self.get(&asked.id) {
            return Ok(there.shown());
        }
        let parts = &self.0.parts;
        // One of no task has no folder that goes; and on a worker nothing is held: it opens there in minutes, which its
        // lead's start would wait for.
        let place = parts.places.place(&asked).await?;
        let terminal = if asked.task_id.is_none() || place.there.is_some() {
            self.begun(asked, place).await?
        } else {
            // Its folder can't go between being found and the shell being among those that close with it: found again
            // where it went since.
            let (mut begun, whose) = (None, asked.clone());
            let begins = async {
                let path = place.path.clone();
                let is_here = on_disk(move || path.exists()).await.unwrap_or(false);
                let place = match is_here {
                    true => Ok(place),
                    false => parts.places.place(&asked).await,
                };
                begun = Some(match place {
                    Ok(place) => self.begun(asked, place).await,
                    Err(error) => Err(error),
                });
            };
            parts
                .places
                .while_folders_stay(&whose, Box::pin(begins))
                .await;
            let nothing = || ReadError::unreadable("a terminal", "nothing began it");
            begun.unwrap_or_else(|| Err(nothing().into()))?
        };
        // Removing a project also closes its terminals. If that happened while this one was opening and wasn't among them
        // yet, it is closed here.
        let there = parts.places.is_there(&terminal.facts.project_id).await;
        if !matches!(there, Ok(true)) {
            self.forget(&terminal);
            terminal.close();
            terminal.gone.wait().await;
            return Err(there.map_or_else(ActError::from, |_| {
                refused(LaunchRefusedWhy::ProjectRemoved)
            }));
        }
        self.0.told.tell(&terminal.facts.project_id);
        Ok(terminal.shown())
    }

    /// Starts one's shell where it opens: from then it is among those open.
    async fn begun(&self, asked: ToOpen, place: Opens) -> Result<Arc<Terminal>, ActError> {
        let parts = &self.0.parts;
        let platform = Platform::here();
        let shell = shell_of(platform, &parts.env, |path| Path::new(path).exists());
        let env = env_of(&parts.env, platform).with(&place.env);
        let starts = Starts {
            program: shell.file.clone().into(),
            args: shell.args.iter().map(Into::into).collect(),
            cwd: place.path.clone(),
            env: (env.iter())
                .map(|(name, value)| (name.into(), value.into()))
                .collect(),
            cols: asked.cols,
            rows: asked.rows,
        };
        let refused = |words: String| ReadError::Refused { by: "Error", words };
        let is_there = place.there.is_some();
        let opened = if let Some(there) = place.there {
            let opened = there.opens(asked.cols, asked.rows, &parts.scope).await;
            opened.map_err(refused)?
        } else {
            let opens = parts.opens.clone();
            let opened = on_disk(move || opens.open(&starts)).await?;
            opened.map_err(|why| {
                refused(format!(
                    "Althar couldn't start {}: {why}",
                    base_of(&shell.file)
                ))
            })?
        };
        let now = parts.background.clock().now_millis();
        let facts = Facts {
            id: asked.id,
            project_id: asked.project_id,
            task_id: asked.task_id,
            launch_id: asked.launch_id,
            folder: place.path,
            at: place.at,
            shell: shell.file,
            started_at: iso_of_millis(now),
            pid: opened.pid,
            is_there,
        };
        // From here what holds it has it closed, whatever becomes of its opening.
        let (terminal, held) = Terminal::new(facts, opened);
        locked(&self.0.open).push(terminal.clone());
        self.hold(terminal.clone(), held);
        Ok(terminal)
    }

    fn hold(&self, terminal: Arc<Terminal>, held: Held) {
        let this = self.clone();
        let parts = &self.0.parts;
        let holding = move |_| async move {
            let stops = this.0.parts.scope.closing();
            let ended = terminal.hold(held, stops).await;
            // Ended well, by `exit` or the last key, it is gone, as in an editor; not well, it stays to say how.
            match ended {
                Some(exit) if exit.code != 0 || exit.signalled => terminal.end(exit.code),
                _ => {
                    this.forget(&terminal);
                    terminal.end(0);
                }
            }
            terminal.gone.open();
            this.0.told.tell(&terminal.facts.project_id);
        };
        let held = parts
            .background
            .hold("Terminals.shell", &parts.scope, holding);
        drop(held);
    }

    /// The project's, in the order they opened.
    pub fn of_project(&self, project_id: &str) -> Vec<ShownTerminal> {
        let open = locked(&self.0.open);
        let ours = open.iter().filter(|one| one.facts.project_id == project_id);
        ours.map(|one| one.shown()).collect()
    }

    /// The projects' terminals as they change, from now on.
    pub fn watch(&self) -> Changes {
        Changes {
            terminals: self.clone(),
            since: self.0.told.watch(),
        }
    }

    /// How many, in every project, run something in front of their shell: what quitting would stop.
    pub fn busy(&self) -> usize {
        let open = locked(&self.0.open);
        open.iter().filter(|one| one.shown().busy).count()
    }

    /// What one printed, kept to its end, then each piece as it comes, until it ends or is closed.
    pub fn attach(&self, id: &str) -> Result<Attached, ActError> {
        Ok(self.get(id).ok_or_else(|| gone(id))?.attach())
    }

    /// What is asked of one, done in its turn: asked for as it comes, and done only once this is waited on.
    fn in_turn<D: FnOnce(&Terminal) + Send + 'static>(
        &self,
        id: &str,
        done: D,
    ) -> impl Future<Output = Result<(), ActError>> + Send + 'static + use<D> {
        let asked = self.get(id).map(|one| (one.line.join(), one));
        let (this, id) = (self.clone(), id.to_owned());
        async move {
            let Some((place, terminal)) = asked else {
                return Err(gone(&id));
            };
            place.turn().await;
            if !this.is_open(&terminal) {
                return Err(gone(&id));
            }
            done(&terminal);
            Ok(())
        }
    }

    /// Types into it.
    pub fn write(
        &self,
        id: &str,
        text: String,
    ) -> impl Future<Output = Result<(), ActError>> + Send + 'static + use<> {
        self.in_turn(id, move |terminal| terminal.write(text))
    }

    /// Gives it a new size, in characters.
    pub fn resize(
        &self,
        id: &str,
        cols: u16,
        rows: u16,
    ) -> impl Future<Output = Result<(), ActError>> + Send + 'static + use<> {
        self.in_turn(id, move |terminal| terminal.resize(cols, rows))
    }

    /// Closes it: its shell, and whatever runs in it, stop.
    pub fn close(&self, id: &str) {
        if let Some(terminal) = self.get(id) {
            self.forget(&terminal);
            terminal.close();
            self.0.told.tell(&terminal.facts.project_id);
        }
    }

    /// Closes every terminal of a project, or only a task's, over once their shells are gone.
    pub async fn close_all(&self, project_id: &str, task_id: Option<&str>) {
        let is_ours = |one: &Arc<Terminal>| {
            one.facts.project_id == project_id
                && task_id.is_none_or(|task_id| one.facts.task_id.as_deref() == Some(task_id))
        };
        let ours: Vec<_> = {
            let mut open = locked(&self.0.open);
            open.extract_if(.., |one| is_ours(one)).collect()
        };
        if ours.is_empty() {
            return;
        }
        for one in &ours {
            one.close();
        }
        self.0.told.tell(project_id);
        let gone = join_all(ours.iter().map(|one| one.gone.wait()));
        if tokio::time::timeout(GONE_WITHIN, gone).await.is_err() {
            tracing::warn!("The shell of a closed terminal hasn’t gone");
        }
    }

    /// Reads what runs in front of each shell, and tells of the projects where that changed.
    async fn look(&self) {
        let all = locked(&self.0.open).clone();
        let opens = &self.0.parts.opens;
        let says = opens.says_front();
        let (says, asked): (Vec<_>, Vec<_>) =
            (all.into_iter()).partition(|one| says || one.facts.is_there);
        let mut changed: Vec<_> = says.into_iter().filter(|one| one.look()).collect();
        // Read only where one moved: it lists every process, too much to do at every look.
        let due: Vec<_> = asked.into_iter().filter(|one| one.is_due()).collect();
        if !due.is_empty() {
            let shells: Vec<u32> = due.iter().map(|one| one.facts.pid).collect();
            let opens = opens.clone();
            let programs = on_disk(move || opens.programs_in(&shells)).await;
            if let Ok(Some(mut programs)) = programs {
                let mut found = |one: &Arc<Terminal>| {
                    let program = programs.remove(&one.facts.pid);
                    one.found(program.unwrap_or_default())
                };
                changed.extend(due.into_iter().filter(|one| found(one)));
            }
        }
        let projects: BTreeSet<_> = changed.iter().map(|one| &one.facts.project_id).collect();
        for project in projects {
            self.0.told.tell(project);
        }
    }
}

/// A shell's file, by its name alone.
fn base_of(file: &str) -> &str {
    file.rsplit('/').next().unwrap_or(file)
}

/// A terminal as the wire has it.
pub fn wire_of(terminal: &ShownTerminal) -> WireTerminal {
    WireTerminal {
        busy: terminal.busy,
        exited: terminal.exited.map(|code| ShownTerminalExited {
            code: (code as f64).into(),
            extra: Default::default(),
        }),
        folder: terminal.folder.to_string_lossy().into_owned(),
        id: terminal.id.clone(),
        launch_id: terminal.launch_id.clone(),
        project_id: terminal.project_id.clone(),
        started_at: terminal.started_at.clone(),
        task_id: terminal.task_id.clone(),
        title: terminal.title.clone(),
        r#where: terminal.at.clone(),
        extra: Default::default(),
    }
}
