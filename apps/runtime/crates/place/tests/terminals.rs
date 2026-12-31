//! The person's own terminals, held to packages/runtime/tests/workspace/launches/terminals.test.ts: with shells the tests
//! play, and with the system's own.

use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_agents::system::Variables;
use althar_kit::background::{Background, KeyedLock, Scope};
use althar_kit::clock::SystemClock;
use althar_kit::machine::terminal::{Exit, Screen, Shell, Starts, Terminal};
use althar_rt_place::launches::terminals::{
    Attached, Chunk, Kept, Opens, OpensTerminals, Parts, PersonsShell, PlacesTerminals,
    ShownTerminal, Terminals, ToOpen, env_of, is_shell, shell_of,
};
use althar_rt_store::{ActError, ReadError};
use althar_rules::system::Platform;
use futures_util::future::BoxFuture;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _, DuplexStream, duplex};
use tokio::sync::watch;

const WITHIN: Duration = Duration::from_secs(20);
/// Long enough for what is under way to have come, where nothing should.
const A_WHILE: Duration = Duration::from_millis(80);

/// What was done to a shell the test plays, and what it is made to say.
#[derive(Default)]
struct Played {
    front: Mutex<Option<String>>,
    sizes: Mutex<Vec<(u16, u16)>>,
    hung_up: Mutex<u32>,
    killed: Mutex<u32>,
}

struct PlayedScreen(Arc<Played>);

impl Screen for PlayedScreen {
    fn resize(&self, cols: u16, rows: u16) {
        self.0.sizes.lock().unwrap().push((cols, rows));
    }

    fn front(&self) -> Option<String> {
        self.0.front.lock().unwrap().clone()
    }
}

struct PlayedShell {
    played: Arc<Played>,
    ended: watch::Receiver<Option<Exit>>,
    ends: watch::Sender<Option<Exit>>,
    /// Whether it goes as it is hung up.
    minds: bool,
}

const SIGNALLED: Exit = Exit {
    code: 0,
    signalled: true,
};

impl Shell for PlayedShell {
    fn ended(&mut self) -> BoxFuture<'_, Exit> {
        Box::pin(async move {
            let ended = self.ended.wait_for(Option::is_some).await;
            (*ended.unwrap()).unwrap()
        })
    }

    fn hang_up(&mut self) {
        *self.played.hung_up.lock().unwrap() += 1;
        if self.minds {
            self.ends.send_replace(Some(SIGNALLED));
        }
    }

    fn kill(&mut self) {
        *self.played.killed.lock().unwrap() += 1;
        self.ends.send_replace(Some(SIGNALLED));
    }
}

/// The test's end of a shell it plays.
struct Play {
    starts: Starts,
    played: Arc<Played>,
    prints: DuplexStream,
    typed: DuplexStream,
    ends: watch::Sender<Option<Exit>>,
}

impl Play {
    async fn print(&mut self, text: &str) {
        self.prints.write_all(text.as_bytes()).await.unwrap();
    }

    fn end(self, code: i64, signalled: bool) {
        self.ends.send_replace(Some(Exit { code, signalled }));
    }

    async fn typed(&mut self, bytes: usize) -> String {
        let mut typed = vec![0; bytes];
        let reading = self.typed.read_exact(&mut typed);
        tokio::time::timeout(WITHIN, reading)
            .await
            .unwrap()
            .unwrap();
        String::from_utf8(typed).unwrap()
    }

    fn runs(&self, front: &str) {
        *self.played.front.lock().unwrap() = Some(front.to_owned());
    }
}

/// How much of what a shell prints its terminal holds before it is held itself.
const HOLDS: usize = 4096;

/// Shells the test plays.
struct Plays {
    opened: Mutex<Vec<Play>>,
    minds: bool,
    /// What each shell runs, where its terminal can't say, and who asked.
    programs: Option<Mutex<BTreeMap<u32, String>>>,
    asked: Mutex<Vec<Vec<u32>>>,
    refuses: Option<&'static str>,
    /// What the next one to open waits for.
    waits: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
}

const PID: u32 = 4_242;

