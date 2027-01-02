//! One terminal: its shell held from its start until nothing of it runs, what it prints taken to each window as it comes and
//! its end kept, and what is typed taken to it.
//!
//! What it prints is read only while every window keeps up, so one that can't holds the shell, as an editor's does, rather
//! than Althar keeping all it printed; what it printed before it ended is read all the same, as that much is the system's
//! to hold, and no more.

use std::collections::VecDeque;
use std::future::pending;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use althar_kit::background::Latch;
use althar_kit::js::Decoder;
use althar_kit::machine::terminal::{Exit, Screen, Shell, Terminal as Opened};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
use tokio::sync::{Notify, mpsc};
use tokio::time::{Instant, timeout, timeout_at};

use super::super::launch::locked;
use super::kept::{KEPT, Kept};
use super::line::Line;
use super::shell::{is_shell, name_of};

/// How long what a terminal prints is gathered after the last of it went, and how much goes at once at most: a key's echo,
/// on its own, goes at once.
const GATHER: Duration = Duration::from_millis(4);
const GATHER_MOST: usize = 64 * 1024;
/// How much is read at once.
const READ: usize = 16 * 1024;
/// How many pieces wait for a window before its terminal is held.
const WAITING: usize = 16;
/// How long and how much is still read of a shell that ended while something it left running holds its terminal, as what
/// Node's terminals wait.
const REST: Duration = Duration::from_millis(200);
const REST_MOST: usize = 1024 * 1024;
/// How long a shell told that its terminal is closing has to go by itself.
const GOES_WITHIN: Duration = Duration::from_secs(3);
/// How many looks a terminal that never stops printing goes before its shell's program is read all the same.
const LOOKS: u32 = 5;

/// A terminal as a client is shown it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShownTerminal {
    pub id: String,
    pub project_id: String,
    pub task_id: Option<String>,
    pub launch_id: Option<String>,
    pub folder: PathBuf,
    /// Where it is, in words: the run's, the task's title, or the repository's name.
    pub at: String,
    /// What runs in it, by name.
    pub title: String,
    /// Whether something runs in front of its shell, which closing it stops.
    pub busy: bool,
    pub started_at: String,
    /// Its exit code, where it ended badly.
    pub exited: Option<i64>,
}

/// What a window attached to one is told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Chunk {
    Printed(String),
    /// Its shell ended, with this code.
    Ended(i64),
}

/// What a terminal is, from its start.
pub(super) struct Facts {
    pub id: String,
    pub project_id: String,
    pub task_id: Option<String>,
    pub launch_id: Option<String>,
    pub folder: PathBuf,
    pub at: String,
    pub shell: String,
    pub started_at: String,
    pub pid: u32,
    /// It runs on its task's worker, whose terminal says what runs in front.
    pub is_there: bool,
}

/// A terminal.
pub(super) struct Terminal {
    pub facts: Facts,
    now: Mutex<Now>,
    typed: mpsc::UnboundedSender<String>,
    /// A window took what waited for it, or left.
    took: Notify,
    /// Those asking something of it, in order.
    pub line: Arc<Line>,
    /// Open once it is asked to close.
    close: Latch,
    /// Open once its shell is gone.
    pub gone: Latch,
}

/// What of it changes.
struct Now {
    kept: Kept,
    windows: Vec<Arc<Window>>,
    /// Its size and what runs in front, until its shell ends.
    screen: Option<Box<dyn Screen>>,
    front: String,
    /// It printed or was typed to since what runs in it was last looked for: whether it has been still since, and for how
    /// many looks it went on.
    moved: Option<Moved>,
    exited: Option<i64>,
}

#[derive(Clone, Copy, Default)]
struct Moved {
    still: bool,
    looks: u32,
}

/// A window attached: what waits for it.
#[derive(Default)]
struct Window {
    waiting: Mutex<Waiting>,
    arrived: Notify,
}

#[derive(Default)]
struct Waiting {
    pieces: VecDeque<Arc<str>>,
    ended: Option<i64>,
}

impl Window {
    fn is_behind(&self) -> bool {
        locked(&self.waiting).pieces.len() >= WAITING
    }

    fn put(&self, piece: Arc<str>) {
        locked(&self.waiting).pieces.push_back(piece);
        self.arrived.notify_one();
    }

    fn end(&self, code: i64) {
        locked(&self.waiting).ended = Some(code);
        self.arrived.notify_one();
    }
}

/// What a terminal prints, to one window, for as long as it holds this.
pub struct Attached {
    terminal: Arc<Terminal>,
    window: Arc<Window>,
    over: bool,
}

impl Attached {
    /// What it printed since the last asking, once it has, then how it ended; none after that.
    pub async fn next(&mut self) -> Option<Vec<Chunk>> {
        loop {
            if self.over {
                return None;
            }
            let (pieces, ended) = {
                let mut waiting = locked(&self.window.waiting);
                (std::mem::take(&mut waiting.pieces), waiting.ended)
            };
            self.over = ended.is_some();
            let printed: String = pieces.iter().map(|piece| &**piece).collect();
            if !printed.is_empty() {
                self.terminal.took.notify_one();
            }
            let printed = Some(printed).filter(|text| !text.is_empty());
            let chunks: Vec<Chunk> = (printed.map(Chunk::Printed).into_iter())
                .chain(ended.map(Chunk::Ended))
                .collect();
            if !chunks.is_empty() {
                return Some(chunks);
            }
            self.window.arrived.notified().await;
        }
    }
}

impl Drop for Attached {
    fn drop(&mut self) {
        let mut now = self.terminal.now();
        now.windows.retain(|one| !Arc::ptr_eq(one, &self.window));
        drop(now);
        self.terminal.took.notify_one();
    }
}

/// Its shell and its ends, for what holds it.
pub(super) struct Held {
    output: Box<dyn AsyncRead + Send + Unpin>,
    input: Box<dyn AsyncWrite + Send + Unpin>,
    shell: Owned,
    typed: mpsc::UnboundedReceiver<String>,
}

/// Its shell, which goes with it: let go of before it ended, as where Althar stops in the moment it opened, it is killed.
struct Owned {
    shell: Box<dyn Shell>,
    is_over: bool,
}

impl Owned {
    async fn ended(&mut self) -> Exit {
        let exit = self.shell.ended().await;
        self.is_over = true;
        exit
    }

    /// Waits for it to go, asked to, and for what ran in front of it to.
    async fn goes(&mut self) {
        self.shell.gone().await;
        self.is_over = true;
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        if !self.is_over {
            self.shell.kill();
        }
    }
}

impl Terminal {
    pub fn new(facts: Facts, opened: Opened) -> (Arc<Self>, Held) {
        let (typed, to_type) = mpsc::unbounded_channel();
        let terminal = Self {
            facts,
            now: Mutex::new(Now {
                kept: Kept::default(),
                windows: Vec::new(),
                screen: Some(opened.screen),
                front: String::new(),
                moved: None,
                exited: None,
            }),
            typed,
            took: Notify::new(),
            line: Arc::default(),
            close: Latch::default(),
            gone: Latch::default(),
        };
        let held = Held {
            output: opened.output,
            input: opened.input,
            shell: Owned {
                shell: opened.shell,
                is_over: false,
            },
            typed: to_type,
        };
        (Arc::new(terminal), held)
    }