impl OpensTerminals for Plays {
    fn open(&self, starts: &Starts) -> io::Result<Terminal> {
        if let Some(why) = self.refuses {
            return Err(io::Error::other(why));
        }
        if let Some(waits) = self.waits.lock().unwrap().take() {
            waits.recv().unwrap();
        }
        let (prints, output) = duplex(HOLDS);
        let (input, typed) = duplex(HOLDS);
        let (ends, ended) = watch::channel(None);
        let played = Arc::<Played>::default();
        let shell = PlayedShell {
            played: played.clone(),
            ended,
            ends: ends.clone(),
            minds: self.minds,
        };
        let screen = Box::new(PlayedScreen(played.clone()));
        self.opened.lock().unwrap().push(Play {
            starts: starts.clone(),
            played,
            prints,
            typed,
            ends,
        });
        Ok(Terminal {
            pid: PID,
            output: Box::new(output),
            input: Box::new(input),
            screen,
            shell: Box::new(shell),
        })
    }

    fn says_front(&self) -> bool {
        self.programs.is_none()
    }

    fn programs_in(&self, shells: &[u32]) -> Option<BTreeMap<u32, String>> {
        self.asked.lock().unwrap().push(shells.to_vec());
        Some(self.programs.as_ref()?.lock().unwrap().clone())
    }
}

/// The folders terminals open in.
#[derive(Default)]
struct Places {
    asked: Mutex<Vec<ToOpen>>,
    /// Where all open, rather than somewhere only said.
    all_in: Option<PathBuf>,
    removed: Mutex<bool>,
    /// The tasks' folders, one thing at a time.
    folders: KeyedLock,
}

impl PlacesTerminals for Places {
    fn place(&self, asked: &ToOpen) -> BoxFuture<'static, Result<Opens, ActError>> {
        self.asked.lock().unwrap().push(asked.clone());
        let (path, at) = match (&asked.launch_id, &asked.task_id) {
            (Some(_), _) => ("/runs/ios".to_owned(), "main"),
            (None, None) => ("/repo".to_owned(), "althar"),
            (None, Some(task)) => (format!("/worktrees/{task}"), "A task"),
        };
        let stack = asked
            .task_id
            .iter()
            .map(|_| ("COMPOSE_PROJECT_NAME", "a-task"));
        let opens = Opens {
            path: self.all_in.clone().unwrap_or_else(|| path.into()),
            at: at.to_owned(),
            env: stack.collect(),
            there: None,
        };
        Box::pin(async move { Ok(opens) })
    }

    fn while_folders_stay<'a>(
        &'a self,
        asked: &'a ToOpen,
        work: BoxFuture<'a, ()>,
    ) -> BoxFuture<'a, ()> {
        match &asked.task_id {
            None => work,
            Some(task) => Box::pin(self.folders.with_lock(task, work)),
        }
    }

    fn is_there(&self, _: &str) -> BoxFuture<'static, Result<bool, ReadError>> {
        let is_there = !*self.removed.lock().unwrap();
        Box::pin(async move { Ok(is_there) })
    }
}

/// The terminals, and what the test knows of them.
struct Stage {
    terminals: Terminals,
    plays: Arc<Plays>,
    places: Arc<Places>,
    background: Background,
    scope: Scope,
}

fn begun(opens: Arc<dyn OpensTerminals>, places: Arc<Places>, plays: Arc<Plays>) -> Stage {
    let background = Background::new(SystemClock::shared());
    let scope = Scope::new();
    let terminals = Terminals::begin(Parts {
        places: places.clone(),
        opens,
        env: Variables::of_this_process(),
        background: background.clone(),
        scope: scope.child(),
    });
    Stage {
        terminals,
        plays,
        places,
        background,
        scope,
    }
}

fn plays() -> Plays {
    Plays {
        opened: Mutex::default(),
        minds: true,
        programs: None,
        asked: Mutex::default(),
        refuses: None,
        waits: Mutex::default(),
    }
}

fn staged(plays: Plays) -> Stage {
    let plays = Arc::new(plays);
    begun(plays.clone(), Arc::default(), plays)
}

fn to_open(id: &str, task: Option<&str>) -> ToOpen {
    ToOpen {
        id: id.to_owned(),
        project_id: "p".to_owned(),
        task_id: task.map(str::to_owned),
        launch_id: None,
        cols: 80,
        rows: 24,
    }
}

impl Stage {
    async fn opens(&self, id: &str, task: Option<&str>) -> ShownTerminal {
        self.terminals.open(to_open(id, task)).await.unwrap()
    }

    async fn plays_one(&self, id: &str) -> Play {
        self.opens(id, None).await;
        self.played()
    }