    fn now(&self) -> MutexGuard<'_, Now> {
        locked(&self.now)
    }

    pub fn shown(&self) -> ShownTerminal {
        let now = self.now();
        let theirs = now.screen.as_ref().and_then(|screen| screen.shell());
        let shell = theirs.as_ref().unwrap_or(&self.facts.shell);
        ShownTerminal {
            id: self.facts.id.clone(),
            project_id: self.facts.project_id.clone(),
            task_id: self.facts.task_id.clone(),
            launch_id: self.facts.launch_id.clone(),
            folder: self.facts.folder.clone(),
            at: self.facts.at.clone(),
            title: name_of(if now.front.is_empty() {
                shell
            } else {
                &now.front
            }),
            busy: now.exited.is_none() && !is_shell(&now.front, shell),
            started_at: self.facts.started_at.clone(),
            exited: now.exited,
        }
    }

    /// What it printed, kept to its end, then each piece as it comes: with nothing between lost, nor said twice.
    pub fn attach(self: &Arc<Self>) -> Attached {
        let window = Arc::<Window>::default();
        let mut now = self.now();
        let kept = now.kept.text();
        if !kept.is_empty() {
            window.put(kept.into());
        }
        match now.exited {
            Some(code) => window.end(code),
            None => now.windows.push(window.clone()),
        }
        drop(now);
        Attached {
            terminal: self.clone(),
            window,
            over: false,
        }
    }

    /// What was typed goes to its shell; nowhere, where that ended.
    pub fn write(&self, text: String) {
        let mut now = self.now();
        if now.exited.is_none() {
            now.moves();
            drop(now);
            // What holds it takes it, until it ends.
            let _ = self.typed.send(text);
        }
    }

    pub fn resize(&self, cols: u16, rows: u16) {
        if let Some(screen) = &self.now().screen {
            screen.resize(cols, rows);
        }
    }

    /// Asks its shell, and whatever runs in it, to go; whoever watches is told it ended.
    pub fn close(&self) {
        self.end(0);
        self.close.open();
    }

    /// What it printed goes to each window, and is kept.
    fn print(&self, text: &str) {
        let mut now = self.now();
        if text.is_empty() || now.exited.is_some() {
            return;
        }
        now.moves();
        now.kept.add(text, KEPT);
        let piece: Arc<str> = text.into();
        for window in &now.windows {
            window.put(piece.clone());
        }
    }

    /// Its shell ended: its windows are told, after all it printed.
    pub fn end(&self, code: i64) {
        let mut now = self.now();
        if now.exited.is_some() {
            return;
        }
        now.exited = Some(code);
        for window in now.windows.drain(..) {
            window.end(code);
        }
    }

    /// Over once no window is behind.
    async fn keeps_up(&self) {
        while self.now().windows.iter().any(|one| one.is_behind()) {
            self.took.notified().await;
        }
    }

    /// Notes what runs in front, as its terminal says it; whether that changed.
    pub fn look(&self) -> bool {
        let mut now = self.now();
        let front = now.screen.as_ref().and_then(|screen| screen.front());
        front.is_some_and(|front| now.fronts(front))
    }

    /// Notes what was found to run in front.
    pub fn found(&self, front: String) -> bool {
        self.now().fronts(front)
    }

    /// Whether what it runs is to be read now, where its terminal can't say: once it moved and is still again, or has gone
    /// on for long.
    pub fn is_due(&self) -> bool {
        let mut now = self.now();
        if now.exited.is_some() {
            return false;
        }
        match now.moved {
            None => false,
            Some(moved) if moved.still || moved.looks >= LOOKS => {
                now.moved = None;
                true
            }
            Some(moved) => {
                now.moved = Some(Moved {
                    still: true,
                    looks: moved.looks + 1,
                });
                false
            }
        }
    }

    /// Holds it until its shell is gone: how that ended by itself, or none where it was asked to close, or Althar stops.
    pub async fn hold(&self, held: Held, stops: impl Future<Output = ()>) -> Option<Exit> {
        let Held {
            output,
            input,
            mut shell,
            typed,
        } = held;
        let mut printing = Printing::new(self, output);
        let ended = {
            let ends = async {
                tokio::select! {
                    exit = shell.ended() => exit,
                    never = async { printing.goes_on().await; pending().await } => never,
                    never = async { type_in(input, typed).await; pending().await } => never,
                }
            };
            tokio::select! {
                biased;
                () = self.close.wait() => None,
                () = stops => None,
                exit = ends => Some(exit),
            }
        };
        if ended.is_some() {
            printing.rest().await;
            self.now().screen = None;
            return ended;
        }
        shell.shell.hang_up();
        // Its terminal closed, the system tells what runs in front too, which may mind it as little as its shell.
        drop(printing);
        self.end(0);
        self.now().screen = None;
        if timeout(GOES_WITHIN, shell.goes()).await.is_err() {
            shell.shell.kill();
            shell.ended().await;
            // Killed, it is gone in a moment: only one the system can't end holds what waits for this no longer.
            let _ = timeout(GOES_WITHIN, shell.goes()).await;
        }
        None
    }
}

impl Now {
    /// It moved, so what runs in it may be another program.
    fn moves(&mut self) {
        let looks = self.moved.map_or(0, |moved| moved.looks);
        self.moved = Some(Moved {
            still: false,
            looks,
        });
    }

    fn fronts(&mut self, front: String) -> bool {
        let is_new = self.exited.is_none() && self.front != front;
        if is_new {
            self.front = front;
        }
        is_new
    }
}

/// What is typed, taken to a shell as it takes it.
async fn type_in(
    mut input: Box<dyn AsyncWrite + Send + Unpin>,
    mut typed: mpsc::UnboundedReceiver<String>,
) {
    while let Some(text) = typed.recv().await {
        let written = async {
            input.write_all(text.as_bytes()).await?;
            input.flush().await
        };
        // Its terminal is gone, which its shell's end says.
        if written.await.is_err() {
            return;
        }
    }
}

/// What a terminal prints, on its way: what was read and hasn't gone stays here, wherever the reading is left.
struct Printing<'a> {
    terminal: &'a Terminal,
    output: Box<dyn AsyncRead + Send + Unpin>,
    decoder: Decoder,
    buffer: Vec<u8>,
    gathered: String,
    went: Instant,
}

impl<'a> Printing<'a> {
    fn new(terminal: &'a Terminal, output: Box<dyn AsyncRead + Send + Unpin>) -> Self {
        Self {
            terminal,
            output,
            decoder: Decoder::default(),
            buffer: vec![0; READ],
            gathered: String::new(),
            went: Instant::now(),
        }
    }

    /// Reads what there is, once there is something: how much, none where nothing holds the terminal any more.
    async fn read(&mut self) -> Option<usize> {
        let read = self.output.read(&mut self.buffer).await;
        let read = read.ok().filter(|&read| read > 0)?;
        let piece = self.buffer.get(..read).unwrap_or_default();
        self.gathered.push_str(&self.decoder.read(piece));
        Some(read)
    }

    fn goes(&mut self) {
        self.terminal.print(&self.gathered);
        self.gathered.clear();
        self.went = Instant::now();
    }

    /// Takes what it prints to its windows, while each keeps up, until nothing holds the terminal any more.
    async fn goes_on(&mut self) {
        loop {
            self.terminal.keeps_up().await;
            let mut more = self.read().await;
            let until = self.went + GATHER;
            while more.is_some() && self.gathered.len() < GATHER_MOST {
                match timeout_at(until, self.read()).await {
                    Ok(read) => more = read,
                    Err(_) => break,
                }
            }
            self.goes();
            if more.is_none() {
                return;
            }
        }
    }

    /// Takes the rest of what it printed, its shell ended.
    async fn rest(&mut self) {
        let until = Instant::now() + REST;
        let mut most = REST_MOST;
        while let Ok(Some(read)) = timeout_at(until, self.read()).await {
            if self.gathered.len() >= GATHER_MOST {
                self.goes();
            }
            most = most.saturating_sub(read);
            if most == 0 {
                break;
            }
        }
        let left = self.decoder.end();
        self.gathered.push_str(&left);
        self.goes();
    }
}