    /// The shell opened last.
    fn played(&self) -> Play {
        self.plays.opened.lock().unwrap().pop().unwrap()
    }

    fn all(&self) -> Vec<ShownTerminal> {
        self.terminals.of_project("p")
    }

    /// The one terminal there is: whether it is busy, and with what.
    fn front(&self) -> (bool, String) {
        let one = self.all().remove(0);
        (one.busy, one.title)
    }

    async fn looks(&self, times: usize) {
        for _ in 0..times {
            self.background.tick("Terminals.front").await.unwrap();
        }
    }

    async fn until(&self, holds: impl Fn(&Self) -> bool) {
        let holding = async {
            while !holds(self) {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        };
        tokio::time::timeout(WITHIN, holding).await.unwrap();
    }
}

/// What a window reads until it holds `wanted`, how its shell ended said as text.
async fn reads(window: &mut Attached, wanted: &str) -> String {
    let mut read = String::new();
    let reading = async {
        while !read.contains(wanted) {
            for chunk in window.next().await.expect("more to come") {
                match chunk {
                    Chunk::Printed(text) => read.push_str(&text),
                    Chunk::Ended(code) => read.push_str(&format!("[exit {code}]")),
                }
            }
        }
    };
    let done = tokio::time::timeout(WITHIN, reading).await;
    done.unwrap_or_else(|_| panic!("{wanted} never came"));
    read
}

fn is_missing(answer: Result<impl Sized, ActError>) -> bool {
    matches!(
        answer.err(),
        Some(ActError::Read(ReadError::NotFound { .. }))
    )
}

#[tokio::test]
async fn one_opens_in_the_folder_asked_for_once_by_its_id_and_says_so() {
    let stage = staged(plays());
    let mut told = stage.terminals.watch();
    let project = stage.opens("term_project1", None).await;
    let task = ToOpen {
        cols: 100,
        rows: 30,
        ..to_open("term_task0001", Some("t"))
    };
    let task = stage.terminals.open(task).await.unwrap();
    let run = ToOpen {
        launch_id: Some("l".to_owned()),
        ..to_open("term_fromrun1", None)
    };
    // Asked for twice at once, it opens once.
    let (run, again) = tokio::join!(stage.terminals.open(run.clone()), stage.terminals.open(run));
    let run = run.unwrap();
    assert_eq!(run, again.unwrap());
    assert_eq!(project, stage.opens("term_project1", None).await);
    let seen: Vec<_> = [&project, &task, &run]
        .map(|one| (one.folder.to_str().unwrap().to_owned(), one.at.clone()))
        .into();
    let said = [
        ("/repo", "althar"),
        ("/worktrees/t", "A task"),
        ("/runs/ios", "main"),
    ];
    assert_eq!(
        seen,
        said.map(|(path, at)| (path.to_owned(), at.to_owned()))
    );
    // The task's is looked for again while its folder is held, as the one found isn't there: these are made up.
    assert_eq!(stage.places.asked.lock().unwrap().len(), 4);

    let opened = std::mem::take(&mut *stage.plays.opened.lock().unwrap());
    assert_eq!(opened.len(), 3);
    let starts = &opened[1].starts;
    assert_eq!(
        (starts.cwd.to_str(), starts.cols, starts.rows),
        (Some("/worktrees/t"), 100, 30)
    );
    let of = |play: &Play, name: &str| {
        let value = play.starts.env.get(std::ffi::OsStr::new(name));
        value.map(|value| value.to_str().unwrap().to_owned())
    };
    assert_eq!(of(&opened[0], "TERM").as_deref(), Some("xterm-256color"));
    // In a task's own folder, its shell knows the stack its setup started.
    assert_eq!(
        of(&opened[1], "COMPOSE_PROJECT_NAME").as_deref(),
        Some("a-task")
    );
    let ids: Vec<_> = stage.all().into_iter().map(|one| one.id).collect();
    assert_eq!(ids, ["term_project1", "term_task0001", "term_fromrun1"]);
    assert!(stage.terminals.of_project("elsewhere").is_empty());
    // One who watches slowly is told once, of all there are.
    let changed = told.next().await;
    assert_eq!(changed, [("p".to_owned(), stage.all())]);
}

#[tokio::test]
async fn what_it_prints_goes_to_each_window_and_to_one_that_attaches_later() {
    let stage = staged(plays());
    let mut shell = stage.plays_one("term_project1").await;
    let mut first = stage.terminals.attach("term_project1").unwrap();
    shell.print("$ ").await;
    shell.print("ls\r\n").await;
    assert_eq!(reads(&mut first, "ls\r\n").await, "$ ls\r\n");
    let mut second = stage.terminals.attach("term_project1").unwrap();
    assert_eq!(reads(&mut second, "ls\r\n").await, "$ ls\r\n");
    // A character that comes in two pieces is whole.
    let (half, rest) = "é.txt\r\n".as_bytes().split_at(1);
    shell.prints.write_all(half).await.unwrap();
    tokio::time::sleep(A_WHILE).await;
    shell.prints.write_all(rest).await.unwrap();
    assert_eq!(reads(&mut second, "\n").await, "é.txt\r\n");
    assert_eq!(reads(&mut first, "\n").await, "é.txt\r\n");
    stage
        .terminals
        .write("term_project1", "echo hi\r".to_owned())
        .await
        .unwrap();
    stage
        .terminals
        .resize("term_project1", 120, 40)
        .await
        .unwrap();
    assert_eq!(shell.typed(8).await, "echo hi\r");
    assert_eq!(*shell.played.sizes.lock().unwrap(), [(120, 40)]);
}

#[tokio::test]
async fn a_window_that_attaches_as_it_prints_loses_nothing_and_reads_nothing_twice() {
    let stage = staged(plays());
    let mut shell = stage.plays_one("term_project1").await;
    let lines = 4_000;
    let all: String = (0..lines).map(|line| format!("line {line}\r\n")).collect();
    let last = format!("line {}\r\n", lines - 1);
    let prints = async {
        for piece in all.as_bytes().chunks(97) {
            shell.prints.write_all(piece).await.unwrap();
            tokio::task::yield_now().await;
        }
    };
    let attaches = futures_util::future::join_all((0..20_u64).map(|at| {
        let (stage, last) = (&stage, &last);
        async move {
            tokio::time::sleep(Duration::from_millis(at)).await;
            let mut window = stage.terminals.attach("term_project1").unwrap();
            reads(&mut window, last).await
        }
    }));
    let ((), read) = tokio::join!(prints, attaches);
    assert!(read.iter().all(|read| *read == all));
}

#[tokio::test]
async fn keys_go_in_the_order_they_were_pressed_whichever_is_answered_first() {
    let stage = staged(plays());
    let mut shell = stage.plays_one("term_project1").await;
    let keys: Vec<String> = (0..200).map(|key| format!("{key};")).collect();
    let pressed: Vec<_> = (keys.iter())
        .map(|key| stage.terminals.write("term_project1", key.clone()))
        .collect();
    // One given up before its turn keeps none back.
    drop(stage.terminals.write("term_project1", "never".to_owned()));
    let after = stage.terminals.write("term_project1", "after".to_owned());
    let answered = futures_util::future::join_all(pressed.into_iter().rev());
    let (after, answered) = tokio::join!(after, answered);
    assert!(after.is_ok() && answered.iter().all(Result::is_ok));
    let all = keys.concat() + "after";
    assert_eq!(shell.typed(all.len()).await, all);
}

/// Prints until its terminal takes no more: how many lines went.
async fn printed_until_held(shell: &mut Play) -> usize {
    for line in 0.. {
        let text = format!("line {line} {}\r\n", "x".repeat(1_000));
        let print = shell.print(&text);
        if tokio::time::timeout(Duration::from_millis(500), print)
            .await
            .is_err()
        {
            return line;
        }
        assert!(line < 10_000, "it was never held");
    }
    unreachable!()
}

#[tokio::test]
async fn a_window_that_cannot_keep_up_holds_the_shell_until_it_has() {
    let stage = staged(plays());
    let mut shell = stage.plays_one("term_project1").await;
    let mut window = stage.terminals.attach("term_project1").unwrap();
    let went = printed_until_held(&mut shell).await;
    // It reads all that waited, and the shell goes on.
    let read = reads(&mut window, &format!("line {} ", went - 1)).await;
    for line in 0..went {
        assert!(read.contains(&format!("line {line} x")), "line {line}");
    }
    let goes_on = shell.print("\r\ngoes on\r\n");
    let (read, ()) = tokio::join!(reads(&mut window, "goes on"), goes_on);
    assert!(read.ends_with("goes on\r\n"));

    // One that leaves while behind holds it no longer.
    let left = stage.terminals.attach("term_project1").unwrap();
    drop(window);
    printed_until_held(&mut shell).await;
    drop(left);
    let goes_on = shell.print("alone\r\n");
    tokio::time::timeout(WITHIN, goes_on).await.unwrap();
}

#[tokio::test]
async fn a_window_behind_is_told_it_ended_after_all_it_printed() {
    let stage = staged(plays());
    let mut shell = stage.plays_one("term_project1").await;
    let mut window = stage.terminals.attach("term_project1").unwrap();
    let went = printed_until_held(&mut shell).await;
    shell.end(1, false);
    stage.until(|stage| stage.all()[0].exited == Some(1)).await;
    let read = reads(&mut window, "[exit 1]").await;
    assert!(read.contains(&format!("line {} x", went - 1)));
    assert!(read.ends_with("[exit 1]"));
    assert!(window.next().await.is_none());
}

#[tokio::test]
async fn what_runs_in_front_says_that_closing_it_stops_something() {
    let stage = staged(plays());
    let shell = stage.plays_one("term_project1").await;
    let other = ToOpen {
        project_id: "q".to_owned(),
        ..to_open("term_other001", None)
    };
    stage.terminals.open(other).await.unwrap();
    assert!(!stage.front().0);
    assert_eq!(stage.terminals.busy(), 0);
    let mut told = stage.terminals.watch();
    shell.runs("/usr/local/bin/bun");
    stage.looks(1).await;
    assert_eq!(stage.front(), (true, "bun".to_owned()));
    assert_eq!(told.next().await, [("p".to_owned(), stage.all())]);
    assert_eq!(stage.terminals.busy(), 1);
    stage.terminals.close("term_project1");
    assert!(stage.all().is_empty());
    assert_eq!(stage.terminals.busy(), 0);
    stage
        .until(|_| *shell.played.hung_up.lock().unwrap() == 1)
        .await;
}

#[tokio::test]
async fn what_runs_is_found_among_the_processes_once_it_moved_and_is_still() {
    let stage = staged(Plays {
        programs: Some(Mutex::default()),
        ..plays()
    });
    let runs = |name: Option<&str>| {
        let programs = name.map(|name| (PID, name.to_owned()));
        *stage.plays.programs.as_ref().unwrap().lock().unwrap() = programs.into_iter().collect();
    };
    let mut shell = stage.plays_one("term_project1").await;
    stage.looks(3).await;
    assert!(stage.plays.asked.lock().unwrap().is_empty());
    assert!(!stage.front().0);

    runs(Some("PING.EXE"));
    stage
        .terminals
        .write("term_project1", "ping\r".to_owned())
        .await
        .unwrap();
    stage.looks(3).await;
    assert_eq!(*stage.plays.asked.lock().unwrap(), [[PID]]);
    assert_eq!(stage.front(), (true, "PING".to_owned()));

    // It ended, and the shell's prompt says so by printing.
    runs(None);
    let mut window = stage.terminals.attach("term_project1").unwrap();
    shell.print("PS> ").await;
    reads(&mut window, "PS> ").await;
    stage.looks(3).await;
    assert!(!stage.front().0);

    // One that never stops printing is read all the same, now and then.
    runs(Some("node.exe"));
    for _ in 0..7 {
        shell.print(".").await;
        reads(&mut window, ".").await;
        stage.looks(1).await;
    }
    assert_eq!(stage.front(), (true, "node".to_owned()));
}

#[tokio::test]
async fn one_that_ends_well_is_gone_and_one_that_ends_badly_stays_to_say_how() {
    let stage = staged(plays());
    let well = stage.plays_one("term_project1").await;
    stage.opens("term_project2", Some("t")).await;
    let mut badly = stage.played();
    let mut window = stage.terminals.attach("term_project2").unwrap();
    well.end(0, false);
    badly.print("bye\r\n").await;
    badly.end(130, false);
    let how = |stage: &Stage| -> Vec<_> {
        let all = stage.all().into_iter();
        all.map(|one| (one.id, one.exited, one.busy)).collect()
    };
    let left = [("term_project2".to_owned(), Some(130), false)];
    stage.until(|stage| how(stage) == left).await;
    assert_eq!(reads(&mut window, "[exit").await, "bye\r\n[exit 130]");
    // A window that comes back sees how it ended.
    let mut later = stage.terminals.attach("term_project2").unwrap();
    assert_eq!(reads(&mut later, "[exit").await, "bye\r\n[exit 130]");
    let gone = stage.terminals.write("term_project1", "x".to_owned()).await;
    assert!(is_missing(gone));
    // Keys and a new size for a shell that ended go nowhere.
    stage
        .terminals
        .write("term_project2", "x".to_owned())
        .await
        .unwrap();
    stage
        .terminals
        .resize("term_project2", 100, 30)
        .await
        .unwrap();
    // Its task's going closes it.
    stage.terminals.close_all("p", Some("t")).await;
    assert!(stage.all().is_empty());
    // One stopped by a signal stays too, though its code was 0.
    let signalled = stage.plays_one("term_signal1").await;
    signalled.end(0, true);
    stage
        .until(|stage| how(stage) == [("term_signal1".to_owned(), Some(0), false)])
        .await;
}

#[tokio::test]
async fn what_is_not_there_is_said_to_be_gone_and_closing_it_changes_nothing() {
    let stage = staged(plays());
    assert!(is_missing(stage.terminals.attach("term_none")));
    assert!(is_missing(
        stage.terminals.write("term_none", "x".to_owned()).await
    ));
    assert!(is_missing(stage.terminals.resize("term_none", 1, 1).await));
    stage.terminals.close("term_none");
    stage.terminals.close_all("nowhere", None).await;
}

#[tokio::test]
async fn one_whose_shell_cannot_start_says_why_and_is_not_kept() {
    let stage = staged(Plays {
        refuses: Some("no such file"),
        ..plays()
    });
    let failed = stage.terminals.open(to_open("term_fail0001", None)).await;
    let said = failed.unwrap_err().to_string();
    assert!(
        said.contains("couldn't start") && said.contains("no such file"),
        "{said}"
    );
    assert!(stage.all().is_empty());
}

#[tokio::test]
async fn one_that_opens_as_its_project_goes_is_closed() {
    let stage = staged(plays());
    *stage.places.removed.lock().unwrap() = true;
    assert!(
        stage
            .terminals
            .open(to_open("term_late0001", None))
            .await
            .is_err()
    );
    assert!(stage.all().is_empty());
    assert_eq!(*stage.played().played.hung_up.lock().unwrap(), 1);
}

#[tokio::test]
async fn one_that_opens_as_its_folder_goes_is_closed_with_it() {
    let (starts, started) = std::sync::mpsc::channel();
    let stage = staged(Plays {
        waits: Mutex::new(Some(started)),
        ..plays()
    });
    let opening = stage.terminals.open(to_open("term_task0001", Some("t")));
    // As a removal does, once this one is on its way: what is open there closes, then the folder goes.
    let going = async {
        while stage.places.asked.lock().unwrap().is_empty() {
            tokio::task::yield_now().await;
        }
        let closes = stage.terminals.close_all("p", Some("t"));
        let mut goes = Box::pin(stage.places.folders.with_lock("t", closes));
        let waits = tokio::time::timeout(A_WHILE, &mut goes).await;
        starts.send(()).unwrap();
        if waits.is_err() {
            goes.await;
        }
    };
    let (opened, ()) = tokio::join!(opening, going);
    opened.unwrap();
    assert!(stage.all().is_empty());
    assert_eq!(*stage.played().played.hung_up.lock().unwrap(), 1);
}

#[tokio::test]
async fn every_shell_stops_as_althar_does_and_one_deaf_to_it_is_killed() {
    let stage = staged(Plays {
        minds: false,
        ..plays()
    });
    let mut shell = stage.plays_one("term_project1").await;
    let mut window = stage.terminals.attach("term_project1").unwrap();
    shell.print("$ ").await;
    reads(&mut window, "$ ").await;
    // One opened in the moment Althar stops.
    let late = stage.plays_one("term_project2").await;
    stage.scope.close().await;
    let done = |shell: &Play| {
        let played = &shell.played;
        (
            *played.hung_up.lock().unwrap(),
            *played.killed.lock().unwrap(),
        )
    };
    assert_eq!(done(&shell), (1, 1));
    assert_eq!(done(&late).1, 1);
}

#[test]
fn starts_the_persons_own_shell_else_the_systems() {
    let here = |platform, shell: &[(&str, &str)], there: fn(&str) -> bool| {
        shell_of(platform, &shell.iter().copied().collect(), there)
    };
    let login = |file: &str| PersonsShell {
        file: file.to_owned(),
        args: &["-l"],
    };
    let fish = [("SHELL", "/opt/homebrew/bin/fish")];
    assert_eq!(
        here(Platform::MacOs, &fish, |_| true),
        login("/opt/homebrew/bin/fish")
    );
    assert_eq!(
        here(Platform::MacOs, &[("SHELL", "/gone")], |_| false),
        login("/bin/zsh")
    );
    assert_eq!(
        here(Platform::Linux, &[], |path| path == "/bin/bash"),
        login("/bin/bash")
    );
    assert_eq!(
        here(Platform::Linux, &[("SHELL", "")], |_| false),
        login("/bin/sh")
    );
    let windows = here(Platform::Windows, &[("SHELL", "/bin/zsh")], |_| true);
    assert_eq!(
        (windows.file.as_str(), windows.args),
        ("powershell.exe", &["-NoLogo"][..])
    );
}

#[test]
fn gives_the_shell_althars_environment_less_althars_own() {
    let env: Variables = [
        ("PATH", "/usr/bin"),
        ("ELECTRON_RUN_AS_NODE", "1"),
        ("ALTHAR_PROFILE", "x"),
        ("NODE_OPTIONS", "--inspect"),
        ("HOME", "/h"),
        ("npm_package_version", "0.9.0"),
    ]
    .into_iter()
    .collect();
    let told = env_of(&env, Platform::MacOs);
    let told: BTreeMap<_, _> = told.iter().collect();
    let expected = BTreeMap::from([
        ("PATH", "/usr/bin"),
        ("HOME", "/h"),
        ("npm_package_version", "0.9.0"),
        ("TERM", "xterm-256color"),
        ("COLORTERM", "truecolor"),
        ("TERM_PROGRAM", "Althar"),
        ("TERM_PROGRAM_VERSION", "0.9.0"),
        ("LANG", "en_US.UTF-8"),
    ]);
    assert_eq!(told, expected);
    let german = [("LANG", "de_DE.UTF-8")].into_iter().collect();
    assert_eq!(
        env_of(&german, Platform::Linux).get("LANG"),
        Some("de_DE.UTF-8")
    );
    assert_eq!(
        env_of(&Variables::default(), Platform::Windows).get("LANG"),
        None
    );
}

#[test]
fn tells_the_shell_from_a_program_in_front_of_it() {
    let windows = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";
    for (front, shell) in [
        ("zsh", "/bin/zsh"),
        ("-zsh", "/bin/zsh"),
        ("", "/bin/zsh"),
        ("powershell.exe", "powershell.exe"),
        ("/bin/bash", "/bin/bash"),
        ("-/bin/bash", "/bin/bash"),
        (windows, "powershell.exe"),
    ] {
        assert!(is_shell(front, shell), "{front}");
    }
    assert!(!is_shell("vim", "/bin/zsh"));
    assert!(!is_shell("/usr/bin/sleep", "/bin/bash"));
}

#[test]
fn keeps_the_end_of_what_was_printed_from_the_start_of_a_line() {
    let kept = |pieces: &[&str], most: usize| {
        let mut kept = Kept::default();
        for piece in pieces {
            kept.add(piece, most);
        }
        assert_eq!(kept.size(), kept.text().encode_utf16().count());
        kept.text()
    };
    assert_eq!(
        kept(&["first line\nsecond line\nthird\n"], 19),
        "second line\nthird\n"
    );
    assert_eq!(kept(&["a\nb\n"], 10), "a\nb\n");
    assert_eq!(kept(&["xxxxyyyyzz\nzz"], 4), "zz");
    // A piece with no line in what is kept of it goes whole.
    assert_eq!(kept(&["abcdefghij"], 4), "");
    // Counted as JavaScript does, two to a character past its first plane.
    assert_eq!(kept(&["😀😀\n😀😀"], 5), "😀😀");
    // Long pieces go whole from the front, however many there were.
    let long: Vec<String> = (0..9)
        .map(|piece| format!("{piece}\n{}\n", "x".repeat(9_997)))
        .collect();
    let long: Vec<&str> = long.iter().map(String::as_str).collect();
    assert_eq!(kept(&long, 20_000), long[7..].concat());
}

/// With the system's own shells.
#[cfg(unix)]
mod shells {
    use std::time::Instant;

    use althar_kit::machine::reader::runs;
    use althar_rt_place::launches::terminals::Computers;

    use super::*;

    fn real(at: &std::path::Path) -> Stage {
        let places = Places {
            all_in: Some(at.to_owned()),
            ..Places::default()
        };
        begun(Arc::new(Computers), Arc::new(places), Arc::new(plays()))
    }

    async fn types(stage: &Stage, text: &str) {
        stage
            .terminals
            .write("term_real0001", text.to_owned())
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn one_opens_types_says_what_runs_and_goes_whole_as_it_closes() {
        let at = tempfile::tempdir().unwrap();
        let stage = real(at.path());
        stage.opens("term_real0001", None).await;
        let mut window = stage.terminals.attach("term_real0001").unwrap();
        types(&stage, "stty size; pwd -P; echo o''ver\n").await;
        let read = reads(&mut window, "over").await;
        assert!(read.contains("24 80"), "{read}");
        let whole = at.path().canonicalize().unwrap();
        assert!(read.contains(whole.to_str().unwrap()), "{read}");
        types(&stage, "sh -c 'echo fr\"\"ont:$$:here; exec sleep 600'\n").await;
        let read = reads(&mut window, ":here\r").await;
        let front = read.rsplit("front:").next().unwrap();
        let front: u32 = front.split(':').next().unwrap().parse().unwrap();
        stage.until(|_| runs(front)).await;
        let named = async {
            while stage.front() != (true, "sleep".to_owned()) {
                stage.looks(1).await;
            }
        };
        tokio::time::timeout(WITHIN, named).await.unwrap();
        stage.terminals.close_all("p", None).await;
        stage.until(|_| !runs(front)).await;
    }

    /// As `nohup` runs one, or a server that reads its settings again as it is hung up.
    #[tokio::test]
    async fn what_minds_no_hang_up_goes_with_its_terminal() {
        let at = tempfile::tempdir().unwrap();
        let stage = real(at.path());
        stage.opens("term_real0001", None).await;
        let mut window = stage.terminals.attach("term_real0001").unwrap();
        types(
            &stage,
            "sh -c 'trap \"\" HUP; echo fr\"\"ont:$$:here; sleep 600; sleep 600'\n",
        )
        .await;
        let read = reads(&mut window, ":here\r").await;
        let front = read.rsplit("front:").next().unwrap();
        let front: u32 = front.split(':').next().unwrap().parse().unwrap();
        assert!(runs(front));
        stage.terminals.close_all("p", None).await;
        assert!(!runs(front));
    }

    /// The bytes as they were printed, held back by a window behind, however many.
    #[tokio::test]
    async fn a_chatty_shell_is_read_whole_and_in_order() {
        let at = tempfile::tempdir().unwrap();
        let stage = real(at.path());
        stage.opens("term_real0001", None).await;
        let mut window = stage.terminals.attach("term_real0001").unwrap();
        types(&stage, "echo be''gin; seq 100001 400000; echo o''ver\n").await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        let read = reads(&mut window, "\nover\r").await;
        let printed = read.split("begin\r\n").last().unwrap();
        let numbers = printed.lines().map_while(|line| line.parse::<u32>().ok());
        assert!(numbers.eq(100_001..=400_000));
    }

    /// A key's echo comes as it is typed, not once a gathering is over.
    #[tokio::test]
    async fn an_echo_comes_at_once() {
        let at = tempfile::tempdir().unwrap();
        let stage = real(at.path());
        stage.opens("term_real0001", None).await;
        let mut window = stage.terminals.attach("term_real0001").unwrap();
        types(&stage, "stty -echo; exec cat\n").await;
        types(&stage, "ready\n").await;
        reads(&mut window, "ready").await;
        let mut took: Vec<Duration> = Vec::new();
        for key in 0..100 {
            tokio::time::sleep(Duration::from_millis(5)).await;
            let pressed = Instant::now();
            types(&stage, &format!("k{key}.\n")).await;
            reads(&mut window, &format!("k{key}.")).await;
            took.push(pressed.elapsed());
        }
        took.sort();
        println!("An echo took {:?}, at the 95th {:?}", took[50], took[95]);
        assert!(took[50] < Duration::from_millis(4), "{:?}", took[50]);
    }
}
